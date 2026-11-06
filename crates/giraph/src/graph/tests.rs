//! Slice 1 engine tests: diff then fold, property tests, determinism.

use std::collections::BTreeMap;

use gg_extract::{Kind, NodeKey};
use proptest::prelude::*;

use super::codec::tests::header;
use super::codec::{decode, encode};
use super::diff::{diff, diff_partitions};
use super::fold::{Folded, Keys, PreState, apply, fold, touched, validate};
use super::model::*;

fn node(kind: Kind, file: &str, qn: &str, body: u8) -> Node {
    Node::new(
        NodeKey::new(kind, file, qn, ""),
        qn.into(),
        kind.as_str().into(),
        [1, 2],
        [body; 16],
        true,
    )
}

fn delta(kind: DeltaKind, records: Records) -> Delta {
    // Round-trip through bytes so every test also exercises the codec.
    let d = Delta {
        header: header(kind),
        records,
    };
    let back = decode(&encode(&d)).expect("canonical");
    assert_eq!(back, d);
    back
}

fn graph(nodes: &[Node], edges: &[(EdgeKind, usize, Target)], deps: &[(&str, &str)]) -> Graph {
    let mut g = Graph::default();
    for n in nodes {
        g.nodes.insert(n.id, n.clone());
    }
    for (k, from, to) in edges {
        g.edges.insert(Edge {
            kind: *k,
            from: nodes[*from].id,
            to: to.clone(),
        });
    }
    for (f, p) in deps {
        g.deps.insert(Dep {
            file: (*f).into(),
            path: (*p).into(),
        });
    }
    g
}

#[test]
fn diff_partitions_then_fold_gives_target_graph() {
    let a_mod = node(Kind::Module, "a.py", "a", 0);
    let a_f = node(Kind::Function, "a.py", "a.f", 1);
    let b_mod = node(Kind::Module, "b.py", "b", 0);
    let b_g = node(Kind::Function, "b.py", "b.g", 2);
    let b_g2 = node(Kind::Function, "b.py", "b.g", 3); // same id, new payload
    let c_mod = node(Kind::Module, "c.py", "c", 0);
    let pkg = node(Kind::Folder, "pkg", "pkg", 0);

    let base = graph(
        &[a_mod.clone(), a_f.clone(), b_mod.clone(), b_g.clone(), pkg.clone()],
        &[
            (EdgeKind::Defines, 0, Target::Node(a_f.id)),
            (EdgeKind::Calls, 1, Target::Node(b_g.id)),
            (EdgeKind::Defines, 2, Target::Node(b_g.id)),
        ],
        &[("a.py", "b.py"), ("a.py", "c.py")],
    );
    // Commit: b.py rebuilt (g payload changes), a.py re-resolved (call becomes
    // USAGE), c.py added, folder unchanged.
    let target = graph(
        &[
            a_mod.clone(),
            a_f.clone(),
            b_mod.clone(),
            b_g2.clone(),
            c_mod.clone(),
            pkg.clone(),
        ],
        &[
            (EdgeKind::Defines, 0, Target::Node(a_f.id)),
            (EdgeKind::Usage, 1, Target::Name("g".into())),
            (EdgeKind::Defines, 2, Target::Node(b_g2.id)),
        ],
        &[("a.py", "b.py"), ("a.py", "c.py")],
    );
    let tp = target.partitions();
    let new: BTreeMap<String, Graph> = ["a.py", "b.py", "c.py"]
        .into_iter()
        .map(|k| (k.to_owned(), tp[k].clone()))
        .collect();

    let records = diff_partitions(&base, &new);
    assert_eq!(records.remove_nodes.len(), 1, "b.g replaced");
    assert!(records.add_nodes.contains_key(&b_g2.id));
    assert!(
        !records.add_nodes.contains_key(&pkg.id),
        "untouched partition not in delta"
    );

    let chain = [
        delta(DeltaKind::Root, diff(&Graph::default(), &base)),
        delta(DeltaKind::Commit, records),
    ];
    assert_eq!(fold(&chain).unwrap().graph, target);

    // Deleting a partition: map it to an empty graph.
    let del: BTreeMap<String, Graph> = [("c.py".to_owned(), Graph::default())].into();
    let mut f = fold(&chain).unwrap();
    apply(&mut f, &delta(DeltaKind::Commit, diff_partitions(&target, &del))).unwrap();
    let mut expect = target.clone();
    expect.nodes.remove(&c_mod.id);
    assert_eq!(f.graph, expect);
}

#[test]
fn lineage_kept_apart_from_graph() {
    let old = node(Kind::Function, "a.py", "a.f", 1);
    let new = node(Kind::Function, "b.py", "b.f", 1);
    let base = graph(std::slice::from_ref(&old), &[], &[]);
    let target = graph(std::slice::from_ref(&new), &[], &[]);
    let mut r = diff(&base, &target);
    let lin = Edge {
        kind: EdgeKind::RenamedFrom,
        from: new.id,
        to: Target::Node(old.id),
    };
    r.lineage.insert(lin.clone());
    let f = fold(&[
        delta(DeltaKind::Root, diff(&Graph::default(), &base)),
        delta(DeltaKind::Commit, r),
    ])
    .unwrap();
    assert_eq!(f.graph, target);
    assert_eq!(f.lineage, vec![lin]);
}

#[test]
fn fold_is_strict() {
    let n = node(Kind::File, "a.py", "", 0);
    let g = graph(std::slice::from_ref(&n), &[], &[]);
    let root = delta(DeltaKind::Root, diff(&Graph::default(), &g));
    // add of a present node
    assert!(fold(&[root.clone(), delta(DeltaKind::Commit, diff(&Graph::default(), &g))]).is_err());
    // remove of an absent node
    assert!(
        fold(&[
            root.clone(),
            delta(DeltaKind::Commit, diff(&g, &Graph::default())),
            delta(DeltaKind::Working, diff(&g, &Graph::default()))
        ])
        .is_err()
    );
    // chain must start with root, and only once
    assert!(fold(&[delta(DeltaKind::Commit, Records::default())]).is_err());
    assert!(fold(&[root.clone(), root]).is_err());
}

#[test]
fn fold_rejects_edge_from_absent_node() {
    let m = node(Kind::Module, "a.py", "a", 0);
    let f = node(Kind::Function, "a.py", "a.f", 1);
    let g = graph(
        &[m.clone(), f.clone()],
        &[(EdgeKind::Defines, 0, Target::Node(f.id))],
        &[],
    );
    let root = delta(DeltaKind::Root, diff(&Graph::default(), &g));
    let base = fold(std::slice::from_ref(&root)).unwrap();
    // A delta that removes the module but keeps its DEFINES edge.
    let mut r = Records::default();
    r.remove_nodes.insert(m.id);
    let mut f1 = base.clone();
    assert!(
        apply(
            &mut f1,
            &Delta {
                header: header(DeltaKind::Commit),
                records: r
            }
        )
        .is_err()
    );
    // A delta that adds an edge from a node the graph does not hold.
    let ghost = node(Kind::Function, "b.py", "b.g", 2);
    let mut r = Records::default();
    r.add_edges.insert(Edge {
        kind: EdgeKind::Calls,
        from: ghost.id,
        to: Target::Name("x".into()),
    });
    let mut f2 = base.clone();
    assert!(
        apply(
            &mut f2,
            &Delta {
                header: header(DeltaKind::Commit),
                records: r
            }
        )
        .is_err()
    );
    // A replace (remove and add of one id) keeps the edge valid.
    let mut r = Records::default();
    r.remove_nodes.insert(m.id);
    r.add_nodes.insert(m.id, m.clone());
    let mut f3 = base;
    apply(
        &mut f3,
        &Delta {
            header: header(DeltaKind::Commit),
            records: r,
        },
    )
    .unwrap();
}

// ---- property tests -------------------------------------------------------

type RawNode = (usize, usize, usize, usize, u8, (u32, u32), bool);
type RawEdge = (usize, usize, Option<usize>, usize);

const FILES: [&str; 4] = ["a.py", "b.py", "pkg", "x/y.ts"];
const QNS: [&str; 4] = ["m", "m.f", "m.C", "m.C.g"];
const SIGS: [&str; 3] = ["", "(a, b)", "()"];
const NAMES: [&str; 3] = ["f", "os.path.join", "g\"\n"];

fn build(nodes: &[RawNode], edges: &[RawEdge], deps: &[(usize, usize)]) -> Graph {
    let mut g = Graph::default();
    for &(k, f, q, s, body, span, exp) in nodes {
        let key = NodeKey::new(Kind::ALL[k], FILES[f], QNS[q], SIGS[s]);
        let n = Node::new(
            key,
            NAMES[body as usize % 3].into(),
            "L".into(),
            [span.0, span.1],
            [body; 16],
            exp,
        );
        g.nodes.entry(n.id).or_insert(n);
    }
    let ids: Vec<NodeId> = g.nodes.keys().copied().collect();
    if !ids.is_empty() {
        for &(k, from, to_node, name) in edges {
            let to = match to_node {
                Some(i) => Target::Node(ids[i % ids.len()]),
                None => Target::Name(NAMES[name].into()),
            };
            // RENAMED_FROM is lineage, never a graph edge.
            g.edges.insert(Edge {
                kind: EdgeKind::ALL[k],
                from: ids[from % ids.len()],
                to,
            });
        }
    }
    for &(f, p) in deps {
        g.deps.insert(Dep {
            file: FILES[f].into(),
            path: FILES[p].into(),
        });
    }
    g
}

fn arb_graph() -> impl Strategy<Value = Graph> {
    let node = (
        0..7usize,
        0..4usize,
        0..4usize,
        0..3usize,
        any::<u8>(),
        (0..9u32, 0..9u32),
        any::<bool>(),
    );
    let edge_kinds: Vec<usize> = (0..EdgeKind::ALL.len())
        .filter(|&i| EdgeKind::ALL[i] != EdgeKind::RenamedFrom)
        .collect();
    let edge = (
        proptest::sample::select(edge_kinds),
        any::<usize>(),
        proptest::option::of(any::<usize>()),
        0..3usize,
    );
    (
        proptest::collection::vec(node, 0..14),
        proptest::collection::vec(edge, 0..14),
        proptest::collection::vec((0..4usize, 0..4usize), 0..6),
    )
        .prop_map(|(n, e, d)| build(&n, &e, &d))
}

proptest! {
    #[test]
    fn fold_of_diffs_equals_target(a in arb_graph(), b in arb_graph()) {
        let chain = [
            delta(DeltaKind::Root, diff(&Graph::default(), &a)),
            delta(DeltaKind::Commit, diff(&a, &b)),
        ];
        prop_assert_eq!(&fold(&chain).unwrap().graph, &b);
    }

    #[test]
    fn fold_of_partition_diffs_equals_target(a in arb_graph(), b in arb_graph()) {
        let mut new = b.partitions();
        for k in a.partitions().into_keys() {
            new.entry(k).or_default();
        }
        let chain = [
            delta(DeltaKind::Root, diff(&Graph::default(), &a)),
            delta(DeltaKind::Commit, diff_partitions(&a, &new)),
        ];
        prop_assert_eq!(&fold(&chain).unwrap().graph, &b);
    }

    #[test]
    fn same_input_gives_identical_bytes(a in arb_graph(), b in arb_graph()) {
        // Rebuild b by inserting in reverse order: bytes must not change.
        let mut rev = Graph::default();
        for (id, n) in b.nodes.iter().rev() { rev.nodes.insert(*id, n.clone()); }
        for e in b.edges.iter().rev() { rev.edges.insert(e.clone()); }
        for d in b.deps.iter().rev() { rev.deps.insert(d.clone()); }
        let one = encode(&Delta { header: header(DeltaKind::Commit), records: diff(&a, &b) });
        let two = encode(&Delta { header: header(DeltaKind::Commit), records: diff(&a, &rev) });
        prop_assert_eq!(&one, &two);
        prop_assert_eq!(encode(&decode(&one).unwrap()), one);
    }
}

/// Golden id (D2): a node id is shared across machines and versions, so the
/// hash input layout must never drift. Pinned once from `NodeId::of`.
#[test]
fn node_id_golden() {
    let key = NodeKey::new(Kind::Function, "pkg/mod.py", "pkg.mod.f", "(a, b)");
    assert_eq!(NodeId::of(&key).to_string(), "8c54f03aca4db66065833877a9508a6a");
}

/// The failure classes of add-mcp-query-server D5 (plus `None`): each turns a
/// valid diff into a delta that may or may not still be valid.
fn mutate(a: &Graph, r: &mut Records, class: usize, pick: usize) {
    let absent = NodeId([0xee; 16]);
    let nth_node = a.nodes.values().nth(pick % a.nodes.len().max(1)).cloned();
    match class {
        1 => {
            r.remove_edges.insert(Edge {
                kind: EdgeKind::Calls,
                from: absent,
                to: Target::Name("zz".into()),
            });
        }
        2 => {
            r.remove_nodes.insert(absent);
        }
        3 => {
            r.remove_deps.insert(Dep {
                file: "zz".into(),
                path: "zz".into(),
            });
        }
        4 => {
            if let Some(n) = nth_node {
                r.add_nodes.insert(n.id, n);
            }
        }
        5 => {
            if let Some(e) = a.edges.iter().nth(pick % a.edges.len().max(1)) {
                r.add_edges.insert(e.clone());
            }
        }
        6 => {
            r.add_edges.insert(Edge {
                kind: EdgeKind::Calls,
                from: absent,
                to: Target::Name("zz".into()),
            });
        }
        7 => {
            if let Some(n) = nth_node {
                r.remove_nodes.insert(n.id);
                r.add_nodes.remove(&n.id);
            }
        }
        8 => {
            if let Some(n) = nth_node {
                r.remove_nodes.insert(n.id);
                r.add_nodes.insert(n.id, n);
            }
        }
        9 => {
            if let Some(d) = a.deps.iter().nth(pick % a.deps.len().max(1)) {
                r.add_deps.insert(d.clone());
            }
        }
        10 => {
            if let Some(e) = a.edges.iter().nth(pick % a.edges.len().max(1)) {
                r.remove_edges.insert(e.clone());
                r.add_edges.insert(e.clone());
            }
        }
        _ => {}
    }
}

/// A target that shares most rows with `a`, so removed nodes keep edges and
/// edges survive next to removed rows: `a` filtered by `keep`, plus `extra`.
fn overlap(a: &Graph, extra: &Graph, keep: &[bool]) -> Graph {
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

proptest! {
    /// `validate` over the loaded rows of `touched` keys accepts exactly the
    /// deltas that `apply` accepts on the full pre-state (D5, N4).
    #[test]
    fn validate_agrees_with_apply(
        a in arb_graph(),
        extra in arb_graph(),
        keep in proptest::collection::vec(any::<bool>(), 32),
        class in 0..11usize,
        pick in any::<usize>(),
    ) {
        let b = overlap(&a, &extra, &keep);
        let mut records = diff(&a, &b);
        mutate(&a, &mut records, class, pick);
        // The loader path of the store driver (`read::load_prestate`) over the
        // scan reads of the pre-state graph, which the `memory` backend uses.
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let pre = rt.block_on(crate::read::load_prestate(touched(&records), &mut &a)).unwrap();
        prop_assert_eq!(&pre, &PreState::of_graph(&a, touched(&records)));
        let by_validate = validate(&records, &pre);
        let mut f = Folded { graph: a.clone(), ..Folded::default() };
        let by_apply = apply(&mut f, &Delta { header: header(DeltaKind::Commit), records });
        prop_assert_eq!(by_validate.is_ok(), by_apply.is_ok(), "validate {:?} apply {:?}", by_validate, by_apply);
        if class == 0 {
            prop_assert!(by_validate.is_ok());
        }
    }
}

#[test]
fn validate_fails_on_a_key_it_did_not_load() {
    let n = node(Kind::Module, "a.py", "a", 0);
    let g = graph(std::slice::from_ref(&n), &[], &[]);
    let mut r = Records::default();
    r.remove_nodes.insert(n.id);
    let err = validate(&r, &PreState::of_graph(&g, Keys::default())).unwrap_err();
    assert!(err.0.starts_with("not loaded: node"), "{err}");
    assert!(validate(&r, &PreState::of_graph(&g, touched(&r))).is_ok());
}

#[test]
fn touched_covers_the_from_of_added_edges_and_edges_of_removed_nodes() {
    let m = node(Kind::Module, "a.py", "a", 0);
    let f = node(Kind::Function, "a.py", "a.f", 1);
    let mut r = Records::default();
    r.remove_nodes.insert(f.id);
    r.add_edges.insert(Edge {
        kind: EdgeKind::Usage,
        from: m.id,
        to: Target::Name("g".into()),
    });
    let k = touched(&r);
    assert!(k.nodes.contains(&m.id) && k.nodes.contains(&f.id));
    assert_eq!(k.edges_from.iter().collect::<Vec<_>>(), [&f.id]);
}
