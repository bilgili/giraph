//! Slice 12: linked worktrees (AC-19, design D16). One graph repository,
//! one graph worktree per source worktree with its own `HEAD` and
//! `WORKING.jsonl`. Watchers are stopped by the `Daemon` Drop guard.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{Daemon, Env, wait_until, write};

fn source(e: &Env) -> (PathBuf, PathBuf) {
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    e.commit(&src, "one");
    let graph = e.init(&src);
    (src, graph)
}

fn base_of(wt: &Path) -> Option<String> {
    let text = fs::read_to_string(wt.join("deltas/WORKING.jsonl")).ok()?;
    let h: serde_json::Value = serde_json::from_str(text.lines().next()?).ok()?;
    h.get("base_source_sha")?.as_str().map(str::to_owned)
}

#[test]
fn ac19_linked_worktree_has_own_graph_worktree_head_and_working() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let wt2 = e.root().join("wt2");
    let gwt2 = e.root().join("src-graph.worktrees/wt2");

    // `git worktree add` runs post-checkout in the new worktree: lazy creation.
    e.git(&src, &["worktree", "add", "-q", "-b", "b2", wt2.to_str().unwrap()]);
    let h1 = e.git(&src, &["rev-parse", "HEAD"]);
    assert!(gwt2.join(".git").is_file(), "graph worktree not created");
    assert_eq!(e.git(&gwt2, &["rev-parse", "HEAD"]), e.tag(&graph, &h1).unwrap());
    assert!(e.git(&graph, &["worktree", "list"]).contains("src-graph.worktrees/wt2"));

    // One watcher per source worktree; each writes its own WORKING.
    let d1 = Daemon::start(&e, &src, &[]);
    let d2 = Daemon::start(&e, &wt2, &[]);
    write(&src, "m.py", "def main_only():\n    pass\n");
    write(&wt2, "w.py", "def wt_only():\n    pass\n");
    assert!(
        wait_until(Duration::from_secs(3), || base_of(&graph).is_some()
            && base_of(&gwt2).is_some()),
        "{}\n{}",
        d1.log(),
        d2.log()
    );
    let main_working = fs::read(graph.join("deltas/WORKING.jsonl")).unwrap();
    assert!(String::from_utf8_lossy(&main_working).contains("main_only"));
    assert!(!String::from_utf8_lossy(&main_working).contains("wt_only"));
    assert!(
        fs::read_to_string(gwt2.join("deltas/WORKING.jsonl"))
            .unwrap()
            .contains("wt_only")
    );
    let main_head = e.git(&graph, &["rev-parse", "HEAD"]);

    // A commit in W2 moves only W2's graph HEAD and clears only W2's WORKING.
    let c2 = e.commit(&wt2, "wt2 commit");
    let t2 = e.tag(&graph, &c2).expect("W2 commit tagged");
    assert_eq!(e.git(&gwt2, &["rev-parse", "HEAD"]), t2);
    assert!(
        wait_until(Duration::from_secs(3), || !gwt2.join("deltas/WORKING.jsonl").exists()),
        "{}",
        d2.log()
    );
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(
        e.git(&graph, &["rev-parse", "HEAD"]),
        main_head,
        "W2 commit moved W1's graph HEAD"
    );
    assert_eq!(
        fs::read(graph.join("deltas/WORKING.jsonl")).unwrap(),
        main_working,
        "W2 commit changed W1's WORKING"
    );

    // And vice versa.
    write(&wt2, "w.py", "def wt_again():\n    pass\n");
    assert!(
        wait_until(Duration::from_secs(3), || base_of(&gwt2).as_deref()
            == Some(c2.as_str())),
        "{}",
        d2.log()
    );
    let wt_working = fs::read(gwt2.join("deltas/WORKING.jsonl")).unwrap();
    let c1 = e.commit(&src, "main commit");
    assert_eq!(e.git(&graph, &["rev-parse", "HEAD"]), e.tag(&graph, &c1).unwrap());
    assert!(
        wait_until(Duration::from_secs(3), || !graph.join("deltas/WORKING.jsonl").exists()),
        "{}",
        d1.log()
    );
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(
        e.git(&gwt2, &["rev-parse", "HEAD"]),
        t2,
        "W1 commit moved W2's graph HEAD"
    );
    assert_eq!(
        fs::read(gwt2.join("deltas/WORKING.jsonl")).unwrap(),
        wt_working,
        "W1 commit changed W2's WORKING"
    );

    // `git worktree remove` runs no hook; the next invocation cleans up.
    drop(d2);
    e.git(&src, &["worktree", "remove", "--force", wt2.to_str().unwrap()]);
    assert!(gwt2.exists());
    write(&src, "z.py", "x = 1\n");
    e.commit(&src, "after remove");
    assert!(!gwt2.exists(), "graph worktree not removed");
    assert!(!e.git(&graph, &["worktree", "list"]).contains("wt2"));
    drop(d1);
}

#[test]
fn worktree_add_no_checkout_gets_graph_worktree_on_next_invocation() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let wt = e.root().join("nc");
    e.git(
        &src,
        &[
            "worktree",
            "add",
            "-q",
            "--no-checkout",
            "--detach",
            wt.to_str().unwrap(),
        ],
    );
    let gwt = e.root().join("src-graph.worktrees/nc");
    assert!(!gwt.exists(), "no-checkout runs no post-checkout");
    let out = e.giraph(&wt, &["backfill"], &[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let h = e.git(&src, &["rev-parse", "HEAD"]);
    assert_eq!(e.git(&gwt, &["rev-parse", "HEAD"]), e.tag(&graph, &h).unwrap());
}

#[test]
fn stray_directory_in_graph_worktrees_does_not_stop_tagging() {
    let e = Env::new();
    let (src, graph) = source(&e);
    // Not a graph worktree: `git worktree remove` fails on it (D16 cleanup is best effort).
    write(&e.root().join("src-graph.worktrees/stray"), "junk.txt", "x\n");
    write(&src, "b.py", "x = 1\n");
    let c = e.commit(&src, "two");
    let t = e.tag(&graph, &c).expect("commit tagged despite the stray directory");
    assert_eq!(e.git(&graph, &["rev-parse", "HEAD"]), t);
    assert!(
        e.root().join("src-graph.worktrees/stray/junk.txt").exists(),
        "stray directory touched"
    );
}
