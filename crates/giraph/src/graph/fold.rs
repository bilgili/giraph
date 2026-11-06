//! Fold of a delta chain into a [`Graph`] (design D3, D14).
//!
//! Per delta: all removes, then all adds, so a `remove_node` + `add_node` with
//! one id is a replace. Fold is strict: a remove of an absent record or an add
//! of a present record is an error (a malformed or foreign chain). Lineage
//! records go to `lineage`, never into the graph (gap G1).
//!
//! [`validate`] states the same strictness without mutation, over a
//! [`PreState`] that holds only the rows of the [`touched`] keys, so an index
//! store can check a delta without the whole graph (add-mcp-query-server D5).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::model::{Delta, DeltaKind, Dep, Edge, EdgeKind, Graph, Hash16, NodeId, Records, Target};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folded {
    pub graph: Graph,
    /// `RENAMED_FROM` records in chain order (canonical order inside a delta).
    pub lineage: Vec<Edge>,
    /// Fingerprint of the last applied header (input to the D7 fingerprint rule).
    pub fingerprint: Hash16,
}

#[derive(Debug, PartialEq, Eq)]
pub struct FoldError(pub String);

impl fmt::Display for FoldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "fold: {}", self.0)
    }
}

impl std::error::Error for FoldError {}

/// Fold a chain. The first delta must be `root`; no later delta may be.
pub fn fold<'a>(chain: impl IntoIterator<Item = &'a Delta>) -> Result<Folded, FoldError> {
    let mut chain = chain.into_iter();
    let root = chain.next().ok_or_else(|| FoldError("empty chain".into()))?;
    if root.header.kind != DeltaKind::Root {
        return Err(FoldError("chain does not start with a root delta".into()));
    }
    let mut f = Folded::default();
    apply_records(&mut f, root)?;
    for d in chain {
        apply(&mut f, d)?;
    }
    Ok(f)
}

/// Apply one non-root delta on top of a fold (the D14 cache step).
/// On error `f` is partly applied and must be dropped.
pub fn apply(f: &mut Folded, d: &Delta) -> Result<(), FoldError> {
    if d.header.kind == DeltaKind::Root {
        return Err(FoldError("root delta inside a chain".into()));
    }
    apply_records(f, d)
}

fn apply_records(f: &mut Folded, d: &Delta) -> Result<(), FoldError> {
    let Records {
        remove_edges,
        remove_nodes,
        remove_deps,
        add_nodes,
        add_edges,
        lineage,
        add_deps,
    } = &d.records;
    let g = &mut f.graph;
    let missing = |what: &str, k: &dyn fmt::Debug| FoldError(format!("remove of absent {what} {k:?}"));
    let present = |what: &str, k: &dyn fmt::Debug| FoldError(format!("add of present {what} {k:?}"));
    for e in remove_edges {
        g.edges.remove(e).then_some(()).ok_or_else(|| missing("edge", e))?;
    }
    for id in remove_nodes {
        g.nodes.remove(id).ok_or_else(|| missing("node", id))?;
    }
    for x in remove_deps {
        g.deps.remove(x).then_some(()).ok_or_else(|| missing("dep", x))?;
    }
    for (id, n) in add_nodes {
        g.nodes
            .insert(*id, n.clone())
            .is_none()
            .then_some(())
            .ok_or_else(|| present("node", id))?;
    }
    for e in add_edges {
        g.edges
            .insert(e.clone())
            .then_some(())
            .ok_or_else(|| present("edge", e))?;
    }
    for x in add_deps {
        g.deps
            .insert(x.clone())
            .then_some(())
            .ok_or_else(|| present("dep", x))?;
    }
    // Graph invariant (D2, D17 fetch trust): every edge's `from` is a node.
    // Checked per delta in O(added edges + removed nodes × log E): an added
    // edge needs its `from`, and a removed node that is not added back must
    // leave no edge behind.
    if let Some(e) = add_edges.iter().find(|e| !g.nodes.contains_key(&e.from)) {
        return Err(FoldError(format!("edge from absent node {e:?}")));
    }
    if let Some(id) = remove_nodes
        .iter()
        .find(|id| !g.nodes.contains_key(id) && has_edge_from(g, id))
    {
        return Err(FoldError(format!("node {id:?} removed with its edges kept")));
    }
    f.lineage.extend(lineage.iter().cloned());
    f.fingerprint = d.header.fingerprint;
    Ok(())
}

/// Whether some edge starts at `id`: one range probe per edge kind, since
/// edges sort by `(kind, from, to)` and `Name("")` is the least target.
fn has_edge_from(g: &Graph, id: &NodeId) -> bool {
    EdgeKind::ALL.into_iter().any(|kind| {
        let lo = Edge {
            kind,
            from: *id,
            to: Target::Name(String::new()),
        };
        g.edges
            .range(lo..)
            .next()
            .is_some_and(|e| e.kind == kind && e.from == *id)
    })
}

/// Keys a delta reads when it is validated (add-mcp-query-server D5).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    /// Removed and added node ids, and the `from` id of every added edge.
    pub nodes: BTreeSet<NodeId>,
    /// Removed and added edge keys.
    pub edges: BTreeSet<Edge>,
    /// Removed and added dep keys.
    pub deps: BTreeSet<Dep>,
    /// Removed node ids: the loader reads every edge from each of them.
    pub edges_from: BTreeSet<NodeId>,
}

/// Exactly the keys that [`validate`] asks [`PreState`] about. Lineage
/// records are not checked by the fold, so they touch nothing.
pub fn touched(r: &Records) -> Keys {
    let mut k = Keys::default();
    k.nodes.extend(r.remove_nodes.iter().copied());
    k.nodes.extend(r.add_nodes.keys().copied());
    k.nodes.extend(r.add_edges.iter().map(|e| e.from));
    k.edges.extend(r.remove_edges.iter().cloned());
    k.edges.extend(r.add_edges.iter().cloned());
    k.deps.extend(r.remove_deps.iter().cloned());
    k.deps.extend(r.add_deps.iter().cloned());
    k.edges_from.extend(r.remove_nodes.iter().copied());
    k
}

/// Pre-state rows of a set of [`Keys`]: which keyed nodes, edges, and deps
/// exist, and every edge from each `edges_from` id. A question about a key
/// outside the set is an error, never "absent", so a gap in [`touched`] or
/// in a loader fails loudly.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreState {
    keys: Keys,
    nodes: BTreeSet<NodeId>,
    edges: BTreeSet<Edge>,
    deps: BTreeSet<Dep>,
    edges_from: BTreeMap<NodeId, BTreeSet<Edge>>,
}

impl PreState {
    /// Rows that a loader found for `keys`. Rows outside `keys` are dropped.
    pub fn new(
        keys: Keys,
        nodes: impl IntoIterator<Item = NodeId>,
        edges: impl IntoIterator<Item = Edge>,
        deps: impl IntoIterator<Item = Dep>,
        edges_from: impl IntoIterator<Item = Edge>,
    ) -> PreState {
        let mut from: BTreeMap<NodeId, BTreeSet<Edge>> =
            keys.edges_from.iter().map(|id| (*id, BTreeSet::new())).collect();
        for e in edges_from {
            if let Some(set) = from.get_mut(&e.from) {
                set.insert(e);
            }
        }
        PreState {
            nodes: nodes.into_iter().filter(|id| keys.nodes.contains(id)).collect(),
            edges: edges.into_iter().filter(|e| keys.edges.contains(e)).collect(),
            deps: deps.into_iter().filter(|d| keys.deps.contains(d)).collect(),
            edges_from: from,
            keys,
        }
    }

    /// The reference loader: the rows of `keys` in `g`.
    pub fn of_graph(g: &Graph, keys: Keys) -> PreState {
        let nodes: Vec<NodeId> = keys
            .nodes
            .iter()
            .filter(|id| g.nodes.contains_key(id))
            .copied()
            .collect();
        let edges: Vec<Edge> = keys.edges.iter().filter(|e| g.edges.contains(*e)).cloned().collect();
        let deps: Vec<Dep> = keys.deps.iter().filter(|d| g.deps.contains(*d)).cloned().collect();
        let from: Vec<Edge> = keys.edges_from.iter().flat_map(|id| edges_from(g, id)).collect();
        PreState::new(keys, nodes, edges, deps, from)
    }

    fn node(&self, id: &NodeId) -> Result<bool, FoldError> {
        self.keys
            .nodes
            .contains(id)
            .then(|| self.nodes.contains(id))
            .ok_or_else(|| not_loaded("node", id))
    }

    fn edge(&self, e: &Edge) -> Result<bool, FoldError> {
        self.keys
            .edges
            .contains(e)
            .then(|| self.edges.contains(e))
            .ok_or_else(|| not_loaded("edge", e))
    }

    fn dep(&self, d: &Dep) -> Result<bool, FoldError> {
        self.keys
            .deps
            .contains(d)
            .then(|| self.deps.contains(d))
            .ok_or_else(|| not_loaded("dep", d))
    }

    fn from(&self, id: &NodeId) -> Result<&BTreeSet<Edge>, FoldError> {
        self.edges_from.get(id).ok_or_else(|| not_loaded("edges from", id))
    }
}

fn not_loaded(what: &str, k: &dyn fmt::Debug) -> FoldError {
    FoldError(format!("not loaded: {what} {k:?}"))
}

/// Accepts `r` exactly when [`apply`] accepts it on the state that `pre`
/// was loaded from (property test `validate_agrees_with_apply`). Changes
/// nothing. Same order and messages as `apply_records`.
pub fn validate(r: &Records, pre: &PreState) -> Result<(), FoldError> {
    let missing = |what: &str, k: &dyn fmt::Debug| FoldError(format!("remove of absent {what} {k:?}"));
    let present = |what: &str, k: &dyn fmt::Debug| FoldError(format!("add of present {what} {k:?}"));
    for e in &r.remove_edges {
        pre.edge(e)?.then_some(()).ok_or_else(|| missing("edge", e))?;
    }
    for id in &r.remove_nodes {
        pre.node(id)?.then_some(()).ok_or_else(|| missing("node", id))?;
    }
    for x in &r.remove_deps {
        pre.dep(x)?.then_some(()).ok_or_else(|| missing("dep", x))?;
    }
    // State after the removes.
    let node_kept = |id: &NodeId| -> Result<bool, FoldError> { Ok(pre.node(id)? && !r.remove_nodes.contains(id)) };
    for id in r.add_nodes.keys() {
        (!node_kept(id)?).then_some(()).ok_or_else(|| present("node", id))?;
    }
    for e in &r.add_edges {
        (!(pre.edge(e)? && !r.remove_edges.contains(e)))
            .then_some(())
            .ok_or_else(|| present("edge", e))?;
    }
    for x in &r.add_deps {
        (!(pre.dep(x)? && !r.remove_deps.contains(x)))
            .then_some(())
            .ok_or_else(|| present("dep", x))?;
    }
    // Post-state graph invariant, as in `apply_records`.
    for e in &r.add_edges {
        if !(node_kept(&e.from)? || r.add_nodes.contains_key(&e.from)) {
            return Err(FoldError(format!("edge from absent node {e:?}")));
        }
    }
    for id in r.remove_nodes.iter().filter(|id| !r.add_nodes.contains_key(id)) {
        let keeps =
            pre.from(id)?.iter().any(|e| !r.remove_edges.contains(e)) || r.add_edges.iter().any(|e| e.from == *id);
        if keeps {
            return Err(FoldError(format!("node {id:?} removed with its edges kept")));
        }
    }
    Ok(())
}

/// Every edge from `id`: one range per edge kind, as in [`has_edge_from`].
fn edges_from<'g>(g: &'g Graph, id: &NodeId) -> impl Iterator<Item = Edge> + 'g {
    let id = *id;
    EdgeKind::ALL.into_iter().flat_map(move |kind| {
        let lo = Edge {
            kind,
            from: id,
            to: Target::Name(String::new()),
        };
        g.edges
            .range(lo..)
            .take_while(move |e| e.kind == kind && e.from == id)
            .cloned()
    })
}
