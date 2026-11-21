//! Measurements of the add-mcp-query-server performance budget (task 7.1).
//! Run: `cargo test --release --test measure_mcp -- --ignored --nocapture
//! --test-threads 1`.

mod common;

use std::time::{Duration, Instant};

use common::{Env, write};
use gg_extract::{Kind, NodeKey};
use giraph::graph::diff::diff;
use giraph::graph::fold::Folded;
use giraph::graph::model::{Delta, DeltaKind, Edge, EdgeKind, Graph, Header, Node, NodeId, Target};
use giraph::query;
use giraph::read::{Field, Match};
use giraph::store::memory::MemStore;
use giraph::store::sqlite::SqliteStore;
use giraph::store::url::ConnectOptions;
use giraph::store::{IndexStore, SlotKey, advance, reset};
use serde_json::Map;

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn slot() -> SlotKey {
    SlotKey {
        ns: "local".into(),
        worktree: "m".into(),
    }
}

fn func(file: usize, f: usize, body: u8) -> Node {
    let path = format!("pkg{}/m{file}.py", file % 50);
    let qn = format!("pkg{}.m{file}.f{f}", file % 50);
    Node::new(
        NodeKey::new(Kind::Function, &path, &qn, "()"),
        format!("f{f}"),
        "Function".into(),
        [1, 2],
        [body; 16],
        true,
    )
}

/// `files × per` functions; each calls the next one, and every tenth also
/// has an unproven call.
fn big(files: usize, per: usize) -> Graph {
    let mut g = Graph::default();
    for file in 0..files {
        for f in 0..per {
            let n = func(file, f, 0);
            g.nodes.insert(n.id, n);
        }
    }
    let ids: Vec<NodeId> = g.nodes.keys().copied().collect();
    for (i, id) in ids.iter().enumerate() {
        g.edges.insert(Edge {
            kind: EdgeKind::Calls,
            from: *id,
            to: Target::Node(ids[(i + 1) % ids.len()]),
        });
        if i % 10 == 0 {
            g.edges.insert(Edge {
                kind: EdgeKind::Usage,
                from: *id,
                to: Target::Name(format!("obj.f{}", i % 7)),
            });
        }
    }
    g
}

fn folded(g: &Graph) -> Folded {
    Folded {
        graph: g.clone(),
        lineage: Vec::new(),
        fingerprint: [1; 16],
    }
}

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

fn time<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let t = Instant::now();
    let out = f();
    (out, t.elapsed())
}

/// Tool calls on a slot of 100,000 nodes, on both backends.
#[test]
#[ignore]
fn measure_tools_on_100k_nodes() {
    let g = big(10_000, 10);
    let tmp = tempfile::tempdir().unwrap();
    let sql = SqliteStore::open(&tmp.path().join("index"), &ConnectOptions::default()).unwrap();
    let mem = MemStore::default();
    rt().block_on(async {
        let hub = *g.nodes.keys().nth(500).unwrap();
        for (name, store) in [("memory", None), ("sqlite", Some(&sql))] {
            let (_, build) = match store {
                None => {
                    let t = Instant::now();
                    reset(&mem, &slot(), "g1", &folded(&g)).await.unwrap();
                    ((), t.elapsed())
                }
                Some(s) => {
                    let t = Instant::now();
                    reset(s, &slot(), "g1", &folded(&g)).await.unwrap();
                    ((), t.elapsed())
                }
            };
            let mut search = Vec::new();
            let mut callers = Vec::new();
            for _ in 0..7 {
                macro_rules! run {
                    ($r:expr) => {{
                        let mut r = $r;
                        let t = Instant::now();
                        let s = query::Search { text: "f3".into(), field: Field::Qn, mode: Match::Substring, kinds: vec![], file_prefix: None, include_data: true, limit: Some(50) };
                        let (p, _) = query::search_nodes(&mut r, &s).await.unwrap();
                        search.push(t.elapsed());
                        assert_eq!(p.items.len(), 50);
                        let t = Instant::now();
                        query::callers(&mut r, &hub, true, false, Some(50)).await.unwrap();
                        callers.push(t.elapsed());
                    }};
                }
                match store {
                    None => run!(mem.read(&slot()).await.unwrap()),
                    Some(s) => run!(s.read(&slot()).await.unwrap()),
                }
            }
            eprintln!(
                "100k nodes, {name}: reset {build:?}; search_nodes (substring, limit 50) median {:?}; callers median {:?}",
                median(search),
                median(callers)
            );
        }
        sql.close().await;
    });
}

/// Advance by one commit delta of 50 changed files (500 replaced nodes).
#[test]
#[ignore]
fn measure_advance_50_files() {
    let a = big(1_000, 10);
    let mut b = a.clone();
    for file in 0..50 {
        for f in 0..10 {
            let old = func(file, f, 0);
            let new = func(file, f, 9);
            b.nodes.insert(old.id, new);
        }
    }
    let delta = Delta {
        header: Header {
            kind: DeltaKind::Commit,
            source_sha: Some("1".repeat(40)),
            base_source_sha: Some("0".repeat(40)),
            parent_graph_rev: Some("0".repeat(40)),
            engine: "m".into(),
            fingerprint: [2; 16],
        },
        records: diff(&a, &b),
    };
    let tmp = tempfile::tempdir().unwrap();
    let sql = SqliteStore::open(&tmp.path().join("index"), &ConnectOptions::default()).unwrap();
    let mem = MemStore::default();
    rt().block_on(async {
        for (name, is_sql) in [("memory", false), ("sqlite", true)] {
            let one = || tokio_stream::iter(vec![Ok(delta.clone())]);
            let t = if is_sql {
                reset(&sql, &slot(), "g1", &folded(&a)).await.unwrap();
                let t = Instant::now();
                advance(&sql, &slot(), "g1", "g2", one()).await.unwrap();
                t.elapsed()
            } else {
                reset(&mem, &slot(), "g1", &folded(&a)).await.unwrap();
                let t = Instant::now();
                advance(&mem, &slot(), "g1", "g2", one()).await.unwrap();
                t.elapsed()
            };
            eprintln!("advance by 50 changed files (10,000-node slot), {name}: {t:?}");
        }
        sql.close().await;
    });
}

/// First build of a 2,000-node slot on sqlite (the fold itself is the v1
/// measurement: 437 ms for 10,000 commits).
#[test]
#[ignore]
fn measure_first_build_2000_nodes() {
    let g = big(200, 10);
    let tmp = tempfile::tempdir().unwrap();
    let sql = SqliteStore::open(&tmp.path().join("index"), &ConnectOptions::default()).unwrap();
    rt().block_on(async {
        let t = Instant::now();
        reset(&sql, &slot(), "g1", &folded(&g)).await.unwrap();
        eprintln!("first build (reset) of 2,000 nodes, sqlite: {:?}", t.elapsed());
        sql.close().await;
    });
}

/// `impact` with 1,000 visited nodes: a tree of fan-out 10, depth 3.
#[test]
#[ignore]
fn measure_impact_1000_on_sqlite() {
    let mut g = Graph::default();
    let root = func(0, 0, 0);
    g.nodes.insert(root.id, root.clone());
    let mut level = vec![root.clone()];
    let mut k = 1;
    for _ in 0..3 {
        let mut next = Vec::new();
        for parent in &level {
            for _ in 0..10 {
                let n = func(k, 0, 0);
                k += 1;
                g.edges.insert(Edge {
                    kind: EdgeKind::Calls,
                    from: n.id,
                    to: Target::Node(parent.id),
                });
                g.nodes.insert(n.id, n.clone());
                next.push(n);
            }
        }
        level = next;
    }
    let tmp = tempfile::tempdir().unwrap();
    let sql = SqliteStore::open(&tmp.path().join("index"), &ConnectOptions::default()).unwrap();
    rt().block_on(async {
        reset(&sql, &slot(), "g1", &folded(&g)).await.unwrap();
        let mut runs = Vec::new();
        for _ in 0..5 {
            let mut r = sql.read(&slot()).await.unwrap();
            let t = Instant::now();
            let i = query::impact(&mut r, &root.id, &query::IMPACT_KINDS, false, false, Some(3))
                .await
                .unwrap();
            runs.push(t.elapsed());
            assert_eq!(i.hits.len(), 1_000);
        }
        eprintln!("impact, 1,000 visited nodes, sqlite: median {:?}", median(runs));
        sql.close().await;
    });
}

/// A warm `graph_status` call (view resolution, slot check, working probe,
/// counts) on a real repository; and the no-op `post-commit` hook time
/// (task 6.8: the hook path builds no runtime).
#[test]
#[ignore]
fn measure_warm_call_and_hook_start() {
    let e = Env::new();
    let src = e.bare_source();
    for i in 0..50 {
        write(&src, &format!("m{i}.py"), &format!("def f{i}():\n    return {i}\n"));
    }
    e.commit(&src, "one");
    e.init(&src);
    let (calls, _) = time(|| {
        rt().block_on(async {
            let s = giraph::serve::open(&src, Some("memory:")).await.unwrap();
            s.call("graph_status", &Map::new()).await.unwrap();
            let mut v = Vec::new();
            for _ in 0..21 {
                let t = Instant::now();
                s.call("graph_status", &Map::new()).await.unwrap();
                v.push(t.elapsed());
            }
            v
        })
    });
    eprintln!("warm graph_status call (memory:): median {:?}", median(calls));
    let mut hooks = Vec::new();
    for _ in 0..11 {
        let t = Instant::now();
        let out = e.giraph(&src, &["hook", "post-commit"], &[]);
        hooks.push(t.elapsed());
        assert!(out.status.success());
    }
    eprintln!("no-op post-commit hook run: median {:?}", median(hooks));
}
