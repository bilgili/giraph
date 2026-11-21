//! Slice 11: the watcher (AC-9, AC-14, finding F2, `--stop` with a stale
//! pidfile). Every daemon a test starts is stopped by a Drop guard, with a
//! SIGKILL fallback, so no watcher outlives the test run.
#![cfg(unix)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use common::{Daemon, Env, KillOnDrop, WAIT, alive, wait_until, write};
use giraph::graph::build::build;
use giraph::graph::cache::FoldCache;
use giraph::graph::codec;
use giraph::graph::fold::apply;
use giraph::graph::model::{Delta, DeltaKind, Graph};
use giraph::repo::marker;
use giraph::repo::tree::GitTree;
use giraph::sync::fold_at;

fn source(e: &Env) -> (PathBuf, PathBuf) {
    let src = e.bare_source();
    write(
        &src,
        "a.py",
        "def f():\n    return 1\n\nclass C:\n    def m(self):\n        f()\n",
    );
    write(&src, "README.md", "hi\n");
    e.commit(&src, "one");
    let graph = e.init(&src);
    (src, graph)
}

fn working(graph: &Path) -> Option<Delta> {
    fs::read(graph.join("deltas/WORKING.jsonl"))
        .ok()
        .and_then(|b| codec::decode(&b).ok())
}

/// Full index of the working tree, built from a scratch index so it does not
/// share code with the watcher overlay: `read-tree HEAD`, `add -A`, `write-tree`.
fn working_tree_index(e: &Env, src: &Path) -> Graph {
    let idx = e.root().join("scratch-index");
    let _ = fs::remove_file(&idx);
    let git = |args: &[&str]| {
        let out = e
            .cmd("git", src)
            .env("GIT_INDEX_FILE", &idx)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    git(&["read-tree", "HEAD"]);
    git(&["add", "-A"]);
    let tree = git(&["write-tree"]);
    build(&GitTree::open(src, &tree).unwrap()).unwrap()
}

/// Fold of the HEAD tag plus the WORKING delta.
fn head_plus_working(e: &Env, src: &Path, graph: &Path, d: &Delta) -> Graph {
    let head = e.git(src, &["rev-parse", "HEAD"]);
    let repo = marker::open(src).unwrap().unwrap();
    let mut cache = FoldCache::default();
    let mut f = fold_at(&repo, &mut cache, &e.tag(graph, &head).unwrap())
        .unwrap()
        .clone();
    apply(&mut f, d).unwrap();
    f.graph
}

#[test]
fn ac9_edit_rewrites_working_within_2s_and_commit_removes_it() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let d = Daemon::start(&e, &src, &[]);
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    assert!(working(&graph).is_none(), "clean tree has no WORKING");

    let t0 = Instant::now();
    write(&src, "a.py", "def f():\n    return 2\n\ndef g():\n    f()\n");
    write(&src, "pkg/b.py", "class B:\n    pass\n");
    std::os::unix::fs::symlink("a.py", src.join("link.py")).unwrap();
    let expected = working_tree_index(&e, &src);
    let mut latency = None;
    // Spec bound (working-tree-watcher: "within 2 seconds"), not a wait cap: keep it.
    let ok = wait_until(Duration::from_secs(2), || match working(&graph) {
        Some(w) if head_plus_working(&e, &src, &graph, &w) == expected => {
            latency.get_or_insert(t0.elapsed());
            true
        }
        _ => false,
    });
    assert!(ok, "WORKING not the working-vs-HEAD delta within 2 s:\n{}", d.log());
    eprintln!("AC-9 latency: {:?}", latency.unwrap());
    let w = working(&graph).unwrap();
    assert_eq!(w.header.kind, DeltaKind::Working);
    assert_eq!(w.header.source_sha, None);
    assert_eq!(w.header.base_source_sha.as_deref(), Some(head.as_str()));
    assert!(!expected.nodes.values().any(|n| n.file == "link.py"), "symlink skipped");
    assert!(
        e.git(&graph, &["status", "--porcelain"])
            .lines()
            .any(|l| l == "?? deltas/WORKING.jsonl")
    );

    // A full commit removes WORKING (hook F1 delete, then a clean-tree cycle).
    let two = e.commit(&src, "two");
    // Plumbing builds graph trees from explicit entries, so WORKING never enters one.
    let files = e.git(
        &graph,
        &["ls-tree", "-r", "--name-only", &format!("refs/tags/src/{two}")],
    );
    assert!(
        files
            .lines()
            .all(|f| f.starts_with("deltas/") && f != "deltas/WORKING.jsonl"),
        "{files}"
    );
    assert!(wait_until(WAIT, || !graph.join("deltas/WORKING.jsonl").exists()));
    std::thread::sleep(Duration::from_millis(800));
    assert!(
        !graph.join("deltas/WORKING.jsonl").exists(),
        "watcher must not rewrite WORKING for a clean tree"
    );

    // The watcher keeps running against the new HEAD.
    write(&src, "c.py", "def h():\n    pass\n");
    let head2 = e.git(&src, &["rev-parse", "HEAD"]);
    assert!(wait_until(WAIT, || working(&graph).is_some_and(|w| w
        .header
        .base_source_sha
        .as_deref()
        == Some(head2.as_str()))));
}

#[test]
fn ac14_detach_lock_second_start_fails_stop_removes_working() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let d = Daemon::start(&e, &src, &[]);
    let pidfile = src.join(".git/giraph/watch.pid");
    assert_eq!(fs::read_to_string(&pidfile).unwrap().trim(), d.pid.to_string());
    assert!(alive(d.pid));

    let out = e.giraph(&src, &["watch", "-d"], &[]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains(&format!("already running (pid {})", d.pid)), "{err}");
    assert!(alive(d.pid), "second start must not disturb the first");

    write(&src, "b.py", "def g():\n    pass\n");
    assert!(wait_until(WAIT, || graph.join("deltas/WORKING.jsonl").exists()));

    let out = d.stop();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains(&format!("stopped watcher (pid {})", d.pid)));
    assert!(
        src.join(".git/giraph/watch.lock").exists(),
        "the instance lock file is permanent"
    );
    assert!(!graph.join("deltas/WORKING.jsonl").exists(), "WORKING deleted on stop");
    assert!(wait_until(WAIT, || !alive(d.pid)));
    let out = d.stop();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "no watcher running");
}

#[test]
fn f2_result_computed_before_a_commit_is_discarded() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let d = Daemon::start(&e, &src, &[("GIRAPH_WATCH_PAUSE_BEFORE_LOCK_MS", "1500")]);
    let h0 = e.git(&src, &["rev-parse", "HEAD"]);
    let paused = format!("computed against {h0}, pausing");
    let before = d.log().matches(&paused).count();

    write(&src, "a.py", "def f():\n    return 9\n");
    assert!(
        wait_until(WAIT, || d.log().matches(&paused).count() > before),
        "{}",
        d.log()
    );
    // Commit with no hook while the result for h0 waits for the lock (the F2
    // trace: the hook crashed, so nothing else deletes a stale WORKING).
    let h1 = e.commit_nohook(&src, "two");
    let mut saw_stale = false;
    let discarded = wait_until(WAIT, || {
        saw_stale |= working(&graph).is_some_and(|w| w.header.base_source_sha.as_deref() == Some(h0.as_str()));
        d.log().contains(&format!("discarded result computed against {h0}"))
    });
    assert!(discarded, "{}", d.log());
    // The next cycle repairs HEAD (F4/F5) and finds a clean tree.
    assert!(wait_until(WAIT, || {
        saw_stale |= working(&graph).is_some_and(|w| w.header.base_source_sha.as_deref() == Some(h0.as_str()));
        e.tag(&graph, &h1).is_some() && d.log().ends_with("idle\n")
    }));
    assert!(!saw_stale, "a WORKING based on the old HEAD was written");
    assert!(working(&graph).is_none());
    assert_eq!(e.git(&graph, &["rev-parse", "HEAD"]), e.tag(&graph, &h1).unwrap());
}

#[test]
fn stop_with_stale_lock_file_signals_nothing() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let bystander = KillOnDrop(Command::new("sleep").arg("30").spawn().unwrap());
    let pid = bystander.0.id();
    common::state_dir(&src);
    fs::write(src.join(".git/giraph/watch.pid"), format!("{pid}\n")).unwrap();
    fs::write(graph.join("deltas/WORKING.jsonl"), "stale").unwrap();

    let out = e.giraph(&src, &["watch", "--stop"], &[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("no watcher running"));
    std::thread::sleep(Duration::from_millis(200));
    assert!(alive(pid), "a process named by a stale pid file was signalled");
    assert!(!graph.join("deltas/WORKING.jsonl").exists());
}

#[test]
fn w1_failed_cycle_retries_on_a_timer_without_events() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let d = Daemon::start(&e, &src, &[]);
    // Hold the graph lock so the next cycle times out (D10 step 1).
    let lock = fs::OpenOptions::new()
        .write(true)
        .open(graph.join(".git/giraph.lock"))
        .unwrap();
    lock.lock().unwrap();
    write(&src, "b.py", "def g():\n    pass\n");
    assert!(wait_until(WAIT, || d.log().contains("cycle failed")), "{}", d.log());
    lock.unlock().unwrap();
    // No further file event: only the retry timer can produce WORKING.
    assert!(wait_until(WAIT, || working(&graph).is_some()), "no retry:\n{}", d.log());
}

#[test]
fn w2_constant_churn_still_gets_a_cycle_within_2s() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let d = Daemon::start(&e, &src, &[]);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let churn = {
        let (src, stop) = (src.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut i = 0;
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                write(&src, "churn.py", &format!("def f{i}():\n    pass\n"));
                i += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
        })
    };
    // Spec bound (working-tree-watcher: "within 2 seconds"), not a wait cap: keep it.
    let ok = wait_until(Duration::from_secs(2), || working(&graph).is_some());
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    churn.join().unwrap();
    assert!(ok, "no cycle under constant churn within 2 s:\n{}", d.log());
}

/// `add-index-exclude-file` (working-tree-watcher "Working exclude file"):
/// an uncommitted `scripts/` line removes the nodes under `scripts/` in
/// `WORKING.jsonl`; reverting the edit deletes `WORKING.jsonl`.
#[test]
fn uncommitted_exclude_line_changes_working_and_revert_removes_it() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    write(&src, "scripts/s.py", "def run():\n    pass\n");
    write(&src, ".giraphignore", "# none\n");
    e.commit(&src, "one");
    let graph = e.init(&src);
    let d = Daemon::start(&e, &src, &[]);

    write(&src, ".giraphignore", "# none\nscripts/\n");
    let expected = working_tree_index(&e, &src);
    assert!(!expected.nodes.values().any(|n| n.file.starts_with("scripts")));
    let ok = wait_until(WAIT, || {
        working(&graph).is_some_and(|w| head_plus_working(&e, &src, &graph, &w) == expected)
    });
    assert!(ok, "WORKING does not drop scripts/:\n{}", d.log());
    let w = working(&graph).unwrap();
    assert!(w.records.add_nodes.is_empty(), "{:?}", w.records.add_nodes);
    assert!(!w.records.remove_nodes.is_empty());

    write(&src, ".giraphignore", "# none\n");
    assert!(
        wait_until(WAIT, || !graph.join("deltas/WORKING.jsonl").exists()),
        "revert leaves WORKING:\n{}",
        d.log()
    );
}
