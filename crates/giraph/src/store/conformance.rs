//! Conformance suite (add-mcp-query-server D5): one generic check per store
//! rule. Every backend runs it (`tests/store_conformance.rs`); the oracle is
//! the scan of the in-memory fold (`impl GraphRead for &Graph`). A failed
//! check panics with the read that differs.

use gg_extract::Kind;

use super::{Advance, IndexStore, ReadTxn, SlotKey, advance, reset};
use crate::graph::diff::diff;
use crate::graph::fold::Folded;
use crate::graph::model::{Delta, DeltaKind, Dep, Edge, EdgeKind, Graph, Header, Node, NodeId, Records, Target};
use crate::read::{Dir, Error, Field, GraphRead, Match, NodeQuery, Result, last_segment};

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
        same_set!(edges_to_last(&names, kinds, None));
        same_set!(count_edges(&ids, Dir::Out, kinds));
        same_set!(count_edges(&ids, Dir::In, kinds));
        for limit in [Some(0), Some(1), Some(3)] {
            same_seq!(edges_from(&ids, kinds, limit));
            same_seq!(edges_to(&targets, kinds, limit));
            same_seq!(edges_to_last(&names, kinds, limit));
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
        for t in [text.clone(), probe] {
            for field in [Field::Qn, Field::Name] {
                for mode in [Match::Exact, Match::Prefix, Match::Substring] {
                    for (kinds, file_prefix) in [
                        (vec![], None),
                        (vec![Kind::Function, Kind::Class], Some("a".to_owned())),
                    ] {
                        let q = NodeQuery {
                            text: t.clone(),
                            field,
                            mode,
                            kinds,
                            file_prefix,
                            limit: 3,
                        };
                        same_seq!(find_nodes(&q));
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

/// Runs every check above on fresh slots of `store`.
pub async fn run_all<S: IndexStore>(store: &S, a: &Graph, b: &Graph) {
    advance_matches_fold(store, a, b).await;
    rejected_delta_changes_nothing(store, a, b).await;
    wrong_from_is_moved(store, a, b).await;
    read_sees_one_commit(store, a, b).await;
    concurrent_advances_commit_once(store, a, b).await;
    concurrent_resets_leave_one_fold(store, a, b).await;
}
