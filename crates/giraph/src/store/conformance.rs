//! Conformance suite (add-mcp-query-server D5): one generic check per store
//! rule. Every backend runs it (`tests/store_conformance.rs`); the oracle is
//! the scan of the in-memory fold (`impl GraphRead for &Graph`). A failed
//! check panics with the read that differs.

use std::collections::BTreeSet;

use gg_extract::{Kind, NodeKey};

use super::{Advance, IndexStore, ReadTxn, SlotKey, advance, reset};
use crate::graph::diff::diff;
use crate::graph::fold::Folded;
use crate::graph::model::{Delta, DeltaKind, Dep, Edge, EdgeKind, Graph, Header, Node, NodeId, Records, Target};
use crate::query::overlay::Overlay;
use crate::read::{COUNT_STOP, Dir, Error, Field, GraphRead, LastName, Match, NodeQuery, Result, last_segment};

pub fn slot(worktree: &str) -> SlotKey {
    SlotKey {
        ns: "local".into(),
        worktree: worktree.into(),
    }
}

pub fn folded(g: &Graph, fingerprint: u8) -> Folded {
    Folded {
        graph: g.clone(),
        lineage: Vec::new(),
        fingerprint: [fingerprint; 16],
    }
}

pub fn commit_delta(records: Records, fingerprint: u8) -> Delta {
    Delta {
        header: Header {
            kind: DeltaKind::Commit,
            source_sha: Some("1".repeat(40)),
            base_source_sha: Some("0".repeat(40)),
            parent_graph_rev: Some("0".repeat(40)),
            engine: "giraph test".into(),
            fingerprint: [fingerprint; 16],
        },
        records,
    }
}

fn deltas(ds: Vec<Delta>) -> impl tokio_stream::Stream<Item = Result<Delta>> + Send + Unpin {
    tokio_stream::iter(ds.into_iter().map(Ok))
}

/// Like [`deltas`], but yields to the runtime before each delta, so two
/// advances under `join!` interleave inside their write transactions.
fn yielding(ds: Vec<Delta>) -> impl tokio_stream::Stream<Item = Result<Delta>> + Send + Unpin {
    use tokio_stream::StreamExt;
    Box::pin(deltas(ds).then(|d| async {
        tokio::task::yield_now().await;
        d
    }))
}

const ABSENT: NodeId = NodeId([0xee; 16]);

fn by_id(v: Vec<Node>) -> std::collections::BTreeMap<NodeId, Node> {
    v.into_iter().map(|n| (n.id, n)).collect()
}

fn sorted<T: Ord>(mut v: Vec<T>) -> Vec<T> {
    v.sort();
    v
}

/// Every primitive of `r` equals the same primitive over `oracle`. Reads
/// without a limit compare as sets; reads with a limit, and `find_nodes`,
/// compare in order (the D1 order rule).
pub async fn same_reads<R: GraphRead>(r: &mut R, oracle: &Graph) {
    same_reads_probing(r, oracle, oracle).await
}

/// [`same_reads`] that also probes the keys of `extra`, for example the
/// rows that an overlay removed from its base.
pub async fn same_reads_probing<R: GraphRead>(r: &mut R, oracle: &Graph, extra: &Graph) {
    let mut o = oracle;
    let mut probe = oracle.clone();
    probe.nodes.extend(extra.nodes.iter().map(|(k, v)| (*k, v.clone())));
    probe.edges.extend(extra.edges.iter().cloned());
    probe.deps.extend(extra.deps.iter().cloned());
    let oracle = &probe;
    let mut ids: Vec<NodeId> = oracle.nodes.keys().copied().collect();
    ids.push(ABSENT);
    let mut targets: Vec<Target> = ids.iter().map(|id| Target::Node(*id)).collect();
    targets.extend(oracle.edges.iter().map(|e| e.to.clone()));
    targets.push(Target::Name("zz".into()));
    let mut names: Vec<String> = oracle
        .edges
        .iter()
        .filter_map(|e| match &e.to {
            Target::Name(n) => Some(last_segment(n).to_owned()),
            Target::Node(_) => None,
        })
        .collect();
    names.push("zz".into());
    let any: Vec<LastName> = names.iter().map(|n| (n.clone(), None)).collect();
    // query-answer-economy D7: language sets per name, one name twice with
    // two sets, an empty set, and `""` (a path with no row).
    let sets = [
        vec!["python".to_owned()],
        vec!["typescript".into(), "zz".into()],
        vec![],
        vec!["".into(), "json".into()],
    ];
    let mixed: Vec<LastName> = names
        .iter()
        .enumerate()
        .flat_map(|(i, n)| {
            let one = (n.clone(), (i % 5 < 4).then(|| sets[i % 5].clone()));
            let two = (n.clone(), Some(sets[(i + 1) % 4].clone()));
            [one, two]
        })
        .collect();
    let python: Vec<LastName> = names.iter().map(|n| (n.clone(), Some(sets[0].clone()))).collect();
    let mut files: Vec<String> = oracle.nodes.values().map(|n| n.partition_key()).collect();
    files.extend(oracle.deps.iter().map(|d| d.file.clone()));
    files.push("zz".into());
    let mut edges: Vec<Edge> = oracle.edges.iter().cloned().collect();
    edges.push(Edge {
        kind: EdgeKind::Calls,
        from: ABSENT,
        to: Target::Name("zz".into()),
    });
    let mut deps: Vec<Dep> = oracle.deps.iter().cloned().collect();
    deps.push(Dep {
        file: "zz".into(),
        path: "zz".into(),
    });

    macro_rules! same_set {
        ($call:ident($($a:expr),*)) => {
            assert_eq!(
                sorted(r.$call($($a),*).await.unwrap()),
                sorted(o.$call($($a),*).await.unwrap()),
                "{}", stringify!($call($($a),*))
            )
        };
    }
    macro_rules! same_nodes {
        ($call:ident($($a:expr),*)) => {
            assert_eq!(
                by_id(r.$call($($a),*).await.unwrap()),
                by_id(o.$call($($a),*).await.unwrap()),
                "{}", stringify!($call($($a),*))
            )
        };
    }
    macro_rules! same_seq {
        ($call:ident($($a:expr),*)) => {
            assert_eq!(
                r.$call($($a),*).await.unwrap(),
                o.$call($($a),*).await.unwrap(),
                "{}", stringify!($call($($a),*))
            )
        };
    }

    same_nodes!(nodes(&ids));
    same_nodes!(nodes_in_files(&files));
    same_set!(deps_of(&files));
    same_set!(has_edges(&edges));
    same_set!(has_deps(&deps));
    assert_eq!(r.counts().await.unwrap(), o.counts().await.unwrap(), "counts");
    for kinds in [&[][..], &[EdgeKind::Calls], &[EdgeKind::Usage, EdgeKind::Calls]] {
        same_set!(edges_from(&ids, kinds, None));
        same_set!(edges_to(&targets, kinds, None));
        same_set!(count_edges(&ids, Dir::Out, kinds));
        same_set!(count_edges(&ids, Dir::In, kinds));
        for last in [&any, &mixed, &python] {
            same_set!(edges_to_last(last, kinds, None));
        }
        for limit in [Some(0), Some(1), Some(3)] {
            same_seq!(edges_from(&ids, kinds, limit));
            same_seq!(edges_to(&targets, kinds, limit));
            for last in [&any, &mixed] {
                same_seq!(edges_to_last(last, kinds, limit));
            }
        }
    }
    let mut texts: Vec<String> = oracle
        .nodes
        .values()
        .flat_map(|n| [n.qn.clone(), n.name.clone()])
        .collect();
    texts.extend(["", "a", "zz"].map(String::from));
    for text in texts.iter().take(12) {
        let probe: String = text.chars().take(2).collect();
        // The last two characters, for `Suffix` (query-answer-economy D2).
        let tail: String = text
            .chars()
            .rev()
            .take(2)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        for t in [text.clone(), probe, tail] {
            for field in [Field::Qn, Field::Name, Field::Any] {
                for mode in [Match::Exact, Match::Prefix, Match::Substring, Match::Suffix] {
                    for (kinds, file_prefix, exclude_langs) in [
                        (vec![], None, vec![]),
                        (vec![Kind::Function, Kind::Class], Some("a".to_owned()), vec![]),
                        (vec![], None, vec!["python".to_owned()]),
                        (vec![], None, vec!["".into(), "json".into()]),
                        (
                            vec![Kind::Module],
                            Some("pkg".to_owned()),
                            vec!["typescript".into(), "json".into()],
                        ),
                    ] {
                        let mut q = NodeQuery {
                            text: t.clone(),
                            field,
                            mode,
                            kinds,
                            file_prefix,
                            exclude_langs,
                            limit: 3,
                        };
                        same_seq!(find_nodes(&q));
                        same_seq!(count_nodes(&q));
                        q.limit = COUNT_STOP;
                        same_seq!(count_nodes(&q));
                    }
                }
            }
        }
    }
}

/// (a) After a reset to `a` and an advance by `diff(a, b)`, every read
/// equals the fold `b`, and the slot names the new commit and fingerprint.
pub async fn advance_matches_fold<S: IndexStore>(store: &S, a: &Graph, b: &Graph) {
    let s = slot("a");
    reset(store, &s, "g1", &folded(a, 1)).await.unwrap();
    let d = commit_delta(diff(a, b), 2);
    assert_eq!(
        advance(store, &s, "g1", "g2", deltas(vec![d])).await.unwrap(),
        Advance::Done
    );
    let mut r = store.read(&s).await.unwrap();
    let rev = r.rev().cloned().unwrap();
    assert_eq!((rev.graph_rev.as_str(), rev.fingerprint), ("g2", [2; 16]));
    same_reads(&mut r, b).await;
}

/// (b) A delta that the validator rejects rolls the whole advance back.
pub async fn rejected_delta_changes_nothing<S: IndexStore>(store: &S, a: &Graph, b: &Graph) {
    let s = slot("b");
    reset(store, &s, "g1", &folded(a, 1)).await.unwrap();
    let mut bad = Records::default();
    bad.remove_nodes.insert(ABSENT);
    let ds = vec![commit_delta(diff(a, b), 2), commit_delta(bad, 3)];
    let err = advance(store, &s, "g1", "g3", deltas(ds)).await.unwrap_err();
    assert!(matches!(err, Error::Fold(_)), "{err}");
    let mut r = store.read(&s).await.unwrap();
    assert_eq!(r.rev().map(|r| r.graph_rev.as_str()), Some("g1"));
    same_reads(&mut r, a).await;
}

/// (c) An advance whose `from` is not the slot revision changes nothing.
pub async fn wrong_from_is_moved<S: IndexStore>(store: &S, a: &Graph, b: &Graph) {
    let s = slot("c");
    reset(store, &s, "g1", &folded(a, 1)).await.unwrap();
    let out = advance(store, &s, "gx", "g2", deltas(vec![commit_delta(diff(a, b), 2)]))
        .await
        .unwrap();
    assert!(
        matches!(&out, Advance::Moved(Some(r)) if r.graph_rev == "g1"),
        "{out:?}"
    );
    same_reads(&mut store.read(&s).await.unwrap(), a).await;
}

/// (d) A read transaction open across a commit keeps the old state.
pub async fn read_sees_one_commit<S: IndexStore>(store: &S, a: &Graph, b: &Graph) {
    let s = slot("d");
    reset(store, &s, "g1", &folded(a, 1)).await.unwrap();
    let mut old = store.read(&s).await.unwrap();
    advance(store, &s, "g1", "g2", deltas(vec![commit_delta(diff(a, b), 2)]))
        .await
        .unwrap();
    assert_eq!(old.rev().map(|r| r.graph_rev.as_str()), Some("g1"));
    same_reads(&mut old, a).await;
}

/// (f) Two concurrent advances of one slot from one revision commit once.
pub async fn concurrent_advances_commit_once<S: IndexStore>(store: &S, a: &Graph, b: &Graph) {
    let s = slot("f");
    reset(store, &s, "g1", &folded(a, 1)).await.unwrap();
    let one = advance(store, &s, "g1", "g2", yielding(vec![commit_delta(diff(a, b), 2)]));
    let two = advance(store, &s, "g1", "g2", yielding(vec![commit_delta(diff(a, b), 2)]));
    let (one, two) = tokio::join!(one, two);
    let mut outs = [one.unwrap(), two.unwrap()];
    outs.sort_by_key(|o| matches!(o, Advance::Moved(_)));
    assert_eq!(outs[0], Advance::Done);
    assert!(
        matches!(&outs[1], Advance::Moved(Some(r)) if r.graph_rev == "g2"),
        "{:?}",
        outs[1]
    );
    same_reads(&mut store.read(&s).await.unwrap(), b).await;
}

/// (f, g) Two concurrent resets of an empty slot leave the fold of the one
/// that committed last, never a mix (finding R2).
pub async fn concurrent_resets_leave_one_fold<S: IndexStore>(store: &S, a: &Graph, b: &Graph) {
    let s = slot("g");
    let (fa, fb) = (folded(a, 1), folded(b, 2));
    let (x, y) = tokio::join!(reset(store, &s, "g1", &fa), reset(store, &s, "g2", &fb));
    x.unwrap();
    y.unwrap();
    let mut r = store.read(&s).await.unwrap();
    let want = match r.rev().map(|r| r.graph_rev.clone()).as_deref() {
        Some("g1") => a,
        Some("g2") => b,
        other => panic!("slot holds {other:?}"),
    };
    same_reads(&mut r, want).await;
}

fn fixed_node(kind: Kind, file: &str, qn: &str, name: &str) -> Node {
    Node::new(
        NodeKey::new(kind, file, qn, ""),
        name.into(),
        kind.as_str().into(),
        [1, 2],
        [0; 16],
        false,
    )
}

/// The graph of [`filters_and_rank`].
fn filter_graph() -> Graph {
    let mut g = Graph::default();
    let mut add = |n: Node| {
        g.nodes.insert(n.id, n);
    };
    for i in 0..60 {
        add(fixed_node(
            Kind::Variable,
            &format!("d{i:02}.json"),
            &format!("d{i:02}.helper"),
            "helper",
        ));
    }
    for i in 0..5 {
        add(fixed_node(
            Kind::Function,
            &format!("m{i}.py"),
            &format!("m{i}.helper"),
            "helper",
        ));
    }
    add(fixed_node(Kind::File, "cfg.json", "cfg_json", "cfg"));
    add(fixed_node(Kind::Folder, "x.json", "x_json", "cfg"));
    add(fixed_node(Kind::Variable, "v.json", "v.cfg", "cfg"));
    for (qn, name) in [
        ("z.Buffer", "Buffer"),
        ("a.BufferPool", "BufferPool"),
        ("a.MyBuffer", "MyBuffer"),
    ] {
        add(fixed_node(Kind::Class, "r.py", qn, name));
    }
    let java = fixed_node(Kind::Function, "a.java", "a.A.run", "run");
    let cpp = fixed_node(Kind::Function, "b.cpp", "b.run", "run");
    for (n, to) in [(&java, "w.bump"), (&cpp, "bump")] {
        g.edges.insert(Edge {
            kind: EdgeKind::Usage,
            from: n.id,
            to: Target::Name(to.into()),
        });
    }
    add(java);
    add(cpp);
    g
}

fn files(v: &[Node]) -> Vec<&str> {
    v.iter().map(|n| n.file.as_str()).collect()
}

/// The scenarios of query-answer-economy D6 and D7 on one read of
/// [`filter_graph`].
async fn check_filters<R: GraphRead>(r: &mut R) {
    let q = |text: &str, field, mode, exclude: &[&str], limit| NodeQuery {
        text: text.into(),
        field,
        mode,
        kinds: vec![],
        file_prefix: None,
        exclude_langs: exclude.iter().map(|l| (*l).to_owned()).collect(),
        limit,
    };
    // "Language filter before the cut".
    let helper = q("helper", Field::Name, Match::Exact, &["json"], 50);
    let got = r.find_nodes(&helper).await.unwrap();
    assert_eq!(files(&got), ["m0.py", "m1.py", "m2.py", "m3.py", "m4.py"]);
    assert_eq!(r.count_nodes(&helper).await.unwrap(), 5);
    let all = q("helper", Field::Name, Match::Exact, &[], 50);
    assert_eq!(r.find_nodes(&all).await.unwrap().len(), 50);
    assert_eq!(r.count_nodes(&all).await.unwrap(), 50, "count stops at limit");
    let all = NodeQuery {
        limit: COUNT_STOP,
        ..all
    };
    assert_eq!(r.count_nodes(&all).await.unwrap(), 65);
    // A File or Folder node of a left-out language stays.
    let cfg = r
        .find_nodes(&q("cfg", Field::Name, Match::Exact, &["json"], 10))
        .await
        .unwrap();
    assert_eq!(
        cfg.iter().map(|n| n.kind).collect::<Vec<_>>(),
        [Kind::File, Kind::Folder]
    );
    let cfg = r
        .find_nodes(&q("cfg", Field::Name, Match::Exact, &[], 10))
        .await
        .unwrap();
    assert_eq!(files(&cfg), ["cfg.json", "v.json", "x.json"]);
    // D6 rank: exact name, then name prefix, then the rest; QN inside each.
    let buf = r
        .find_nodes(&q("Buffer", Field::Qn, Match::Substring, &[], 10))
        .await
        .unwrap();
    let qns: Vec<&str> = buf.iter().map(|n| n.qn.as_str()).collect();
    assert_eq!(qns, ["z.Buffer", "a.BufferPool", "a.MyBuffer"]);
    let one = r
        .find_nodes(&q("Buffer", Field::Qn, Match::Substring, &[], 1))
        .await
        .unwrap();
    assert_eq!(one[0].qn, "z.Buffer", "the cut follows the rank");
    // "Source language of a name-targeted edge", before the limit.
    let from = |es: Vec<Edge>, ns: &[Node]| {
        es.iter()
            .map(|e| ns.iter().find(|n| n.id == e.from).unwrap().file.clone())
            .collect::<Vec<_>>()
    };
    let ns = r
        .find_nodes(&q("run", Field::Name, Match::Exact, &[], 10))
        .await
        .unwrap();
    for (langs, limit, want) in [
        (Some(vec!["cpp".to_owned()]), None, vec!["b.cpp"]),
        (Some(vec!["cpp".to_owned()]), Some(1), vec!["b.cpp"]),
        (Some(vec!["java".to_owned()]), Some(1), vec!["a.java"]),
        (Some(vec![]), None, vec![]),
    ] {
        let es = r.edges_to_last(&[("bump".into(), langs)], &[], limit).await.unwrap();
        assert_eq!(from(es, &ns), want);
    }
    let both = r.edges_to_last(&[("bump".into(), None)], &[], None).await.unwrap();
    assert_eq!(both.len(), 2);
    let union = [
        ("bump".into(), Some(vec!["cpp".into()])),
        ("bump".into(), Some(vec!["java".into()])),
    ];
    assert_eq!(r.edges_to_last(&union, &[], None).await.unwrap(), both);
}

/// query-answer-economy D6, D7: the language filters and the rank, on a
/// slot of `store` and through the working overlay, with every row working
/// and with half of the rows working and base rows removed.
pub async fn filters_and_rank<S: IndexStore>(store: &S) {
    let g = filter_graph();
    let s = slot("lang");
    reset(store, &s, "g1", &folded(&g, 1)).await.unwrap();
    check_filters(&mut store.read(&s).await.unwrap()).await;
    let mut base = Graph::default();
    for (i, (id, n)) in g.nodes.iter().enumerate() {
        if i % 2 == 0 {
            base.nodes.insert(*id, n.clone());
        }
    }
    base.edges = g
        .edges
        .iter()
        .filter(|e| base.nodes.contains_key(&e.from))
        .cloned()
        .collect();
    for i in 0..10 {
        let n = fixed_node(Kind::Function, &format!("j{i}.py"), &format!("j{i}.helper"), "helper");
        base.nodes.insert(n.id, n);
    }
    for (name, from) in [("w", Graph::default()), ("h", base)] {
        let s = slot(&format!("lang-{name}"));
        reset(store, &s, "g1", &folded(&from, 1)).await.unwrap();
        let mut r = store.read(&s).await.unwrap();
        check_filters(&mut Overlay::new(&mut r, diff(&from, &g)).await.unwrap()).await;
    }
}

/// A source node that is not in the slot has no language: a language set
/// never keeps its edge, `None` does. The fold invariant forbids such an
/// edge, but `reset` writes rows without checks, so every backend and the
/// oracle must agree on it.
pub async fn missing_source_has_no_language<S: IndexStore>(store: &S) {
    let mut g = Graph::default();
    g.edges.insert(Edge {
        kind: EdgeKind::Usage,
        from: ABSENT,
        to: Target::Name("bump".into()),
    });
    let s = slot("dangling");
    reset(store, &s, "g1", &folded(&g, 1)).await.unwrap();
    let mut r = store.read(&s).await.unwrap();
    let mut o = &g;
    for langs in [None, Some(vec![String::new()]), Some(vec!["python".to_owned()])] {
        let names = [("bump".to_owned(), langs.clone())];
        let want = usize::from(langs.is_none());
        assert_eq!(
            o.edges_to_last(&names, &[], None).await.unwrap().len(),
            want,
            "oracle {langs:?}"
        );
        assert_eq!(
            r.edges_to_last(&names, &[], None).await.unwrap().len(),
            want,
            "store {langs:?}"
        );
    }
}

/// `add-schema-and-package-nodes` D2: one node of each new node kind and one
/// edge of each new edge kind round-trip, and the edges keep the canonical
/// order (`DEFINES` < `DEPENDS_ON` < `IMPLEMENTS`, `READS` < `REFERENCES` <
/// `RENAMED_FROM`) on the backend as in the oracle.
pub async fn schema_and_package_kinds<S: IndexStore>(store: &S) {
    let table = fixed_node(Kind::Table, "s.sql", "s.orders", "orders");
    let view = fixed_node(Kind::View, "s.sql", "s.open_orders", "open_orders");
    let pkg = fixed_node(Kind::Package, "Cargo.toml", "app", "app");
    let mut g = Graph::default();
    let mut edge = |kind, from: &Node, to| {
        g.edges.insert(Edge {
            kind,
            from: from.id,
            to,
        });
    };
    edge(EdgeKind::References, &table, Target::Node(table.id));
    edge(EdgeKind::References, &table, Target::Name("customers".into()));
    edge(EdgeKind::Reads, &table, Target::Node(view.id));
    edge(EdgeKind::DependsOn, &pkg, Target::Name("serde".into()));
    edge(EdgeKind::Defines, &pkg, Target::Node(table.id));
    edge(EdgeKind::Implements, &pkg, Target::Name("x".into()));
    edge(EdgeKind::Usage, &view, Target::Name("orders".into()));
    for n in [table, view, pkg] {
        g.nodes.insert(n.id, n);
    }
    let s = slot("schema");
    reset(store, &s, "g1", &folded(&g, 1)).await.unwrap();
    let mut r = store.read(&s).await.unwrap();
    same_reads(&mut r, &g).await;
    let ids: Vec<NodeId> = g.nodes.keys().copied().collect();
    let got: Vec<EdgeKind> = r
        .edges_from(&ids, &[], None)
        .await
        .unwrap()
        .iter()
        .map(|e| e.kind)
        .collect();
    let mut want: Vec<EdgeKind> = g.edges.iter().map(|e| e.kind).collect();
    want.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    assert_eq!(got, want, "edge order by wire bytes");
    let nodes = r.nodes(&ids).await.unwrap();
    let kinds: BTreeSet<Kind> = nodes.iter().map(|n| n.kind).collect();
    assert_eq!(kinds, BTreeSet::from([Kind::Table, Kind::View, Kind::Package]));
}

/// `add-rationale-and-section-nodes` D1: a Section, a Note, and an
/// `ANNOTATES` edge round-trip, and `ANNOTATES` sorts first by wire bytes.
pub async fn section_and_note_kinds<S: IndexStore>(store: &S) {
    let sec = fixed_node(Kind::Section, "README.md", "README.Install", "Install");
    let note = fixed_node(Kind::Note, "a.rs", "a.f.SAFETY", "SAFETY");
    let mut g = Graph::default();
    for (kind, from, to) in [
        (EdgeKind::Annotates, &note, Target::Node(sec.id)),
        (EdgeKind::Calls, &note, Target::Node(sec.id)),
        (EdgeKind::Contains, &sec, Target::Node(note.id)),
    ] {
        g.edges.insert(Edge {
            kind,
            from: from.id,
            to,
        });
    }
    for n in [sec, note] {
        g.nodes.insert(n.id, n);
    }
    let s = slot("rationale");
    reset(store, &s, "g1", &folded(&g, 1)).await.unwrap();
    let mut r = store.read(&s).await.unwrap();
    same_reads(&mut r, &g).await;
    let ids: Vec<NodeId> = g.nodes.keys().copied().collect();
    let got: Vec<EdgeKind> = r
        .edges_from(&ids, &[], None)
        .await
        .unwrap()
        .iter()
        .map(|e| e.kind)
        .collect();
    assert_eq!(got, [EdgeKind::Annotates, EdgeKind::Calls, EdgeKind::Contains]);
    let kinds: BTreeSet<Kind> = r.nodes(&ids).await.unwrap().iter().map(|n| n.kind).collect();
    assert_eq!(kinds, BTreeSet::from([Kind::Section, Kind::Note]));
}

/// Runs every check above on fresh slots of `store`.
pub async fn run_all<S: IndexStore>(store: &S, a: &Graph, b: &Graph) {
    advance_matches_fold(store, a, b).await;
    rejected_delta_changes_nothing(store, a, b).await;
    wrong_from_is_moved(store, a, b).await;
    read_sees_one_commit(store, a, b).await;
    concurrent_advances_commit_once(store, a, b).await;
    concurrent_resets_leave_one_fold(store, a, b).await;
}
