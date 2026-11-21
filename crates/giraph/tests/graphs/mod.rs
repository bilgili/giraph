//! Random graphs and runtime helpers of the store and query integration tests.
#![allow(dead_code)]

use gg_extract::{Kind, NodeKey};
use giraph::graph::model::{Dep, Edge, EdgeKind, Graph, Node, Target};
use proptest::prelude::*;

// A data row (`e.json`) and a path with no row (`README`), for the language filters.
pub const FILES: [&str; 6] = ["a.py", "a/b.py", "pkg/c.ts", "d.py", "e.json", "README"];
pub const KINDS: [Kind; Kind::ALL.len()] = Kind::ALL;
// Names that a byte-exact store must not fold or treat as wildcards (N8).
pub const NAMES: [&str; 8] = ["f", "F", "a%b", "a_b", "a.b", "é", "f.g", "Foo.f"];

pub fn node(kind: usize, file: usize, name: usize, body: u8) -> Node {
    let (kind, file, name) = (KINDS[kind % KINDS.len()], FILES[file % FILES.len()], NAMES[name % 8]);
    let qn = format!(
        "{}.{name}",
        file.trim_end_matches(".py").trim_end_matches(".ts").replace('/', ".")
    );
    Node::new(
        NodeKey::new(kind, file, &qn, ""),
        name.into(),
        kind.as_str().into(),
        [1, 2],
        [body; 16],
        body.is_multiple_of(2),
    )
}

/// Graphs that keep the fold invariant: every edge starts at a node.
pub fn arb_graph() -> impl Strategy<Value = Graph> {
    let arb_node = (0..KINDS.len(), 0..FILES.len(), 0..8usize, any::<u8>());
    let kinds: Vec<EdgeKind> = EdgeKind::ALL
        .into_iter()
        .filter(|k| *k != EdgeKind::RenamedFrom)
        .collect();
    let edge = (
        proptest::sample::select(kinds),
        any::<usize>(),
        proptest::option::of(any::<usize>()),
        0..8usize,
    );
    (
        proptest::collection::vec(arb_node, 0..12),
        proptest::collection::vec(edge, 0..16),
        proptest::collection::vec((0..FILES.len(), 0..FILES.len()), 0..5),
    )
        .prop_map(|(ns, es, ds)| {
            let mut g = Graph::default();
            for (k, f, n, b) in ns {
                let n = node(k, f, n, b);
                g.nodes.insert(n.id, n);
            }
            let ids: Vec<_> = g.nodes.keys().copied().collect();
            if !ids.is_empty() {
                for (kind, from, to, name) in es {
                    let to = match to {
                        Some(i) => Target::Node(ids[i % ids.len()]),
                        None => Target::Name(NAMES[name].into()),
                    };
                    g.edges.insert(Edge {
                        kind,
                        from: ids[from % ids.len()],
                        to,
                    });
                }
            }
            for (f, p) in ds {
                g.deps.insert(Dep {
                    file: FILES[f].into(),
                    path: FILES[p].into(),
                });
            }
            g
        })
}

pub fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}

/// A target that shares most rows with `a`, so a diff removes rows next to
/// rows it keeps: `a` filtered by `keep`, plus `extra`.
pub fn overlap(a: &Graph, extra: &Graph, keep: &[bool]) -> Graph {
    let on = |i: usize| keep[i % keep.len()];
    let mut g = extra.clone();
    for (i, (id, n)) in a.nodes.iter().enumerate() {
        if on(i) {
            g.nodes.entry(*id).or_insert_with(|| n.clone());
        }
    }
    for (i, e) in a.edges.iter().enumerate() {
        if on(i + 7) && g.nodes.contains_key(&e.from) {
            g.edges.insert(e.clone());
        }
    }
    for (i, d) in a.deps.iter().enumerate() {
        if on(i + 13) {
            g.deps.insert(d.clone());
        }
    }
    g
}
