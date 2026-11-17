//! The shortest path between two nodes (add-shortest-path-tool D2-D5): one
//! breadth-first search over the primitive reads of [`GraphRead`], with a
//! total tie rule, so the same graph gives the same path on every backend.
//! No state across calls.

use std::collections::{BTreeMap, BTreeSet};

use super::{Error, Result, Strength, name_hit, unproven_to};
use crate::graph::model::{EdgeKind, Node, NodeId, Target};
use crate::read::{GraphRead, NodeQuery, langs_admit};

/// A level reads at most this many edges for each read (D2).
pub const PATH_EDGES: usize = 50_000;
/// The search admits at most this many nodes, `from` included (D5).
pub const PATH_VISIT_MAX: usize = 10_000;
/// The search does at most this many name reads for unproven steps (D4).
pub const PATH_NAME_READS: usize = 1_000;
pub const HOPS_DEFAULT: usize = 6;
pub const HOPS_MAX: usize = 8;
/// Rows kept from one name read; a read returns one more to show a cut.
const NAME_ROWS: usize = 100;

pub fn clamp_hops(h: Option<usize>) -> usize {
    h.unwrap_or(HOPS_DEFAULT).clamp(1, HOPS_MAX)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathQuery {
    pub from: NodeId,
    pub to: NodeId,
    /// Empty: every kind.
    pub kinds: Vec<EdgeKind>,
    pub directed: bool,
    pub include_unproven: bool,
    pub max_hops: usize,
}

/// One step of a path, in path order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hop {
    pub from: NodeId,
    pub to: NodeId,
    /// The kind of the stored edge.
    pub kind: EdgeKind,
    /// The step goes against the stored edge.
    pub reverse: bool,
    /// The name of the `USAGE` edge; only a step of D4 has it.
    pub to_name: Option<String>,
}

impl Hop {
    /// A step of D4 is unproven; any other hop has the strength of its kind.
    pub fn strength(&self) -> Option<Strength> {
        if self.to_name.is_some() {
            Some(Strength::Unproven)
        } else {
            Strength::of(self.kind)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Path {
    pub found: bool,
    pub nodes: Vec<Node>,
    pub hops: Vec<Hop>,
    /// A limit cut the search: a found path is then not proven shortest (D5).
    pub truncated: bool,
}

impl Path {
    /// `Unproven` when one hop is unproven, `Proven` when every hop is, else
    /// none. A path with no hop has none.
    pub fn weakest(&self) -> Option<Strength> {
        if self.hops.iter().any(|h| h.strength() == Some(Strength::Unproven)) {
            Some(Strength::Unproven)
        } else if !self.hops.is_empty() && self.hops.iter().all(|h| h.strength() == Some(Strength::Proven)) {
            Some(Strength::Proven)
        } else {
            None
        }
    }
}

/// How a node was reached. The derived order is the tie key of D3: the
/// unproven hops on the path, the parent id, the edge kind, the direction,
/// and the name of an unproven step.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Step {
    unproven: usize,
    parent: NodeId,
    kind: EdgeKind,
    reverse: bool,
    to_name: Option<String>,
}

type Cands = BTreeMap<NodeId, Step>;

fn offer(c: &mut Cands, node: NodeId, step: Step) {
    match c.get_mut(&node) {
        Some(old) if *old <= step => {}
        Some(old) => *old = step,
        None => {
            c.insert(node, step);
        }
    }
}

/// `n` and each part of it after a `.`: the names a node can have so that
/// [`name_hit`] holds (D4).
fn dot_suffixes(n: &str) -> impl Iterator<Item = &str> {
    std::iter::once(n)
        .chain(n.match_indices('.').map(|(i, _)| &n[i + 1..]))
        .filter(|s| !s.is_empty())
}

/// The name reads of the unproven steps, with their budget (D4).
#[derive(Default)]
struct Names {
    /// The nodes of one exact name.
    reads: BTreeMap<String, Vec<Node>>,
    /// The nodes that a `to_name` can mean.
    matches: BTreeMap<String, Vec<Node>>,
    used: usize,
    /// The budget is spent or a read was cut.
    cut: bool,
    /// The budget is spent: no more unproven steps.
    spent: bool,
}

impl Names {
    /// One read against the budget; false when it is spent.
    fn spend(&mut self) -> bool {
        if self.spent || self.used >= PATH_NAME_READS {
            self.spent = true;
            self.cut = true;
            return false;
        }
        self.used += 1;
        true
    }

    async fn targets<R: GraphRead>(&mut self, r: &mut R, to_name: &str) -> Result<&[Node]> {
        if self.spent {
            return Ok(&[]);
        }
        if !self.matches.contains_key(to_name) {
            let mut all = Vec::new();
            for s in dot_suffixes(to_name) {
                if !self.reads.contains_key(s) {
                    if !self.spend() {
                        return Ok(&[]);
                    }
                    let q = NodeQuery {
                        text: s.to_owned(),
                        field: crate::read::Field::Name,
                        mode: crate::read::Match::Exact,
                        kinds: Vec::new(),
                        file_prefix: None,
                        exclude_langs: Vec::new(),
                        limit: NAME_ROWS + 1,
                    };
                    let mut rows = r.find_nodes(&q).await?;
                    if rows.len() > NAME_ROWS {
                        rows.truncate(NAME_ROWS);
                        self.cut = true;
                    }
                    self.reads.insert(s.to_owned(), rows);
                }
                all.extend(self.reads[s].iter().cloned());
            }
            self.matches.insert(to_name.to_owned(), all);
        }
        Ok(&self.matches[to_name])
    }
}

/// The shortest path from `q.from` to `q.to`: fewest hops, then fewest
/// unproven hops, then the lowest parent ids walking back from `to` (D3).
pub async fn shortest<R: GraphRead>(r: &mut R, q: &PathQuery) -> Result<Path> {
    let ends = r.nodes(&[q.from, q.to]).await?;
    for id in [q.from, q.to] {
        if !ends.iter().any(|n| n.id == id) {
            return Err(Error::UnknownNode(id.to_string()));
        }
    }
    if q.from == q.to {
        let nodes = ends.into_iter().filter(|n| n.id == q.from).collect();
        return Ok(Path {
            found: true,
            nodes,
            hops: Vec::new(),
            truncated: false,
        });
    }
    let mut seen = BTreeSet::from([q.from]);
    // The unproven hops on the path to each admitted node.
    let mut cost = BTreeMap::from([(q.from, 0usize)]);
    let mut parent: BTreeMap<NodeId, Step> = BTreeMap::new();
    let mut frontier = BTreeSet::from([q.from]);
    let mut names = Names::default();
    let mut truncated = false;
    let mut found = false;
    for _ in 0..q.max_hops.clamp(1, HOPS_MAX) {
        if frontier.is_empty() {
            break;
        }
        let ids: Vec<NodeId> = frontier.iter().copied().collect();
        let mut cands = Cands::new();
        let fwd = r.edges_from(&ids, &q.kinds, Some(PATH_EDGES + 1)).await?;
        truncated |= fwd.len() > PATH_EDGES;
        for e in fwd.into_iter().take(PATH_EDGES) {
            if let Target::Node(t) = e.to
                && !seen.contains(&t)
            {
                let step = Step {
                    unproven: cost[&e.from],
                    parent: e.from,
                    kind: e.kind,
                    reverse: false,
                    to_name: None,
                };
                offer(&mut cands, t, step);
            }
        }
        if !q.directed {
            let targets: Vec<Target> = ids.iter().map(|i| Target::Node(*i)).collect();
            let back = r.edges_to(&targets, &q.kinds, Some(PATH_EDGES + 1)).await?;
            truncated |= back.len() > PATH_EDGES;
            for e in back.into_iter().take(PATH_EDGES) {
                if let Target::Node(p) = e.to
                    && !seen.contains(&e.from)
                {
                    let step = Step {
                        unproven: cost[&p],
                        parent: p,
                        kind: e.kind,
                        reverse: true,
                        to_name: None,
                    };
                    offer(&mut cands, e.from, step);
                }
            }
        }
        if q.include_unproven {
            unproven_steps(r, q, &ids, &seen, &cost, &mut names, &mut cands, &mut truncated).await?;
        }
        if let Some(step) = cands.remove(&q.to) {
            parent.insert(q.to, step);
            found = true;
            break;
        }
        let mut next = BTreeSet::new();
        for (id, step) in cands {
            if seen.len() >= PATH_VISIT_MAX {
                truncated = true;
                break;
            }
            cost.insert(id, step.unproven);
            seen.insert(id);
            parent.insert(id, step);
            next.insert(id);
        }
        frontier = next;
    }
    truncated |= names.cut;
    if !found {
        return Ok(Path {
            found: false,
            nodes: Vec::new(),
            hops: Vec::new(),
            truncated,
        });
    }
    // Walk the parents back from `to`.
    let mut hops = Vec::new();
    let mut at = q.to;
    while at != q.from {
        let s = &parent[&at];
        hops.push(Hop {
            from: s.parent,
            to: at,
            kind: s.kind,
            reverse: s.reverse,
            to_name: s.to_name.clone(),
        });
        at = s.parent;
    }
    hops.reverse();
    let ids: Vec<NodeId> = std::iter::once(q.from).chain(hops.iter().map(|h| h.to)).collect();
    let mut by_id: BTreeMap<NodeId, Node> = r.nodes(&ids).await?.into_iter().map(|n| (n.id, n)).collect();
    let nodes = ids
        .iter()
        .map(|id| by_id.remove(id).or_else(|| ends.iter().find(|n| n.id == *id).cloned()))
        .collect::<Option<Vec<Node>>>()
        .ok_or_else(|| Error::UnknownNode(q.to.to_string()))?;
    Ok(Path {
        found: true,
        nodes,
        hops,
        truncated,
    })
}

/// The steps of D4 from the frontier `ids` into `cands`.
#[allow(clippy::too_many_arguments)]
async fn unproven_steps<R: GraphRead>(
    r: &mut R,
    q: &PathQuery,
    ids: &[NodeId],
    seen: &BTreeSet<NodeId>,
    cost: &BTreeMap<NodeId, usize>,
    names: &mut Names,
    cands: &mut Cands,
    truncated: &mut bool,
) -> Result<()> {
    let nodes: BTreeMap<NodeId, Node> = r.nodes(ids).await?.into_iter().map(|n| (n.id, n)).collect();
    let usage = r.edges_from(ids, &[EdgeKind::Usage], Some(PATH_EDGES + 1)).await?;
    *truncated |= usage.len() > PATH_EDGES;
    for e in usage.into_iter().take(PATH_EDGES) {
        let (Target::Name(to_name), Some(u)) = (&e.to, nodes.get(&e.from)) else {
            continue;
        };
        for v in names.targets(r, to_name).await? {
            // The family rule of `callers`: the family of `v` admits `u`.
            let rows = gg_extract::plugin::family_rows(gg_extract::plugin::family_of_path(&v.file));
            if v.id != u.id
                && !seen.contains(&v.id)
                && name_hit(&e.to, &v.name)
                && langs_admit(Some(&rows), || Some(u.lang()))
            {
                let step = Step {
                    unproven: cost[&u.id] + 1,
                    parent: u.id,
                    kind: EdgeKind::Usage,
                    reverse: false,
                    to_name: Some(to_name.clone()),
                };
                offer(cands, v.id, step);
            }
        }
    }
    if q.directed {
        return Ok(());
    }
    for v in nodes.values() {
        if !names.spend() {
            break;
        }
        let rows = unproven_to(r, v, false, &[EdgeKind::Usage], PATH_EDGES + 1).await?;
        *truncated |= rows.len() > PATH_EDGES;
        for e in rows.into_iter().take(PATH_EDGES) {
            if let Target::Name(to_name) = &e.to
                && e.from != v.id
                && !seen.contains(&e.from)
            {
                let step = Step {
                    unproven: cost[&v.id] + 1,
                    parent: v.id,
                    kind: EdgeKind::Usage,
                    reverse: true,
                    to_name: Some(to_name.clone()),
                };
                offer(cands, e.from, step);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::model::{Edge, Graph};
    use gg_extract::{Kind, NodeKey};

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    fn node(kind: Kind, file: &str, qn: &str, name: &str) -> Node {
        Node::new(
            NodeKey::new(kind, file, qn, "()"),
            name.into(),
            kind.as_str().into(),
            [1, 2],
            [0; 16],
            true,
        )
    }

    /// `k` function nodes of `file`, in id order.
    fn nodes(file: &str, k: usize) -> Vec<Node> {
        let mut v: Vec<Node> = (0..k)
            .map(|i| node(Kind::Function, file, &format!("n{i}"), &format!("n{i}")))
            .collect();
        v.sort_by_key(|n| n.id);
        v
    }

    fn edge(kind: EdgeKind, a: &Node, b: &Node) -> Edge {
        Edge {
            kind,
            from: a.id,
            to: Target::Node(b.id),
        }
    }

    fn usage(a: &Node, to: &str) -> Edge {
        Edge {
            kind: EdgeKind::Usage,
            from: a.id,
            to: Target::Name(to.into()),
        }
    }

    fn graph(ns: &[&Node], es: Vec<Edge>) -> Graph {
        let mut g = Graph::default();
        for n in ns {
            g.nodes.insert(n.id, (*n).clone());
        }
        g.edges.extend(es);
        g
    }

    fn q(from: &Node, to: &Node) -> PathQuery {
        PathQuery {
            from: from.id,
            to: to.id,
            kinds: super::super::IMPACT_KINDS.to_vec(),
            directed: true,
            include_unproven: false,
            max_hops: HOPS_DEFAULT,
        }
    }

    fn run(g: &Graph, q: &PathQuery) -> Path {
        block_on(shortest(&mut &*g, q)).unwrap()
    }

    fn ids(p: &Path) -> Vec<NodeId> {
        p.nodes.iter().map(|n| n.id).collect()
    }

    const CALLS: EdgeKind = EdgeKind::Calls;

    #[test]
    fn call_chain() {
        let n = nodes("a.rs", 3);
        let g = graph(
            &[&n[0], &n[1], &n[2]],
            vec![edge(CALLS, &n[0], &n[1]), edge(CALLS, &n[1], &n[2])],
        );
        let p = run(&g, &q(&n[0], &n[2]));
        assert!(p.found && p.hops.len() == 2 && !p.truncated);
        assert_eq!(p.weakest(), Some(Strength::Proven));
        assert_eq!(ids(&p), vec![n[0].id, n[1].id, n[2].id]);
    }

    #[test]
    fn equal_paths_take_the_lower_parent() {
        let n = nodes("a.rs", 4);
        // a = n0, b = n1 < c = n2, d = n3
        let g = graph(
            &[&n[0], &n[1], &n[2], &n[3]],
            vec![
                edge(CALLS, &n[0], &n[2]),
                edge(CALLS, &n[0], &n[1]),
                edge(CALLS, &n[1], &n[3]),
                edge(CALLS, &n[2], &n[3]),
            ],
        );
        // a = n0, b = n1 < c = n2, d = n3.
        for _ in 0..3 {
            let p = run(&g, &q(&n[0], &n[3]));
            assert_eq!(ids(&p), vec![n[0].id, n[1].id, n[3].id]);
        }
    }

    /// `a->b->d->t` and `a->c->e->t` with `b < c` and `e < d`: `t` takes `e`.
    #[test]
    fn two_level_tie_walks_back_from_the_end() {
        let n = nodes("a.rs", 6);
        // Sorted ids: n0 < n1 < ... < n5. e = n0, b = n1, c = n2, d = n3, a = n4, t = n5.
        let (e, b, c, d, a, t) = (&n[0], &n[1], &n[2], &n[3], &n[4], &n[5]);
        let g = graph(
            &[a, b, c, d, e, t],
            vec![
                edge(CALLS, a, b),
                edge(CALLS, b, d),
                edge(CALLS, d, t),
                edge(CALLS, a, c),
                edge(CALLS, c, e),
                edge(CALLS, e, t),
            ],
        );
        let p = run(&g, &q(a, t));
        assert_eq!(ids(&p), vec![a.id, c.id, e.id, t.id]);
    }

    #[test]
    fn no_path_and_hop_limit() {
        let n = nodes("a.rs", 3);
        let g = graph(
            &[&n[0], &n[1], &n[2]],
            vec![edge(CALLS, &n[0], &n[1]), edge(CALLS, &n[1], &n[2])],
        );
        let p = run(&g, &q(&n[2], &n[0]));
        assert!(!p.found && p.hops.is_empty() && p.nodes.is_empty() && !p.truncated);
        let mut one = q(&n[0], &n[2]);
        one.max_hops = 1;
        assert!(!run(&g, &one).found);
    }

    #[test]
    fn from_equals_to() {
        let n = nodes("a.rs", 1);
        let g = graph(&[&n[0]], vec![]);
        let p = run(&g, &q(&n[0], &n[0]));
        assert!(p.found && p.hops.is_empty() && p.nodes.len() == 1 && p.weakest().is_none());
    }

    #[test]
    fn unknown_node_is_an_error() {
        let n = nodes("a.rs", 2);
        let g = graph(&[&n[0]], vec![]);
        let err = block_on(shortest(&mut &g, &q(&n[0], &n[1]))).unwrap_err();
        assert_eq!(err.to_string(), format!("unknown node {}", n[1].id));
    }

    #[test]
    fn imports_hop_has_no_strength() {
        let f = node(Kind::File, "f.py", "f.py", "f.py");
        let m = node(Kind::Module, "m.py", "m", "m.py");
        let g = graph(&[&f, &m], vec![edge(EdgeKind::Imports, &f, &m)]);
        let p = run(&g, &q(&f, &m));
        assert!(p.found);
        assert_eq!(p.hops[0].strength(), None);
        assert_eq!(p.weakest(), None);
    }

    #[test]
    fn unproven_step_forward_and_with_a_dotted_name() {
        let n = nodes("a.py", 3);
        let (a, t, b) = (&n[0], &n[1], &n[2]);
        let g = graph(&[a, t, b], vec![usage(a, &t.name)]);
        assert!(!run(&g, &q(a, t)).found);
        let mut u = q(a, t);
        u.include_unproven = true;
        let p = run(&g, &u);
        assert!(p.found);
        assert_eq!(p.weakest(), Some(Strength::Unproven));
        assert_eq!(p.hops[0].to_name.as_deref(), Some(t.name.as_str()));
        // `pkg.t` is a dot-suffix `t`; a node of the name `pkg.t` is found too.
        let dotted = node(Kind::Function, "a.py", "pkg.t", "pkg.t");
        let g = graph(&[a, &dotted], vec![usage(a, "x.pkg.t")]);
        assert!(run(&g, &q_unproven(a, &dotted)).found);
        let _ = b;
    }

    fn q_unproven(a: &Node, t: &Node) -> PathQuery {
        PathQuery {
            include_unproven: true,
            ..q(a, t)
        }
    }

    #[test]
    fn unproven_step_is_family_scoped() {
        let a = node(Kind::Function, "a.py", "a", "a");
        let t = node(Kind::Function, "t.rs", "t", "t");
        let g = graph(&[&a, &t], vec![usage(&a, "t")]);
        assert!(!run(&g, &q_unproven(&a, &t)).found);
    }

    /// The proven path wins over an unproven path of the same length.
    #[test]
    fn proven_path_first() {
        let n = nodes("a.py", 4);
        // b = n1 < c = n2; a = n0, d = n3. The `b` step is unproven.
        let (a, b, c, d) = (&n[0], &n[1], &n[2], &n[3]);
        let g = graph(
            &[a, b, c, d],
            vec![
                usage(a, &b.name),
                edge(CALLS, b, d),
                edge(CALLS, a, c),
                edge(CALLS, c, d),
            ],
        );
        let p = run(&g, &q_unproven(a, d));
        assert_eq!(ids(&p), vec![a.id, c.id, d.id]);
        assert_eq!(p.weakest(), Some(Strength::Proven));
    }

    #[test]
    fn undirected_reverse_hop_and_unproven_backward() {
        let n = nodes("a.py", 3);
        let (a, b, c) = (&n[0], &n[1], &n[2]);
        let g = graph(&[a, b, c], vec![edge(CALLS, b, a), usage(c, &b.name)]);
        let mut u = q_unproven(a, c);
        assert!(!run(&g, &u).found);
        u.directed = false;
        let p = run(&g, &u);
        assert!(p.found);
        assert_eq!(ids(&p), vec![a.id, b.id, c.id]);
        assert!(p.hops[0].reverse && p.hops[1].reverse);
        assert_eq!(p.hops[0].kind, CALLS);
        assert_eq!(p.hops[1].to_name.as_deref(), Some(b.name.as_str()));
        assert_eq!(p.weakest(), Some(Strength::Unproven));
    }

    #[test]
    fn visit_limit_sets_truncated() {
        let hub = node(Kind::Function, "a.rs", "hub", "hub");
        let t = node(Kind::Function, "a.rs", "target", "target");
        let leaves: Vec<Node> = (0..PATH_VISIT_MAX + 1)
            .map(|i| node(Kind::Function, "a.rs", &format!("l{i}"), "l"))
            .collect();
        let mut ns: Vec<&Node> = leaves.iter().collect();
        ns.extend([&hub, &t]);
        let es = leaves.iter().map(|l| edge(CALLS, &hub, l)).collect();
        let g = graph(&ns, es);
        let p = run(&g, &q(&hub, &t));
        assert!(!p.found && p.truncated);
    }
}
