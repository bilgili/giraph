//! Tool semantics of the MCP server (add-mcp-query-server D13), generic over
//! [`GraphRead`], so every backend and the working overlay give the same
//! answers. No IO of its own, no MCP, no SQL.
//!
//! Each list is in a deterministic order and carries `truncated` when a
//! limit cut it: a read asks for `limit + 1` rows and keeps `limit`.

pub mod overlay;
pub mod semantic;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use gg_extract::Kind;

use crate::graph::model::{Dep, Edge, EdgeKind, Node, NodeId, Target};
use crate::read::{self, Dir, Field, GraphRead, Match, NodeQuery, last_segment};

pub const LIMIT_DEFAULT: usize = 50;
pub const LIMIT_MAX: usize = 500;
pub const DEPTH_DEFAULT: usize = 3;
pub const DEPTH_MAX: usize = 8;
/// `impact` visits at most this many nodes.
pub const IMPACT_MAX: usize = 1_000;

#[derive(Debug)]
pub enum Error {
    Read(read::Error),
    /// `id` names no node of the view.
    UnknownNode(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Read(e) => e.fmt(f),
            Error::UnknownNode(id) => write!(f, "unknown node {id}"),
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

/// `CALLS` is proven, `USAGE` is unproven; other kinds have no strength.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strength {
    Proven,
    Unproven,
}

impl Strength {
    pub fn of(kind: EdgeKind) -> Option<Strength> {
        match kind {
            EdgeKind::Calls => Some(Strength::Proven),
            EdgeKind::Usage => Some(Strength::Unproven),
            _ => None,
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

/// Edges of `kinds` whose `to_name` is `name` or ends with `.` + `name`
/// (D13). The store reads them by [`last_segment`]; a `name` with a `.` has
/// no such segment, so then the read is unlimited and the rule filters.
async fn unproven_to<R: GraphRead>(r: &mut R, name: &str, kinds: &[EdgeKind], limit: usize) -> Result<Vec<Edge>> {
    let plain = !name.contains('.');
    let key = last_segment(name).to_owned();
    let rows = r.edges_to_last(&[(key, None)], kinds, plain.then_some(limit)).await?;
    let dotted = format!(".{name}");
    Ok(rows
        .into_iter()
        .filter(|e| matches!(&e.to, Target::Name(n) if n == name || n.ends_with(&dotted)))
        .take(limit)
        .collect())
}

pub async fn search_nodes<R: GraphRead>(
    r: &mut R,
    text: &str,
    field: Field,
    mode: Match,
    kinds: Vec<Kind>,
    file_prefix: Option<String>,
    limit: Option<usize>,
) -> Result<Page<Node>> {
    let limit = clamp_limit(limit);
    let q = NodeQuery {
        text: text.to_owned(),
        field,
        mode,
        kinds,
        file_prefix,
        exclude_langs: vec![],
        limit: limit + 1,
    };
    Ok(Page::of(r.find_nodes(&q).await?, limit))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    Id(NodeId),
    Qn {
        qn: String,
        file: Option<String>,
        kind: Option<Kind>,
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
        // With `file`, read that partition (and `<file>/` for a Folder)
        // and filter exactly: a limited prefix search could return only
        // nodes of files that start with `file` (codex finding 6).
        Lookup::Qn {
            qn,
            file: Some(file),
            kind,
        } => {
            let mut v = r.nodes_in_files(&[file.clone(), format!("{file}/")]).await?;
            v.retain(|n| n.file == file && n.qn == qn && kind.is_none_or(|k| n.kind == k));
            Page::of(v, LIMIT_DEFAULT)
        }
        Lookup::Qn { qn, file: None, kind } => {
            let q = NodeQuery {
                text: qn,
                field: Field::Qn,
                mode: Match::Exact,
                kinds: kind.into_iter().collect(),
                file_prefix: None,
                exclude_langs: vec![],
                limit: LIMIT_DEFAULT + 1,
            };
            Page::of(r.find_nodes(&q).await?, LIMIT_DEFAULT)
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
/// whose name matches the node name (D13). Edge order: canonical, so proven
/// edges come first. Each hit carries the calling node.
pub async fn callers<R: GraphRead>(
    r: &mut R,
    id: &NodeId,
    include_unproven: bool,
    limit: Option<usize>,
) -> Result<Page<Hit>> {
    let limit = clamp_limit(limit);
    let n = node(r, id).await?;
    let mut edges = r
        .edges_to(&[Target::Node(*id)], &[EdgeKind::Calls], Some(limit + 1))
        .await?;
    if include_unproven {
        edges.extend(unproven_to(r, &n.name, &[EdgeKind::Usage], limit + 1).await?);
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

/// The nodes that reach `id` through reverse edges of `kinds` (D13),
/// breadth first, at most `depth` steps and [`IMPACT_MAX`] nodes. A File or
/// Module start adds every node of its partition to the start set. One
/// capped `edges_to` batch per depth level (N3); a batch that hits its cap
/// marks the result truncated.
pub async fn impact<R: GraphRead>(
    r: &mut R,
    id: &NodeId,
    kinds: &[EdgeKind],
    include_unproven: bool,
    depth: Option<usize>,
) -> Result<Impact> {
    let depth = clamp_depth(depth);
    let start = node(r, id).await?;
    let mut frontier: Vec<Node> = if matches!(start.kind, Kind::File | Kind::Module) {
        r.nodes_in_files(&[start.partition_key()]).await?
    } else {
        vec![start]
    };
    let mut seen: BTreeSet<NodeId> = frontier.iter().map(|n| n.id).collect();
    let mut found: Vec<(NodeId, usize)> = Vec::new();
    let mut truncated = false;
    // Name-targeted edges under `include_unproven`: the USAGE, INHERITS,
    // IMPLEMENTS, and TYPE_REF that the request names (an unresolved callee or
    // base, a Rust trait impl, a type name: `rust-qualified-calls-and-impls`
    // D4, `signature-type-edges` D7), and USAGE for CALLS. An empty `kinds`
    // reads every kind, as `edges_to` does.
    let by_name: Vec<EdgeKind> = [
        EdgeKind::Implements,
        EdgeKind::Inherits,
        EdgeKind::TypeRef,
        EdgeKind::Usage,
    ]
    .into_iter()
    .filter(|k| kinds.is_empty() || kinds.contains(k) || (*k == EdgeKind::Usage && kinds.contains(&EdgeKind::Calls)))
    .collect();
    for d in 1..=depth {
        if frontier.is_empty() || found.len() >= IMPACT_MAX {
            break;
        }
        let cap = IMPACT_MAX - found.len() + 1;
        let targets: Vec<Target> = frontier.iter().map(|n| Target::Node(n.id)).collect();
        let mut edges = r.edges_to(&targets, kinds, Some(cap)).await?;
        truncated |= edges.len() >= cap;
        // An empty kind list reads every kind, so no name kind means no read.
        if include_unproven && !by_name.is_empty() {
            for n in &frontier {
                let u = unproven_to(r, &n.name, &by_name, cap).await?;
                truncated |= u.len() >= cap;
                edges.extend(u);
            }
        }
        let next: BTreeSet<NodeId> = edges.iter().map(|e| e.from).filter(|f| !seen.contains(f)).collect();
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileGraph {
    pub nodes: Page<Node>,
    pub out_edges: Page<Edge>,
    /// Edges from other partitions to nodes of this one.
    pub in_edges: Page<Edge>,
    pub deps: Page<Dep>,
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
    let take = |v: Vec<Node>| Page::of(v.into_iter().take(LIMIT_MAX + 1).collect(), LIMIT_MAX);
    Ok(FileGraph {
        nodes: take(nodes),
        out_edges: Page::of(out, LIMIT_MAX),
        in_edges: Page::of(inn, LIMIT_MAX),
        deps: Page::of(deps.into_iter().take(LIMIT_MAX + 1).collect(), LIMIT_MAX),
        module_qn,
    })
}
