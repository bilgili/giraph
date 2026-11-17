//! Whole-graph analytics (add-hub-and-cycle-analysis D1, D2, D4, D5, D7):
//! the [`Projection`] of a view, the hub rank, and the cycle search.
//!
//! Pure and synchronous: no IO, no store. The async loader is
//! `query::analysis::load`. This module uses `Vec` and `BTreeMap` only, and
//! no float, so the same input gives the same bytes on every backend.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use gg_extract::Kind;

use super::model::{Edge, EdgeKind, Node, NodeId, Target};

/// The edge kinds that the loader reads (D2). A `READS` edge is for the
/// later changes of the group.
pub const LOAD_KINDS: [EdgeKind; 5] = [
    EdgeKind::Calls,
    EdgeKind::Implements,
    EdgeKind::Imports,
    EdgeKind::Inherits,
    EdgeKind::Reads,
];
/// The edge kinds that count for the hub score (D4).
pub const HUB_KINDS: [EdgeKind; 4] = [
    EdgeKind::Calls,
    EdgeKind::Implements,
    EdgeKind::Imports,
    EdgeKind::Inherits,
];
/// The default node kinds of `hubs` (D2). One owner for the tool and the
/// tests.
pub const HUB_DEFAULT_KINDS: [Kind; 3] = [Kind::Class, Kind::Function, Kind::Method];
/// The vertices of the symbol-level cycle graph (D5).
pub const SYMBOL_KINDS: [Kind; 4] = [Kind::Class, Kind::Function, Kind::Method, Kind::Variable];

/// One edge between two nodes of a [`Projection`], by node index. The
/// target is a node (the edge is resolved). The strength label of an edge
/// stays with `query::Strength::of`; this type carries no label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Link {
    pub kind: EdgeKind,
    pub from: u32,
    pub to: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Projection {
    /// Every node of the view, sorted by id, no duplicate. Index = position.
    pub nodes: Vec<Node>,
    /// The `LOAD_KINDS` edges that target a node, with both ends in
    /// `nodes`, sorted by `(kind, from, to)`, no duplicate. Self-loops stay.
    pub links: Vec<Link>,
}

impl Projection {
    /// Sorts and dedups both inputs. Drops name targets, edges of other
    /// kinds, and edges with an end outside `nodes`.
    pub fn new(mut nodes: Vec<Node>, edges: Vec<Edge>) -> Projection {
        nodes.sort_by_key(|n| n.id);
        nodes.dedup_by_key(|n| n.id);
        let mut p = Projection {
            nodes,
            links: Vec::new(),
        };
        let mut links: Vec<Link> = edges
            .iter()
            .filter(|e| LOAD_KINDS.contains(&e.kind))
            .filter_map(|e| match &e.to {
                Target::Node(to) => Some(Link {
                    kind: e.kind,
                    from: p.index(&e.from)?,
                    to: p.index(to)?,
                }),
                Target::Name(_) => None,
            })
            .collect();
        links.sort();
        links.dedup();
        p.links = links;
        p
    }

    /// Binary search on `nodes`.
    pub fn index(&self, id: &NodeId) -> Option<u32> {
        self.nodes.binary_search_by_key(id, |n| n.id).ok().map(|i| i as u32)
    }
}

/// The edges of the file graph of D5, as `(File node index a, File node
/// index b)`: sorted, deduplicated, `a != b`. The one owner of the rule: an
/// `IMPORTS` link from a node of file `a` to a node of file `b`, where both
/// files have a `File` node.
pub fn file_edges(p: &Projection) -> Vec<(u32, u32)> {
    let mut of_file: BTreeMap<&str, u32> = BTreeMap::new();
    for (i, n) in p.nodes.iter().enumerate() {
        if n.kind == Kind::File {
            of_file.entry(n.file.as_str()).or_insert(i as u32);
        }
    }
    let end = |i: u32| of_file.get(p.nodes[i as usize].file.as_str()).copied();
    let mut v: Vec<(u32, u32)> = p
        .links
        .iter()
        .filter(|l| l.kind == EdgeKind::Imports)
        .filter_map(|l| Some((end(l.from)?, end(l.to)?)))
        .filter(|(a, b)| a != b)
        .collect();
    v.sort();
    v.dedup();
    v
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    In,
    Out,
    Both,
}

/// The hub rank (D4): `(node index, score)`, highest score first, then the
/// node index. A node with score 0 is absent. A self-loop does not count.
/// `path` is a byte prefix of the file of the node.
pub fn hubs(p: &Projection, kinds: &[Kind], dir: Direction, path: Option<&str>) -> Vec<(u32, u64)> {
    let mut score = vec![0u64; p.nodes.len()];
    for l in p.links.iter().filter(|l| HUB_KINDS.contains(&l.kind) && l.from != l.to) {
        if dir != Direction::Out {
            score[l.to as usize] += 1;
        }
        if dir != Direction::In {
            score[l.from as usize] += 1;
        }
    }
    let mut v: Vec<(u32, u64)> = p
        .nodes
        .iter()
        .enumerate()
        .filter(|(i, n)| score[*i] > 0 && kinds.contains(&n.kind) && path.is_none_or(|x| n.file.starts_with(x)))
        .map(|(i, _)| (i as u32, score[i]))
        .collect();
    v.sort_by_key(|&(i, s)| (Reverse(s), i));
    v
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    File,
    Symbol,
}

/// The cycles of D5: each strongly connected component with two or more
/// vertices, as sorted node indices. Largest first, then by first member.
pub fn cycles(p: &Projection, level: Level) -> Vec<Vec<u32>> {
    // `verts` ascending, so the local order equals the index order.
    let (verts, edges): (Vec<u32>, Vec<(u32, u32)>) = match level {
        Level::File => (
            (0..p.nodes.len() as u32)
                .filter(|&i| p.nodes[i as usize].kind == Kind::File)
                .collect(),
            file_edges(p),
        ),
        Level::Symbol => {
            let sym = |i: u32| SYMBOL_KINDS.contains(&p.nodes[i as usize].kind);
            (
                (0..p.nodes.len() as u32).filter(|&i| sym(i)).collect(),
                p.links
                    .iter()
                    .filter(|l| l.kind == EdgeKind::Calls && sym(l.from) && sym(l.to))
                    .map(|l| (l.from, l.to))
                    .collect(),
            )
        }
    };
    let local = |i: u32| verts.binary_search(&i).ok();
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); verts.len()];
    for (a, b) in edges {
        if let (Some(a), Some(b)) = (local(a), local(b)) {
            adj[a].push(b as u32);
        }
    }
    for a in &mut adj {
        a.sort_unstable();
        a.dedup();
    }
    let mut out: Vec<Vec<u32>> = tarjan(&adj)
        .into_iter()
        .filter(|c| c.len() >= 2)
        .map(|c| {
            let mut m: Vec<u32> = c.into_iter().map(|v| verts[v as usize]).collect();
            m.sort_unstable();
            m
        })
        .collect();
    out.sort_by_key(|c| (Reverse(c.len()), c[0]));
    out
}

/// Tarjan's strongly connected components (1972) with an explicit stack, so
/// a chain of 200,000 vertices cannot overflow the thread stack. Vertices
/// start in index order, and `adj` lists are sorted by the caller.
fn tarjan(adj: &[Vec<u32>]) -> Vec<Vec<u32>> {
    const UNSEEN: u32 = u32::MAX;
    let n = adj.len();
    let (mut index, mut low) = (vec![UNSEEN; n], vec![0u32; n]);
    let mut on = vec![false; n];
    let (mut stack, mut out): (Vec<u32>, Vec<Vec<u32>>) = (Vec::new(), Vec::new());
    let mut next = 0u32;
    // (vertex, position in its adjacency list)
    let mut call: Vec<(u32, usize)> = Vec::new();
    let mut enter = |v: usize, index: &mut Vec<u32>, low: &mut Vec<u32>, stack: &mut Vec<u32>, on: &mut Vec<bool>| {
        index[v] = next;
        low[v] = next;
        next += 1;
        stack.push(v as u32);
        on[v] = true;
    };
    for root in 0..n {
        if index[root] != UNSEEN {
            continue;
        }
        enter(root, &mut index, &mut low, &mut stack, &mut on);
        call.push((root as u32, 0));
        while let Some(top) = call.last_mut() {
            let v = top.0 as usize;
            if let Some(&w) = adj[v].get(top.1) {
                top.1 += 1;
                let w = w as usize;
                if index[w] == UNSEEN {
                    enter(w, &mut index, &mut low, &mut stack, &mut on);
                    call.push((w as u32, 0));
                } else if on[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            call.pop();
            if low[v] == index[v] {
                let mut comp = Vec::new();
                while let Some(w) = stack.pop() {
                    on[w as usize] = false;
                    comp.push(w);
                    if w as usize == v {
                        break;
                    }
                }
                out.push(comp);
            }
            if let Some(&(parent, _)) = call.last() {
                low[parent as usize] = low[parent as usize].min(low[v]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use gg_extract::NodeKey;

    fn node(kind: Kind, file: &str, qn: &str) -> Node {
        Node::new(
            NodeKey::new(kind, file, qn, ""),
            qn.into(),
            kind.as_str().into(),
            [1, 2],
            [0; 16],
            true,
        )
    }

    fn edge(kind: EdgeKind, from: &Node, to: &Node) -> Edge {
        Edge {
            kind,
            from: from.id,
            to: Target::Node(to.id),
        }
    }

    fn names(p: &Projection, v: &[(u32, u64)]) -> Vec<(String, u64)> {
        v.iter().map(|&(i, s)| (p.nodes[i as usize].qn.clone(), s)).collect()
    }

    const DEFAULT: [Kind; 3] = HUB_DEFAULT_KINDS;

    #[test]
    fn star_ranks_log_first_and_edges_dedup() {
        let log = node(Kind::Function, "l.py", "log");
        let parse = node(Kind::Function, "l.py", "parse");
        let callers: Vec<Node> = (0..5).map(|i| node(Kind::Function, "c.py", &format!("c{i}"))).collect();
        let mut nodes = vec![log.clone(), parse.clone()];
        nodes.extend(callers.clone());
        let mut edges: Vec<Edge> = callers.iter().map(|c| edge(EdgeKind::Calls, c, &log)).collect();
        edges.push(edge(EdgeKind::Calls, &callers[0], &log)); // dup: counts once
        edges.extend(callers[..2].iter().map(|c| edge(EdgeKind::Calls, c, &parse)));
        edges.push(edge(EdgeKind::Calls, &log, &log)); // self-loop
        edges.push(Edge {
            kind: EdgeKind::Inherits,
            from: log.id,
            to: Target::Name("Base".into()),
        });
        let p = Projection::new(nodes, edges);
        let r = hubs(&p, &DEFAULT, Direction::In, None);
        assert_eq!(names(&p, &r), [("log".into(), 5), ("parse".into(), 2)]);
        // out: c0, c1 have 2; c2..c4 have 1; ties by index
        let out = hubs(&p, &DEFAULT, Direction::Out, None);
        assert_eq!(out.iter().map(|x| x.1).collect::<Vec<_>>(), [2, 2, 1, 1, 1]);
        assert!(out.windows(2).all(|w| w[0].1 > w[1].1 || w[0].0 < w[1].0));
        // the name target gives no out score to log; log is absent (score 0)
        assert!(out.iter().all(|&(i, _)| p.nodes[i as usize].qn != "log"));
        let both = hubs(&p, &DEFAULT, Direction::Both, None);
        assert_eq!(names(&p, &both)[0], ("log".into(), 5));
        // the path filter: callers have only an out score
        let callers_only = hubs(&p, &DEFAULT, Direction::Out, Some("c.py"));
        assert_eq!(callers_only.len(), 5);
        assert!(callers_only.iter().all(|&(i, _)| p.nodes[i as usize].file == "c.py"));
        assert_eq!(hubs(&p, &DEFAULT, Direction::Out, Some("l.")), []);
        assert_eq!(hubs(&p, &DEFAULT, Direction::In, Some("l.")).len(), 2);
    }

    #[test]
    fn imports_count_only_for_module_kind() {
        let a = node(Kind::Module, "a.py", "a");
        let b = node(Kind::Module, "b.py", "b");
        let p = Projection::new(vec![a.clone(), b.clone()], vec![edge(EdgeKind::Imports, &a, &b)]);
        assert!(hubs(&p, &DEFAULT, Direction::In, None).is_empty());
        assert_eq!(
            names(&p, &hubs(&p, &[Kind::Module], Direction::In, None)),
            [("b".into(), 1)]
        );
    }

    #[test]
    fn projection_drops_foreign_edges() {
        let a = node(Kind::Function, "a.py", "a");
        let ghost = node(Kind::Function, "g.py", "g");
        let p = Projection::new(
            vec![a.clone(), a.clone()],
            vec![
                edge(EdgeKind::Calls, &a, &ghost),
                edge(EdgeKind::Usage, &a, &a),
                Edge {
                    kind: EdgeKind::Usage,
                    from: a.id,
                    to: Target::Name("x".into()),
                },
            ],
        );
        assert_eq!((p.nodes.len(), p.links.len()), (1, 0));
    }

    /// Three `File` nodes and the `Module` node of each file.
    fn files(names: &[&str]) -> (Vec<Node>, Vec<Node>) {
        (
            names.iter().map(|f| node(Kind::File, f, "")).collect(),
            names.iter().map(|f| node(Kind::Module, f, f)).collect(),
        )
    }

    fn file_proj(names: &[&str], imports: &[(usize, usize)], extra: Vec<Edge>) -> Projection {
        let (f, m) = files(names);
        let mut edges: Vec<Edge> = imports
            .iter()
            .map(|&(a, b)| edge(EdgeKind::Imports, &m[a], &m[b]))
            .collect();
        edges.extend(extra);
        Projection::new(f.into_iter().chain(m).collect(), edges)
    }

    fn file_names(p: &Projection, c: &[u32]) -> Vec<String> {
        c.iter().map(|&i| p.nodes[i as usize].file.clone()).collect()
    }

    #[test]
    fn file_edges_dedup_sort_and_skip_inner() {
        let (f, m) = files(&["a.py", "b.py"]);
        let inner = node(Kind::Function, "a.py", "a.f");
        let edges = vec![
            edge(EdgeKind::Imports, &m[0], &m[1]),
            edge(EdgeKind::Imports, &inner, &m[1]), // second link, same file edge
            edge(EdgeKind::Imports, &m[0], &m[0]),
            edge(EdgeKind::Imports, &m[1], &inner), // inner of a.py
        ];
        let p = Projection::new(f.into_iter().chain(m).chain([inner]).collect(), edges);
        let e = file_edges(&p);
        let n = |i: u32| p.nodes[i as usize].file.clone();
        assert_eq!(
            e.iter().map(|&(a, b)| (n(a), n(b))).collect::<Vec<_>>(),
            [
                ("a.py".to_string(), "b.py".to_string()),
                ("b.py".to_string(), "a.py".to_string())
            ]
        );
        assert!(e.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn three_file_cycle_and_self_import() {
        let p = file_proj(
            &["a.py", "b.py", "c.py", "d.py"],
            &[(0, 1), (1, 2), (2, 0), (2, 3)],
            vec![],
        );
        let c = cycles(&p, Level::File);
        assert_eq!(c.len(), 1);
        assert_eq!(file_names(&p, &c[0]).len(), 3);
        assert!(file_names(&p, &c[0]).iter().all(|f| f != "d.py"));
        let s = file_proj(&["a.py"], &[(0, 0)], vec![]);
        assert!(cycles(&s, Level::File).is_empty());
    }

    #[test]
    fn recursion_is_no_cycle_and_larger_component_first() {
        let walk = node(Kind::Function, "w.py", "walk");
        let fs: Vec<Node> = (0..5).map(|i| node(Kind::Function, "x.py", &format!("f{i}"))).collect();
        let edges = vec![
            edge(EdgeKind::Calls, &walk, &walk),
            edge(EdgeKind::Calls, &fs[0], &fs[1]),
            edge(EdgeKind::Calls, &fs[1], &fs[0]),
            edge(EdgeKind::Calls, &fs[2], &fs[3]),
            edge(EdgeKind::Calls, &fs[3], &fs[4]),
            edge(EdgeKind::Calls, &fs[4], &fs[2]),
        ];
        let p = Projection::new([walk].into_iter().chain(fs).collect(), edges);
        let c = cycles(&p, Level::Symbol);
        assert_eq!(c.iter().map(Vec::len).collect::<Vec<_>>(), [3, 2]);
        assert!(c.iter().all(|m| m.windows(2).all(|w| w[0] < w[1])));
    }

    #[test]
    fn equal_components_order_by_first_member() {
        let fs: Vec<Node> = (0..4).map(|i| node(Kind::Function, "x.py", &format!("f{i}"))).collect();
        let edges = vec![
            edge(EdgeKind::Calls, &fs[2], &fs[3]),
            edge(EdgeKind::Calls, &fs[3], &fs[2]),
            edge(EdgeKind::Calls, &fs[0], &fs[1]),
            edge(EdgeKind::Calls, &fs[1], &fs[0]),
        ];
        let p = Projection::new(fs, edges);
        let c = cycles(&p, Level::Symbol);
        assert_eq!(c.len(), 2);
        assert!(c[0][0] < c[1][0]);
    }

    /// D8 measurement, not a gate: `cargo test --release -p giraph --lib
    /// d8_measure -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn d8_measure() {
        let t = std::time::Instant::now();
        let n = 200_000usize;
        let nodes: Vec<Node> = (0..n)
            .map(|i| node(Kind::Function, &format!("f{}.py", i / 20), &format!("m.f{i}")))
            .collect();
        let mut edges = Vec::with_capacity(n * 3);
        for i in 0..n {
            for k in [1usize, 7, 1013] {
                edges.push(edge(EdgeKind::Calls, &nodes[i], &nodes[(i * 31 + k) % n]));
            }
        }
        eprintln!("build input {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let p = Projection::new(nodes, edges);
        eprintln!("Projection::new {:?} ({} links)", t.elapsed(), p.links.len());
        let t = std::time::Instant::now();
        let h = hubs(&p, &HUB_DEFAULT_KINDS, Direction::In, None);
        eprintln!("hubs {:?} ({})", t.elapsed(), h.len());
        let t = std::time::Instant::now();
        let c = cycles(&p, Level::Symbol);
        eprintln!("cycles {:?} ({} sccs)", t.elapsed(), c.len());
    }

    #[test]
    fn long_chain_cycle_does_not_overflow() {
        let n = 200_000u32;
        let adj: Vec<Vec<u32>> = (0..n).map(|i| vec![(i + 1) % n]).collect();
        let t = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || tarjan(&adj))
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].len(), n as usize);
    }
}
