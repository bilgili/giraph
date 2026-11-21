//! The primitive read surface of a graph (add-mcp-query-server D1, D5).
//!
//! Every index store backend and the working overlay implement [`GraphRead`];
//! the query layer builds every tool from these reads, so a new backend adds
//! no query code. Reads are batched and async, and every future is `Send`
//! (D15), because `rmcp` runs each request as its own task.
//!
//! Order rule (D1): a read with no `limit` returns a set, which the caller
//! may not rely on the order of; a read with a `limit` (and `find_nodes`)
//! cuts in the canonical order of the model, so the cut is the same on
//! every backend.

use std::collections::BTreeSet;
use std::fmt;
use std::future::Future;

use gg_extract::Kind;

use crate::graph::fold::{FoldError, Keys, PreState};
use crate::graph::model::{Dep, Edge, EdgeKind, Graph, Node, NodeId, Target};

#[derive(Debug)]
pub enum Error {
    /// A delta the validator rejected, or a key the loader did not load.
    Fold(FoldError),
    /// Another writer holds the store (SQLite busy, pool timeout): D8 step 4.
    Busy(String),
    /// Any other backend failure.
    Backend(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Fold(e) => e.fmt(f),
            Error::Busy(m) => write!(f, "store busy: {m}"),
            Error::Backend(m) => write!(f, "store: {m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<FoldError> for Error {
    fn from(e: FoldError) -> Error {
        Error::Fold(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Qn,
    Name,
    /// `qn` or `name` (query-answer-economy D3): `Exact`, `Prefix`, and
    /// `Suffix` match either field, `Substring` matches `qn`.
    Any,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    Exact,
    Prefix,
    Substring,
    /// The value ends with the text (query-answer-economy D2 step 2).
    Suffix,
}

/// `find_nodes` and `count_nodes` arguments. Matching is byte-exact (no
/// case folding, no wildcards). Result order (query-answer-economy D6): the
/// rank of the name (equal to `text`, then starts with it, then the rest),
/// then `qn` bytes, then id; at most `limit` rows. `count_nodes` stops
/// counting at `limit`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeQuery {
    pub text: String,
    pub field: Field,
    pub mode: Match,
    /// Empty: every kind.
    pub kinds: Vec<Kind>,
    pub file_prefix: Option<String>,
    /// Language rows to leave out (query-answer-economy D7), by
    /// [`Node::lang`]; a File or Folder node always stays.
    pub exclude_langs: Vec<String>,
    pub limit: usize,
}

impl NodeQuery {
    pub fn matches(&self, n: &Node) -> bool {
        self.matches_with(n, || n.lang())
    }

    /// [`matches`](Self::matches) with the language of `n` from `lang`,
    /// which it calls only when a language filter decides.
    pub fn matches_with(&self, n: &Node, lang: impl FnOnce() -> &'static str) -> bool {
        let one = |v: &str| match self.mode {
            Match::Exact => v == self.text,
            Match::Prefix => v.starts_with(&self.text),
            Match::Substring => v.contains(&self.text),
            Match::Suffix => v.ends_with(&self.text),
        };
        let hit = match (self.field, self.mode) {
            (Field::Qn, _) | (Field::Any, Match::Substring) => one(&n.qn),
            (Field::Name, _) => one(&n.name),
            (Field::Any, _) => one(&n.qn) || one(&n.name),
        };
        hit && (self.kinds.is_empty() || self.kinds.contains(&n.kind))
            && self.file_prefix.as_ref().is_none_or(|p| n.file.starts_with(p.as_str()))
            && (self.exclude_langs.is_empty() || matches!(n.kind, Kind::File | Kind::Folder) || {
                let lang = lang();
                !self.exclude_langs.iter().any(|l| l == lang)
            })
    }

    /// Sort key of the `find_nodes` order (D6): rank of the name, QN bytes, id.
    pub fn order_key<'n>(&self, n: &'n Node) -> (u8, &'n [u8], NodeId) {
        let rank = if n.name == self.text {
            0
        } else if n.name.starts_with(&self.text) {
            1
        } else {
            2
        };
        (rank, n.qn.as_bytes(), n.id)
    }
}

/// The count at which the `search_nodes` total stops (query-answer-economy
/// D6): pass it as the `limit` of `count_nodes`.
pub const COUNT_STOP: usize = 10_000;

/// One name of `edges_to_last` with the language rows its source node must
/// have (query-answer-economy D7); `None`: any language.
pub type LastName = (String, Option<Vec<String>>);

/// Whether `edges_to_last(names)` keeps an edge to `to` whose source node
/// has the language `lang` (asked only when a set needs it). A source node
/// that is not there (`None`) passes no set, as the sqlite `EXISTS` does.
pub fn last_name_hit(names: &[LastName], to: &Target, lang: impl Fn() -> Option<&'static str>) -> bool {
    let Target::Name(n) = to else { return false };
    let last = last_segment(n);
    let src = std::cell::OnceCell::new();
    names
        .iter()
        .any(|(m, langs)| m == last && langs_admit(langs.as_deref(), || *src.get_or_init(&lang)))
}

/// Whether a language set admits a source node of the language `lang()`:
/// `None` admits every node; a set admits only a node that is there and has
/// a row of the set. `lang` runs only when a set needs it.
pub fn langs_admit(langs: Option<&[String]>, lang: impl FnOnce() -> Option<&'static str>) -> bool {
    langs.is_none_or(|ls| lang().is_some_and(|s| ls.iter().any(|l| l == s)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// Edges from the node.
    Out,
    /// Edges to `Target::Node(node)`.
    In,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub nodes: u64,
    pub edges: u64,
    pub deps: u64,
}

/// The text after the last `.` of an unresolved name, or all of it (N3).
pub fn last_segment(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(_, last)| last)
}

/// The batched primitive reads (D1). `&mut self` because an `sqlx`
/// transaction needs `&mut` per query (N2).
pub trait GraphRead: Send {
    /// The nodes of `ids` that exist.
    fn nodes(&mut self, ids: &[NodeId]) -> impl Future<Output = Result<Vec<Node>>> + Send;
    fn find_nodes(&mut self, q: &NodeQuery) -> impl Future<Output = Result<Vec<Node>>> + Send;
    /// The number of matches of `q`, stopping at `q.limit` (D6).
    fn count_nodes(&mut self, q: &NodeQuery) -> impl Future<Output = Result<u64>> + Send;
    /// The nodes of the partitions `files` (D2 partition rule: `<dir>/` for a Folder).
    fn nodes_in_files(&mut self, files: &[String]) -> impl Future<Output = Result<Vec<Node>>> + Send;
    /// Edges from `from` of `kinds` (empty: every kind).
    fn edges_from(
        &mut self,
        from: &[NodeId],
        kinds: &[EdgeKind],
        limit: Option<usize>,
    ) -> impl Future<Output = Result<Vec<Edge>>> + Send;
    /// Edges to `to` of `kinds` (empty: every kind).
    fn edges_to(
        &mut self,
        to: &[Target],
        kinds: &[EdgeKind],
        limit: Option<usize>,
    ) -> impl Future<Output = Result<Vec<Edge>>> + Send;
    /// Edges to a `Target::Name` whose [`last_segment`] is a name of
    /// `names`, from a source node of a language of its set ([`last_name_hit`]).
    fn edges_to_last(
        &mut self,
        names: &[LastName],
        kinds: &[EdgeKind],
        limit: Option<usize>,
    ) -> impl Future<Output = Result<Vec<Edge>>> + Send;
    /// Edge counts per node and kind, with no edge rows; zero counts left out.
    fn count_edges(
        &mut self,
        ids: &[NodeId],
        dir: Dir,
        kinds: &[EdgeKind],
    ) -> impl Future<Output = Result<Vec<(NodeId, EdgeKind, u64)>>> + Send;
    fn deps_of(&mut self, files: &[String]) -> impl Future<Output = Result<Vec<Dep>>> + Send;
    /// The edges of `keys` that exist.
    fn has_edges(&mut self, keys: &[Edge]) -> impl Future<Output = Result<Vec<Edge>>> + Send;
    /// The deps of `keys` that exist.
    fn has_deps(&mut self, keys: &[Dep]) -> impl Future<Output = Result<Vec<Dep>>> + Send;
    fn counts(&mut self) -> impl Future<Output = Result<Counts>> + Send;
}

/// Loads the pre-state rows of `keys` with one batch per read kind (D5).
pub async fn load_prestate<R: GraphRead>(keys: Keys, r: &mut R) -> Result<PreState> {
    let ids: Vec<NodeId> = keys.nodes.iter().copied().collect();
    let edges: Vec<Edge> = keys.edges.iter().cloned().collect();
    let deps: Vec<Dep> = keys.deps.iter().cloned().collect();
    let from: Vec<NodeId> = keys.edges_from.iter().copied().collect();
    let nodes = r.nodes(&ids).await?.into_iter().map(|n| n.id);
    let edges = r.has_edges(&edges).await?;
    let deps = r.has_deps(&deps).await?;
    let from = r.edges_from(&from, &[], None).await?;
    Ok(PreState::new(keys, nodes, edges, deps, from))
}

fn kind_ok(kinds: &[EdgeKind], k: EdgeKind) -> bool {
    kinds.is_empty() || kinds.contains(&k)
}

/// The nodes of `g` that match `q`, with one `Node::lang` per file per call:
/// the registry lookup costs more than the rest of the match.
fn matching<'g>(g: &'g Graph, q: &'g NodeQuery) -> impl Iterator<Item = &'g Node> {
    let mut langs: std::collections::HashMap<&'g str, &'static str> = std::collections::HashMap::new();
    g.nodes
        .values()
        .filter(move |n| q.matches_with(n, || *langs.entry(n.file.as_str()).or_insert_with(|| n.lang())))
}

fn cut<T>(it: impl Iterator<Item = T>, limit: Option<usize>) -> Vec<T> {
    it.take(limit.unwrap_or(usize::MAX)).collect()
}

// ponytail: every read is a scan over the BTree sets, O(graph) per call.
// Implemented for `&Graph`, so a read snapshot shares its graph (`Arc`).
// This is the reference (oracle) and the `memory:` fallback; add secondary
// maps if `memory:` ever serves large graphs for long.
/// Every read is in memory and never returns `Pending`: a caller on the
/// blocking pool polls the future once (add-branch-impact-tool D5).
impl GraphRead for &Graph {
    async fn nodes(&mut self, ids: &[NodeId]) -> Result<Vec<Node>> {
        let ids: BTreeSet<&NodeId> = ids.iter().collect();
        Ok(ids.into_iter().filter_map(|id| self.nodes.get(id).cloned()).collect())
    }

    async fn find_nodes(&mut self, q: &NodeQuery) -> Result<Vec<Node>> {
        let mut hits: Vec<&Node> = matching(self, q).collect();
        hits.sort_by(|a, b| q.order_key(a).cmp(&q.order_key(b)));
        Ok(hits.into_iter().take(q.limit).cloned().collect())
    }

    async fn count_nodes(&mut self, q: &NodeQuery) -> Result<u64> {
        Ok(matching(self, q).take(q.limit).count() as u64)
    }

    async fn nodes_in_files(&mut self, files: &[String]) -> Result<Vec<Node>> {
        Ok(self
            .nodes
            .values()
            .filter(|n| files.contains(&n.partition_key()))
            .cloned()
            .collect())
    }

    async fn edges_from(&mut self, from: &[NodeId], kinds: &[EdgeKind], limit: Option<usize>) -> Result<Vec<Edge>> {
        let from: BTreeSet<&NodeId> = from.iter().collect();
        let it = self
            .edges
            .iter()
            .filter(|e| from.contains(&e.from) && kind_ok(kinds, e.kind));
        Ok(cut(it.cloned(), limit))
    }

    async fn edges_to(&mut self, to: &[Target], kinds: &[EdgeKind], limit: Option<usize>) -> Result<Vec<Edge>> {
        let to: BTreeSet<&Target> = to.iter().collect();
        let it = self
            .edges
            .iter()
            .filter(|e| to.contains(&e.to) && kind_ok(kinds, e.kind));
        Ok(cut(it.cloned(), limit))
    }

    async fn edges_to_last(
        &mut self,
        names: &[LastName],
        kinds: &[EdgeKind],
        limit: Option<usize>,
    ) -> Result<Vec<Edge>> {
        let it = self.edges.iter().filter(|e| {
            kind_ok(kinds, e.kind) && last_name_hit(names, &e.to, || self.nodes.get(&e.from).map(Node::lang))
        });
        Ok(cut(it.cloned(), limit))
    }

    async fn count_edges(
        &mut self,
        ids: &[NodeId],
        dir: Dir,
        kinds: &[EdgeKind],
    ) -> Result<Vec<(NodeId, EdgeKind, u64)>> {
        let ids: BTreeSet<&NodeId> = ids.iter().collect();
        let mut counts = std::collections::BTreeMap::<(NodeId, EdgeKind), u64>::new();
        for e in self.edges.iter().filter(|e| kind_ok(kinds, e.kind)) {
            let id = match (dir, &e.to) {
                (Dir::Out, _) => Some(e.from),
                (Dir::In, Target::Node(t)) => Some(*t),
                (Dir::In, Target::Name(_)) => None,
            };
            if let Some(id) = id.filter(|id| ids.contains(id)) {
                *counts.entry((id, e.kind)).or_default() += 1;
            }
        }
        Ok(counts.into_iter().map(|((id, k), n)| (id, k, n)).collect())
    }

    async fn deps_of(&mut self, files: &[String]) -> Result<Vec<Dep>> {
        Ok(self.deps.iter().filter(|d| files.contains(&d.file)).cloned().collect())
    }

    async fn has_edges(&mut self, keys: &[Edge]) -> Result<Vec<Edge>> {
        Ok(keys.iter().filter(|e| self.edges.contains(*e)).cloned().collect())
    }

    async fn has_deps(&mut self, keys: &[Dep]) -> Result<Vec<Dep>> {
        Ok(keys.iter().filter(|d| self.deps.contains(*d)).cloned().collect())
    }

    async fn counts(&mut self) -> Result<Counts> {
        Ok(Counts {
            nodes: self.nodes.len() as u64,
            edges: self.edges.len() as u64,
            deps: self.deps.len() as u64,
        })
    }
}
