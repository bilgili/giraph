//! Query layer (add-mcp-query-server D4, D13, task 4.3): the working overlay
//! reads as the fold of its delta on every backend, and every tool gives the
//! same answer on every backend.

mod graphs;

use gg_extract::{Kind, NodeKey};
use giraph::graph::diff::diff;
use giraph::graph::model::{Edge, EdgeKind, Graph, Node, NodeId, Records, Target};
use giraph::query::overlay::Overlay;
use giraph::query::{self, Error, Lookup, Strength, ranked};
use giraph::read::{self, Field, GraphRead, Match};
use giraph::store::conformance::{folded, same_reads_probing, slot};
use giraph::store::memory::MemStore;
use giraph::store::sqlite::SqliteStore;
use giraph::store::url::ConnectOptions;
use giraph::store::{IndexStore, reset};
use graphs::{arb_graph, block_on, overlap};
use proptest::prelude::*;

fn search(text: &str, field: Field, mode: Match, limit: Option<usize>, include_data: bool) -> query::Search {
    query::Search {
        text: text.into(),
        field,
        mode,
        kinds: vec![],
        file_prefix: None,
        include_data,
        limit,
    }
}

/// Every tool, on a few ids of `g` and one absent id, as comparable text.
async fn tools<R: GraphRead>(r: &mut R, g: &Graph) -> Vec<String> {
    let mut ids: Vec<NodeId> = g.nodes.keys().copied().take(4).collect();
    ids.push(NodeId([0xee; 16]));
    let mut out = Vec::new();
    for id in &ids {
        out.push(format!("{:?}", query::get_node(r, Lookup::Id(*id)).await));
        out.push(format!("{:?}", query::same_name(r, id).await));
        for (unproven, cross) in [(false, false), (true, false), (true, true)] {
            out.push(format!("{:?}", query::callers(r, id, unproven, cross, Some(3)).await));
            out.push(format!("{:?}", query::callees(r, id, unproven, Some(3)).await));
            for kinds in [&query::IMPACT_KINDS[..], &[EdgeKind::TypeRef], &[]] {
                out.push(format!(
                    "{:?}",
                    query::impact(r, id, kinds, unproven, cross, Some(3)).await
                ));
            }
        }
    }
    for n in g.nodes.values().take(3) {
        for file in [None, Some(n.file.clone())] {
            let qn = Lookup::Qn {
                qn: n.qn.clone(),
                file,
                kind: None,
                line: None,
            };
            out.push(format!("{:?}", query::get_node(r, qn).await));
        }
        out.push(format!("{:?}", query::file_graph(r, &n.partition_key(), &[]).await));
        out.push(format!(
            "{:?}",
            query::file_graph(r, &n.partition_key(), &[EdgeKind::Calls]).await
        ));
        let text: String = n.name.chars().take(1).collect();
        for mode in [Match::Exact, Match::Prefix, Match::Substring] {
            for (field, include_data) in [(Field::Name, true), (Field::Any, false)] {
                let s = search(&text, field, mode, Some(2), include_data);
                out.push(format!("{:?}", query::search_nodes(r, &s).await));
            }
        }
        // add-ranked-query D11: a small budget, so the fill cuts too.
        for mode in [ranked::Mode::Bfs, ranked::Mode::Dfs] {
            let ask = ranked::Ask::new(format!("{} {}", n.name, n.qn), Some(200), Some(3), mode);
            out.push(format!("{:?}", ranked::run(r, &ask, &[]).await));
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    /// D4: the overlay of `diff(a, b)` over a read of `a` reads as `b`, on
    /// the plain graph, the `memory` backend, and the `sqlite` backend.
    #[test]
    fn overlay_reads_as_the_fold(
        a in arb_graph(),
        extra in arb_graph(),
        keep in proptest::collection::vec(any::<bool>(), 32),
    ) {
        let b = overlap(&a, &extra, &keep);
        let tmp = tempfile::tempdir().unwrap();
        let mem = MemStore::default();
        let sql = SqliteStore::open(&tmp.path().join("index"), &ConnectOptions::default()).unwrap();
        block_on(async {
            let mut plain = &a;
            same_reads_probing(&mut Overlay::new(&mut plain, diff(&a, &b)).await.unwrap(), &b, &a).await;
            reset(&mem, &slot("o"), "g1", &folded(&a, 1)).await.unwrap();
            let mut r = mem.read(&slot("o")).await.unwrap();
            same_reads_probing(&mut Overlay::new(&mut r, diff(&a, &b)).await.unwrap(), &b, &a).await;
            reset(&sql, &slot("o"), "g1", &folded(&a, 1)).await.unwrap();
            let mut r = sql.read(&slot("o")).await.unwrap();
            same_reads_probing(&mut Overlay::new(&mut r, diff(&a, &b)).await.unwrap(), &b, &a).await;
            drop(r);
            sql.close().await;
        });
    }

    /// D13: every tool gives the same answer on the oracle, on `memory`, on
    /// `sqlite`, and through an overlay that changes nothing.
    #[test]
    fn tools_agree_on_every_backend(g in arb_graph()) {
        let tmp = tempfile::tempdir().unwrap();
        let mem = MemStore::default();
        let sql = SqliteStore::open(&tmp.path().join("index"), &ConnectOptions::default()).unwrap();
        block_on(async {
            let mut plain = &g;
            let want = tools(&mut plain, &g).await;
            reset(&mem, &slot("t"), "g1", &folded(&g, 1)).await.unwrap();
            prop_assert_eq!(&tools(&mut mem.read(&slot("t")).await.unwrap(), &g).await, &want);
            reset(&sql, &slot("t"), "g1", &folded(&g, 1)).await.unwrap();
            let mut r = sql.read(&slot("t")).await.unwrap();
            prop_assert_eq!(&tools(&mut r, &g).await, &want);
            let mut o = Overlay::new(&mut r, Records::default()).await.unwrap();
            prop_assert_eq!(&tools(&mut o, &g).await, &want);
            drop(r);
            sql.close().await;
            Ok(())
        })?;
    }
}

fn func(file: &str, qn: &str) -> Node {
    let name = qn.rsplit('.').next().unwrap();
    Node::new(
        NodeKey::new(Kind::Function, file, qn, "()"),
        name.into(),
        "Function".into(),
        [1, 2],
        [0; 16],
        true,
    )
}

fn edge(kind: EdgeKind, from: &Node, to: Target) -> Edge {
    Edge {
        kind,
        from: from.id,
        to,
    }
}

fn graph(nodes: &[&Node], edges: Vec<Edge>) -> Graph {
    let mut g = Graph::default();
    for n in nodes {
        g.nodes.insert(n.id, (*n).clone());
    }
    g.edges.extend(edges);
    g
}

/// Spec scenario "Proven and unproven callers".
#[test]
fn callers_proven_then_unproven() {
    let f = func("b.py", "b.f");
    let a = func("a.py", "a.main");
    let c = func("c.py", "c.run");
    let d = func("d.py", "d.go");
    let e = func("e.py", "e.no");
    let g = graph(
        &[&f, &a, &c, &d, &e],
        vec![
            edge(EdgeKind::Calls, &a, Target::Node(f.id)),
            edge(EdgeKind::Usage, &c, Target::Name("f".into())),
            edge(EdgeKind::Usage, &d, Target::Name("obj.f".into())),
            edge(EdgeKind::Usage, &e, Target::Name("ff".into())),
        ],
    );
    block_on(async {
        let mut r = &g;
        let proven = query::callers(&mut r, &f.id, false, false, None).await.unwrap();
        assert_eq!(proven.items.iter().map(|h| h.edge.from).collect::<Vec<_>>(), [a.id]);
        let all = query::callers(&mut r, &f.id, true, false, None).await.unwrap();
        let got: Vec<(NodeId, Option<Strength>)> = all
            .items
            .iter()
            .map(|h| (h.edge.from, Strength::of(h.edge.kind)))
            .collect();
        assert_eq!(got[0], (a.id, Some(Strength::Proven)), "proven first");
        let mut unproven: Vec<NodeId> = got[1..].iter().map(|(id, _)| *id).collect();
        unproven.sort();
        let mut want = vec![c.id, d.id];
        want.sort();
        assert_eq!(unproven, want, "`f` and `obj.f` match, `ff` does not");
        assert!(got[1..].iter().all(|(_, s)| *s == Some(Strength::Unproven)));
        assert_eq!(all.items[0].node.as_ref().map(|n| n.qn.as_str()), Some("a.main"));
    });
}

/// Spec scenario "Impact depth", and the 1,000-node cap.
#[test]
fn impact_depth_and_cap() {
    let (x, y, z) = (func("a.py", "a.x"), func("a.py", "a.y"), func("a.py", "a.z"));
    let g = graph(
        &[&x, &y, &z],
        vec![
            edge(EdgeKind::Calls, &x, Target::Node(y.id)),
            edge(EdgeKind::Calls, &y, Target::Node(z.id)),
        ],
    );
    block_on(async {
        let mut r = &g;
        let two = query::impact(&mut r, &z.id, &query::IMPACT_KINDS, false, false, Some(2))
            .await
            .unwrap();
        let got: Vec<(&str, usize)> = two.hits.iter().map(|(n, d)| (n.qn.as_str(), *d)).collect();
        assert_eq!(got, [("a.y", 1), ("a.x", 2)]);
        assert!(!two.truncated);
        let one = query::impact(&mut r, &z.id, &query::IMPACT_KINDS, false, false, Some(1))
            .await
            .unwrap();
        assert_eq!(one.hits.len(), 1);
    });
    let hub = func("hub.py", "hub.h");
    let callers: Vec<Node> = (0..1_100).map(|i| func("c.py", &format!("c.f{i}"))).collect();
    let mut refs: Vec<&Node> = callers.iter().collect();
    refs.push(&hub);
    let edges = callers
        .iter()
        .map(|c| edge(EdgeKind::Calls, c, Target::Node(hub.id)))
        .collect();
    let g = graph(&refs, edges);
    block_on(async {
        let mut r = &g;
        let i = query::impact(&mut r, &hub.id, &query::IMPACT_KINDS, false, false, None)
            .await
            .unwrap();
        assert_eq!(i.hits.len(), query::IMPACT_MAX);
        assert!(i.truncated);
        // Spec scenario "Truncated in every shape" (impact-shapes D3): the
        // walk limit cuts before the grouping.
        let mut items = Vec::new();
        for shape in ["full", "names", "files", "brief"] {
            let args = serde_json::json!({"id": hub.id.to_string(), "shape": shape});
            let v = giraph::serve::tools::call(&mut r, "impact", args.as_object().unwrap())
                .await
                .unwrap();
            assert_eq!(v["truncated"], serde_json::json!(true), "{shape}");
            items.push(if shape == "brief" {
                v["groups"].clone()
            } else {
                v["items"].clone()
            });
        }
        // The brief shape: one group, 1,000 hits (query-answer-economy D4).
        assert_eq!(items[3][0]["file"], serde_json::json!("c.py"));
        assert_eq!(items[3][0]["hits"].as_array().unwrap().len(), query::IMPACT_MAX);
        assert_eq!(items[0].as_array().unwrap().len(), query::IMPACT_MAX);
        assert_eq!(items[1].as_array().unwrap().len(), query::IMPACT_MAX);
        assert_eq!(
            items[2],
            serde_json::json!([{"file": "c.py", "depth": 1, "count": query::IMPACT_MAX}])
        );
    });
}

/// Spec scenarios "Large result" and "Unknown node".
#[test]
fn search_limit_and_unknown_node() {
    let nodes: Vec<Node> = (0..40).map(|i| func("s.py", &format!("s.g{i:02}"))).collect();
    let g = graph(&nodes.iter().collect::<Vec<_>>(), vec![]);
    block_on(async {
        let mut r = &g;
        let (p, total) = query::search_nodes(&mut r, &search("s.g", Field::Qn, Match::Prefix, Some(10), false))
            .await
            .unwrap();
        assert_eq!(p.items.len(), 10);
        assert!(p.truncated);
        assert_eq!(total, Some(40));
        assert_eq!(p.items[0].qn, "s.g00");
        let err = query::callers(&mut r, &NodeId([0xee; 16]), false, false, None)
            .await
            .unwrap_err();
        assert!(
            matches!(&err, Error::UnknownNode(id) if id == &"ee".repeat(16)),
            "{err}"
        );
    });
}

/// D4 step 5: a working delta that the validator rejects is not applied.
#[test]
fn overlay_rejects_an_invalid_delta() {
    let g = graph(&[&func("a.py", "a.f")], vec![]);
    let mut w = Records::default();
    w.remove_nodes.insert(NodeId([0xee; 16]));
    block_on(async {
        let mut r = &g;
        let err = Overlay::new(&mut r, w).await.err().expect("rejected");
        assert!(matches!(err, read::Error::Fold(_)), "{err}");
    });
}

/// Codex finding 6: `get_node` with `file` finds the node of that exact
/// file even behind more than 51 nodes of files that start with its name.
#[test]
fn get_node_by_qn_and_exact_file() {
    let siblings: Vec<Node> = (0..400).map(|i| func(&format!("a.py.{i:03}"), "pkg.f")).collect();
    // A target in `a.py` whose id sorts late; the signature is free, the
    // lookup filters on qn, file, and kind only.
    let target = (0..64)
        .map(|i| {
            Node::new(
                NodeKey::new(Kind::Function, "a.py", "pkg.f", &format!("({i})")),
                "f".into(),
                "Function".into(),
                [1, 2],
                [0; 16],
                true,
            )
        })
        .max_by_key(|n| n.id)
        .unwrap();
    // The search order is qn, then id: make sure more than a page of
    // siblings sorts before the target, so a limited prefix search misses it.
    assert!(siblings.iter().filter(|n| n.id < target.id).count() > query::LIMIT_DEFAULT + 1);
    let mut refs: Vec<&Node> = siblings.iter().collect();
    refs.push(&target);
    let g = graph(&refs, vec![]);
    block_on(async {
        let mut r = &g;
        let lookup = Lookup::Qn {
            qn: "pkg.f".into(),
            file: Some("a.py".into()),
            kind: Some(Kind::Function),
            line: None,
        };
        let p = query::get_node(&mut r, lookup).await.unwrap();
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.items[0].node.id, target.id);
        let none = Lookup::Qn {
            qn: "pkg.f".into(),
            file: Some("a.py".into()),
            kind: Some(Kind::Class),
            line: None,
        };
        assert!(query::get_node(&mut r, none).await.unwrap().items.is_empty());
        let all = Lookup::Qn {
            qn: "pkg.f".into(),
            file: None,
            kind: None,
            line: None,
        };
        let p = query::get_node(&mut r, all).await.unwrap();
        assert_eq!(p.items.len(), query::LIMIT_DEFAULT);
        assert!(p.truncated);
    });
}

/// Spec scenario "Implementors by name" (`rust-qualified-calls-and-impls`
/// D4): `impact` with `include_unproven` follows INHERITS and IMPLEMENTS
/// edges to the node's name for the kinds the request names.
#[test]
fn impact_follows_name_targeted_bases() {
    let t = func("m.rs", "m.Store");
    let s = func("s.rs", "s.Sqlite");
    let o = func("o.rs", "o.Other");
    let n = func("n.rs", "n.Near");
    let g = graph(
        &[&t, &s, &o, &n],
        vec![
            edge(EdgeKind::Implements, &s, Target::Name("Store".into())),
            edge(EdgeKind::Inherits, &o, Target::Name("x.Store".into())),
            edge(EdgeKind::Implements, &n, Target::Name("Storex".into())),
        ],
    );
    block_on(async {
        let mut r = &g;
        let hits = |i: query::Impact| {
            let mut v: Vec<(String, usize)> = i.hits.into_iter().map(|(n, d)| (n.qn, d)).collect();
            v.sort();
            v
        };
        let one = query::impact(&mut r, &t.id, &[EdgeKind::Implements], true, false, Some(1))
            .await
            .unwrap();
        assert_eq!(hits(one), [("s.Sqlite".to_owned(), 1)]);
        let both = query::impact(
            &mut r,
            &t.id,
            &[EdgeKind::Implements, EdgeKind::Inherits],
            true,
            false,
            Some(1),
        )
        .await
        .unwrap();
        assert_eq!(hits(both), [("o.Other".to_owned(), 1), ("s.Sqlite".to_owned(), 1)]);
        let proven = query::impact(&mut r, &t.id, &[EdgeKind::Implements], false, false, Some(1))
            .await
            .unwrap();
        assert!(proven.hits.is_empty());
        let calls = query::impact(&mut r, &t.id, &[EdgeKind::Calls], true, false, Some(1))
            .await
            .unwrap();
        assert!(calls.hits.is_empty());
    });
}

/// Spec scenarios "File graph edge kinds" and "Filter before the limit"
/// (`file-graph-views` D1): the kind filter runs at the read, before the
/// 500-item limit, in both edge lists; the deps do not depend on it.
#[test]
fn file_graph_filters_before_the_limit() {
    let hub = func("a.py", "a.hub");
    let targets: Vec<Node> = (0..=query::LIMIT_MAX)
        .map(|i| func("t.py", &format!("t.f{i}")))
        .collect();
    let caller = func("c.py", "c.run");
    let mut refs: Vec<&Node> = targets.iter().collect();
    refs.extend([&hub, &caller]);
    let mut edges: Vec<Edge> = targets
        .iter()
        .map(|t| edge(EdgeKind::Calls, &hub, Target::Node(t.id)))
        .collect();
    edges.push(edge(EdgeKind::Usage, &hub, Target::Name("helper".into())));
    edges.push(edge(EdgeKind::Calls, &caller, Target::Node(hub.id)));
    edges.push(edge(EdgeKind::Usage, &caller, Target::Name("a.hub".into())));
    let mut g = graph(&refs, edges);
    g.deps.insert(giraph::graph::model::Dep {
        file: "a.py".into(),
        path: "t.py".into(),
    });
    block_on(async {
        let mut r = &g;
        let all = query::file_graph(&mut r, "a.py", &[]).await.unwrap();
        assert_eq!(all.out_edges.items.len(), query::LIMIT_MAX);
        assert!(all.out_edges.truncated);
        assert!(
            all.out_edges.items.iter().all(|e| e.kind == EdgeKind::Calls),
            "the limit cuts the USAGE edge, which sorts last"
        );
        assert_eq!(all.in_edges.items.len(), 1, "a name target is no in-edge of the node");

        let usage = query::file_graph(&mut r, "a.py", &[EdgeKind::Usage]).await.unwrap();
        assert_eq!(usage.out_edges.items.len(), 1);
        assert_eq!(usage.out_edges.items[0].to, Target::Name("helper".into()));
        assert!(!usage.out_edges.truncated);
        assert!(usage.in_edges.items.is_empty());

        let calls = query::file_graph(&mut r, "a.py", &[EdgeKind::Calls]).await.unwrap();
        assert!(calls.out_edges.truncated);
        assert_eq!(calls.in_edges.items.len(), 1);
        assert_eq!(calls.in_edges.items[0].from, caller.id);

        assert_eq!(all.deps, usage.deps);
        assert_eq!(all.deps.items.len(), 1);
        assert_eq!(all.nodes, usage.nodes);
    });
}

/// Spec scenario "Functions that take a type" (`signature-type-edges` D7):
/// `impact` follows `TYPE_REF` edges by name under `include_unproven` when
/// `kinds` names the kind or is empty.
#[test]
fn impact_follows_type_refs_by_name() {
    let t = func("r.rs", "r.GraphRepo");
    let open = func("r.rs", "r.GraphRepo.open");
    let run = func("u.rs", "u.run");
    let other = func("o.rs", "o.other");
    let g = graph(
        &[&t, &open, &run, &other],
        vec![
            edge(EdgeKind::TypeRef, &open, Target::Name("GraphRepo".into())),
            edge(EdgeKind::TypeRef, &run, Target::Name("repo.GraphRepo".into())),
            edge(EdgeKind::Usage, &other, Target::Name("GraphRepo".into())),
        ],
    );
    block_on(async {
        let mut r = &g;
        let hits = |i: query::Impact| {
            let mut v: Vec<(String, usize)> = i.hits.into_iter().map(|(n, d)| (n.qn, d)).collect();
            v.sort();
            v
        };
        // USAGE by name joins only for CALLS, USAGE, or every kind, so the
        // call-name hit `other` is not a type reference.
        let typed = query::impact(&mut r, &t.id, &[EdgeKind::TypeRef], true, false, Some(1))
            .await
            .unwrap();
        assert_eq!(
            hits(typed),
            [("r.GraphRepo.open".to_owned(), 1), ("u.run".to_owned(), 1)]
        );
        // No name kind requested: no name read (an empty list reads every kind).
        let imports = query::impact(&mut r, &t.id, &[EdgeKind::Imports], true, false, Some(1))
            .await
            .unwrap();
        assert!(imports.hits.is_empty());
        let proven = query::impact(&mut r, &t.id, &[EdgeKind::TypeRef], false, false, Some(1))
            .await
            .unwrap();
        assert!(proven.hits.is_empty());
        let calls = query::impact(&mut r, &t.id, &[EdgeKind::Calls], true, false, Some(1))
            .await
            .unwrap();
        assert_eq!(hits(calls), [("o.other".to_owned(), 1)]);
        let all = query::impact(&mut r, &t.id, &[], true, false, Some(1)).await.unwrap();
        assert_eq!(hits(all).len(), 3);
    });
}
