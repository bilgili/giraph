//! The server pipeline on real repositories (add-mcp-query-server D2–D4, D8,
//! D13; tasks 6.2, 6.4, 6.5): view resolution, the slot advance, the working
//! overlay, and the read-only rule. The MCP protocol layer is tested apart.
#![cfg(unix)]

mod common;

use std::collections::BTreeSet;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use common::{Daemon, Env, WAIT, alive, wait_until, write};
use giraph::serve::{self, Session, Writes};
use serde_json::{Map, Value, json};

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn obj(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

fn source(e: &Env) -> (PathBuf, PathBuf) {
    let src = e.bare_source();
    write(
        &src,
        "a.py",
        "def f():\n    return 1\n\nclass C:\n    def m(self):\n        f()\n",
    );
    e.commit(&src, "one");
    let graph = e.init(&src);
    (src, graph)
}

async fn call(s: &Session, tool: &str, args: Value) -> Value {
    s.call(tool, &obj(args))
        .await
        .unwrap_or_else(|e| panic!("{tool}: {}", e.0))
}

async fn id_of(s: &Session, name: &str) -> Option<String> {
    let v = call(
        s,
        "search_nodes",
        json!({"query": name, "field": "name", "mode": "exact", "kinds": ["Function", "Method"]}),
    )
    .await;
    v["items"]
        .as_array()
        .unwrap()
        .first()
        .map(|n| n["id"].as_str().unwrap().to_owned())
}

fn stores(e: &Env) -> Vec<String> {
    vec!["memory:".into(), format!("sqlite:{}", e.root().join("index").display())]
}

/// D3 exact view, D13 tools, on both stores; a second call reuses the slot.
#[test]
fn exact_view_and_tools_on_both_stores() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    for url in stores(&e) {
        rt().block_on(async {
            let s = serve::open(&src, Some(&url)).await.unwrap();
            let st = call(&s, "graph_status", json!({})).await;
            let view = &st["view"];
            assert_eq!(view["source_head"], json!(head), "{url}");
            assert_eq!(view["graph_rev"], json!(e.tag(&graph, &head).unwrap()));
            assert_eq!(
                (view["exact"].clone(), view["working"].clone()),
                (json!(true), json!("absent"))
            );
            assert_eq!(view["engine_match"], json!(true));
            assert!(st["counts"]["nodes"].as_u64().unwrap() >= 4, "{st}");
            let f = id_of(&s, "f").await.expect("f");
            let callers = call(&s, "callers", json!({"id": f})).await;
            let items = callers["items"].as_array().unwrap();
            assert_eq!(items.len(), 1, "{callers}");
            assert_eq!(items[0]["strength"], json!("proven"));
            assert_eq!(items[0]["node"]["name"], json!("m"));
            let again = call(&s, "graph_status", json!({})).await;
            assert_eq!(again["counts"], st["counts"]);
            let err = s
                .call("callers", &obj(json!({"id": "ee".repeat(16)})))
                .await
                .unwrap_err();
            assert!(err.0.contains("unknown node"), "{}", err.0);
            s.close().await;
        });
    }
}

/// Spec scenarios "Untagged HEAD" and "Reset without a hook".
#[test]
fn untagged_head_then_reset_without_hook() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let one = e.git(&src, &["rev-parse", "HEAD"]);
    write(&src, "b.py", "def g():\n    pass\n");
    let two = e.commit_nohook(&src, "two");
    assert!(e.tag(&graph, &two).is_none());
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let v = call(&s, "graph_status", json!({})).await["view"].clone();
        assert_eq!(
            (v["source_head"].clone(), v["exact"].clone()),
            (json!(two), json!(false))
        );
        assert_eq!(v["graph_rev"], json!(e.tag(&graph, &one).unwrap()));
        // compact-answers D4: a tool other than graph_status names both commits.
        let v = call(&s, "search_nodes", json!({"query": "f"})).await["view"].clone();
        assert_eq!(
            keys(&v),
            BTreeSet::from(["engine_match", "exact", "graph_source", "source_head", "working"])
        );
        assert_eq!(
            (v["source_head"].clone(), v["graph_source"].clone(), v["exact"].clone()),
            (json!(two), json!(one), json!(false))
        );
        e.git(&src, &["update-ref", "HEAD", &one]);
        let v = call(&s, "graph_status", json!({})).await["view"].clone();
        assert_eq!(
            (v["source_head"].clone(), v["exact"].clone()),
            (json!(one), json!(true))
        );
    });
}

/// Spec scenario "No graph": no tagged commit on the first-parent chain.
#[test]
fn no_graph_names_init_and_backfill() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    let hooks = format!("core.hooksPath={}", e.root().join("nohooks").display());
    e.git(&src, &["-c", &hooks, "checkout", "-q", "--orphan", "other"]);
    e.commit_nohook(&src, "orphan");
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let err = s.call("graph_status", &Map::new()).await.unwrap_err();
        assert!(
            err.0.contains("giraph init") && err.0.contains("giraph backfill"),
            "{}",
            err.0
        );
    });
}

fn graph_state(e: &Env, graph: &Path, src: &Path) -> String {
    [
        e.git(graph, &["for-each-ref"]),
        e.git(graph, &["rev-parse", "HEAD"]),
        e.git(graph, &["status", "--porcelain", "--untracked-files=all"]),
        e.git(src, &["for-each-ref", "refs/notes"]),
        e.git(graph, &["count-objects", "-v"]),
    ]
    .join("\n")
}

/// D2, spec scenario "No graph writes": every tool leaves the graph
/// repository and the source notes as they were.
#[test]
fn tools_change_nothing_in_the_graph_repository() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let before = graph_state(&e, &graph, &src);
    rt().block_on(async {
        let s = serve::open_writes(&src, Some(&stores(&e)[1]), Writes::Local)
            .await
            .unwrap();
        let f = id_of(&s, "f").await.unwrap();
        for (tool, args) in [
            ("graph_status", json!({})),
            (
                "record_finding",
                json!({"question": "q", "node_ids": [f], "outcome": "useful"}),
            ),
            ("findings", json!({})),
            ("search_nodes", json!({"query": "a"})),
            ("get_node", json!({"id": f})),
            ("callers", json!({"id": f, "include_unproven": true})),
            ("callees", json!({"id": f})),
            ("impact", json!({"id": f})),
            ("file_graph", json!({"path": "a.py"})),
            ("hubs", json!({})),
            ("cycles", json!({"level": "symbol"})),
            ("communities", json!({})),
            ("bridges", json!({})),
            ("commit_changes", json!({"rev": "HEAD"})),
            ("history", json!({"name": "f"})),
            ("doc_search", json!({"query": "x"})),
            ("doc_links", json!({"node": f})),
        ] {
            call(&s, tool, args).await;
        }
        s.close().await;
    });
    assert_eq!(graph_state(&e, &graph, &src), before);
}

fn keys(v: &Value) -> BTreeSet<&str> {
    v.as_object().unwrap().keys().map(String::as_str).collect()
}

/// Spec scenarios "File graph names shape", "File graph default unchanged",
/// and "Bad arguments" (`file-graph-views` D2, D3, D7).
#[test]
fn file_graph_shapes() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let plain = call(&s, "file_graph", json!({"path": "a.py"})).await;
        let full = call(
            &s,
            "file_graph",
            json!({"path": "a.py", "shape": "full", "edge_kinds": []}),
        )
        .await;
        assert_eq!(plain, full);
        let nodes = full["nodes"]["items"].as_array().unwrap();
        assert!(nodes.len() >= 3, "{full}");
        for n in nodes {
            assert_eq!(
                keys(n),
                BTreeSet::from(["exported", "file", "id", "kind", "label", "name", "qn", "sig", "span"])
            );
        }
        assert!(!full["out_edges"]["items"].as_array().unwrap().is_empty(), "{full}");

        let names = call(&s, "file_graph", json!({"path": "a.py", "shape": "names"})).await;
        let short = names["nodes"]["items"].as_array().unwrap();
        assert_eq!(short.len(), nodes.len());
        for (n, f) in short.iter().zip(nodes) {
            assert_eq!(keys(n), BTreeSet::from(["id", "kind", "name", "qn", "span"]));
            assert_eq!(n["id"], f["id"]);
            assert_eq!(n["qn"], f["qn"]);
        }
        for list in ["out_edges", "in_edges"] {
            assert_eq!(keys(&names[list]), BTreeSet::from(["count", "truncated"]), "{list}");
            assert_eq!(
                names[list]["count"],
                json!(full[list]["items"].as_array().unwrap().len())
            );
            assert_eq!(names[list]["truncated"], full[list]["truncated"]);
        }
        // query-answer-economy D5: the count of the dependency rows.
        assert_eq!(
            names["deps"],
            json!({"count": full["deps"]["items"].as_array().unwrap().len()})
        );
        assert_eq!(
            names["view"], full["view"],
            "the view block does not depend on the shape"
        );

        let calls = call(&s, "file_graph", json!({"path": "a.py", "edge_kinds": ["CALLS"]})).await;
        let out = calls["out_edges"]["items"].as_array().unwrap();
        assert!(out.iter().all(|e| e["kind"] == json!("CALLS")), "{calls}");
        assert!(
            out.len() < full["out_edges"]["items"].as_array().unwrap().len(),
            "{full}"
        );
        let counted = call(
            &s,
            "file_graph",
            json!({"path": "a.py", "shape": "names", "edge_kinds": ["CALLS"]}),
        )
        .await;
        assert_eq!(counted["out_edges"]["count"], json!(out.len()));

        for (bad, want) in [
            (
                json!({"path": "a.py", "shape": "other"}),
                "shape must be full, names, edges, or outline: other",
            ),
            (json!({"path": "a.py", "shape": 3}), "shape must be a string"),
            (json!({"path": "a.py", "edge_kinds": ["NOPE"]}), "bad edge_kinds item"),
        ] {
            let err = s.call("file_graph", &obj(bad.clone())).await.unwrap_err();
            assert!(err.0.contains(want), "{bad}: {}", err.0);
        }
    });
}

/// `path` over the server (add-shortest-path-tool D10): the hop, the
/// `view` block, a path that is not there, and the error of an unknown id.
#[test]
fn path_tool() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let (m, f) = (id_of(&s, "m").await.unwrap(), id_of(&s, "f").await.unwrap());
        let v = call(&s, "path", json!({"from": m, "to": f})).await;
        assert_eq!(
            (v["found"].clone(), v["length"].clone()),
            (json!(true), json!(1)),
            "{v}"
        );
        assert_eq!(v["weakest"], json!("proven"));
        assert_eq!(v["hops"][0]["strength"], json!("proven"));
        assert_eq!(v["nodes"][0]["name"], json!("m"));
        assert_eq!(v["nodes"][1]["name"], json!("f"));
        assert_eq!(v["view"]["exact"], json!(true));
        let none = call(&s, "path", json!({"from": f, "to": m})).await;
        assert_eq!((none["found"].clone(), none["hops"].clone()), (json!(false), json!([])));
        let back = call(&s, "path", json!({"from": f, "to": m, "directed": false})).await;
        assert_eq!(back["hops"][0]["reverse"], json!(true), "{back}");
        // The D8 errors, `kinds: []` for every kind, and the clamp of `max_hops`.
        let err = s
            .call("path", &obj(json!({"from": m, "to": f, "kinds": ["Nope"]})))
            .await
            .unwrap_err();
        assert!(err.0.contains("bad kinds item"), "{}", err.0);
        let every = call(&s, "path", json!({"from": m, "to": f, "kinds": []})).await;
        assert_eq!(every["found"], json!(true), "{every}");
        let wide = call(&s, "path", json!({"from": m, "to": f, "max_hops": 99})).await;
        assert_eq!(wide["found"], json!(true), "{wide}");
        let err = s
            .call("path", &obj(json!({"from": m, "to": "ee".repeat(16)})))
            .await
            .unwrap_err();
        assert!(err.0.contains("unknown node"), "{}", err.0);
        let err = s.call("path", &obj(json!({"from": "zz", "to": f}))).await.unwrap_err();
        assert!(err.0.contains("from must be 32 lowercase hex"), "{}", err.0);
        s.close().await;
    });
}

/// The same `path` call gives the same answer on both stores (D7).
#[test]
fn path_is_equal_on_both_stores() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    let mut out: Vec<Vec<Value>> = Vec::new();
    for url in stores(&e) {
        out.push(rt().block_on(async {
            let s = serve::open(&src, Some(&url)).await.unwrap();
            let (m, f) = (id_of(&s, "m").await.unwrap(), id_of(&s, "f").await.unwrap());
            let mut v = Vec::new();
            for args in [
                json!({"from": m, "to": f}),
                json!({"from": f, "to": m, "directed": false, "include_unproven": true}),
                json!({"from": f, "to": m}),
            ] {
                let mut r = call(&s, "path", args).await;
                r.as_object_mut().unwrap().remove("view");
                v.push(r);
            }
            s.close().await;
            v
        }));
    }
    assert_eq!(out[0], out[1]);
}

/// Spec scenarios "Impact names shape", "Impact default unchanged", and
/// "Bad impact shape" (`impact-shapes` D2, D3, D6, D7).
#[test]
fn impact_shapes() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let f = id_of(&s, "f").await.unwrap();
        let plain = call(&s, "impact", json!({"id": f, "include_unproven": true})).await;
        let full = call(
            &s,
            "impact",
            json!({"id": f, "include_unproven": true, "shape": "full"}),
        )
        .await;
        assert_eq!(plain, full);
        let hits = full["items"].as_array().unwrap();
        assert!(!hits.is_empty(), "{full}");

        let names = call(
            &s,
            "impact",
            json!({"id": f, "include_unproven": true, "shape": "names"}),
        )
        .await;
        let short = names["items"].as_array().unwrap();
        assert_eq!(short.len(), hits.len());
        for (n, h) in short.iter().zip(hits) {
            assert_eq!(keys(n), BTreeSet::from(["depth", "file", "id", "kind", "name"]));
            assert_eq!(n["id"], h["node"]["id"]);
            assert_eq!(n["depth"], h["depth"]);
        }
        assert_eq!(names["truncated"], full["truncated"]);

        let files = call(
            &s,
            "impact",
            json!({"id": f, "include_unproven": true, "shape": "files"}),
        )
        .await;
        let groups = files["items"].as_array().unwrap();
        for g in groups {
            assert_eq!(keys(g), BTreeSet::from(["count", "depth", "file"]));
        }
        let total: u64 = groups.iter().map(|g| g["count"].as_u64().unwrap()).sum();
        assert_eq!(total as usize, short.len());
        // No Folder is reached here; a Folder is `<dir>/` in `files` only.
        let a: BTreeSet<&str> = groups.iter().map(|g| g["file"].as_str().unwrap()).collect();
        let b: BTreeSet<&str> = short.iter().map(|n| n["file"].as_str().unwrap()).collect();
        assert_eq!(a, b);
        assert_eq!(files["truncated"], full["truncated"]);
        // The brief shape (query-answer-economy D4): one hit per item of
        // `names`, and the same `truncated`.
        let brief = call(
            &s,
            "impact",
            json!({"id": f, "include_unproven": true, "shape": "brief"}),
        )
        .await;
        let n: usize = brief["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["hits"].as_array().unwrap().len())
            .sum();
        assert_eq!(n, short.len(), "{brief}");
        assert_eq!(brief["truncated"], full["truncated"]);

        for (bad, want) in [
            (
                json!({"id": f, "shape": "other"}),
                "shape must be full, names, files, or brief: other",
            ),
            (json!({"id": f, "shape": 3}), "shape must be a string"),
        ] {
            let err = s.call("impact", &obj(bad.clone())).await.unwrap_err();
            assert!(err.0.contains(want), "{bad}: {}", err.0);
        }
    });
}

/// Spec scenarios "Live edit" and "Killed watcher" (D4).
#[test]
fn live_edit_then_killed_watcher() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let d = Daemon::start(&e, &src, &[]);
    write(
        &src,
        "a.py",
        "def f():\n    return 1\n\ndef added():\n    f()\n\nclass C:\n    def m(self):\n        f()\n",
    );
    assert!(
        wait_until(WAIT, || graph.join("deltas/WORKING.jsonl").exists()),
        "no WORKING.jsonl:\n{}",
        d.log()
    );
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let st = call(&s, "graph_status", json!({})).await;
        assert_eq!(st["view"]["working"], json!("applied"), "{st}");
        assert!(id_of(&s, "added").await.is_some(), "the working change is visible");
        let f = id_of(&s, "f").await.unwrap();
        let callers = call(&s, "callers", json!({"id": f})).await;
        assert_eq!(callers["items"].as_array().unwrap().len(), 2, "{callers}");

        let _ = std::process::Command::new("kill")
            .args(["-9", &d.pid.to_string()])
            .status();
        assert!(wait_until(WAIT, || !alive(d.pid)));
        assert!(graph.join("deltas/WORKING.jsonl").exists(), "kill -9 leaves the file");
        let st = call(&s, "graph_status", json!({})).await;
        assert_eq!(st["view"]["working"], json!("no_watcher"), "{st}");
        assert!(id_of(&s, "added").await.is_none());
    });
}

/// A stand-in watcher: a listener on `watch.sock` in the state directory, so
/// the liveness probe sees a live watcher, with no watcher process.
struct FakeWatcher {
    _link: tempfile::TempDir,
}

impl FakeWatcher {
    fn start(src: &Path) -> FakeWatcher {
        let state = common::state_dir(src);
        // Bind through a short link: the state path can pass the socket limit.
        let link = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(&state, link.path().join("s")).unwrap();
        let listener = std::os::unix::net::UnixListener::bind(link.path().join("s/watch.sock")).unwrap();
        std::thread::spawn(move || {
            for s in listener.incoming() {
                drop(s);
            }
        });
        FakeWatcher { _link: link }
    }
}

fn working_delta(base: &str, parent: &str, records: giraph::graph::model::Records) -> Vec<u8> {
    use giraph::graph::model::{Delta, DeltaKind, Header};
    giraph::graph::codec::encode(&Delta {
        header: Header {
            kind: DeltaKind::Working,
            source_sha: None,
            base_source_sha: Some(base.to_owned()),
            parent_graph_rev: Some(parent.to_owned()),
            engine: giraph::graph::build::engine(),
            fingerprint: giraph::graph::build::fingerprint(),
        },
        records,
    })
}

fn adds(name: &str) -> giraph::graph::model::Records {
    use gg_extract::{Kind, NodeKey};
    use giraph::graph::model::{Node, Records};
    let n = Node::new(
        NodeKey::new(Kind::Function, "w.py", &format!("w.{name}"), "()"),
        name.into(),
        "Function".into(),
        [1, 2],
        [7; 16],
        true,
    );
    let mut r = Records::default();
    r.add_nodes.insert(n.id, n);
    r
}

/// D4 and R3/R4 with exact control of `WORKING.jsonl`: a stale base, a
/// valid delta, an in-place rewrite with the same size and inode, and a
/// delta that the validator rejects (task 6.5).
#[test]
fn working_overlay_rules() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    let g = e.tag(&graph, &head).unwrap();
    let _w = FakeWatcher::start(&src);
    let path = graph.join("deltas/WORKING.jsonl");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let working = |v: Value| v["view"]["working"].as_str().unwrap().to_owned();

        std::fs::write(&path, working_delta(&"0".repeat(40), &g, adds("zz1"))).unwrap();
        assert_eq!(working(call(&s, "graph_status", json!({})).await), "stale_base");
        std::fs::write(&path, working_delta(&head, &"0".repeat(40), adds("zz1"))).unwrap();
        assert_eq!(
            working(call(&s, "graph_status", json!({})).await),
            "stale_base",
            "parent check (R4)"
        );

        std::fs::write(&path, working_delta(&head, &g, adds("zz1"))).unwrap();
        assert_eq!(working(call(&s, "graph_status", json!({})).await), "applied");
        assert!(id_of(&s, "zz1").await.is_some());

        // Same size, same inode, in place (R3): the content hash notices.
        let ino = |p: &Path| std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(p).unwrap());
        let before = ino(&path);
        let bytes = working_delta(&head, &g, adds("zz2"));
        assert_eq!(bytes.len() as u64, std::fs::metadata(&path).unwrap().len());
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .write_all_at(&bytes, 0)
            .unwrap();
        assert_eq!(ino(&path), before);
        assert!(id_of(&s, "zz2").await.is_some(), "the rewrite is seen");
        assert!(id_of(&s, "zz1").await.is_none());

        let mut bad = giraph::graph::model::Records::default();
        bad.remove_nodes.insert(giraph::graph::model::NodeId([0xee; 16]));
        std::fs::write(&path, working_delta(&head, &g, bad)).unwrap();
        let st = call(&s, "graph_status", json!({})).await;
        assert_eq!(working(st), "invalid");
        std::fs::write(&path, b"not a delta\n").unwrap();
        assert_eq!(working(call(&s, "graph_status", json!({})).await), "invalid");
    });
}

/// Spec scenario "Probe does not block a watcher start" (task 6.5).
#[test]
fn probing_does_not_block_a_watcher_start() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    let state = common::state_dir(&src);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let probes = {
        let (stop, state) = (stop.clone(), state.clone());
        std::thread::spawn(move || {
            let mut n = 0u32;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = giraph::watch::probe::probe(&state);
                n += 1;
            }
            n
        })
    };
    let d = Daemon::start(&e, &src, &[]);
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(probes.join().unwrap() > 0);
    // The probe loop can outrun the one accept thread of the daemon, and the stopped loop leaves
    // closed connections in the listen queue. On macOS a full queue makes `connect` fail with
    // ECONNREFUSED, which `probe` reports as `NotLive`. The queue drains in microseconds, so wait
    // for it: the property is that the watcher is live once the probes stop, not at that instant.
    use giraph::watch::probe::{Probe, probe};
    assert!(
        wait_until(WAIT, || probe(&state) == Probe::Live),
        "the watcher is not live after the probes stopped: {:?}",
        probe(&state)
    );
    drop(d);
}

/// Two worktrees, two slots; two servers on one slot; concurrent calls in
/// one server (task 6.6). Uses the default `sqlite:` store.
#[test]
fn worktrees_slots_and_concurrent_calls() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let wt = e.root().join("wt");
    e.git(&src, &["worktree", "add", "-q", wt.to_str().unwrap(), "-b", "topic"]);
    write(&wt, "b.py", "def g():\n    pass\n");
    let wt_head = e.commit(&wt, "on topic");
    let main_head = e.git(&src, &["rev-parse", "HEAD"]);
    rt().block_on(async {
        let a = serve::open(&src, None).await.unwrap();
        let b = serve::open(&wt, None).await.unwrap();
        let (va, vb) = (
            call(&a, "graph_status", json!({})).await,
            call(&b, "graph_status", json!({})).await,
        );
        assert_eq!(va["view"]["store"], json!("sqlite"));
        assert_eq!(
            (va["view"]["source_head"].clone(), va["view"]["slot"].clone()),
            (json!(main_head), json!("main"))
        );
        assert_eq!(vb["view"]["source_head"], json!(wt_head));
        assert_ne!(vb["view"]["slot"], json!("main"));
        assert!(id_of(&b, "g").await.is_some() && id_of(&a, "g").await.is_none());

        let a2 = serve::open(&src, None).await.unwrap();
        let (none, search) = (Map::new(), obj(json!({"query": "f"})));
        let callers = obj(json!({"id": id_of(&a, "f").await.unwrap()}));
        let (x, y, z, w) = tokio::join!(
            a.call("graph_status", &none),
            a2.call("graph_status", &none),
            a.call("search_nodes", &search),
            a2.call("callers", &callers)
        );
        let (x, y) = (x.unwrap(), y.unwrap());
        assert_eq!(x["counts"], y["counts"]);
        assert!(z.is_ok() && w.is_ok());
        for s in [&a, &a2, &b] {
            s.close().await;
        }
    });
    let index = graph.join(".git/giraph/index");
    let mut files: Vec<String> = std::fs::read_dir(&index)
        .unwrap()
        .flatten()
        .map(|f| f.file_name().to_string_lossy().into_owned())
        .filter(|f| f.ends_with(".sqlite"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 2, "one file per slot: {files:?}");
    assert!(files.contains(&"main.sqlite".to_owned()));
}

/// Codex finding 3, spec scenario "Unusable store file": a symbolic link
/// side file makes the server use `memory:` from the start.
#[test]
fn unusable_sqlite_file_falls_back_to_memory_at_open() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let index = graph.join(".git/giraph/index");
    std::fs::create_dir_all(&index).unwrap();
    for d in [graph.join(".git/giraph"), index.clone()] {
        std::fs::set_permissions(&d, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    }
    let target = e.root().join("elsewhere");
    std::fs::write(&target, b"x").unwrap();
    std::os::unix::fs::symlink(&target, index.join("main.sqlite-wal")).unwrap();
    rt().block_on(async {
        let s = serve::open(&src, None).await.unwrap();
        let st = call(&s, "graph_status", json!({})).await;
        assert_eq!(st["view"]["store"], json!("memory"), "{st}");
        assert!(
            st["store_fallback"].as_str().unwrap().contains("not a regular file"),
            "{st}"
        );
    });
    assert_eq!(std::fs::read(&target).unwrap(), b"x");
}

fn names_of(entry: &Value, list: &str) -> Vec<String> {
    entry[list]
        .as_array()
        .map(|a| a.iter().map(|n| n["name"].as_str().unwrap().to_owned()).collect())
        .unwrap_or_default()
}

fn entry<'v>(v: &'v Value, file: &str) -> &'v Value {
    v["files"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["file"] == json!(file))
        .unwrap_or_else(|| panic!("no entry {file}: {v}"))
}

/// Spec scenarios "Body change and span move", "Removal names the node",
/// "Merge commit", "Commit with no graph change", and "No graph commit"
/// (add-commit-changes-tool D2 to D5, D8).
#[test]
fn commit_changes_body_move_removal_merge_alias() {
    let e = Env::new();
    let src = e.bare_source();
    write(
        &src,
        "a.py",
        "def f():\n    return 1\n\ndef g():\n    return 2\n\ndef h():\n    return 3\n",
    );
    e.commit(&src, "one");
    let graph = e.init(&src);
    write(
        &src,
        "a.py",
        "def f():\n    return 10\n    # x\n    # y\n\ndef g():\n    return 2\n",
    );
    write(&src, "e.py", "def p():\n    pass\n");
    let two = e.commit(&src, "two");
    e.git(&src, &["checkout", "-q", "-b", "side"]);
    write(&src, "b.py", "def k():\n    pass\n");
    e.commit(&src, "side");
    e.git(&src, &["checkout", "-q", "main"]);
    write(&src, "c.py", "def m():\n    pass\n");
    let main = e.commit(&src, "main");
    e.git(&src, &["merge", "-q", "--no-ff", "-m", "merge", "side"]);
    let merge = e.git(&src, &["rev-parse", "HEAD"]);
    e.git(&src, &["commit", "-q", "--allow-empty", "-m", "empty"]);
    let empty = e.git(&src, &["rev-parse", "HEAD"]);
    write(&src, "d.py", "def n():\n    pass\n");
    let untagged = e.commit_nohook(&src, "untagged");
    for sha in [&two, &main, &merge, &empty] {
        assert!(e.tag(&graph, sha).is_some(), "the hook did not tag {sha}");
    }
    assert_eq!(e.tag(&graph, &empty), e.tag(&graph, &merge), "an empty-delta alias");
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();

        let v = call(&s, "commit_changes", json!({"rev": &two[..7]})).await;
        assert_eq!(v["commit"], json!(two), "a short sha resolves");
        assert!(v.get("view").is_none(), "{v}");
        let a = entry(&v, "a.py");
        assert_eq!(names_of(a, "changed"), ["f"], "{v}");
        assert_eq!(names_of(a, "removed"), ["h"], "{v}");
        assert_eq!(a["removed"][0], json!({"name": "h", "kind": "Function"}));
        assert!(a.get("added").is_none() && a.get("status").is_none(), "{v}");
        assert_eq!(a["moved"], json!(1), "g only moved: {v}");
        assert_eq!(v["files"]["truncated"], json!(false));
        let v = call(&s, "commit_changes", json!({"rev": two, "limit": 1})).await;
        let items = v["files"]["items"].as_array().unwrap();
        assert_eq!((items.len(), v["files"]["truncated"].clone()), (1, json!(true)), "{v}");
        assert_eq!(items[0]["file"], json!("a.py"), "sorted by path");

        let v = call(&s, "commit_changes", json!({"rev": merge})).await;
        let parents = v["parents"].as_array().unwrap();
        assert_eq!(parents.len(), 2, "{v}");
        assert_eq!(v["base"], json!(main));
        assert_eq!(v["base"], parents[0]);
        let b = entry(&v, "b.py");
        assert_eq!(b["status"], json!("added"));
        assert_eq!(names_of(b, "added"), ["k"], "first-parent change of the merge: {v}");

        let v = call(&s, "commit_changes", json!({"rev": empty})).await;
        assert_eq!(v["base"], json!(merge));
        assert_eq!(v["files"]["items"], json!([]), "{v}");

        let v = call(&s, "commit_changes", json!({"rev": merge, "path": "c"})).await;
        assert_eq!(v["files"]["items"], json!([]), "path filter: {v}");
        let v = call(&s, "commit_changes", json!({"rev": merge, "path": "b"})).await;
        assert_eq!(v["files"]["items"].as_array().unwrap().len(), 1, "path filter: {v}");

        for (rev, want) in [("nope", "unknown revision"), (untagged.as_str(), "backfill")] {
            let err = s.call("commit_changes", &obj(json!({"rev": rev}))).await.unwrap_err();
            assert!(err.0.contains(want), "{rev}: {}", err.0);
        }
        let err = s.call("commit_changes", &obj(json!({}))).await.unwrap_err();
        assert!(err.0.contains("missing argument rev"), "{}", err.0);
    });
}

/// Spec scenario "Snapshot root after a backfill" (D2, design review
/// finding 1): `init` writes a root delta at HEAD; a later backfill tags
/// the parent. The change of HEAD is against that parent, not the empty graph.
#[test]
fn commit_changes_snapshot_root_after_backfill() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    let one = e.commit(&src, "one");
    write(&src, "b.py", "def g():\n    pass\n");
    let two = e.commit(&src, "two");
    let graph = e.init(&src);
    assert!(e.tag(&graph, &one).is_none());
    // Git parents, but no tagged ancestor yet: an error, not the whole repo.
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let err = s.call("commit_changes", &obj(json!({"rev": two}))).await.unwrap_err();
        assert!(
            err.0.contains("first-parent chain") && err.0.contains("backfill"),
            "{}",
            err.0
        );
    });
    let out = e.giraph(&src, &["backfill", "--all"], &[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(e.tag(&graph, &one).is_some());
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let v = call(&s, "commit_changes", json!({"rev": two})).await;
        assert_eq!(v["base"], json!(one));
        let files: Vec<&str> = v["files"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["file"].as_str().unwrap())
            .collect();
        assert_eq!(files, ["b.py"], "{v}");
        assert_eq!(names_of(entry(&v, "b.py"), "added"), ["g"]);
        // The root commit: everything it holds is new.
        let v = call(&s, "commit_changes", json!({"rev": one})).await;
        assert_eq!((v["base"].clone(), v["parents"].clone()), (Value::Null, json!([])));
        assert_eq!(names_of(entry(&v, "a.py"), "added"), ["f"]);
    });
}

/// Spec scenarios "Compact view", "Compact view on an alias tag", "Search
/// names shape", "Callers names shape", "Hit shapes default unchanged", and
/// "Bad hit shape" (`compact-answers` D2–D5, D7).
#[test]
fn compact_answers() {
    let e = Env::new();
    let (src, graph) = source(&e);
    // A call of `f` with no import: a USAGE edge with a name target.
    write(&src, "c.py", "def k():\n    f()\n");
    let one = e.commit(&src, "c");
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let full = call(&s, "search_nodes", json!({"query": "f"})).await;
        assert_eq!(
            keys(&full["view"]),
            BTreeSet::from(["engine_match", "exact", "source_head", "working"])
        );
        assert_eq!(full["view"]["source_head"], json!(one));
        let status = call(&s, "graph_status", json!({})).await;
        assert_eq!(keys(&status["view"]).len(), 8, "{status}");

        assert_eq!(
            call(&s, "search_nodes", json!({"query": "f", "shape": "full"})).await,
            full
        );
        assert!(full["items"][0].get("sig").is_some(), "the default is full: {full}");
        let names = call(&s, "search_nodes", json!({"query": "f", "shape": "names"})).await;
        let (a, b) = (full["items"].as_array().unwrap(), names["items"].as_array().unwrap());
        assert!(!a.is_empty());
        assert_eq!(a.len(), b.len());
        for (f, n) in a.iter().zip(b) {
            assert_eq!(keys(n), BTreeSet::from(["file", "id", "kind", "name", "qn", "span"]));
            assert_eq!((&n["id"], &n["file"]), (&f["id"], &f["file"]));
        }

        let f = id_of(&s, "f").await.unwrap();
        let m = id_of(&s, "m").await.unwrap();
        for (tool, id) in [("callers", &f), ("callees", &m)] {
            let args = json!({"id": id, "include_unproven": true});
            let full = call(&s, tool, args.clone()).await;
            let mut with = args.clone();
            with["shape"] = json!("full");
            assert_eq!(call(&s, tool, with.clone()).await, full, "{tool}");
            with["shape"] = json!("names");
            let names = call(&s, tool, with).await;
            let (a, b) = (full["items"].as_array().unwrap(), names["items"].as_array().unwrap());
            assert!(!a.is_empty(), "{tool}: {full}");
            assert_eq!(a.len(), b.len(), "{tool}");
            for (f, n) in a.iter().zip(b) {
                assert_eq!(n["kind"], f["kind"], "{tool}");
                let mut want = BTreeSet::from(["kind"]);
                if f.get("node").is_some() {
                    want.extend(["id", "name", "file"]);
                    assert_eq!(n["id"], f["node"]["id"]);
                }
                if f.get("to_name").is_some() {
                    want.insert("to_name");
                    assert_eq!(n["to_name"], f["to_name"]);
                }
                assert_eq!(keys(n), want, "{tool}: {n}");
            }
        }
        let callers = call(&s, "callers", json!({"id": f, "shape": "names"})).await;
        assert_eq!(callers["items"][0]["name"], json!("m"), "{callers}");
        // Spec scenarios "Callers names shape" (USAGE half) and "Callee by name".
        let callers = call(
            &s,
            "callers",
            json!({"id": f, "include_unproven": true, "shape": "names"}),
        )
        .await;
        let usage = callers["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["kind"] == json!("USAGE"));
        let usage = usage.unwrap_or_else(|| panic!("no USAGE caller: {callers}"));
        assert_eq!(keys(usage), BTreeSet::from(["file", "id", "kind", "name", "to_name"]));
        assert_eq!((&usage["name"], &usage["file"]), (&json!("k"), &json!("c.py")));
        let k = usage["id"].clone();
        let callees = call(&s, "callees", json!({"id": k, "shape": "names"})).await;
        assert!(
            callees["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| keys(i) == BTreeSet::from(["kind", "to_name"])),
            "{callees}"
        );

        for tool in ["search_nodes", "callers", "callees"] {
            for (bad, want) in [
                (json!("other"), "shape must be full, names, or brief: other"),
                (json!(3), "shape must be a string"),
            ] {
                let mut args = match tool {
                    "search_nodes" => json!({"query": "f"}),
                    _ => json!({"id": f}),
                };
                args["shape"] = bad;
                let err = s.call(tool, &obj(args)).await.unwrap_err();
                assert!(err.0.contains(want), "{tool}: {}", err.0);
            }
        }
    });

    // A commit with no graph content: its tag aliases the parent's graph
    // commit, the view is exact, and the compact block names HEAD only.
    e.git(&src, &["commit", "-q", "--allow-empty", "-m", "empty"]);
    let two = e.git(&src, &["rev-parse", "HEAD"]);
    assert_eq!(e.tag(&graph, &two), e.tag(&graph, &one));
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let v = call(&s, "search_nodes", json!({"query": "f"})).await["view"].clone();
        assert_eq!(
            (v["exact"].clone(), v["source_head"].clone()),
            (json!(true), json!(two))
        );
        assert!(v.get("graph_source").is_none(), "{v}");
        let st = call(&s, "graph_status", json!({})).await["view"].clone();
        assert_eq!(st["graph_source"], json!(one), "{st}");
    });
}

/// Spec scenario "File graph edges shape" (`compact-answers` D1, D7).
#[test]
fn file_graph_edges_shape() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "b.py", "def g():\n    pass\n");
    write(&src, "a.py", "from b import g\nimport os\n\ndef h():\n    g()\n");
    e.commit(&src, "one");
    e.init(&src);
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let args = |shape: &str| json!({"path": "a.py", "shape": shape, "edge_kinds": ["IMPORTS"]});
        let full = call(&s, "file_graph", args("full")).await;
        let edges = call(&s, "file_graph", args("edges")).await;
        assert_eq!(keys(&edges["nodes"]), BTreeSet::from(["count", "truncated"]));
        assert_eq!(
            edges["nodes"]["count"],
            json!(full["nodes"]["items"].as_array().unwrap().len())
        );
        // query-answer-economy D5: the items of `full` in the same order,
        // plus `to_file` / `from_file`; deps as their count.
        for list in ["out_edges", "in_edges"] {
            let strip: Vec<Value> = edges[list]["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| {
                    let mut e = e.clone();
                    let m = e.as_object_mut().unwrap();
                    m.remove("to_file");
                    m.remove("from_file");
                    e
                })
                .collect();
            assert_eq!(json!(strip), full[list]["items"], "{list}");
        }
        let out = edges["out_edges"]["items"].as_array().unwrap();
        let to_b = out.iter().find(|e| e.get("to").is_some()).expect("a proven import");
        assert_eq!(to_b["to_file"], json!("b.py"), "{edges}");
        let os = out.iter().find(|e| e["to_name"] == json!("os")).expect("os");
        assert!(os.get("to_file").is_none(), "{os}");
        assert_eq!(keys(&edges["deps"]), BTreeSet::from(["count"]));
        assert_eq!(
            edges["deps"]["count"],
            json!(full["deps"]["items"].as_array().unwrap().len())
        );
        assert!(
            full["deps"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["path"] == json!("b.py")),
            "{full}"
        );
        let err = s
            .call("file_graph", &obj(json!({"path": "a.py", "shape": "other"})))
            .await
            .unwrap_err();
        assert!(
            err.0.contains("shape must be full, names, edges, or outline: other"),
            "{}",
            err.0
        );
    });
}

/// Spec scenarios "File graph outline shape" and "File graph outline of a
/// folder" (`file-graph-outline` D1, D4).
#[test]
fn file_graph_outline_shape() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "pkg/b.py", "def g():\n    pass\n");
    let big: String = (0..2000).map(|i| format!("def f{i}():\n    pass\n")).collect();
    write(&src, "big.py", &big);
    write(
        &src,
        "a.py",
        "def f():\n    g()\n\nclass C:\n    def m(self):\n        pass\n",
    );
    e.commit(&src, "one");
    e.init(&src);
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let full = call(&s, "file_graph", json!({"path": "a.py"})).await;
        let o = call(&s, "file_graph", json!({"path": "a.py", "shape": "outline"})).await;
        assert_eq!(keys(&o["nodes"]), BTreeSet::from(["outline", "truncated"]));
        assert_eq!(
            o["nodes"]["outline"],
            json!({"Class": {"C": 4}, "Function": {"f": 1}, "Method": {"C.m": 5}}),
            "{o}"
        );
        assert_eq!(o["nodes"]["truncated"], json!(false));
        for list in ["out_edges", "in_edges"] {
            assert_eq!(keys(&o[list]), BTreeSet::from(["count", "truncated"]), "{list}");
            assert_eq!(
                o[list]["count"],
                json!(full[list]["items"].as_array().unwrap().len()),
                "{list}"
            );
        }
        assert_eq!(
            o["deps"],
            json!({"count": full["deps"]["items"].as_array().unwrap().len()})
        );
        let folder = call(&s, "file_graph", json!({"path": "pkg/"})).await;
        assert!(
            folder["nodes"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["kind"] == json!("Folder")),
            "{folder}"
        );
        let folder = call(&s, "file_graph", json!({"path": "pkg/", "shape": "outline"})).await;
        assert_eq!(folder["nodes"]["outline"], json!({}), "{folder}");
        // D3: the file module is found before the 500-node limit, so every
        // name stays short when the limit cuts the list.
        let full_big = call(&s, "file_graph", json!({"path": "big.py"})).await;
        let kinds: Vec<&Value> = full_big["nodes"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| &n["kind"])
            .collect();
        assert!(
            !kinds.contains(&&json!("Module")),
            "the fixture needs the file module past the limit"
        );
        let big = call(&s, "file_graph", json!({"path": "big.py", "shape": "outline"})).await;
        assert_eq!(big["nodes"]["truncated"], json!(true));
        let names = big["nodes"]["outline"]["Function"].as_object().unwrap();
        assert!(names.len() > 490, "{}", names.len());
        assert!(
            names.keys().all(|k| k.starts_with('f') && !k.contains('.')),
            "{names:?}"
        );
    });
}

/// Spec scenarios "Symbol history", "Removed only", "Renamed file", "Side
/// branch and merge", "Untagged commit", "History limit", and "Bad history
/// arguments" (`add-history-tool` D2 to D6, D8).
#[test]
fn history_tool() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n\ndef g():\n    return 2\n");
    let c1 = e.commit(&src, "one");
    e.init(&src);
    write(&src, "a.py", "def f():\n    return 3\n\n\n\ndef g():\n    return 2\n");
    let c2 = e.commit(&src, "f body, g moves");
    e.git(&src, &["mv", "a.py", "b.py"]);
    let c3 = e.commit(&src, "rename");
    write(&src, "b.py", "def g():\n    return 2\n");
    let c4 = e.commit(&src, "drop f");
    let main = e.git(&src, &["rev-parse", "--abbrev-ref", "HEAD"]);
    e.git(&src, &["checkout", "-q", "-b", "side"]);
    write(&src, "c.py", "def h():\n    pass\n");
    let c5 = e.commit(&src, "h");
    e.git(&src, &["checkout", "-q", &main]);
    e.git(&src, &["merge", "-q", "--no-ff", "side", "-m", "merge"]);
    let c6 = e.git(&src, &["rev-parse", "HEAD"]);
    write(&src, "b.py", "def g():\n    return 7\n");
    e.commit_nohook(&src, "no hook");
    write(&src, "b.py", "def g():\n    return 8\n");
    let c8 = e.commit(&src, "g again");
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let rows = |v: &Value| -> Vec<(String, String, String, Option<String>)> {
            v["changes"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| {
                    let str = |k: &str| i[k].as_str().unwrap().to_owned();
                    (
                        str("commit"),
                        str("change"),
                        str("file"),
                        i["from"].as_str().map(str::to_owned),
                    )
                })
                .collect()
        };
        let row = |c: &str, change: &str, file: &str, from: Option<&str>| {
            (
                c.to_owned(),
                change.to_owned(),
                file.to_owned(),
                from.map(str::to_owned),
            )
        };
        let oldest = call(&s, "history", json!({"name": "f", "order": "oldest"})).await;
        assert!(oldest.get("view").is_none(), "{oldest}");
        let want = vec![
            row(&c1, "added", "a.py", None),
            row(&c2, "changed", "a.py", None),
            row(&c3, "moved", "b.py", Some("a.py")),
            row(&c4, "removed", "b.py", None),
        ];
        assert_eq!(rows(&oldest), want, "{oldest}");
        let newest = call(&s, "history", json!({"name": "f"})).await;
        assert_eq!(rows(&newest), want.into_iter().rev().collect::<Vec<_>>());
        // Spec scenario "History page" (query-answer-economy D8).
        let commits = newest["commits"].as_object().unwrap();
        assert_eq!(commits.len(), 4, "{newest}");
        for (c, subject) in [(&c1, "one"), (&c2, "f body, g moves"), (&c3, "rename"), (&c4, "drop f")] {
            assert_eq!(commits[c]["subject"], json!(subject));
            assert_eq!(commits[c]["date"].as_str().unwrap().len(), 10, "YYYY-MM-DD");
        }

        let g = call(&s, "history", json!({"name": "g", "order": "oldest"})).await;
        let g_rows = rows(&g);
        assert!(g_rows.iter().all(|r| r.0 != c2), "g only moved in c2: {g}");
        assert_eq!(g["untagged"], json!(1), "{g}");
        let last = g["changes"]["items"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(
            (last["commit"].clone(), last["base"].clone()),
            (json!(c8), json!(c6)),
            "{g}"
        );

        let removed = call(&s, "history", json!({"name": "f", "change": ["removed"]})).await;
        assert_eq!(rows(&removed), vec![row(&c4, "removed", "b.py", None)]);
        let renamed = call(&s, "history", json!({"path": "b.py", "change": ["renamed"]})).await;
        assert_eq!(rows(&renamed), vec![row(&c3, "renamed", "b.py", Some("a.py"))]);
        // A rename out of `path` names the new path (pre-merge review finding 3).
        let old = call(&s, "history", json!({"path": "a.py", "change": ["renamed"]})).await;
        assert_eq!(rows(&old), vec![row(&c3, "renamed", "b.py", Some("a.py"))]);
        let h = call(&s, "history", json!({"name": "h"})).await;
        assert_eq!(rows(&h), vec![row(&c5, "added", "c.py", None)]);

        same_as_commit_changes(&s, &src).await;
        let one = call(&s, "history", json!({"name": "f", "limit": 1})).await;
        assert_eq!(one["changes"]["items"].as_array().unwrap().len(), 1);
        assert_eq!(one["changes"]["truncated"], json!(true));
        for (bad, want) in [
            (json!({}), "give name or path"),
            (json!({"name": "f", "change": ["nope"]}), "bad change item"),
        ] {
            let err = s.call("history", &obj(bad.clone())).await.unwrap_err();
            assert!(err.0.contains(want), "{bad}: {}", err.0);
        }
    });
}

/// `history` over every file gives, for each commit that `commit_changes`
/// answers, the same files with the same status (add-history-tool D7: the
/// prefilter skips no item). A rename is one item in `history`.
async fn same_as_commit_changes(s: &Session, src: &Path) {
    let all = call(s, "history", json!({"path": "", "limit": 500})).await;
    assert_eq!(all["changes"]["truncated"], json!(false));
    let e = Env::new();
    for sha in e.git(src, &["rev-list", "--no-merges", "HEAD"]).lines() {
        let Ok(c) = s.call("commit_changes", &obj(json!({"rev": sha}))).await else {
            continue;
        };
        let want: BTreeSet<(String, String)> = c["files"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f["file"].as_str().unwrap().to_owned(),
                    f["status"].as_str().unwrap_or("changed").to_owned(),
                )
            })
            .collect();
        let mut got = BTreeSet::new();
        for i in all["changes"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["commit"] == json!(sha))
        {
            let file = i["file"].as_str().unwrap().to_owned();
            match i["change"].as_str().unwrap() {
                "renamed" => {
                    got.insert((file, "added".to_owned()));
                    got.insert((i["from"].as_str().unwrap().to_owned(), "removed".to_owned()));
                }
                change => {
                    got.insert((file, change.to_owned()));
                }
            }
        }
        assert_eq!(got, want, "{sha}: {c}");
    }
}

/// Pre-merge review findings 1 and 2 (`add-history-tool` D7): `init` on a
/// commit that is not the root, and a tag that `backfill` makes after an
/// alias tag. Both deltas are not the step from the base tag.
#[test]
fn history_after_late_init_and_backfill() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "def g():\n    return 2\n\ndef f():\n    return 1\n");
    e.commit(&src, "one");
    write(&src, "a.py", "def g():\n    return 2\n\ndef f():\n    return 2\n");
    e.commit(&src, "two");
    e.init(&src);
    write(&src, "a.py", "def g():\n    return 2\n");
    // `g` keeps its span, so the delta of `three` names no `g` id: the
    // alias tag of `back` below names that delta, and only the trust test
    // of the prefilter makes the walk compare `back`.
    let three = e.commit(&src, "drop f");
    rt().block_on(async {
        // `one` has no tag, and `two` has the root delta of `init`.
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let f = call(&s, "history", json!({"name": "f"})).await;
        let items = f["changes"]["items"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{f}");
        assert_eq!(
            (items[0]["commit"].clone(), items[0]["change"].clone()),
            (json!(three), json!("removed"))
        );
        assert_eq!(f["untagged"], json!(2), "one (no tag) and two (no tagged base): {f}");
    });
    write(&src, "a.py", "def g():\n    return 3\n");
    let u = e.commit_nohook(&src, "g 3, no hook");
    write(&src, "a.py", "def g():\n    return 2\n");
    let back = e.commit(&src, "g back to 2");
    assert!(e.giraph(&src, &["backfill", "--all"], &[]).status.success());
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let g = call(&s, "history", json!({"name": "g", "order": "oldest"})).await;
        let commits: Vec<&str> = g["changes"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["commit"].as_str().unwrap())
            .collect();
        assert_eq!(&commits[commits.len() - 2..], [u.as_str(), back.as_str()], "{g}");
        same_as_commit_changes(&s, &src).await;
    });
}

/// Spec scenarios "Wrong argument name", "History tool", and "Null value"
/// (`query-answer-economy` D1, D9): every tool of the list, the three that
/// `Server::call` runs itself included; the reference errors of D2; and
/// "History page" (D8).
#[test]
fn strict_arguments_and_references() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    let long = "x".repeat(100);
    write(&src, "b.py", "def g():\n    pass\n");
    let sha = e.commit(&src, &long);
    // A first paragraph of two lines: `%s` gives it on one line (m4).
    write(&src, "c.py", "def k():\n    pass\n");
    let two = e.commit(&src, "first line\nsecond line\n\nthe body");
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let tools = s.tools();
        for (name, _, schema) in &tools {
            assert_eq!(schema["additionalProperties"], json!(false), "{name}");
            let err = s.call(name, &obj(json!({"nope": 1}))).await.expect_err(name);
            let mut valid: Vec<&str> = schema["properties"]
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            valid.sort_unstable();
            let valid = if valid.is_empty() {
                "none".to_owned()
            } else {
                valid.join(", ")
            };
            assert_eq!(
                err.0,
                format!("unknown argument nope; valid arguments: {valid}"),
                "{name}"
            );
        }
        for name in ["callers", "callees", "impact"] {
            let (_, _, schema) = tools.iter().find(|(n, _, _)| *n == name).unwrap();
            assert_eq!(schema["required"], json!([]), "{name}: id is not required");
        }
        let err = s
            .call("search_nodes", &obj(json!({"query": "Buffer", "match": "exact"})))
            .await
            .unwrap_err();
        assert!(
            err.0.contains("unknown argument match") && err.0.contains("mode"),
            "{}",
            err.0
        );
        let err = s
            .call("history", &obj(json!({"name": "f", "sort": "oldest"})))
            .await
            .unwrap_err();
        assert!(err.0.contains("unknown argument sort"), "{}", err.0);
        let err = s
            .call("commit_changes", &obj(json!({"rev": "HEAD", "paths": "a"})))
            .await
            .unwrap_err();
        assert!(err.0.contains("unknown argument paths"), "{}", err.0);
        let err = s.call("graph_status", &obj(json!({"x": 1}))).await.unwrap_err();
        assert!(err.0.ends_with("valid arguments: none"), "{}", err.0);
        assert_eq!(
            call(&s, "search_nodes", json!({"query": "f", "file_prefix": null})).await,
            call(&s, "search_nodes", json!({"query": "f"})).await
        );

        let f = id_of(&s, "f").await.unwrap();
        for (args, want) in [
            (json!({"id": f, "qn": "f"}), "give one node reference"),
            (json!({}), "give one node reference"),
            (json!({"id": f, "file": "a.py"}), "give one node reference"),
            (json!({"qn": "f", "kind": "CALLS"}), "kinds"),
            (json!({"file": "a.py"}), "give one node reference"),
        ] {
            for tool in ["callers", "callees", "impact"] {
                let err = s.call(tool, &obj(args.clone())).await.unwrap_err();
                assert!(err.0.contains(want), "{tool} {args}: {}", err.0);
            }
        }
        assert_eq!(
            call(&s, "callers", json!({"qn": "f"})).await,
            call(&s, "callers", json!({"id": f})).await
        );

        // Spec scenario "History page" (D8), and the 72-character cut.
        let h = call(&s, "history", json!({"path": "", "limit": 500})).await;
        let commits = h["commits"].as_object().unwrap();
        let shas: BTreeSet<&str> = h["changes"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["commit"].as_str().unwrap())
            .collect();
        assert_eq!(commits.keys().map(String::as_str).collect::<BTreeSet<_>>(), shas);
        let one = e.git(&src, &["rev-list", "--max-parents=0", "HEAD"]);
        assert_eq!(commits[&one]["subject"], json!("one"), "{h}");
        let date = e.git(&src, &["log", "-1", "--format=%cs", &one]);
        assert_eq!(commits[&one]["date"], json!(date));
        assert_eq!(commits[&sha]["subject"], json!("x".repeat(72)), "{h}");
        assert_eq!(commits[&two]["subject"], json!("first line second line"), "{h}");
    });
}

/// Files `name -> text` in a fresh committed and initialised repository.
fn repo_with(e: &Env, files: &[(&str, &str)]) -> (PathBuf, PathBuf) {
    let src = e.bare_source();
    for (path, text) in files {
        write(&src, path, text);
    }
    e.commit(&src, "one");
    let graph = e.init(&src);
    (src, graph)
}

fn file_names_of(v: &Value, list: &str) -> Vec<Vec<String>> {
    v[list]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            c["members"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m["file"].as_str().unwrap().to_owned())
                .collect()
        })
        .collect()
}

/// add-hub-and-cycle-analysis: `hubs` with `path` and `limit`, `cycles` at
/// file level (no cycle) and at symbol level (one call cycle), argument
/// errors, and the same bytes on `memory:` and `sqlite:`. The uncommitted
/// import cycle is in `cycle_from_an_uncommitted_edit`.
#[test]
fn hubs_and_cycles_tools() {
    let e = Env::new();
    let calls: String = (0..4).map(|i| format!("def c{i}():\n    log()\n\n")).collect();
    let (src, _graph) = repo_with(
        &e,
        &[
            ("src/store/x.py", &format!("def log():\n    return 1\n\n{calls}")),
            (
                "src/other/y.py",
                "def log2():\n    return 1\n\ndef g():\n    log2()\n\ndef ping():\n    pong()\n\ndef pong():\n    ping()\n",
            ),
            ("a.py", "import b\n"),
            ("b.py", "import c\n"),
            ("c.py", "x = 1\n"),
        ],
    );
    let mut seen: Vec<(Value, Value, Value, Value)> = Vec::new();
    for url in stores(&e) {
        rt().block_on(async {
            let s = serve::open(&src, Some(&url)).await.unwrap();
            let all = call(&s, "hubs", json!({})).await;
            let items = all["hubs"]["items"].as_array().unwrap();
            assert_eq!(items[0]["name"], json!("log"), "{all}");
            assert_eq!(items[0]["score"], json!(4));
            assert!(items.iter().all(|i| i["score"].as_u64().unwrap() > 0));
            let scoped = call(&s, "hubs", json!({"path": "src/store/", "limit": 3})).await;
            let items = scoped["hubs"]["items"].as_array().unwrap();
            assert!(
                items.len() <= 3
                    && items
                        .iter()
                        .all(|i| i["file"].as_str().unwrap().starts_with("src/store/"))
            );
            let out = call(&s, "hubs", json!({"direction": "out", "limit": 2})).await;
            assert_eq!(out["hubs"]["items"].as_array().unwrap().len(), 2);
            assert_eq!(out["hubs"]["truncated"], json!(true));
            let none = call(&s, "cycles", json!({})).await;
            assert_eq!(none["cycles"]["items"], json!([]), "{none}");
            assert_eq!(none["view"]["working"], json!("absent"));
            let sym = call(&s, "cycles", json!({"level": "symbol"})).await;
            let items = sym["cycles"]["items"].as_array().unwrap();
            assert_eq!(items.len(), 1, "{sym}");
            assert_eq!(items[0]["size"], json!(2));
            for (tool, bad, msg) in [
                (
                    "hubs",
                    json!({"direction": "up"}),
                    "direction must be in, out, or both: up",
                ),
                ("hubs", json!({"kinds": ["Nope"]}), "bad kinds item"),
                ("cycles", json!({"level": "x"}), "level must be file or symbol: x"),
                ("cycles", json!({"extra": 1}), "extra"),
            ] {
                let err = s.call(tool, &obj(bad)).await.unwrap_err();
                assert!(err.0.contains(msg), "{tool}: {}", err.0);
            }
            seen.push((all, scoped, none, sym));
            s.close().await;
        });
    }
    let strip = |v: &Value| {
        let mut v = v.clone();
        v.as_object_mut().map(|m| m.remove("view"));
        serde_json::to_vec(&v).unwrap()
    };
    for i in 0..4 {
        let (m, q) = (&seen[0], &seen[1]);
        let pick = |t: &(Value, Value, Value, Value)| [t.0.clone(), t.1.clone(), t.2.clone(), t.3.clone()][i].clone();
        assert_eq!(
            strip(&pick(m)),
            strip(&pick(q)),
            "memory and sqlite give the same bytes"
        );
    }
}

/// A working delta that adds `c.py -> a.py` closes the import cycle of the
/// committed `a.py -> b.py -> c.py`.
#[test]
fn cycle_from_an_uncommitted_edit() {
    use giraph::graph::model::{Edge, EdgeKind, NodeId, Records, Target};
    let e = Env::new();
    let (src, graph) = repo_with(
        &e,
        &[("a.py", "import b\n"), ("b.py", "import c\n"), ("c.py", "x = 1\n")],
    );
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    let g = e.tag(&graph, &head).unwrap();
    let _w = FakeWatcher::start(&src);
    let path = graph.join("deltas/WORKING.jsonl");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let before = call(&s, "cycles", json!({})).await;
        assert_eq!(before["cycles"]["items"], json!([]), "{before}");
        let module = |file: &'static str| {
            let s = &s;
            async move {
                let v = call(
                    s,
                    "search_nodes",
                    json!({"query": file.trim_end_matches(".py"), "kinds": ["Module"], "file_prefix": file}),
                )
                .await;
                NodeId::parse(v["items"][0]["id"].as_str().unwrap()).unwrap()
            }
        };
        let (a, c) = (module("a.py").await, module("c.py").await);
        let mut r = Records::default();
        r.add_edges.insert(Edge {
            kind: EdgeKind::Imports,
            from: c,
            to: Target::Node(a),
        });
        std::fs::write(&path, working_delta(&head, &g, r)).unwrap();
        let v = call(&s, "cycles", json!({})).await;
        assert_eq!(v["view"]["working"], json!("applied"), "{v}");
        let mut cycles = file_names_of(&v, "cycles");
        cycles.iter_mut().for_each(|c| c.sort());
        assert_eq!(cycles, [["a.py", "b.py", "c.py"]], "{v}");
        assert_eq!(v["cycles"]["items"][0]["size"], json!(3));
    });
}

/// add-ranked-query spec scenarios "Question with no exact name", "Test
/// paths", "No search words", and the empty result of D12.
#[test]
fn ranked_query_tool() {
    let e = Env::new();
    let src = e.bare_source();
    write(
        &src,
        "watch.py",
        "class Watcher:\n    def stop(self):\n        drain()\n\ndef drain():\n    pass\n",
    );
    write(&src, "tests/test_watch.py", "def stop():\n    pass\n");
    e.commit(&src, "one");
    e.init(&src);
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let v = call(&s, "query", json!({"question": "how does the watcher stop"})).await;
        let seeds = v["seeds"].as_array().unwrap();
        // D10: a seed is `[index into nodes, score]`.
        let score = |file: &str, name: &str| {
            let i = v["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .position(|n| n["file"] == json!(file) && n["name"] == json!(name))?;
            seeds.iter().find(|s| s[0] == json!(i)).map(|s| s[1].as_u64().unwrap())
        };
        let method = score("watch.py", "stop").expect("Watcher.stop is a seed");
        assert_eq!(
            v["nodes"][seeds[0][0].as_u64().unwrap() as usize]["name"],
            json!("stop"),
            "{v}"
        );
        assert!(
            method > score("tests/test_watch.py", "stop").expect("tests stop is a seed"),
            "{v}"
        );
        // The walk reaches `drain` over the proven call.
        let names: Vec<&str> = v["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"drain"), "{v}");
        let (from, to) = (
            names.iter().position(|n| *n == "stop").unwrap(),
            names.iter().position(|n| *n == "drain").unwrap(),
        );
        assert!(
            v["edges"].as_array().unwrap().contains(&json!([from, to, "CALLS"])),
            "{v}"
        );
        assert_eq!(v["truncated"], json!(false));
        assert_eq!(v["view"]["exact"], json!(true));
        let n = &v["nodes"][0];
        assert_eq!(keys(n), BTreeSet::from(["id", "name", "kind", "file", "span"]));
        // Byte-identical on a second call.
        assert_eq!(
            call(&s, "query", json!({"question": "how does the watcher stop"})).await,
            v
        );
        // `dfs` selects the same node set.
        let d = call(
            &s,
            "query",
            json!({"question": "how does the watcher stop", "mode": "dfs"}),
        )
        .await;
        let ids = |r: &Value| {
            r["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n["id"].as_str().unwrap().to_owned())
                .collect::<BTreeSet<_>>()
        };
        assert_eq!(ids(&d), ids(&v));
        // A seed that the budget cut keeps its id and name.
        let cut = call(
            &s,
            "query",
            json!({"question": "how does the watcher stop", "budget": 1}),
        )
        .await;
        assert_eq!(
            (cut["nodes"].clone(), cut["truncated"].clone()),
            (json!([]), json!(true)),
            "{cut}"
        );
        assert_eq!(keys(&cut["seeds"][0]), BTreeSet::from(["id", "name", "score"]), "{cut}");

        let none = call(&s, "query", json!({"question": "zebra quokka"})).await;
        assert_eq!(
            (
                none["seeds"].clone(),
                none["nodes"].clone(),
                none["edges"].clone(),
                none["truncated"].clone()
            ),
            (json!([]), json!([]), json!([]), json!(false))
        );
        for (args, want) in [
            (json!({"question": "how is it"}), "question has no search words"),
            (json!({}), "missing argument question"),
            (json!({"question": 3}), "question must be a string"),
            (
                json!({"question": "stop", "mode": "zig"}),
                "mode must be bfs or dfs: zig",
            ),
        ] {
            let err = s.call("query", &obj(args.clone())).await.unwrap_err();
            assert_eq!(err.0, want, "{args}");
        }
        s.close().await;
    });
}

/// add-branch-impact-tool D2: a linear history, a criss-cross history (the
/// byte-smallest of two bases), and two unrelated roots (no base).
#[test]
fn merge_base_rules() {
    use giraph::repo::read::{is_shallow, merge_base};
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "x = 1\n");
    let root = e.commit_nohook(&src, "root");
    write(&src, "a.py", "x = 2\n");
    let one = e.commit_nohook(&src, "one");
    assert_eq!(merge_base(&src, &root, &one).unwrap(), Some(root.clone()), "linear");
    e.git(&src, &["checkout", "-q", "-b", "side", &root]);
    write(&src, "b.py", "y = 1\n");
    let side = e.commit_nohook(&src, "side");
    // Criss-cross: each line merges the other one.
    e.git(&src, &["merge", "-q", "--no-ff", "-m", "m1", &one]);
    let side2 = e.git(&src, &["rev-parse", "HEAD"]);
    e.git(&src, &["checkout", "-q", "main"]);
    e.git(&src, &["merge", "-q", "--no-ff", "-m", "m2", &side]);
    let main2 = e.git(&src, &["rev-parse", "HEAD"]);
    let want = std::cmp::min(one.clone(), side.clone());
    assert_eq!(merge_base(&src, &main2, &side2).unwrap(), Some(want), "criss-cross");
    e.git(&src, &["checkout", "-q", "--orphan", "other"]);
    write(&src, "c.py", "z = 1\n");
    let other = e.commit_nohook(&src, "other root");
    assert_eq!(merge_base(&src, &other, &one).unwrap(), None, "unrelated roots");
    assert!(!is_shallow(&src).unwrap());
}

async fn impact(s: &Session, args: Value) -> Value {
    call(s, "branch_impact", args).await
}

fn files_at(v: &Value, list: &str) -> Vec<(String, u64)> {
    v[list]["items"]
        .as_array()
        .unwrap_or_else(|| panic!("no {list}: {v}"))
        .iter()
        .map(|i| (i["file"].as_str().unwrap().to_owned(), i["depth"].as_u64().unwrap_or(0)))
        .collect()
}

fn change_entry<'v>(v: &'v Value, file: &str) -> &'v Value {
    v["changes"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["file"] == json!(file))
        .unwrap_or_else(|| panic!("no entry {file}: {v}"))
}

/// Spec scenarios "Changed function with callers", "Added function only",
/// "Untagged head", "Signature change", and "Caller added on the base";
/// a removed function, a module-level variable, the `names` shape, and the
/// errors (add-branch-impact-tool D2 to D9).
#[test]
fn branch_impact_tool() {
    let e = Env::new();
    let src = e.bare_source();
    write(
        &src,
        "a.py",
        "def parse(x):\n    return x\n\ndef old():\n    return 0\n",
    );
    write(
        &src,
        "b.py",
        "from a import parse\n\ndef use_b():\n    return parse(1)\n",
    );
    write(
        &src,
        "c.py",
        "from a import parse\n\ndef use_c():\n    return parse(2)\n",
    );
    write(&src, "e.py", "from a import old\n\ndef use_e():\n    return old()\n");
    write(&src, "v.py", "LIMIT = 3\n\ndef reader():\n    return LIMIT + 1\n");
    let one = e.commit(&src, "one");
    let graph = e.init(&src);
    let branch = |name: &str, file: &str, text: &str| {
        e.git(&src, &["checkout", "-q", "-b", name, &one]);
        write(&src, file, text);
        e.commit(&src, name)
    };
    let body = branch(
        "body",
        "a.py",
        "def parse(x):\n    return x + 1\n\ndef old():\n    return 0\n",
    );
    let added = branch(
        "added",
        "a.py",
        "def parse(x):\n    return x\n\ndef old():\n    return 0\n\ndef new_fn():\n    return 2\n",
    );
    let sig = branch(
        "sig",
        "a.py",
        "def parse(x, y=0):\n    return x\n\ndef old():\n    return 0\n",
    );
    let removed = branch("removed", "a.py", "def parse(x):\n    return x\n");
    let var = branch("var", "v.py", "LIMIT = 4\n\ndef reader():\n    return LIMIT + 1\n");
    e.git(&src, &["checkout", "-q", "-b", "untagged", &one]);
    write(&src, "f.py", "def g():\n    pass\n");
    let untagged = e.commit_nohook(&src, "untagged");
    for sha in [&body, &added, &sig, &removed, &var] {
        assert!(e.tag(&graph, sha).is_some(), "the hook did not tag {sha}");
    }
    e.git(&src, &["checkout", "-q", "main"]);
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let v = impact(&s, json!({"head": body})).await;
        assert_eq!(
            (v["base"].clone(), v["head"].clone(), v["merge_base"].clone()),
            (json!(one), json!(body), json!(one))
        );
        assert!(v.get("view").is_none() && v.get("base_moved").is_none(), "{v}");
        assert_eq!(names_of(change_entry(&v, "a.py"), "changed"), ["parse"], "{v}");
        let files = files_at(&v, "affected");
        for f in ["b.py", "c.py"] {
            assert!(files.contains(&(f.to_owned(), 1)), "{f} at depth 1: {v}");
        }
        assert!(files.iter().all(|(f, _)| f != "a.py" && f != "e.py"), "{v}");
        let again = impact(&s, json!({"base": "main", "head": &body[..7]})).await;
        assert_eq!(again, v, "deterministic, and a short sha resolves");

        let v = impact(&s, json!({"head": "added"})).await;
        assert_eq!(names_of(change_entry(&v, "a.py"), "added"), ["new_fn"], "{v}");
        assert_eq!(v["affected"], json!({"items": [], "truncated": false}), "{v}");

        let v = impact(&s, json!({"head": sig})).await;
        assert_eq!(names_of(change_entry(&v, "a.py"), "changed"), ["parse"], "paired: {v}");
        assert!(files_at(&v, "affected").contains(&("b.py".into(), 1)), "{v}");

        let v = impact(&s, json!({"head": removed, "shape": "names"})).await;
        assert_eq!(names_of(change_entry(&v, "a.py"), "removed"), ["old"], "{v}");
        let items = v["affected"]["items"].as_array().unwrap();
        let use_e = items
            .iter()
            .find(|i| i["name"] == json!("use_e"))
            .unwrap_or_else(|| panic!("{v}"));
        assert_eq!(
            keys(use_e),
            BTreeSet::from(["depth", "file", "id", "kind", "name"]),
            "{v}"
        );
        assert_eq!(
            (use_e["file"].clone(), use_e["depth"].clone()),
            (json!("e.py"), json!(1))
        );

        let v = impact(&s, json!({"head": var, "shape": "names"})).await;
        let names: Vec<&str> = v["affected"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"reader"), "READS: {v}");

        let v = impact(&s, json!({"base": body, "head": one})).await;
        assert_eq!(v["merge_base"], json!(one), "head is the merge base");
        assert_eq!(v["changes"]["items"], json!([]));
        assert_eq!(v["affected"]["items"], json!([]));

        let v = impact(&s, json!({"head": body, "limit": 1})).await;
        assert_eq!(v["affected"]["items"].as_array().unwrap().len(), 1, "{v}");
        assert_eq!(v["affected"]["truncated"], json!(true), "{v}");

        for (args, want) in [
            (json!({"head": untagged}), "giraph backfill"),
            (json!({"head": "nope"}), "unknown revision nope"),
            (json!({"head": body, "shape": "full"}), "shape must be files or names"),
        ] {
            let err = s.call("branch_impact", &obj(args.clone())).await.unwrap_err();
            assert!(err.0.contains(want), "{args}: {}", err.0);
        }
    });

    // Spec scenario "Caller added on the base": main moves past the fork.
    write(
        &src,
        "d.py",
        "from a import parse\n\ndef use_d():\n    return parse(3)\n",
    );
    e.commit(&src, "main adds a caller");
    e.git(&src, &["checkout", "-q", "--orphan", "other"]);
    e.git(&src, &["rm", "-rq", "--cached", "."]);
    write(&src, "z.py", "def z():\n    pass\n");
    e.git(&src, &["add", "z.py"]);
    e.git(&src, &["commit", "-q", "-m", "other root"]);
    e.git(&src, &["checkout", "-q", "-f", "main"]);
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let v = impact(&s, json!({"head": body})).await;
        assert_eq!(
            (v["merge_base"].clone(), v["base_moved"].clone()),
            (json!(one), json!(true)),
            "{v}"
        );
        assert!(files_at(&v, "affected").contains(&("d.py".into(), 1)), "{v}");
        assert!(
            v["changes"]["items"].as_array().unwrap().len() == 1,
            "changes stay m to head: {v}"
        );
        let err = s
            .call("branch_impact", &obj(json!({"head": "other"})))
            .await
            .unwrap_err();
        assert!(err.0.contains("no merge base of main and other"), "{}", err.0);
    });
    // D4 fallback: after the fork, main changes the parameters of `parse`,
    // so the start id of `m` is not in the fold of `base`. The start maps by
    // kind, file, and qn, and the callers on main stay affected.
    write(
        &src,
        "a.py",
        "def parse(x, z=0):\n    return x\n\ndef old():\n    return 0\n",
    );
    e.commit(&src, "main changes the parameters of parse");
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let v = impact(&s, json!({"head": body})).await;
        assert_eq!(v["base_moved"], json!(true), "{v}");
        let files = files_at(&v, "affected");
        for f in ["b.py", "c.py", "d.py"] {
            assert!(files.contains(&(f.to_owned(), 1)), "{f} at depth 1 by qn: {v}");
        }
    });
    // D3: a set stop flag ends the call before the first fold.
    let repo = giraph::repo::marker::open(&src).unwrap().unwrap();
    let b = giraph::history::branch_resolve(&repo, "main", &body).unwrap();
    let m = b.merge_graph.clone();
    let mut cache = giraph::graph::cache::FoldCache::default();
    let stop = std::sync::atomic::AtomicBool::new(true);
    let err = giraph::history::branch_impact(&repo, &mut cache, b, None, &stop).unwrap_err();
    assert_eq!(err.to_string(), "stopped");
    assert!(cache.get(&m).is_none(), "no fold");
    // Pre-merge review: `commit_changes` stops the same way, so it frees
    // the shared apart lock at its deadline.
    let r = giraph::history::resolve(&repo, &body).unwrap();
    let (p, c) = (r.base.clone().unwrap().1, r.graph.clone());
    let err = giraph::history::compare(&repo, &mut cache, r, None, 50, &stop).unwrap_err();
    assert_eq!(err.to_string(), "stopped");
    assert!(cache.get(&p).is_none() && cache.get(&c).is_none(), "no fold");
}

fn findings_file(src: &Path) -> PathBuf {
    src.join(".git/giraph/findings.jsonl")
}

fn lines(src: &Path) -> usize {
    std::fs::read_to_string(findings_file(src))
        .unwrap_or_default()
        .split('\n')
        .filter(|l| !l.is_empty())
        .count()
}

/// add-work-memory spec scenarios "Record and read", "Unknown node", and
/// "Deleted file"; the `findings` field of `get_node` (D7); argument errors
/// (D10).
#[test]
fn record_and_read_findings() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    rt().block_on(async {
        let s = serve::open_writes(&src, Some("memory:"), Writes::Local).await.unwrap();
        let f = id_of(&s, "f").await.unwrap();
        let m = id_of(&s, "m").await.unwrap();
        assert_eq!(call(&s, "findings", json!({})).await["items"], json!([]), "no file");
        let r = call(
            &s,
            "record_finding",
            json!({"question": "who calls f?", "node_ids": [f], "outcome": "dead_end", "note": "n"}),
        )
        .await;
        assert_eq!(r["finding"]["outcome"], json!("dead_end"), "{r}");
        assert_eq!(r["finding"]["commit"], json!(head), "{r}");
        assert!(r["view"].is_object(), "{r}");
        call(
            &s,
            "record_finding",
            json!({"question": "q2", "node_ids": [f, m], "outcome": "useful"}),
        )
        .await;
        assert_eq!(lines(&src), 2);

        let got = call(&s, "findings", json!({"node": f})).await;
        let items = got["items"].as_array().unwrap();
        assert_eq!(items.len(), 2, "{got}");
        assert_eq!(items[0]["question"], json!("q2"), "newest first: {got}");
        assert_eq!(items[1]["outcome"], json!("dead_end"));
        assert_eq!(items[1]["note"], json!("n"));
        assert!(items[0].get("stale").is_none(), "{got}");
        assert_eq!(got["truncated"], json!(false));
        let page = call(&s, "findings", json!({"limit": 1})).await;
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert_eq!(page["truncated"], json!(true));
        let only_m = call(&s, "findings", json!({"node": m})).await;
        assert_eq!(only_m["items"].as_array().unwrap().len(), 1, "{only_m}");

        let node = call(&s, "get_node", json!({"id": f})).await;
        assert_eq!(
            node["items"][0]["findings"],
            json!({"dead_end": 1, "useful": 1}),
            "{node}"
        );
        let g = call(
            &s,
            "search_nodes",
            json!({"query": "C", "field": "name", "mode": "exact"}),
        )
        .await;
        let c = g["items"][0]["id"].as_str().unwrap().to_owned();
        let node = call(&s, "get_node", json!({"id": c})).await;
        assert!(node["items"][0].get("findings").is_none(), "{node}");

        for (args, want) in [
            (
                json!({"question": "q", "node_ids": ["ee".repeat(16)], "outcome": "useful"}),
                "unknown node",
            ),
            (json!({"question": "q", "node_ids": [f], "outcome": "maybe"}), "outcome"),
            (
                json!({"question": "q", "node_ids": [], "outcome": "useful"}),
                "node_ids",
            ),
            (
                json!({"question": "q", "node_ids": [f, f], "outcome": "useful"}),
                "repeated",
            ),
            (
                json!({"question": "q", "node_ids": ["xyz"], "outcome": "useful"}),
                "node_ids",
            ),
            (json!({"node_ids": [f], "outcome": "useful"}), "question"),
            (
                json!({"question": "x".repeat(5000), "node_ids": [f], "outcome": "useful"}),
                "finding too large",
            ),
        ] {
            let err = s.call("record_finding", &obj(args.clone())).await.unwrap_err();
            assert!(err.0.contains(want), "{args}: {}", err.0);
        }
        assert_eq!(lines(&src), 2, "a refused finding adds no line");

        std::fs::remove_file(findings_file(&src)).unwrap();
        assert_eq!(call(&s, "findings", json!({})).await["items"], json!([]));
        let node = call(&s, "get_node", json!({"id": f})).await;
        assert!(node["items"][0].get("findings").is_none(), "{node}");
        s.close().await;
    });
}

/// Spec scenario "Stale finding": a later commit removes the node.
#[test]
fn finding_of_a_removed_node_is_stale() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    write(&src, "b.py", "def g():\n    pass\n");
    e.commit(&src, "two");
    rt().block_on(async {
        let s = serve::open_writes(&src, Some("memory:"), Writes::Local).await.unwrap();
        let g = id_of(&s, "g").await.unwrap();
        let f = id_of(&s, "f").await.unwrap();
        call(
            &s,
            "record_finding",
            json!({"question": "q", "node_ids": [g], "outcome": "corrected"}),
        )
        .await;
        call(
            &s,
            "record_finding",
            json!({"question": "q", "node_ids": [f], "outcome": "useful"}),
        )
        .await;
        std::fs::remove_file(src.join("b.py")).unwrap();
        e.commit(&src, "three");
        let got = call(&s, "findings", json!({})).await;
        let items = got["items"].as_array().unwrap();
        assert_eq!(items.len(), 2, "{got}");
        assert!(items[0].get("stale").is_none(), "{got}");
        assert_eq!(items[1]["stale"], json!(true), "{got}");
        assert_eq!(
            call(&s, "findings", json!({"node": g})).await["items"][0]["stale"],
            json!(true)
        );
        s.close().await;
    });
}

/// add-work-memory D7 and D10: a state directory that others can open, or a
/// symbolic link in its place, is a tool error of `findings` and
/// `record_finding`; `get_node` logs it and answers with no `findings` field.
#[test]
fn bad_state_directory_is_a_findings_error() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new();
    let (src, _graph) = source(&e);
    let dir = src.join(".git/giraph");
    rt().block_on(async {
        let s = serve::open_writes(&src, Some("memory:"), Writes::Local).await.unwrap();
        let f = id_of(&s, "f").await.unwrap();
        let rec = json!({"question": "q", "node_ids": [f], "outcome": "useful"});
        call(&s, "record_finding", rec.clone()).await;
        let real = src.join("real-giraph");
        std::fs::rename(&dir, &real).unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::os::unix::fs::symlink(&real, &dir).unwrap();
        for bad in ["link", "mode"] {
            if bad == "mode" {
                std::fs::remove_file(&dir).unwrap();
                std::fs::rename(&real, &dir).unwrap();
                std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            let err = s.call("findings", &Map::new()).await.unwrap_err();
            assert!(err.0.contains("findings.jsonl"), "{bad}: {}", err.0);
            assert!(s.call("record_finding", &obj(rec.clone())).await.is_err(), "{bad}");
            let node = call(&s, "get_node", json!({"id": f})).await;
            assert!(node["items"][0]["node"].is_object(), "{bad}: {node}");
            assert!(node["items"][0].get("findings").is_none(), "{bad}: {node}");
        }
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(lines(&src), 1, "a refused finding adds no line");
        s.close().await;
    });
}

/// add-work-memory D8: the default `Writes::No` lists `findings` only.
#[test]
fn record_finding_needs_local_writes() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let names: Vec<&str> = s.tools().iter().map(|t| t.0).collect();
        assert!(
            names.contains(&"findings") && !names.contains(&"record_finding"),
            "{names:?}"
        );
        let f = id_of(&s, "f").await.unwrap();
        let err = s
            .call(
                "record_finding",
                &obj(json!({"question": "q", "node_ids": [f], "outcome": "useful"})),
            )
            .await
            .unwrap_err();
        assert_eq!(err.0, "unknown tool record_finding");
        assert!(!findings_file(&src).exists());
        s.close().await;
    });
}

/// Two groups of four functions that call inside their group, and one call
/// `a3 -> b0` between them (add-community-detection test plan).
fn two_groups(e: &Env) -> (PathBuf, PathBuf) {
    repo_with(
        e,
        &[
            (
                "alpha.py",
                "from beta import b0\n\ndef a0():\n    a1()\n    a2()\n\ndef a1():\n    a2()\n    a3()\n\ndef a2():\n    a3()\n    a0()\n\ndef a3():\n    a0()\n    b0()\n",
            ),
            (
                "beta.py",
                "def b0():\n    b1()\n    b2()\n\ndef b1():\n    b2()\n    b3()\n\ndef b2():\n    b3()\n    b0()\n\ndef b3():\n    b0()\n",
            ),
        ],
    )
}

/// `two_groups` plus a second import (`beta` imports `alpha`: one file
/// cycle) and one call of an undefined name (a `USAGE` edge), so the page
/// has a Cycles line, question template 3, and a `USAGE` count.
fn cyclic_groups(e: &Env) -> (PathBuf, PathBuf) {
    repo_with(
        e,
        &[
            (
                "alpha.py",
                "from beta import b0\n\ndef a0():\n    a1()\n    a2()\n\ndef a1():\n    a2()\n    a3()\n\ndef a2():\n    a3()\n    a0()\n\ndef a3():\n    a0()\n    b0()\n",
            ),
            (
                "beta.py",
                "from alpha import a0\n\ndef b0():\n    b1()\n    b2()\n\ndef b1():\n    b2()\n    b3()\n\ndef b2():\n    b3()\n    b0()\n\ndef b3():\n    b0()\n    undefined_name()\n",
            ),
        ],
    )
}

/// add-community-detection spec scenarios "List communities", "Bridge
/// edge", "Unknown community", and "Committed-only tool"; the same bytes
/// on `memory:` and `sqlite:`.
#[test]
fn community_tools() {
    use giraph::graph::model::{Edge, EdgeKind, NodeId, Records, Target};
    let e = Env::new();
    let (src, graph) = two_groups(&e);
    let mut seen: Vec<Vec<u8>> = Vec::new();
    for url in stores(&e) {
        rt().block_on(async {
            let s = serve::open(&src, Some(&url)).await.unwrap();
            let list = call(&s, "communities", json!({})).await;
            assert_eq!(list["view"]["working"], json!("ignored"), "{list}");
            assert_eq!(list["total"], json!(2), "{list}");
            let items = list["communities"]["items"].as_array().unwrap();
            let labels: BTreeSet<&str> = items.iter().map(|c| c["label"].as_str().unwrap()).collect();
            assert_eq!(labels, BTreeSet::from(["alpha", "beta"]), "{list}");
            for c in items {
                assert_eq!(c["size"], json!(4), "{list}");
                assert!(c["cohesion"].as_f64().unwrap() > 0.0, "{list}");
            }
            let id_of_label = |l: &str| {
                items.iter().find(|c| c["label"] == json!(l)).unwrap()["id"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            };
            let (alpha, beta) = (id_of_label("alpha"), id_of_label("beta"));
            let b = call(&s, "bridges", json!({})).await;
            let bs = b["bridges"]["items"].as_array().unwrap();
            assert_eq!(bs.len(), 1, "{b}");
            assert_eq!(bs[0]["from"]["name"], json!("a3"), "{b}");
            assert_eq!(bs[0]["to"]["name"], json!("b0"), "{b}");
            assert_eq!(bs[0]["kind"], json!("CALLS"));
            assert_eq!(bs[0]["strength"], json!("proven"));
            assert_eq!(bs[0]["from_community"], json!(alpha));
            assert_eq!(bs[0]["to_community"], json!(beta));
            assert_eq!(
                (bs[0]["pair_edges"].clone(), bs[0]["score"].clone()),
                (json!(1), json!(16))
            );
            let one = call(&s, "get_community", json!({"id": alpha, "limit": 2})).await;
            assert_eq!(one["label"], json!("alpha"));
            assert_eq!(one["members"]["items"].as_array().unwrap().len(), 2, "{one}");
            assert_eq!(one["members"]["truncated"], json!(true));
            assert_eq!(one["edges"]["items"][0]["kind"], json!("CALLS"), "{one}");
            assert_eq!(one["view"]["working"], json!("ignored"));
            for bad in [beta.replace(|c: char| c != '0', "0"), "zz".to_owned()] {
                let err = s.call("get_community", &obj(json!({"id": bad}))).await.unwrap_err();
                assert_eq!(err.0, format!("unknown community {bad}"));
            }
            let strip = |v: &Value| {
                let mut v = v.clone();
                v.as_object_mut().map(|m| m.remove("view"));
                serde_json::to_vec(&v).unwrap()
            };
            seen.push([strip(&list), strip(&b), strip(&one)].concat());
            s.close().await;
        });
    }
    assert_eq!(seen[0], seen[1], "memory and sqlite give the same bytes");

    // A working delta that adds b1 -> a1, a second bridge if it applied.
    // Each tool runs first on a fresh server, so its memo is cold: the
    // result comes from the committed graph, not from an earlier memo fill.
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    let g = e.tag(&graph, &head).unwrap();
    let _w = FakeWatcher::start(&src);
    let path = graph.join("deltas/WORKING.jsonl");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let id = |n: &'static str| {
            let s = &s;
            async move { NodeId::parse(&id_of(s, n).await.unwrap()).unwrap() }
        };
        let mut r = Records::default();
        r.add_edges.insert(Edge {
            kind: EdgeKind::Calls,
            from: id("b1").await,
            to: Target::Node(id("a1").await),
        });
        let list = call(&s, "communities", json!({})).await;
        let b = call(&s, "bridges", json!({})).await;
        s.close().await;
        std::fs::write(&path, working_delta(&head, &g, r)).unwrap();
        for (tool, key, cold) in [("communities", "communities", &list), ("bridges", "bridges", &b)] {
            let s = serve::open(&src, Some("memory:")).await.unwrap();
            let got = call(&s, tool, json!({})).await;
            assert_eq!(got["view"]["working"], json!("ignored"), "{got}");
            assert_eq!(got[key], cold[key], "{tool} equals a cold server without the delta");
            if tool == "bridges" {
                assert_eq!(got["bridges"]["items"].as_array().unwrap().len(), 1, "{got}");
                let hubs = call(&s, "hubs", json!({})).await;
                assert_eq!(hubs["view"]["working"], json!("applied"), "{hubs}");
            }
            s.close().await;
        }
    });
}

/// D7: three parallel cold calls run `detect` once, and a later call runs
/// none.
#[test]
fn parallel_cold_calls_detect_once() {
    let e = Env::new();
    let (src, _graph) = two_groups(&e);
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let first = id_of(&s, "a0").await.unwrap();
        assert_eq!(s.detect_runs(), 0);
        // the id of a community is its lowest member id; any member id is
        // a valid tool argument here, a known or an unknown community
        let one = obj(json!({"id": first}));
        let (_, _, c) = tokio::join!(
            call(&s, "communities", json!({})),
            call(&s, "bridges", json!({})),
            s.call("get_community", &one),
        );
        let _ = c;
        assert_eq!(s.detect_runs(), 1);
        call(&s, "communities", json!({})).await;
        assert_eq!(s.detect_runs(), 1);
    });
}

/// add-orientation-report spec scenarios "Same page as the command" and
/// "Working edits do not change the page", and the memo test: a second call
/// runs no load. The same bytes on `memory:` and `sqlite:`.
#[test]
fn report_tool_matches_the_command() {
    use giraph::graph::model::{Edge, EdgeKind, NodeId, Records, Target};
    let e = Env::new();
    let (src, graph) = cyclic_groups(&e);
    let cmd = e.giraph(&src, &["report"], &[]);
    assert!(cmd.status.success(), "{}", String::from_utf8_lossy(&cmd.stderr));
    let cmd = String::from_utf8(cmd.stdout).unwrap();
    assert!(cmd.starts_with("# giraph report\n"), "{cmd}");
    assert!(cmd.contains("- 2 files: "), "a file cycle is listed: {cmd}");
    assert!(cmd.contains("Why does `"), "question template 3 runs: {cmd}");
    assert!(cmd.contains("USAGE 1"), "the unresolved call is counted: {cmd}");
    for url in stores(&e) {
        rt().block_on(async {
            let s = serve::open(&src, Some(&url)).await.unwrap();
            let r = call(&s, "graph_report", json!({})).await;
            assert_eq!(
                (&r["view"]["exact"], &r["view"]["working"]),
                (&json!(true), &json!("ignored")),
                "{r}"
            );
            assert_eq!(r["text"].as_str().unwrap(), cmd, "{url}");
            assert_eq!((s.report_loads(), s.detect_runs()), (1, 1));
            let again = call(&s, "graph_report", json!({})).await;
            assert_eq!(again["text"], r["text"]);
            assert_eq!(s.report_loads(), 1, "a page hit runs no load");
            // `communities` shares the memo: no second detect.
            call(&s, "communities", json!({})).await;
            assert_eq!(s.detect_runs(), 1);
            s.close().await;
        });
    }
    // A cold `communities` first: the report then loads, but runs no detect.
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        call(&s, "communities", json!({})).await;
        let r = call(&s, "graph_report", json!({})).await;
        assert_eq!(r["text"].as_str().unwrap(), cmd);
        assert_eq!((s.report_loads(), s.detect_runs()), (1, 1));
        s.close().await;
    });

    // A working delta that adds b1 -> a1 does not change the page.
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    let g = e.tag(&graph, &head).unwrap();
    let _w = FakeWatcher::start(&src);
    let path = graph.join("deltas/WORKING.jsonl");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let id = |n: &'static str| {
            let s = &s;
            async move { NodeId::parse(&id_of(s, n).await.unwrap()).unwrap() }
        };
        let mut r = Records::default();
        r.add_edges.insert(Edge {
            kind: EdgeKind::Calls,
            from: id("b1").await,
            to: Target::Node(id("a1").await),
        });
        s.close().await;
        std::fs::write(&path, working_delta(&head, &g, r)).unwrap();
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let hubs = call(&s, "hubs", json!({})).await;
        assert_eq!(hubs["view"]["working"], json!("applied"), "{hubs}");
        let got = call(&s, "graph_report", json!({})).await;
        assert_eq!(got["view"]["working"], json!("ignored"), "{got}");
        assert_eq!(got["text"].as_str().unwrap(), cmd);
        s.close().await;
    });
}

/// add-orientation-report spec scenario "Untagged source HEAD": the view is
/// not exact, the head line names the ancestor graph commit, and the command
/// refuses the same revision.
#[test]
fn report_on_an_untagged_head() {
    let e = Env::new();
    let (src, graph) = two_groups(&e);
    let one = e.git(&src, &["rev-parse", "HEAD"]);
    let g1 = e.tag(&graph, &one).unwrap();
    write(&src, "c.py", "def c0():\n    pass\n");
    let two = e.commit_nohook(&src, "two");
    assert!(e.tag(&graph, &two).is_none());
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let r = call(&s, "graph_report", json!({})).await;
        assert_eq!(r["view"]["exact"], json!(false), "{r}");
        let line = format!("Source `{one}`, graph `{g1}`,");
        assert!(r["text"].as_str().unwrap().contains(&line), "{r}");
        s.close().await;
    });
    let cmd = e.giraph(&src, &["report"], &[]);
    assert_eq!(cmd.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&cmd.stderr).contains("giraph backfill"));
}

/// The File node and one Function node of `path` as the watcher would give
/// them for `bytes` (`add-rationale-and-section-nodes` D6 tests).
fn working_file(path: &str, bytes: &[u8], fn_qn: &str, span: [u32; 2]) -> giraph::graph::model::Records {
    use gg_extract::{Kind, NodeKey, QnCtx};
    use giraph::graph::model::{Node, Records};
    let mut hash = [0u8; 16];
    hash.copy_from_slice(&blake3::hash(bytes).as_bytes()[..16]);
    let file = Node::new(
        NodeKey::new(
            Kind::File,
            path,
            &gg_extract::fqn_file(&QnCtx { project: "" }, path),
            "",
        ),
        path.rsplit('/').next().unwrap().into(),
        "File".into(),
        [1, 1],
        hash,
        false,
    );
    let f = Node::new(
        NodeKey::new(Kind::Function, path, fn_qn, "()"),
        fn_qn.rsplit('.').next().unwrap().into(),
        "Function".into(),
        span,
        [7; 16],
        true,
    );
    let mut r = Records::default();
    r.add_nodes.insert(file.id, file);
    r.add_nodes.insert(f.id, f);
    r
}

async fn text_err(s: &Session, args: Value) -> String {
    match s.call("get_text", &obj(args)).await {
        Ok(v) => panic!("get_text gave {v}"),
        Err(e) => e.0,
    }
}

/// `add-rationale-and-section-nodes` spec "Section text" and "Long
/// function", plus the error cases of D6 on the committed tree.
#[test]
fn get_text_of_committed_nodes() {
    let e = Env::new();
    let long: String = (0..40).map(|i| format!("    x{i} = {i}\n")).collect();
    let (src, _graph) = repo_with(
        &e,
        &[
            (
                "README.md",
                "# Tool\n\n## Install\n\npip\n\n### With uv\n\nuv add\n\n### Other\n\nx\n\n## Usage\n\nend\n",
            ),
            ("pkg/long.py", &format!("def big():\n{long}")),
        ],
    );
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let v = call(
            &s,
            "search_nodes",
            json!({"query": "With uv", "field": "name", "mode": "exact", "kinds": ["Section"]}),
        )
        .await;
        let id = v["items"][0]["id"].as_str().unwrap().to_owned();
        let t = call(&s, "get_text", json!({"id": id})).await;
        assert_eq!(t["text"], json!("### With uv\n\nuv add\n\n"), "{t}");
        assert_eq!(t["truncated"], json!(false));
        assert_eq!(t["file"], json!("README.md"));
        assert_eq!(t["span"], json!([7, 10]));
        assert!(t["view"].is_object());

        let big = id_of(&s, "big").await.unwrap();
        let t = call(&s, "get_text", json!({"id": big, "max_chars": 100})).await;
        assert_eq!(t["truncated"], json!(true), "{t}");
        assert!(t["text"].as_str().unwrap().chars().count() <= 100);
        assert!(t["text"].as_str().unwrap().starts_with("def big():\n"));

        let folder = call(
            &s,
            "search_nodes",
            json!({"query": "pkg", "mode": "exact", "kinds": ["Folder"]}),
        )
        .await;
        let folder = folder["items"][0]["id"].as_str().unwrap().to_owned();
        assert!(text_err(&s, json!({"id": folder})).await.contains("has no text span"));
        assert!(
            text_err(&s, json!({"id": big, "max_chars": 0}))
                .await
                .contains("max_chars")
        );
        assert!(
            text_err(&s, json!({"id": "0".repeat(32)}))
                .await
                .contains("unknown node")
        );
    });
}

/// `add-rationale-and-section-nodes` D6 with exact control of
/// `WORKING.jsonl`: a node of the working delta reads the disk; an edit
/// after the watcher cycle is the retry error with no text; a rejected
/// delta reads the blob at `graph_source`; a CRLF file under `text=auto`
/// reads clean; an unsafe path reads nothing.
#[test]
fn get_text_against_the_working_delta() {
    let e = Env::new();
    let (src, graph) = repo_with(
        &e,
        &[
            (".gitattributes", "*.py text=auto\n"),
            ("a.py", "def f():\n    return 1\n"),
        ],
    );
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    let g = e.tag(&graph, &head).unwrap();
    let _w = FakeWatcher::start(&src);
    let path = graph.join("deltas/WORKING.jsonl");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let first_id = |r: &giraph::graph::model::Records| {
            r.add_nodes
                .values()
                .find(|n| n.kind == gg_extract::Kind::Function)
                .unwrap()
                .id
                .to_string()
        };

        // A node of the working delta: the disk text.
        let disk = b"def w():\n    return 2\n";
        write(&src, "w.py", std::str::from_utf8(disk).unwrap());
        let r = working_file("w.py", disk, "w.w", [1, 2]);
        let w = first_id(&r);
        std::fs::write(&path, working_delta(&head, &g, r)).unwrap();
        let t = call(&s, "get_text", json!({"id": w})).await;
        assert_eq!(t["view"]["working"], json!("applied"), "{t}");
        assert_eq!(t["text"], json!("def w():\n    return 2\n"), "{t}");

        // A session opened in a subdirectory reads the working file from the
        // worktree top, not from its own directory.
        let sub = src.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let s2 = serve::open(&sub, Some("memory:")).await.unwrap();
        let t = call(&s2, "get_text", json!({"id": w})).await;
        assert_eq!(t["text"], json!("def w():\n    return 2\n"), "{t}");
        s2.close().await;

        // Spec "Edit after the last watcher cycle".
        write(&src, "w.py", "def w():\n    return 3  # secret\n");
        let err = text_err(&s, json!({"id": w})).await;
        assert!(err.contains("changed since the last watcher cycle; retry"), "{err}");
        assert!(!err.contains("secret"));

        // Spec "Span outside its file".
        write(&src, "w.py", std::str::from_utf8(disk).unwrap());
        let r = working_file("w.py", disk, "w.o", [5, 9]);
        let o = first_id(&r);
        std::fs::write(&path, working_delta(&head, &g, r)).unwrap();
        let err = text_err(&s, json!({"id": o})).await;
        assert!(err.contains("is outside its file"), "{err}");

        // A working file over 1 MiB.
        let big = format!("def b():\n{}", "#".repeat(1 << 20));
        write(&src, "big.py", &big);
        let r = working_file("big.py", big.as_bytes(), "big.b", [1, 1]);
        let b = first_id(&r);
        std::fs::write(&path, working_delta(&head, &g, r)).unwrap();
        let err = text_err(&s, json!({"id": b})).await;
        assert!(err.contains("is over 1 MiB"), "{err}");

        // A CRLF working file under `text=auto`: the bytes of the clean rule.
        let clean = b"def c():\n    return 4\n";
        write(&src, "c.py", "def c():\r\n    return 4\r\n");
        let r = working_file("c.py", clean, "c.c", [1, 2]);
        let c = first_id(&r);
        std::fs::write(&path, working_delta(&head, &g, r)).unwrap();
        let t = call(&s, "get_text", json!({"id": c})).await;
        assert_eq!(t["text"], json!("def c():\n    return 4\n"), "{t}");

        // Implementation deviation 1: an unchanged node of an edited file.
        // The delta re-adds only the File node; the read goes to the disk.
        let tail = "def f():\n    return 1\n# tail\n";
        write(&src, "a.py", tail);
        let mut r = working_file("a.py", tail.as_bytes(), "a.f", [1, 2]);
        r.add_nodes.retain(|_, n| n.kind == gg_extract::Kind::File);
        // `graph::diff` gives a changed node as a remove and an add of its id.
        r.remove_nodes.extend(r.add_nodes.keys().copied());
        std::fs::write(&path, working_delta(&head, &g, r)).unwrap();
        let f = id_of(&s, "f").await.unwrap();
        let t = call(&s, "get_text", json!({"id": f})).await;
        assert_eq!(t["view"]["working"], json!("applied"), "{t}");
        assert_eq!(t["text"], json!("def f():\n    return 1\n"), "{t}");

        // A rejected delta: the read goes to the blob at `graph_source`.
        write(&src, "a.py", "def f():\n    return 9\n");
        let f = id_of(&s, "f").await.unwrap();
        let mut bad = working_file("a.py", b"def f():\n    return 9\n", "a.f", [1, 2]);
        bad.remove_nodes.insert(giraph::graph::model::NodeId([0xee; 16]));
        std::fs::write(&path, working_delta(&head, &g, bad)).unwrap();
        let t = call(&s, "get_text", json!({"id": f})).await;
        assert_eq!(t["view"]["working"], json!("invalid"), "{t}");
        assert_eq!(t["text"], json!("def f():\n    return 1\n"), "{t}");

        // Spec "Unsafe path": no read.
        for bad_path in ["../secret.txt", "a\nb.py"] {
            let r = working_file(bad_path, b"x", "s.s", [1, 1]);
            let id = first_id(&r);
            std::fs::write(&path, working_delta(&head, &g, r)).unwrap();
            let err = text_err(&s, json!({"id": id})).await;
            assert!(err.contains("unsafe path"), "{bad_path:?}: {err}");
        }
    });
}

/// `add-rationale-and-section-nodes` D8 recipes through the MCP server:
/// `impact` with `kinds: ["ANNOTATES"]` and `depth: 1` gives the Note of a
/// function, `get_text` gives its comment group, and `file_graph` with
/// `edge_kinds: ["ANNOTATES"]` gives the edge to the function.
#[test]
fn rationale_recipes_end_to_end() {
    let e = Env::new();
    let (src, _graph) = repo_with(
        &e,
        &[(
            "a.py",
            "def g():\n    # SAFETY: the lock is held\n    # by the caller\n    return 1\n",
        )],
    );
    rt().block_on(async {
        let s = serve::open(&src, Some("memory:")).await.unwrap();
        let g = id_of(&s, "g").await.unwrap();
        let v = call(&s, "impact", json!({"id": g, "kinds": ["ANNOTATES"], "depth": 1})).await;
        let items = v["items"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{v}");
        let note = &items[0]["node"];
        assert_eq!(note["kind"], json!("Note"), "{v}");
        assert_eq!(note["name"], json!("SAFETY"), "{v}");
        let t = call(&s, "get_text", json!({"id": note["id"]})).await;
        assert_eq!(
            t["text"],
            json!("    # SAFETY: the lock is held\n    # by the caller\n"),
            "{t}"
        );

        let fg = call(&s, "file_graph", json!({"path": "a.py", "edge_kinds": ["ANNOTATES"]})).await;
        let out = fg["out_edges"]["items"].as_array().unwrap();
        assert_eq!(out.len(), 1, "{fg}");
        assert_eq!(out[0]["kind"], json!("ANNOTATES"), "{fg}");
        assert_eq!(out[0]["from"], note["id"], "{fg}");
        assert_eq!(out[0]["to"], json!(g), "{fg}");
        s.close().await;
    });
}
