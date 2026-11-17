//! add-embedding-store: the queue append of the hook worker and the watcher
//! cycle (tasks 5.3, 5.4), the embed command (task 4.2), and the watcher
//! drain loop (task 6.2). Every source uses the test model `test:8` (design
//! note I4). A store is "down" when its `sqlite:` file cannot be created.
#![cfg(unix)]
#![cfg(feature = "embed")]

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{Daemon, Env, WAIT, alive, state_dir, wait_until, write};

/// A vector store whose file cannot be created: the parent of its parent
/// directory does not exist.
const DOWN: &str = "sqlite:/nonexistent-giraph-test/x/vectors.sqlite";
const UP: Option<&str> = Some("sqlite:");

fn source(e: &Env, url: Option<&str>) -> (PathBuf, PathBuf) {
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    e.commit(&src, "one");
    let graph = e.init(&src);
    e.git(&src, &["config", "giraph.embedModel", "test:8"]);
    if let Some(u) = url {
        e.git(&src, &["config", "giraph.vectorUrl", u]);
    }
    (src, graph)
}

fn embed(e: &Env, src: &Path, args: &[&str]) -> (bool, String) {
    let mut a = vec!["embed"];
    a.extend_from_slice(args);
    let out = e.giraph(src, &a, &[]);
    let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    (out.status.success(), text)
}

/// The queued lines: the sealed file first, then the open file.
fn queued(src: &Path) -> Vec<String> {
    let d = state_dir(src);
    ["embed.queue.draining", "embed.queue"]
        .iter()
        .flat_map(|n| {
            fs::read_to_string(d.join(n))
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn commit_with_the_store_down_queues_its_tag() {
    let e = Env::new();
    let (src, graph) = source(&e, Some(DOWN));
    assert!(queued(&src).is_empty(), "init queues nothing");
    write(&src, "a.py", "def f():\n    return 2\n");
    let s = e.commit(&src, "two");
    let tag = e.tag(&graph, &s).expect("tag of the commit");
    assert_eq!(queued(&src), std::slice::from_ref(&tag));
    // A rerun of the hook finds the tag and appends nothing.
    let out = e.giraph(&src, &["hook", "post-commit"], &[]);
    assert!(out.status.success());
    assert_eq!(queued(&src), [tag]);
    // The drain keeps the line (transient), exit status non-zero.
    let (ok, text) = embed(&e, &src, &["--queue"]);
    assert!(!ok, "{text}");
    assert_eq!(queued(&src).len(), 1);
    // The store comes up: the next drain embeds the line and empties the queue.
    e.git(&src, &["config", "giraph.vectorUrl", "sqlite:"]);
    let (ok, text) = embed(&e, &src, &["--queue"]);
    assert!(ok, "{text}");
    assert!(text.contains("embedded 1 nodes"), "{text}");
    assert!(queued(&src).is_empty());
    assert!(embed(&e, &src, &[]).1.contains("already covered"));
}

#[test]
fn no_url_gives_no_queue_file() {
    let e = Env::new();
    let (src, _) = source(&e, None);
    write(&src, "a.py", "def f():\n    return 2\n");
    e.commit(&src, "two");
    assert!(!state_dir(&src).join("embed.queue").exists());
    // An empty queue: the drain exits 0 before the URL or the model.
    let out = e.giraph(&src, &["embed", "--queue"], &[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn url_from_the_environment_opens_the_gate() {
    let e = Env::new();
    let (src, graph) = source(&e, None);
    write(&src, "a.py", "def f():\n    return 2\n");
    e.git(&src, &["add", "-A"]);
    e.cmd("git", &src)
        .args(["commit", "-q", "-m", "two"])
        .env("GIRAPH_VECTOR_URL", "sqlite:")
        .status()
        .unwrap();
    let s = e.git(&src, &["rev-parse", "HEAD"]);
    assert_eq!(queued(&src), [e.tag(&graph, &s).unwrap()]);
}

#[test]
fn rebase_of_three_commits_queues_three_lines_in_order() {
    let e = Env::new();
    let (src, graph) = source(&e, Some(DOWN));
    e.git(&src, &["checkout", "-q", "-b", "topic"]);
    for i in 0..3 {
        write(&src, &format!("t{i}.py"), &format!("def t{i}():\n    return {i}\n"));
        e.commit(&src, &format!("t{i}"));
    }
    e.git(&src, &["checkout", "-q", "main"]);
    write(&src, "b.py", "def b():\n    return 0\n");
    e.commit(&src, "main");
    e.git(&src, &["checkout", "-q", "topic"]);
    let before = queued(&src).len();
    e.git(&src, &["rebase", "-q", "main"]);
    let rewritten: Vec<String> = e
        .git(&src, &["rev-list", "--reverse", "main..topic"])
        .lines()
        .map(|s| e.tag(&graph, s).expect("tag of a rewritten commit"))
        .collect();
    assert_eq!(rewritten.len(), 3);
    assert_eq!(queued(&src)[before..], rewritten[..]);
}

/// A commit no hook saw; the watcher cycle repairs `HEAD` and queues the
/// tag. The phase A drain child fails, so the line stays and the waits
/// grow. `watch --stop` during a wait returns at once.
#[test]
fn watcher_repair_is_queued_and_a_failing_drain_backs_off() {
    let e = Env::new();
    let (src, graph) = source(&e, Some(DOWN));
    write(&src, "a.py", "def f():\n    return 2\n");
    let s = e.commit_nohook(&src, "two");
    let d = Daemon::start(&e, &src, &[]);
    let tag = e.tag(&graph, &s).expect("repair tag");
    assert_eq!(queued(&src), std::slice::from_ref(&tag));
    assert!(
        wait_until(WAIT, || d.log().contains("retry in 2 s")),
        "no backoff:\n{}",
        d.log()
    );
    assert!(d.log().contains("retry in 1 s"));
    assert_eq!(queued(&src), [tag]);
    let start = Instant::now();
    assert!(d.stop().status.success());
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "stop took {:?}",
        start.elapsed()
    );
}

/// `watch --stop` while a drain child runs ends the child and the daemon
/// within 5 s (D8, finding E3).
#[test]
fn stop_during_a_drain_is_quick() {
    let e = Env::new();
    let (src, _) = source(&e, Some(DOWN));
    write(&src, "a.py", "def f():\n    return 2\n");
    e.commit(&src, "two");
    let d = Daemon::start(&e, &src, &[("GIRAPH_EMBED_PAUSE_MS", "60000")]);
    let child = || {
        let ps = std::process::Command::new("pgrep")
            .args(["-f", "-P", &d.pid.to_string(), "embed --queue"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&ps.stdout).trim().parse::<u32>().ok()
    };
    assert!(wait_until(WAIT, || child().is_some()), "no drain child");
    let pid = child().unwrap();
    let start = Instant::now();
    let out = d.stop();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "stop took {:?}",
        start.elapsed()
    );
    assert!(!alive(pid), "drain child outlived the daemon");
    assert_eq!(queued(&src).len(), 1);
}

/// A SIGKILL of the daemon ends the drain child group (`worker_init`).
#[test]
fn daemon_kill_ends_the_drain_child() {
    let e = Env::new();
    let (src, _) = source(&e, Some(DOWN));
    write(&src, "a.py", "def f():\n    return 2\n");
    e.commit(&src, "two");
    let d = Daemon::start(&e, &src, &[("GIRAPH_EMBED_PAUSE_MS", "60000")]);
    let child = || {
        let ps = std::process::Command::new("pgrep")
            .args(["-f", "-P", &d.pid.to_string(), "embed --queue"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&ps.stdout).trim().parse::<u32>().ok()
    };
    assert!(wait_until(WAIT, || child().is_some()), "no drain child");
    let pid = child().unwrap();
    std::process::Command::new("kill")
        .args(["-9", &d.pid.to_string()])
        .status()
        .unwrap();
    assert!(
        wait_until(WAIT, || !alive(pid)),
        "drain child outlived a SIGKILL of the daemon"
    );
}

/// The drain runs beside the cycle loop: a long drain does not delay
/// `WORKING.jsonl` (D8).
#[test]
fn long_drain_does_not_delay_the_working_delta() {
    let e = Env::new();
    let (src, graph) = source(&e, Some(DOWN));
    write(&src, "a.py", "def f():\n    return 2\n");
    e.commit(&src, "two");
    let d = Daemon::start(&e, &src, &[("GIRAPH_EMBED_PAUSE_MS", "60000")]);
    let pid = d.pid.to_string();
    let draining = || {
        let ps = std::process::Command::new("pgrep")
            .args(["-f", "-P", &pid, "embed --queue"])
            .output()
            .unwrap();
        !ps.stdout.is_empty()
    };
    assert!(wait_until(WAIT, draining), "no drain child");
    write(&src, "a.py", "def f():\n    return 3\n\ndef g():\n    return 4\n");
    assert!(
        wait_until(WAIT, || graph.join("deltas/WORKING.jsonl").exists()),
        "no WORKING.jsonl while a drain runs:\n{}",
        d.log()
    );
    assert!(draining());
}

/// Task 4.2: only the new function is embedded on the second commit; a
/// second run inserts nothing; a store that is down fails and writes no
/// coverage row; a model switch embeds the whole fold again.
#[test]
fn embed_command_embeds_only_new_bodies() {
    let e = Env::new();
    let (src, _) = source(&e, UP);
    let (ok, text) = embed(&e, &src, &[]);
    assert!(ok && text.contains("embedded 1 nodes"), "{text}");
    assert!(embed(&e, &src, &[]).1.contains("already covered"));
    write(&src, "a.py", "def f():\n    return 1\n\ndef g():\n    return 2\n");
    let two = e.commit(&src, "two");
    let (ok, text) = embed(&e, &src, &["--vectors", DOWN]);
    assert!(!ok, "{text}");
    let (ok, text) = embed(&e, &src, &["--rev", &two]);
    assert!(ok && text.contains("embedded 1 nodes"), "{text}");
    let (ok, text) = embed(&e, &src, &["--model", "test:16"]);
    assert!(ok && text.contains("embedded 2 nodes"), "{text}");
    // A rev with no tag.
    write(&src, "c.py", "X = 1\n");
    let three = e.commit_nohook(&src, "three");
    let (ok, text) = embed(&e, &src, &["--rev", &three]);
    assert!(!ok && text.contains("no graph for"), "{text}");
}

/// More absent keys than one step chunk (`KEY_BATCH`, 1000): every chunk is
/// embedded and inserted, and the coverage row comes after the last one.
#[test]
fn embed_command_covers_more_keys_than_one_chunk() {
    let e = Env::new();
    let src = e.bare_source();
    let body: String = (0..1100).map(|i| format!("def f{i}():\n    return {i}\n\n")).collect();
    write(&src, "a.py", &body);
    e.commit(&src, "one");
    e.init(&src);
    e.git(&src, &["config", "giraph.embedModel", "test:8"]);
    e.git(&src, &["config", "giraph.vectorUrl", "sqlite:"]);
    let (ok, text) = embed(&e, &src, &[]);
    assert!(ok && text.contains("embedded 1100 nodes"), "{text}");
    assert!(embed(&e, &src, &[]).1.contains("already covered"));
}

/// Task 6.2: the watcher covers two commits within 10 s of the second one.
#[test]
fn watcher_covers_two_commits_within_ten_seconds() {
    let e = Env::new();
    let (src, _) = source(&e, UP);
    let _d = Daemon::start(&e, &src, &[]);
    write(&src, "a.py", "def f():\n    return 2\n");
    let one = e.commit(&src, "two");
    write(&src, "b.py", "def g():\n    return 3\n");
    let two = e.commit(&src, "three");
    let covered = |s: &str| embed(&e, &src, &["--rev", s]).1.contains("already covered");
    assert!(
        // The bound this test is named for (task 6.2), not a wait cap: keep it.
        wait_until(Duration::from_secs(10), || queued(&src).is_empty()
            && covered(&one)
            && covered(&two)),
        "not covered: queue {:?}",
        queued(&src)
    );
}

/// Task 6.2: a URL set after the watcher started is used with no restart:
/// the drain child resolves it.
#[test]
fn url_set_after_the_start_is_used() {
    let e = Env::new();
    let (src, _) = source(&e, None);
    let _d = Daemon::start(&e, &src, &[]);
    e.git(&src, &["config", "giraph.vectorUrl", "sqlite:"]);
    write(&src, "a.py", "def f():\n    return 2\n");
    let s = e.commit(&src, "two");
    assert!(
        wait_until(WAIT, || embed(&e, &src, &["--rev", &s]).1.contains("already covered")),
        "not covered"
    );
}

fn search(e: &Env, src: &Path, args: &[&str]) -> (bool, String) {
    let mut a = vec!["search"];
    a.extend_from_slice(args);
    let out = e.giraph(src, &a, &[]);
    let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    (out.status.success(), text)
}

/// Tasks 7.1, 7.2 (tests of 7.4): a removed function is not found at the
/// later commit and is found at the earlier one; a commit with no coverage
/// row warns; a `git reset --hard` with no hook searches the tag of the new
/// `HEAD`; a rev with no tag is an error.
#[test]
fn search_follows_the_view_and_the_rev() {
    let e = Env::new();
    let (src, _) = source(&e, UP);
    write(&src, "a.py", "def f():\n    return 1\n\ndef gone():\n    return 2\n");
    let one = e.commit(&src, "one");
    assert!(embed(&e, &src, &[]).0);
    write(&src, "a.py", "def f():\n    return 1\n");
    let two = e.commit(&src, "two");
    // No embed for `two` yet: the coverage row is missing.
    let (ok, text) = search(&e, &src, &["gone", "--k", "5"]);
    assert!(ok, "{text}");
    assert!(text.contains("warning:") && !text.contains("a.gone"), "{text}");
    assert!(embed(&e, &src, &[]).0);
    let (_, text) = search(&e, &src, &["gone", "--k", "5"]);
    assert!(!text.contains("a.gone") && !text.contains("warning:"), "{text}");
    let (_, text) = search(&e, &src, &["gone", "--rev", &one, "--k", "5"]);
    assert!(text.lines().any(|l| l.contains("Function a.gone")), "{text}");
    // `git reset --hard` with no hook: the view follows the tag of `HEAD`.
    e.git(
        &src,
        &[
            "-c",
            &format!("core.hooksPath={}", e.root().join("nohooks").display()),
            "reset",
            "-q",
            "--hard",
            &one,
        ],
    );
    let (_, text) = search(&e, &src, &["gone", "--k", "5"]);
    assert!(
        text.contains(&format!("view: {one}")) && text.contains("Function a.gone"),
        "{text}"
    );
    let _ = two;
    write(&src, "z.py", "Z = 1\n");
    let untagged = e.commit_nohook(&src, "untagged");
    let (ok, text) = search(&e, &src, &["x", "--rev", &untagged]);
    assert!(!ok && text.contains("no graph for"), "{text}");
}

/// Test of 7.4: `unembedded_working_nodes` counts the working additions.
#[test]
fn search_counts_unembedded_working_nodes() {
    let e = Env::new();
    let (src, graph) = source(&e, UP);
    assert!(embed(&e, &src, &[]).0);
    let _d = Daemon::start(&e, &src, &[]);
    write(
        &src,
        "a.py",
        "def f():\n    return 1\n\ndef new_one():\n    return 2\n\ndef new_two():\n    return 3\n",
    );
    assert!(wait_until(WAIT, || graph.join("deltas/WORKING.jsonl").exists()));
    let (ok, text) = search(&e, &src, &["new", "--k", "5"]);
    assert!(ok, "{text}");
    assert!(text.contains("working delta applied"), "{text}");
    assert!(text.contains("2 nodes of the working delta have no vector"), "{text}");
}

fn mcp_call(
    src: &Path,
    vectors: Option<&str>,
    tool: &str,
    args: serde_json::Value,
) -> (Vec<String>, Result<serde_json::Value, String>) {
    let (names, mut r) = mcp_calls(src, vectors, &[(tool, args)]);
    (names, r.remove(0))
}

/// The calls in order on one server, so a later call sees a loaded model.
fn mcp_calls(
    src: &Path,
    vectors: Option<&str>,
    calls: &[(&str, serde_json::Value)],
) -> (Vec<String>, Vec<Result<serde_json::Value, String>>) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let repo = giraph::repo::marker::open(src).unwrap().unwrap();
        let s = giraph::serve::Server::open_flags(repo, Some("memory:"), vectors, None, giraph::serve::Writes::No)
            .await
            .unwrap();
        let names = s.tools().iter().map(|(n, _, _)| (*n).to_owned()).collect();
        let mut out = Vec::new();
        for (tool, args) in calls {
            out.push(s.call(tool, args.as_object().unwrap()).await.map_err(|e| e.0));
        }
        (names, out)
    })
}

/// add-ranked-query D8: a semantic error does not fail `query`; a cold
/// semantic tool adds no seed and is not waited on; a loaded tool adds its
/// hits as seeds, with score 1 when no lexical seed exists.
#[test]
fn mcp_query_meaning_seeds() {
    let e = Env::new();
    let (src, _) = source(&e, None);
    write(
        &src,
        "a.py",
        "def f():\n    return 1\n\ndef parse_config():\n    return 2\n",
    );
    e.commit(&src, "two");
    let q = serde_json::json!({"question": "parse config"});
    let (_, r) = mcp_call(&src, Some(DOWN), "query", q);
    let v = r.unwrap();
    assert_eq!(
        v["nodes"][v["seeds"][0][0].as_u64().unwrap() as usize]["name"],
        "parse_config",
        "{v}"
    );

    assert!(embed(&e, &src, &["--vectors", "sqlite:"]).0);
    let q = serde_json::json!({"question": "zebra quokka"});
    let (_, r) = mcp_calls(
        &src,
        UP,
        &[
            ("query", q.clone()),
            ("semantic_search", serde_json::json!({"text": "zebra quokka", "k": 3})),
            ("query", q),
        ],
    );
    let cold = r[0].clone().unwrap();
    assert_eq!(cold["seeds"], serde_json::json!([]), "{cold}");
    let hits: std::collections::BTreeSet<String> = r[1].clone().unwrap()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["node"]["id"].as_str().unwrap().to_owned())
        .collect();
    assert!(!hits.is_empty());
    let v = r[2].clone().unwrap();
    let seeds = v["seeds"].as_array().unwrap();
    let ids: std::collections::BTreeSet<String> = seeds
        .iter()
        .map(|s| {
            assert_eq!(s[1], 1, "{v}");
            v["nodes"][s[0].as_u64().unwrap() as usize]["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(ids, hits, "{v}");
}

/// Task 7.3 (tests of 7.4): the MCP tool is absent with no URL; with one it
/// answers in the view of the other tools; a store error is a tool error.
#[test]
fn mcp_semantic_search_tool() {
    let e = Env::new();
    let (src, _) = source(&e, None);
    write(
        &src,
        "a.py",
        "def f():\n    return 1\n\ndef parse_config():\n    return 2\n",
    );
    let head = e.commit(&src, "two");
    let q = serde_json::json!({"text": "parse config", "k": 1});
    let (names, r) = mcp_call(&src, None, "semantic_search", q.clone());
    assert!(!names.iter().any(|n| n == "semantic_search"), "{names:?}");
    assert!(r.unwrap_err().contains("unknown tool"));

    let (names, r) = mcp_call(&src, Some(DOWN), "semantic_search", q.clone());
    assert!(names.iter().any(|n| n == "semantic_search"));
    assert!(r.is_err(), "store down must be a tool error");

    assert!(embed(&e, &src, &["--vectors", "sqlite:"]).0);
    let (_, r) = mcp_call(&src, Some("sqlite:"), "semantic_search", q);
    let v = r.unwrap();
    assert_eq!(v["items"][0]["node"]["qn"], "a.parse_config", "{v}");
    assert_eq!(v["coverage"], "covered");
    assert_eq!(v["exhausted"], false);
    assert_eq!(v["view"]["source_head"], head.as_str());
    // The structure tools still answer with the vector store down.
    let (_, r) = mcp_call(&src, Some(DOWN), "graph_status", serde_json::json!({}));
    assert!(r.is_ok());
}
