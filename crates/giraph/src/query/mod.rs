//! Tool semantics of the MCP server (add-mcp-query-server D13), generic over
//! [`GraphRead`], so every backend and the working overlay give the same
//! answers. No IO of its own, no MCP, no SQL.
//!
//! Each list is in a deterministic order and carries `truncated` when a
//! limit cut it: a read asks for `limit + 1` rows and keeps `limit`.

pub mod analysis;
pub mod overlay;
pub mod path;
pub mod ranked;
pub mod semantic;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use gg_extract::Kind;

use crate::graph::model::{Dep, Edge, EdgeKind, Node, NodeId, Target};
use crate::read::{self, COUNT_STOP, Dir, Field, GraphRead, LastName, Match, NodeQuery, last_segment};

pub const LIMIT_DEFAULT: usize = 50;
pub const LIMIT_MAX: usize = 500;
pub const DEPTH_DEFAULT: usize = 3;
pub const DEPTH_MAX: usize = 8;
/// `impact` visits at most this many nodes.
pub const IMPACT_MAX: usize = 1_000;
/// One `impact` call reads at most this many name-targeted edges over all
/// depths (unproven-match-scope D4). The budget counts every edge read:
/// edges from nodes that the walk already reached, and edges that the
/// dotted-name check later drops, count too. At the last level the cut
/// follows the edge order of the read (kind, then source id).
pub const IMPACT_NAME_EDGES: usize = 8_000;

#[derive(Debug)]
pub enum Error {
    Read(read::Error),
    /// `id` names no node of the view.
    UnknownNode(String),
    /// A node reference that names no node, or more than one
    /// (query-answer-economy D2).
    Ref(String),
    /// A bad argument that only the tool semantics can see, such as a
    /// question with no search words (add-ranked-query D12).
    Arg(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Read(e) => e.fmt(f),
            Error::UnknownNode(id) => write!(f, "unknown node {id}"),
            Error::Ref(m) | Error::Arg(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for Error {}

impl From<read::Error> for Error {
    fn from(e: read::Error) -> Error {
        Error::Read(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// `limit` clamped to `1..=LIMIT_MAX`, `LIMIT_DEFAULT` when absent.
pub fn clamp_limit(limit: Option<usize>) -> usize {
    limit.unwrap_or(LIMIT_DEFAULT).clamp(1, LIMIT_MAX)
}

pub fn clamp_depth(depth: Option<usize>) -> usize {
    depth.unwrap_or(DEPTH_DEFAULT).clamp(1, DEPTH_MAX)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub truncated: bool,
}

impl<T> Page<T> {
    /// Keeps `limit` of `v`, which holds at most `limit + 1` items.
    fn of(mut v: Vec<T>, limit: usize) -> Page<T> {
        let truncated = v.len() > limit;
        v.truncate(limit);
        Page { items: v, truncated }
    }
}

/// `CALLS` and `READS` are proven, `USAGE` is unproven; other kinds have no
/// strength (`proven-variable-reads` D1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strength {
    Proven,
    Unproven,
}

impl Strength {
    pub fn of(kind: EdgeKind) -> Option<Strength> {
        match kind {
            EdgeKind::Calls | EdgeKind::Reads => Some(Strength::Proven),
            EdgeKind::Usage => Some(Strength::Unproven),
            // No `_` arm (add-graph-exports D3): a new kind must choose here.
            // `add-schema-and-package-nodes` D-strength: no strength, as `IMPORTS`.
            // `add-rationale-and-section-nodes` D8: no strength.
            EdgeKind::Annotates
            | EdgeKind::Contains
            | EdgeKind::Defines
            | EdgeKind::DependsOn
            | EdgeKind::References
            | EdgeKind::Implements
            | EdgeKind::Imports
            | EdgeKind::Inherits
            | EdgeKind::RenamedFrom
            | EdgeKind::TypeRef => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Strength::Proven => "proven",
            Strength::Unproven => "unproven",
        }
    }
}

/// One edge with the node at its other end (`None`: a name target or a
/// node outside the view).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub edge: Edge,
    pub node: Option<Node>,
}

async fn node<R: GraphRead>(r: &mut R, id: &NodeId) -> Result<Node> {
    r.nodes(&[*id])
        .await?
        .pop()
        .ok_or_else(|| Error::UnknownNode(id.to_string()))
}

async fn with_nodes<R: GraphRead>(
    r: &mut R,
    edges: Vec<Edge>,
    end: impl Fn(&Edge) -> Option<NodeId>,
) -> Result<Vec<Hit>> {
    let ids: Vec<NodeId> = edges
        .iter()
        .filter_map(&end)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let found: BTreeMap<NodeId, Node> = r.nodes(&ids).await?.into_iter().map(|n| (n.id, n)).collect();
    Ok(edges
        .into_iter()
        .map(|e| {
            let node = end(&e).and_then(|id| found.get(&id).cloned());
            Hit { edge: e, node }
        })
        .collect())
}

/// Whether the name target `to` matches the node name `name` (D13): equal,
/// or ends with `.` + `name`.
pub(crate) fn name_hit(to: &Target, name: &str) -> bool {
    matches!(to, Target::Name(n) if name_matches(n, name))
}

/// The D13 name rule over text: `text` equals `name`, or ends with `.` +
/// `name`. The one owner; document mentions use it too
/// (add-document-ingest D8).
pub(crate) fn name_matches(text: &str, name: &str) -> bool {
    text == name || text.strip_suffix(name).is_some_and(|p| p.ends_with('.'))
}

/// The language set of a [`LastName`].
type LastLangs = Option<Vec<String>>;

/// The `edges_to_last` entry of a target node (unproven-match-scope D2): the
/// [`last_segment`] of its name, with the rows of the language family of its
/// file, or any language with `cross_language`.
fn last_name(n: &Node, cross_language: bool) -> LastName {
    let langs = (!cross_language).then(|| gg_extract::plugin::family_rows(gg_extract::plugin::family_of_path(&n.file)));
    (last_segment(&n.name).to_owned(), langs)
}

/// Edges of `kinds` whose `to_name` matches the name of `n` (D13), from a
/// source node of the family of `n` unless `cross_language`. The store reads
/// them by [`last_segment`] and applies the family before the limit; a name
/// with a `.` has no such segment, so then the read is unlimited and the
/// rule filters.
pub(crate) async fn unproven_to<R: GraphRead>(
    r: &mut R,
    n: &Node,
    cross_language: bool,
    kinds: &[EdgeKind],
    limit: usize,
) -> Result<Vec<Edge>> {
    let plain = !n.name.contains('.');
    let rows = r
        .edges_to_last(&[last_name(n, cross_language)], kinds, plain.then_some(limit))
        .await?;
    Ok(rows
        .into_iter()
        .filter(|e| name_hit(&e.to, &n.name))
        .take(limit)
        .collect())
}

/// The `exclude_langs` list of a read that keeps only rows of `family`. The
/// store filters by family before the limit cuts: every row outside the
/// family is excluded, and `""` (no plugin) too unless it is the family.
pub(crate) fn exclude_langs(family: &str) -> Vec<String> {
    let own = gg_extract::plugin::family_rows(family);
    let mut out: Vec<String> = gg_extract::plugin::registry()
        .plugins()
        .iter()
        .map(|p| p.name().to_owned())
        .filter(|r| !own.contains(r))
        .collect();
    if !own.iter().any(String::is_empty) {
        out.push(String::new());
    }
    out
}

/// The family rule of `callers`: the language family of `target` admits the
/// source node `source`.
pub(crate) fn family_admits(target: &Node, source: &Node) -> bool {
    let rows = gg_extract::plugin::family_rows(gg_extract::plugin::family_of_path(&target.file));
    crate::read::langs_admit(Some(rows.as_slice()), || Some(source.lang()))
}

/// `n` and each part of it after a `.`: the names a node can have so that
/// [`name_hit`] holds for the name target `n`. It is the exact inverse of
/// `name_hit`: `name_hit(t, s)` holds exactly when `s` is one of
/// `dot_suffixes(t)`.
pub(crate) fn dot_suffixes(n: &str) -> impl Iterator<Item = &str> {
    std::iter::once(n)
        .chain(n.match_indices('.').map(|(i, _)| &n[i + 1..]))
        .filter(|s| !s.is_empty())
}

/// The kinds of a class of `same_name` (D5); none for a File, Folder, or
/// Module node.
fn name_class(k: Kind) -> &'static [Kind] {
    match k {
        Kind::Function | Kind::Method => &[Kind::Function, Kind::Method],
        Kind::Class => &[Kind::Class],
        Kind::Variable => &[Kind::Variable],
        Kind::Table | Kind::View => &[Kind::Table, Kind::View],
        Kind::Package => &[Kind::Package],
        // `add-rationale-and-section-nodes` D8: a note name says nothing.
        Kind::Section => &[Kind::Section],
        Kind::Note => &[],
        Kind::File | Kind::Folder | Kind::Module => &[],
    }
}

/// `same_name` stops at this count (D5).
pub const SAME_NAME_STOP: u64 = 100;

/// The number of other nodes of the view with the name of `id`, a kind of
/// its class, and a file of its language family (D5), stopped at
/// [`SAME_NAME_STOP`]; `None` when it is 0 or the node has no class.
pub async fn same_name<R: GraphRead>(r: &mut R, id: &NodeId) -> Result<Option<u64>> {
    let n = node(r, id).await?;
    let kinds = name_class(n.kind);
    if kinds.is_empty() {
        return Ok(None);
    }
    let family = gg_extract::plugin::family_of_path(&n.file);
    let exclude_langs = exclude_langs(family);
    let q = NodeQuery {
        text: n.name.clone(),
        field: Field::Name,
        mode: Match::Exact,
        kinds: kinds.to_vec(),
        file_prefix: None,
        exclude_langs,
        limit: 1_001,
    };
    let count = r
        .find_nodes(&q)
        .await?
        .iter()
        .filter(|m| m.id != n.id && gg_extract::plugin::family_of_path(&m.file) == family)
        .count() as u64;
    Ok((count > 0).then_some(count.min(SAME_NAME_STOP)))
}

/// The data rows of `gg-extract` (query-answer-economy D7), as an
/// `exclude_langs` list.
pub fn data_rows() -> Vec<String> {
    gg_extract::plugin::DATA_ROWS.iter().map(|s| (*s).to_owned()).collect()
}

/// The arguments of `search_nodes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    pub text: String,
    pub field: Field,
    pub mode: Match,
    pub kinds: Vec<Kind>,
    pub file_prefix: Option<String>,
    /// Keep the nodes of data rows when `kinds` and `file_prefix` are absent (D7).
    pub include_data: bool,
    pub limit: Option<usize>,
}

/// The matches of `s` in the order of D6, and `total` (stopped at
/// [`COUNT_STOP`]) when `limit` cut them. With no `kinds`, no
/// `file_prefix`, and no `include_data`, the store leaves out the nodes of
/// data rows before the cut (D7), so `limit` and `total` count the rest.
pub async fn search_nodes<R: GraphRead>(r: &mut R, s: &Search) -> Result<(Page<Node>, Option<u64>)> {
    let limit = clamp_limit(s.limit);
    let data = s.include_data || !s.kinds.is_empty() || s.file_prefix.is_some();
    let q = NodeQuery {
        text: s.text.clone(),
        field: s.field,
        mode: s.mode,
        kinds: s.kinds.clone(),
        file_prefix: s.file_prefix.clone(),
        exclude_langs: if data { vec![] } else { data_rows() },
        limit: limit + 1,
    };
    let page = Page::of(r.find_nodes(&q).await?, limit);
    let total = match page.truncated {
        true => Some(r.count_nodes(&NodeQuery { limit: COUNT_STOP, ..q }).await?),
        false => None,
    };
    Ok((page, total))
}

/// A node reference of `callers`, `callees`, and `impact`
/// (query-answer-economy D2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeRef {
    Id(NodeId),
    /// Form 2: the one candidate of [`qn_candidates`].
    Qn {
        qn: String,
        file: Option<String>,
        kind: Option<Kind>,
        line: Option<u32>,
    },
    /// Form 3: the file module (`Module`) or the File node (`File`) of `file`.
    File {
        file: String,
        kind: Kind,
    },
}

/// One step of [`qn_candidates`] with no `file`: a QN read that stops at
/// [`COUNT_STOP`] + 1 nodes, and more is an error.
async fn qn_step<R: GraphRead>(
    r: &mut R,
    qn: &str,
    text: String,
    mode: Match,
    kind: Option<Kind>,
) -> Result<Vec<Node>> {
    let q = NodeQuery {
        text,
        field: Field::Qn,
        mode,
        kinds: kind.into_iter().collect(),
        file_prefix: None,
        // D2 step 3: with no `file` and no `kind`, no node of a data row.
        exclude_langs: if kind.is_none() { data_rows() } else { vec![] },
        limit: COUNT_STOP + 1,
    };
    let v = r.find_nodes(&q).await?;
    if v.len() > COUNT_STOP {
        return Err(Error::Ref(format!("too many matches for {qn}; add file")));
    }
    Ok(v)
}

/// The nodes that a `qn` reference names (D2 form 2), in QN order, then id:
/// the nodes whose QN is `qn` (with `file`, also whose [`name_in_file`] is
/// `qn`), else the nodes whose QN ends with `.qn`. Both steps keep only the
/// nodes that pass `file` (the file of the node, or the `<dir>/` partition
/// of a Folder), `kind`, and `line` (the first line of the node). With no
/// `file` and no `kind`, a node of a data row is no candidate.
pub async fn qn_candidates<R: GraphRead>(
    r: &mut R,
    qn: &str,
    file: Option<&str>,
    kind: Option<Kind>,
    line: Option<u32>,
) -> Result<Vec<Node>> {
    let keep = |n: &Node| kind.is_none_or(|k| n.kind == k) && line.is_none_or(|l| n.span[0] == l);
    let dotted = format!(".{qn}");
    let mut v = match file {
        // One partition read (and `<file>/` for a Folder) serves both steps
        // and gives the file module: a limited QN search could miss the
        // file (codex finding 6).
        Some(file) => {
            let part: Vec<Node> = r
                .nodes_in_files(&[file.to_owned(), format!("{file}/")])
                .await?
                .into_iter()
                .filter(|n| n.file == file || n.partition_key() == file)
                .collect();
            let module = part.iter().find(|n| n.is_file_module()).map(|n| n.qn.clone());
            let mine: Vec<Node> = part.into_iter().filter(keep).collect();
            let named = |n: &Node| n.qn == qn || name_in_file(n, module.as_deref()) == qn;
            match mine.iter().any(named) {
                true => mine.into_iter().filter(named).collect(),
                false => mine.into_iter().filter(|n| n.qn.ends_with(&dotted)).collect(),
            }
        }
        None => {
            let mut v = qn_step(r, qn, qn.to_owned(), Match::Exact, kind).await?;
            v.retain(keep);
            if v.is_empty() {
                v = qn_step(r, qn, dotted, Match::Suffix, kind).await?;
                v.retain(keep);
            }
            v
        }
    };
    v.sort_by(|a, b| (a.qn.as_bytes(), a.id).cmp(&(b.qn.as_bytes(), b.id)));
    Ok(v)
}

/// The id that `rf` names (D2). An `Id` is not checked here: the tool
/// reads its node and reports an unknown one.
pub async fn node_ref<R: GraphRead>(r: &mut R, rf: NodeRef) -> Result<NodeId> {
    match rf {
        NodeRef::Id(id) => Ok(id),
        NodeRef::Qn { qn, file, kind, line } => {
            let v = qn_candidates(r, &qn, file.as_deref(), kind, line).await?;
            match v.as_slice() {
                [n] => Ok(n.id),
                [] => Err(Error::Ref(format!("no node for qn {qn}"))),
                _ => {
                    let first: Vec<serde_json::Value> = v
                        .iter()
                        .take(10)
                        .map(|n| serde_json::json!({"qn": n.qn, "kind": n.kind.as_str(), "file": n.file, "line": n.span[0]}))
                        .collect();
                    Err(Error::Ref(format!(
                        "qn {qn} matches {} nodes; add file, kind, or line: {}",
                        v.len(),
                        serde_json::Value::Array(first)
                    )))
                }
            }
        }
        NodeRef::File { file, kind } => r
            .nodes_in_files(std::slice::from_ref(&file))
            .await?
            .into_iter()
            .find(|n| match kind {
                Kind::Module => n.is_file_module(),
                _ => n.kind == kind && n.file == file,
            })
            .map(|n| n.id)
            .ok_or_else(|| Error::Ref(format!("no {} node for file {file}", kind.as_str()))),
    }
}

/// One file of a `brief` result (query-answer-economy D4): the partition
/// (`<dir>/` for a Folder) and its hits as (name inside the file, first
/// line, the extra value of the tool), by line, then name, then node id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group<T> {
    pub file: String,
    pub hits: Vec<(String, u32, T)>,
}

/// The name of `n` inside its file (D4), the one rule of a `brief` hit and of
/// the `file` step of [`qn_candidates`]: `<file>` for the File node,
/// `<module>` for the file module, the QN of a Folder, else the `qn` rule of
/// `commit_changes` with `module`, the file module QN of the file of `n`.
pub fn name_in_file(n: &Node, module: Option<&str>) -> String {
    match n.kind {
        Kind::File => "<file>".to_owned(),
        Kind::Folder => n.qn.clone(),
        _ if n.is_file_module() => "<module>".to_owned(),
        _ => n.short_qn(module).to_owned(),
    }
}

/// The `brief` projection (D4): `nodes` grouped by partition, in the byte
/// order of the partition, each named by [`name_in_file`]. One
/// `nodes_in_files` read finds the file module QN of each file.
pub async fn brief<R: GraphRead, T: Ord>(r: &mut R, nodes: Vec<(Node, T)>) -> Result<Vec<Group<T>>> {
    let files: Vec<String> = nodes
        .iter()
        .filter(|(n, _)| n.kind != Kind::Folder)
        .map(|(n, _)| n.file.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let modules: BTreeMap<String, String> = match files.is_empty() {
        true => BTreeMap::new(),
        false => r
            .nodes_in_files(&files)
            .await?
            .into_iter()
            .filter(Node::is_file_module)
            .map(|n| (n.file, n.qn))
            .collect(),
    };
    let mut by: BTreeMap<String, Vec<(u32, String, NodeId, T)>> = BTreeMap::new();
    for (n, t) in nodes {
        let name = name_in_file(&n, modules.get(&n.file).map(String::as_str));
        by.entry(n.partition_key())
            .or_default()
            .push((n.span[0], name, n.id, t));
    }
    Ok(by
        .into_iter()
        .map(|(file, mut v)| {
            v.sort();
            Group {
                file,
                hits: v.into_iter().map(|(line, name, _, t)| (name, line, t)).collect(),
            }
        })
        .collect())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    Id(NodeId),
    /// Every candidate of [`qn_candidates`] (D2).
    Qn {
        qn: String,
        file: Option<String>,
        kind: Option<Kind>,
        line: Option<u32>,
    },
}

/// A node with its edge counts per kind, read without edge rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeInfo {
    pub node: Node,
    pub out: Vec<(EdgeKind, u64)>,
    pub r#in: Vec<(EdgeKind, u64)>,
}

pub async fn get_node<R: GraphRead>(r: &mut R, lookup: Lookup) -> Result<Page<NodeInfo>> {
    let page = match lookup {
        Lookup::Id(id) => Page::of(vec![node(r, &id).await?], 1),
        Lookup::Qn { qn, file, kind, line } => {
            let mut v = qn_candidates(r, &qn, file.as_deref(), kind, line).await?;
            v.truncate(LIMIT_DEFAULT + 1);
            Page::of(v, LIMIT_DEFAULT)
        }
    };
    let ids: Vec<NodeId> = page.items.iter().map(|n| n.id).collect();
    let mut out = r.count_edges(&ids, Dir::Out, &[]).await?;
    let mut inn = r.count_edges(&ids, Dir::In, &[]).await?;
    out.sort();
    inn.sort();
    let pick = |v: &[(NodeId, EdgeKind, u64)], id: NodeId| -> Vec<(EdgeKind, u64)> {
        v.iter()
            .filter(|(i, _, _)| *i == id)
            .map(|(_, k, n)| (*k, *n))
            .collect()
    };
    Ok(Page {
        items: page
            .items
            .into_iter()
            .map(|n| NodeInfo {
                out: pick(&out, n.id),
                r#in: pick(&inn, n.id),
                node: n,
            })
            .collect(),
        truncated: page.truncated,
    })
}

/// `CALLS` edges to `id`; with `include_unproven`, also the `USAGE` edges
/// whose name matches the node name (D13), from the language family of the
/// node unless `cross_language` (unproven-match-scope D2). Edge order:
/// canonical, so proven edges come first. Each hit carries the calling node.
pub async fn callers<R: GraphRead>(
    r: &mut R,
    id: &NodeId,
    include_unproven: bool,
    cross_language: bool,
    limit: Option<usize>,
) -> Result<Page<Hit>> {
    let limit = clamp_limit(limit);
    let n = node(r, id).await?;
    let mut edges = r
        .edges_to(&[Target::Node(*id)], &[EdgeKind::Calls], Some(limit + 1))
        .await?;
    if include_unproven {
        edges.extend(unproven_to(r, &n, cross_language, &[EdgeKind::Usage], limit + 1).await?);
    }
    edges.sort();
    edges.truncate(limit + 1);
    let hits = with_nodes(r, edges, |e| Some(e.from)).await?;
    Ok(Page::of(hits, limit))
}

/// `CALLS` edges from `id` with their target nodes; with `include_unproven`
/// (the default of the tool), also `USAGE` edges with their names.
pub async fn callees<R: GraphRead>(
    r: &mut R,
    id: &NodeId,
    include_unproven: bool,
    limit: Option<usize>,
) -> Result<Page<Hit>> {
    let limit = clamp_limit(limit);
    node(r, id).await?;
    let kinds: &[EdgeKind] = if include_unproven {
        &[EdgeKind::Calls, EdgeKind::Usage]
    } else {
        &[EdgeKind::Calls]
    };
    let edges = r.edges_from(&[*id], kinds, Some(limit + 1)).await?;
    let hits = with_nodes(r, edges, |e| match &e.to {
        Target::Node(t) => Some(*t),
        Target::Name(_) => None,
    })
    .await?;
    Ok(Page::of(hits, limit))
}

pub const IMPACT_KINDS: [EdgeKind; 4] = [
    EdgeKind::Calls,
    EdgeKind::Inherits,
    EdgeKind::Implements,
    EdgeKind::Imports,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Impact {
    /// The nodes that reach the start, with their smallest depth; by depth,
    /// then by id.
    pub hits: Vec<(Node, usize)>,
    pub truncated: bool,
}

/// The reverse name step over a whole frontier (unproven-match-scope D4): one
/// `edges_to_last` read for the names of `frontier`, each with the family of
/// its node, within `budget` edges. Returns each edge whose source passes
/// `skip` false, with the frontier nodes that its name target means, and
/// whether the budget cut the read (then `budget` is spent).
pub(crate) async fn unproven_into<R: GraphRead>(
    r: &mut R,
    frontier: &[Node],
    by_name: &[EdgeKind],
    cross_language: bool,
    budget: &mut usize,
    skip: impl Fn(&NodeId) -> bool,
) -> Result<(Vec<(Edge, Vec<NodeId>)>, bool)> {
    // An empty kind list reads every kind, so no name kind means no read.
    if by_name.is_empty() || frontier.is_empty() {
        return Ok((Vec::new(), false));
    }
    // The frontier by the key of its names: (name, family rows).
    let mut by_key: BTreeMap<String, Vec<(&Node, LastLangs)>> = BTreeMap::new();
    for n in frontier {
        let (key, langs) = last_name(n, cross_language);
        by_key.entry(key).or_default().push((n, langs));
    }
    let names: BTreeSet<LastName> = by_key
        .iter()
        .flat_map(|(k, v)| v.iter().map(|(_, l)| (k.clone(), l.clone())))
        .collect();
    let names: Vec<LastName> = names.into_iter().collect();
    let mut u = r.edges_to_last(&names, by_name, Some(*budget + 1)).await?;
    let mut cut = false;
    if u.len() > *budget {
        u.truncate(*budget);
        cut = true;
    }
    *budget -= u.len();
    // The read keeps an edge for some name of its key; the source node
    // decides which frontier node it reaches (D4).
    u.retain(|e| !skip(&e.from));
    let ids: Vec<NodeId> = u.iter().map(|e| e.from).collect::<BTreeSet<_>>().into_iter().collect();
    let src: BTreeMap<NodeId, Node> = r.nodes(&ids).await?.into_iter().map(|n| (n.id, n)).collect();
    let mut out = Vec::new();
    for e in u {
        let Target::Name(to) = &e.to else { continue };
        let lang = src.get(&e.from).map(Node::lang);
        let hit: Vec<NodeId> = by_key
            .get(last_segment(to))
            .into_iter()
            .flatten()
            .filter(|(n, langs)| name_hit(&e.to, &n.name) && crate::read::langs_admit(langs.as_deref(), || lang))
            .map(|(n, _)| n.id)
            .collect();
        if !hit.is_empty() {
            out.push((e, hit));
        }
    }
    Ok((out, cut))
}

/// The nodes that reach `id` through reverse edges of `kinds` (D13),
/// breadth first, at most `depth` steps and [`IMPACT_MAX`] nodes. A File or
/// Module start adds every node of its partition to the start set. One
/// capped `edges_to` batch per depth level (N3); a batch that hits its cap
/// marks the result truncated. With `include_unproven`, also one
/// `edges_to_last` batch per depth for the names of the frontier, each with
/// the family of its node (unproven-match-scope D4), within one budget of
/// [`IMPACT_NAME_EDGES`]; past it the walk stops, truncated.
pub async fn impact<R: GraphRead>(
    r: &mut R,
    id: &NodeId,
    kinds: &[EdgeKind],
    include_unproven: bool,
    cross_language: bool,
    depth: Option<usize>,
) -> Result<Impact> {
    let seeds = impact_starts(r, id).await?.into_iter().map(|n| (n.id, 0)).collect();
    impact_seeded(r, seeds, kinds, include_unproven, cross_language, depth).await
}

/// The start set of [`impact`]: the node `id`, or every node of its
/// partition for a File or Module node.
pub async fn impact_starts<R: GraphRead>(r: &mut R, id: &NodeId) -> Result<Vec<Node>> {
    let start = node(r, id).await?;
    Ok(if matches!(start.kind, Kind::File | Kind::Module) {
        r.nodes_in_files(&[start.partition_key()]).await?
    } else {
        vec![start]
    })
}

/// The walk of [`impact`] from seeds with depths (add-branch-impact-tool
/// D1, D5; add-multi-repo-graph D7): each reached node with its smallest
/// depth over all seeds. The bucketed rule: level 0 is the seeds at depth
/// 0; level `d` is the seeds at depth `d` plus the reverse neighbours of
/// level `d - 1`, less each node of an earlier level. A seed at depth 0 is a
/// start and never a hit; a seed at depth 1 or more is a hit and counts
/// toward [`IMPACT_MAX`]. No partition expansion: the caller gives the
/// seeds it means. Seeds deeper than `depth` are left out.
pub async fn impact_seeded<R: GraphRead>(
    r: &mut R,
    seeds: BTreeMap<NodeId, usize>,
    kinds: &[EdgeKind],
    include_unproven: bool,
    cross_language: bool,
    depth: Option<usize>,
) -> Result<Impact> {
    walk(
        r,
        seeds,
        kinds,
        include_unproven,
        cross_language,
        depth,
        IMPACT_NAME_EDGES,
        false,
    )
    .await
}

/// The name kinds that [`impact`] reads under `include_unproven` for the
/// edge kinds `kinds`: the USAGE, INHERITS, IMPLEMENTS, TYPE_REF, and
/// REFERENCES that the request names (an unresolved callee or base, a Rust
/// trait impl, a type name, a foreign key: `rust-qualified-calls-and-impls`
/// D4, `signature-type-edges` D7, `add-schema-and-package-nodes` D7), and
/// USAGE for CALLS. An empty `kinds` names every kind, as `edges_to` does.
fn name_kinds(kinds: &[EdgeKind]) -> Vec<EdgeKind> {
    let wanted = |k: EdgeKind| kinds.is_empty() || kinds.contains(&k);
    [
        EdgeKind::Implements,
        EdgeKind::Inherits,
        EdgeKind::References,
        EdgeKind::TypeRef,
        EdgeKind::Usage,
    ]
    .into_iter()
    .filter(|k| wanted(*k) || (*k == EdgeKind::Usage && kinds.contains(&EdgeKind::Calls)))
    .collect()
}

/// The links into the dependent repository `r` (add-multi-repo-graph D7):
/// the name edges of `kinds` whose name matches a node of `targets` (nodes
/// of a dependency, with their depths) by the rule of `callers`, from the
/// language family of that node unless `cross_language`. Each source node
/// gets 1 + the smallest depth of a target that it matches. It is the name
/// step of [`impact`] ([`unproven_into`]), so the two rules cannot drift.
/// The read spends `budget`; `true` when the budget cut it.
pub async fn links_to<R: GraphRead>(
    r: &mut R,
    targets: &[(Node, usize)],
    kinds: &[EdgeKind],
    cross_language: bool,
    budget: &mut usize,
) -> Result<(BTreeMap<NodeId, usize>, bool)> {
    let mut depth_of: BTreeMap<NodeId, usize> = BTreeMap::new();
    for (n, d) in targets {
        let e = depth_of.entry(n.id).or_insert(*d);
        *e = (*e).min(*d);
    }
    let nodes: Vec<Node> = targets.iter().map(|(n, _)| n.clone()).collect();
    let (hits, cut) = unproven_into(r, &nodes, kinds, cross_language, budget, |_| false).await?;
    let mut out: BTreeMap<NodeId, usize> = BTreeMap::new();
    for (e, ids) in hits {
        let Some(d) = ids.iter().filter_map(|id| depth_of.get(id)).min() else {
            continue;
        };
        let at = out.entry(e.from).or_insert(d + 1);
        *at = (*at).min(d + 1);
    }
    Ok((out, cut))
}

/// `impact` in a dependent repository (add-multi-repo-graph D7 steps 3 and
/// 4): the [`links_to`] hits of the reached nodes `targets` of its
/// dependencies are the seeds of the bucketed walk. Only targets above
/// the depth limit seed. The links read the name budget of `r`. The link
/// kinds are the name kinds of `kinds`, and IMPORTS when `kinds` is empty
/// or names it.
pub async fn impact_linked<R: GraphRead>(
    r: &mut R,
    targets: &[(Node, usize)],
    kinds: &[EdgeKind],
    cross_language: bool,
    depth: Option<usize>,
) -> Result<Impact> {
    let limit = clamp_depth(depth);
    let mut link_kinds = name_kinds(kinds);
    if kinds.is_empty() || kinds.contains(&EdgeKind::Imports) {
        link_kinds.push(EdgeKind::Imports);
    }
    let near: Vec<(Node, usize)> = targets.iter().filter(|(_, d)| *d < limit).cloned().collect();
    let mut budget = IMPACT_NAME_EDGES;
    let (seeds, cut) = links_to(r, &near, &link_kinds, cross_language, &mut budget).await?;
    walk(r, seeds, kinds, true, cross_language, depth, budget, cut).await
}

/// `callers` links into the dependent repository `r` (add-multi-repo-graph
/// D7): the USAGE edges whose name matches the node `n` of the home
/// repository by the rule of [`callers`], each with its source node. Edge
/// order as in `callers`.
pub async fn callers_links<R: GraphRead>(
    r: &mut R,
    n: &Node,
    cross_language: bool,
    limit: Option<usize>,
) -> Result<Page<Hit>> {
    let limit = clamp_limit(limit);
    let mut edges = unproven_to(r, n, cross_language, &[EdgeKind::Usage], limit + 1).await?;
    edges.sort();
    edges.truncate(limit + 1);
    let hits = with_nodes(r, edges, |e| Some(e.from)).await?;
    Ok(Page::of(hits, limit))
}

/// The bucketed walk of [`impact_seeded`] with the name budget `budget` and
/// the start state `truncated` (a link read before it can spend both).
#[allow(clippy::too_many_arguments)]
async fn walk<R: GraphRead>(
    r: &mut R,
    seeds: BTreeMap<NodeId, usize>,
    kinds: &[EdgeKind],
    include_unproven: bool,
    cross_language: bool,
    depth: Option<usize>,
    budget: usize,
    truncated: bool,
) -> Result<Impact> {
    let depth = clamp_depth(depth);
    // The seeds of each level after level 0, by depth.
    let mut pending: BTreeMap<usize, Vec<NodeId>> = BTreeMap::new();
    let mut level0 = Vec::new();
    for (id, d) in seeds {
        match d {
            0 => level0.push(id),
            d if d <= depth => pending.entry(d).or_default().push(id),
            _ => {}
        }
    }
    let mut frontier = r.nodes(&level0).await?;
    let mut seen: BTreeSet<NodeId> = level0.into_iter().collect();
    let mut found: Vec<(NodeId, usize)> = Vec::new();
    let mut truncated = truncated;
    // DEPENDS_ON has its own read and rule ([`depends_hit`]).
    let wanted = |k: EdgeKind| kinds.is_empty() || kinds.contains(&k);
    let by_name = name_kinds(kinds);
    let by_package = wanted(EdgeKind::DependsOn);
    let mut budget = budget;
    let mut stop = false;
    // The DEPENDS_ON name edges of every Python Package and their sources,
    // read at the first level with a Python frontier (D7).
    let mut py_deps: Option<(Vec<Edge>, BTreeMap<NodeId, Node>)> = None;
    for d in 1..=depth {
        if stop || found.len() >= IMPACT_MAX || (frontier.is_empty() && pending.is_empty()) {
            break;
        }
        // The seeds of this level join the reverse neighbours of the last one.
        let mut next: BTreeSet<NodeId> = pending
            .remove(&d)
            .unwrap_or_default()
            .into_iter()
            .filter(|f| !seen.contains(f))
            .collect();
        if !frontier.is_empty() {
            let cap = IMPACT_MAX - found.len() + 1;
            let targets: Vec<Target> = frontier.iter().map(|n| Target::Node(n.id)).collect();
            let edges = r.edges_to(&targets, kinds, Some(cap)).await?;
            truncated |= edges.len() >= cap;
            next.extend(edges.iter().map(|e| e.from).filter(|f| !seen.contains(f)));
        }
        if include_unproven {
            let (hits, cut) = unproven_into(r, &frontier, &by_name, cross_language, &mut budget, |f| {
                seen.contains(f) || next.contains(f)
            })
            .await?;
            if cut {
                truncated = true;
                stop = true;
            }
            next.extend(hits.into_iter().map(|(e, _)| e.from));
        }
        // DEPENDS_ON by name (`add-schema-and-package-nodes` D7): any
        // language, then the package rule decides. A non-Python key is the
        // name as written, so equal keys have equal last segments and the
        // last-name read is complete. A PEP 503 key can differ in its last
        // segment (`Foo_Bar`, `foo.bar`, `foo-bar`), so a Python frontier
        // reads the DEPENDS_ON edges of every Python Package node instead.
        let packages: Vec<&Node> = frontier.iter().filter(|n| n.kind == Kind::Package).collect();
        if include_unproven && by_package && !stop && !packages.is_empty() {
            let hit = |e: &Edge, src: Option<&Node>| {
                let Target::Name(to) = &e.to else { return false };
                src.is_some_and(|s| packages.iter().any(|n| depends_hit(s, to, n)))
            };
            let (py, other): (Vec<&Node>, Vec<&Node>) = packages.iter().partition(|n| n.label == "python");
            let names: Vec<LastName> = other
                .iter()
                .map(|n| (last_segment(&n.name).to_owned(), None))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let mut walk = NameWalk {
                budget: &mut budget,
                truncated: &mut truncated,
                stop: &mut stop,
                seen: &seen,
                next: &mut next,
            };
            if !names.is_empty() {
                let u = r
                    .edges_to_last(&names, &[EdgeKind::DependsOn], Some(*walk.budget + 1))
                    .await?;
                walk.take(r, u, hit).await?;
            }
            if !py.is_empty() && !*walk.stop {
                // Read once per call and charged once (D7); each level filters.
                if py_deps.is_none() {
                    let q = NodeQuery {
                        text: String::new(),
                        field: Field::Name,
                        mode: Match::Prefix,
                        kinds: vec![Kind::Package],
                        file_prefix: None,
                        exclude_langs: Vec::new(),
                        limit: IMPACT_NAME_EDGES + 1,
                    };
                    let all = r.find_nodes(&q).await?;
                    if all.len() > IMPACT_NAME_EDGES {
                        *walk.truncated = true;
                    }
                    let src: BTreeMap<NodeId, Node> = all
                        .into_iter()
                        .filter(|n| n.label == "python")
                        .map(|n| (n.id, n))
                        .collect();
                    let ids: Vec<NodeId> = src.keys().copied().collect();
                    let mut u = r
                        .edges_from(&ids, &[EdgeKind::DependsOn], Some(*walk.budget + 1))
                        .await?;
                    walk.charge(&mut u);
                    u.retain(|e| matches!(e.to, Target::Name(_)));
                    py_deps = Some((u, src));
                }
                let (u, src) = py_deps.as_ref().expect("read above");
                for e in u {
                    if !walk.seen.contains(&e.from) && hit(e, src.get(&e.from)) {
                        walk.next.insert(e.from);
                    }
                }
            }
        }
        let mut level = Vec::new();
        for f in next {
            if found.len() >= IMPACT_MAX {
                truncated = true;
                break;
            }
            seen.insert(f);
            found.push((f, d));
            level.push(f);
        }
        frontier = r.nodes(&level).await?;
    }
    let ids: Vec<NodeId> = found.iter().map(|(id, _)| *id).collect();
    let nodes: BTreeMap<NodeId, Node> = r.nodes(&ids).await?.into_iter().map(|n| (n.id, n)).collect();
    let hits = found
        .into_iter()
        .filter_map(|(id, d)| nodes.get(&id).cloned().map(|n| (n, d)))
        .collect();
    Ok(Impact { hits, truncated })
}

/// Whether a DEPENDS_ON edge from `src` with the name `to` reaches the
/// Package `n` (`add-schema-and-package-nodes` D7): both are Package nodes
/// of one ecosystem (the label), and the package keys are equal. No `.`
/// suffix rule: `zope.interface` is not the package `interface`.
fn depends_hit(src: &Node, to: &str, n: &Node) -> bool {
    use gg_extract::manifest::package_key;
    src.kind == Kind::Package && src.label == n.label && package_key(&n.label, to) == package_key(&n.label, &n.name)
}

/// The shared state of the DEPENDS_ON name reads of one `impact` level: the
/// budget of [`IMPACT_NAME_EDGES`] that [`unproven_into`] also spends, over
/// all reads and depths (unproven-match-scope D4).
struct NameWalk<'a> {
    budget: &'a mut usize,
    truncated: &'a mut bool,
    stop: &'a mut bool,
    seen: &'a BTreeSet<NodeId>,
    next: &'a mut BTreeSet<NodeId>,
}

impl NameWalk<'_> {
    /// Charges the edges `u` of one read (at most budget + 1) to the budget;
    /// past it, `u` is cut and the walk stops, truncated.
    fn charge(&mut self, u: &mut Vec<Edge>) {
        if u.len() > *self.budget {
            u.truncate(*self.budget);
            *self.truncated = true;
            *self.stop = true;
        }
        *self.budget -= u.len();
    }

    /// The edges `u` of one read (at most budget + 1) within the budget.
    async fn take<R: GraphRead>(
        &mut self,
        r: &mut R,
        mut u: Vec<Edge>,
        hit: impl Fn(&Edge, Option<&Node>) -> bool,
    ) -> Result<()> {
        self.charge(&mut u);
        u.retain(|e| !self.seen.contains(&e.from) && !self.next.contains(&e.from));
        let ids: Vec<NodeId> = u.iter().map(|e| e.from).collect::<BTreeSet<_>>().into_iter().collect();
        let src: BTreeMap<NodeId, Node> = r.nodes(&ids).await?.into_iter().map(|n| (n.id, n)).collect();
        for e in &u {
            if hit(e, src.get(&e.from)) {
                self.next.insert(e.from);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileGraph {
    pub nodes: Page<Node>,
    pub out_edges: Page<Edge>,
    /// Edges from other partitions to nodes of this one.
    pub in_edges: Page<Edge>,
    pub deps: Page<Dep>,
    /// The number of dependency rows of the partition, before the limit
    /// (query-answer-economy D5).
    pub dep_count: usize,
    /// Qn of the file module, found before the node limit (file-graph-outline D3).
    pub module_qn: Option<String>,
}

/// The partition of `path` (`<dir>/` for a folder), its outgoing edges, the
/// incoming edges from other partitions, and the deps of the file. Both edge
/// lists hold only `kinds` (empty: every kind), filtered before the limit
/// (file-graph-views D1); `kinds` does not touch the deps.
pub async fn file_graph<R: GraphRead>(r: &mut R, path: &str, kinds: &[EdgeKind]) -> Result<FileGraph> {
    let path = path.to_owned();
    let nodes = r.nodes_in_files(std::slice::from_ref(&path)).await?;
    let module_qn = nodes.iter().find(|n| n.is_file_module()).map(|n| n.qn.clone());
    let ids: Vec<NodeId> = nodes.iter().map(|n| n.id).collect();
    let own: BTreeSet<NodeId> = ids.iter().copied().collect();
    let out = r.edges_from(&ids, kinds, Some(LIMIT_MAX + 1)).await?;
    let targets: Vec<Target> = ids.iter().map(|id| Target::Node(*id)).collect();
    // ponytail: unlimited read, then the partition filter; a file with a
    // huge fan-in reads all of it. Add a `from_not_in` primitive if measured.
    let inn: Vec<Edge> = r
        .edges_to(&targets, kinds, None)
        .await?
        .into_iter()
        .filter(|e| !own.contains(&e.from))
        .take(LIMIT_MAX + 1)
        .collect();
    let deps = r.deps_of(std::slice::from_ref(&path)).await?;
    let dep_count = deps.len();
    let take = |v: Vec<Node>| Page::of(v.into_iter().take(LIMIT_MAX + 1).collect(), LIMIT_MAX);
    Ok(FileGraph {
        nodes: take(nodes),
        out_edges: Page::of(out, LIMIT_MAX),
        in_edges: Page::of(inn, LIMIT_MAX),
        deps: Page::of(deps.into_iter().take(LIMIT_MAX + 1).collect(), LIMIT_MAX),
        dep_count,
        module_qn,
    })
}

/// The file of each node at the other end of the edges of `f`
/// (query-answer-economy D5): the targets of `out_edges`, the sources of
/// `in_edges`. One `nodes` read.
pub async fn edge_files<R: GraphRead>(r: &mut R, f: &FileGraph) -> Result<BTreeMap<NodeId, String>> {
    let ids: Vec<NodeId> = f
        .out_edges
        .items
        .iter()
        .filter_map(|e| match &e.to {
            Target::Node(id) => Some(*id),
            Target::Name(_) => None,
        })
        .chain(f.in_edges.items.iter().map(|e| e.from))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(r.nodes(&ids).await?.into_iter().map(|n| (n.id, n.file)).collect())
}

#[cfg(test)]
mod name_rule_tests {
    use super::*;

    /// `dot_suffixes` is the exact inverse of `name_hit` (add-shortest-path-tool D1).
    #[test]
    fn dot_suffixes_invert_name_hit() {
        let names = ["t", "pkg.t", "x.pkg.t", "a.b", "b", "pkg", "tt", "xt", "x.t.", ".t"];
        for t in ["t", "pkg.t", "x.pkg.t", "a.b", ".t", "t."] {
            let target = Target::Name(t.to_owned());
            let sfx: Vec<&str> = dot_suffixes(t).collect();
            for s in names.iter().chain(sfx.iter()) {
                assert_eq!(name_hit(&target, s), sfx.contains(s), "target {t} name {s}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::model::Graph;
    use gg_extract::NodeKey;

    fn f(name: &str) -> Node {
        let file = format!("{name}.py");
        Node::new(
            NodeKey::new(Kind::Function, &file, &format!("{name}.{name}"), ""),
            name.into(),
            "L".into(),
            [1, 2],
            [0; 16],
            true,
        )
    }

    /// add-branch-impact-tool D1, D5: two starts give the smallest depth, a
    /// start is never a hit (even when another start reaches it), and
    /// `impact` from one start equals the seeded walk from that start.
    #[test]
    fn seeded_walk_smallest_depth() {
        // x -> a, y -> x, y -> b, b -> a: from {a, b}, x and y are at depth 1.
        let (a, b, x, y) = (f("a"), f("b"), f("x"), f("y"));
        let mut g = Graph::default();
        for n in [&a, &b, &x, &y] {
            g.nodes.insert(n.id, n.clone());
        }
        for (from, to) in [(&x, &a), (&y, &x), (&y, &b), (&b, &a)] {
            g.edges.insert(Edge {
                kind: EdgeKind::Calls,
                from: from.id,
                to: Target::Node(to.id),
            });
        }
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let seeded = |starts: Vec<Node>| {
            let seeds = starts.into_iter().map(|n| (n.id, 0)).collect();
            rt.block_on(impact_seeded(&mut &g, seeds, &IMPACT_KINDS, false, false, None))
                .unwrap()
        };
        let i = seeded(vec![a.clone(), b.clone()]);
        let hits: Vec<(&str, usize)> = i.hits.iter().map(|(n, d)| (n.name.as_str(), *d)).collect();
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert!(hits.contains(&("x", 1)) && hits.contains(&("y", 1)), "{hits:?}");
        let one = rt
            .block_on(impact(&mut &g, &a.id, &IMPACT_KINDS, false, false, None))
            .unwrap();
        assert_eq!(one, seeded(vec![a.clone()]));
        let d: Vec<(&str, usize)> = one.hits.iter().map(|(n, d)| (n.name.as_str(), *d)).collect();
        assert!(d.contains(&("b", 1)) && d.contains(&("y", 2)), "{d:?}");
    }

    /// add-multi-repo-graph D7, the counterexample of `walk-naive.cfg` in one
    /// repository: seeds `{a1: 1, a2: 3}` and `a2 -> a1` give `a2` at depth
    /// 2; a seed at depth 1 or more is a hit, a seed at depth 0 never is,
    /// and two seeds of one node keep the smaller depth.
    #[test]
    fn bucketed_walk_keeps_the_smallest_depth() {
        let (a0, a1, a2, b) = (f("a0"), f("a1"), f("a2"), f("b"));
        let mut g = Graph::default();
        for n in [&a0, &a1, &a2, &b] {
            g.nodes.insert(n.id, n.clone());
        }
        for (from, to) in [(&a2, &a1), (&b, &a0)] {
            g.edges.insert(Edge {
                kind: EdgeKind::Calls,
                from: from.id,
                to: Target::Node(to.id),
            });
        }
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let run = |seeds: &[(&Node, usize)], depth| {
            let seeds = seeds.iter().map(|(n, d)| (n.id, *d)).collect();
            let i = rt
                .block_on(impact_seeded(&mut &g, seeds, &IMPACT_KINDS, false, false, Some(depth)))
                .unwrap();
            i.hits.into_iter().map(|(n, d)| (n.name, d)).collect::<Vec<_>>()
        };
        let pair = |n: &str, d: usize| (n.to_owned(), d);
        assert_eq!(run(&[(&a1, 1), (&a2, 3)], 3), [pair("a1", 1), pair("a2", 2)]);
        // A seed at depth 0 is a start, not a hit; its caller is.
        assert_eq!(
            run(&[(&a0, 0), (&a1, 2)], 3),
            [pair("b", 1), pair("a1", 2), pair("a2", 3)]
        );
        // Seeds past the depth limit, and levels past it, are left out.
        assert_eq!(run(&[(&a1, 2), (&a0, 4)], 2), [pair("a1", 2)]);
    }
}
