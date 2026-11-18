//! `giraph uninstall` (add-uninstall-command D2 to D8, D12).
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use common::{Daemon, Env, alive, wait_until, write};

const HOOKS: [&str; 4] = ["post-commit", "post-merge", "post-rewrite", "post-checkout"];

fn source(e: &Env) -> (PathBuf, PathBuf) {
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    e.commit(&src, "one");
    let graph = e.init(&src);
    (src, graph)
}

fn uninstall(e: &Env, dir: &Path, args: &[&str]) -> Output {
    let mut a = vec!["uninstall"];
    a.extend_from_slice(args);
    e.giraph(dir, &a, &[])
}

fn ok(out: &Output) -> String {
    assert!(
        out.status.success(),
        "status {:?}\nstdout:\n{}\nstderr:\n{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn key(e: &Env, src: &Path) -> Option<String> {
    let out = e.try_git(src, &["config", "--get", "giraph.graphRepo"]);
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn has_ref(e: &Env, dir: &Path, r: &str) -> bool {
    e.try_git(dir, &["rev-parse", "-q", "--verify", r]).status.success()
}

fn giraph_line_in(path: &Path) -> bool {
    fs::read_to_string(path).is_ok_and(|t| t.contains("giraph") && t.contains(" hook "))
}

#[test]
fn user_lines_stay_created_hooks_go_and_the_graph_repository_stays() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    e.commit(&src, "one");
    let hooks = src.join(".git/hooks");
    write(&hooks, "post-commit", "#!/bin/sh\necho user\n");
    let graph = e.init(&src);
    let record = fs::read_to_string(src.join(".git/giraph/installed-hooks")).unwrap();
    assert_eq!(record.lines().count(), 3, "an existing hook is not recorded:\n{record}");
    assert!(!record.contains("post-commit"));
    // A second install does not change the record.
    ok(&e.giraph(&src, &["install"], &[]));
    assert_eq!(
        fs::read_to_string(src.join(".git/giraph/installed-hooks")).unwrap(),
        record
    );

    let out = ok(&uninstall(&e, &src, &[]));
    assert_eq!(
        fs::read_to_string(hooks.join("post-commit")).unwrap(),
        "#!/bin/sh\necho user\n"
    );
    for name in ["post-merge", "post-rewrite", "post-checkout"] {
        assert!(!hooks.join(name).exists(), "{name} stays:\n{out}");
    }
    assert_eq!(key(&e, &src), None);
    assert!(graph.join(".git").exists(), "the graph repository stays");
    assert!(
        out.contains(&format!(
            "graph repository {}: kept (delete it with --delete-graph)",
            graph.display()
        )),
        "{out}"
    );
    assert!(out.contains("giraph.graphRepo: unset"), "{out}");
    assert!(
        !src.join(".git/giraph/installed-hooks").exists(),
        "an empty record is deleted"
    );
    assert!(
        has_ref(&e, &src, "refs/notes/codegraph"),
        "notes stay without --delete-notes"
    );

    // Second run.
    let again = ok(&uninstall(&e, &src, &[]));
    assert!(again.contains("nothing left to uninstall"), "{again}");
}

#[test]
fn a_created_hook_without_a_record_is_kept() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    fs::remove_file(src.join(".git/giraph/installed-hooks")).unwrap();
    let out = ok(&uninstall(&e, &src, &[]));
    let merge = src.join(".git/hooks/post-merge");
    assert_eq!(fs::read_to_string(&merge).unwrap(), "#!/bin/sh\n");
    assert!(
        out.contains(&format!("kept {}: no record that giraph created it", merge.display())),
        "{out}"
    );
}

#[test]
fn a_hand_written_line_is_kept_with_a_warning() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    let path = src.join(".git/hooks/post-commit");
    let mut text = fs::read_to_string(&path).unwrap();
    text.push_str("giraph hook post-commit\n");
    fs::write(&path, text).unwrap();
    let out = ok(&uninstall(&e, &src, &[]));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "#!/bin/sh\ngiraph hook post-commit\n"
    );
    assert!(
        out.contains(&format!(
            "{}:2: kept a line that names giraph hook; remove it by hand",
            path.display()
        )),
        "{out}"
    );
}

#[test]
fn delete_graph_deletes_the_graph_repository_and_its_worktrees() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let wt2 = e.root().join("wt2");
    e.git(&src, &["worktree", "add", "-q", "-b", "b2", wt2.to_str().unwrap()]);
    let linked = e.root().join("src-graph.worktrees");
    assert!(linked.join("wt2").exists());

    let out = ok(&uninstall(&e, &wt2, &["--delete-graph", "--delete-notes"]));
    assert!(!graph.exists() && !linked.exists(), "{out}");
    assert!(!e.root().join("src-graph.giraph-deleting").exists());
    assert!(!e.root().join("src-graph.worktrees.giraph-deleting").exists());
    assert!(!src.join(".git/giraph/uninstall-pending").exists());
    assert!(!has_ref(&e, &src, "refs/notes/codegraph"), "{out}");
    assert!(out.contains("notes: deleted 1 refs"), "{out}");
    assert!(
        out.contains(&format!(
            "graph repository {}: deleted (with its document store and index)",
            graph.display()
        )),
        "{out}"
    );
    assert_eq!(key(&e, &src), None);

    let again = ok(&uninstall(&e, &src, &["--delete-graph", "--delete-notes"]));
    assert!(
        again.contains("graph repository: unknown (giraph.graphRepo is not set)"),
        "{again}"
    );
    assert!(again.contains("nothing left to uninstall"), "{again}");
}

/// Each case changes the graph repository so that the check must refuse;
/// the refusal changes nothing.
#[test]
fn delete_graph_refuses_a_directory_with_other_content() {
    type Spoil = fn(&Env, &Path, &Path);
    let cases: [(&str, Spoil); 4] = [
        ("branch", |e, g, _| {
            e.git(g, &["branch", "extra"]);
        }),
        ("file in HEAD", |e, g, _| {
            write(g, "extra.txt", "x\n");
            e.git(g, &["add", "extra.txt"]);
            e.git(g, &["commit", "-q", "-m", "extra"]);
        }),
        ("untracked file", |_, g, _| write(g, "notes.txt", "mine\n")),
        ("other directory", |e, _, src| {
            let other = e.root().join("other");
            fs::create_dir(&other).unwrap();
            write(&other, "keep.txt", "mine\n");
            e.git(src, &["config", "giraph.graphRepo", other.to_str().unwrap()]);
        }),
    ];
    for (what, spoil) in cases {
        let e = Env::new();
        let (src, graph) = source(&e);
        spoil(&e, &graph, &src);
        let before_key = key(&e, &src);
        let out = uninstall(&e, &src, &["--delete-graph"]);
        assert_eq!(
            out.status.code(),
            Some(1),
            "{what}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(graph.join(".git").exists(), "{what}");
        assert!(!e.root().join("src-graph.giraph-deleting").exists(), "{what}");
        assert!(e.root().join("other").exists() || what != "other directory");
        assert_eq!(key(&e, &src), before_key, "{what}: the key stays");
        for name in HOOKS {
            assert!(giraph_line_in(&src.join(".git/hooks").join(name)), "{what}: {name}");
        }
    }
}

#[test]
fn watchers_of_every_worktree_stop_before_the_hooks_change() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    let wt2 = e.root().join("wt2");
    e.git(&src, &["worktree", "add", "-q", "-b", "b2", wt2.to_str().unwrap()]);
    let d1 = Daemon::start(&e, &src, &[]);
    let d2 = Daemon::start(&e, &wt2, &[]);
    let out = ok(&uninstall(&e, &src, &[]));
    assert!(wait_until(common::WAIT, || !alive(d1.pid) && !alive(d2.pid)), "{out}");
    for (top, d) in [(&src, &d1), (&wt2, &d2)] {
        let line = format!("watcher {}: stopped (pid {})", top.display(), d.pid);
        assert!(out.contains(&line), "{line}\n{out}");
    }
    let first_hook = out.find(".git/hooks/").expect("hook lines");
    assert!(out.find("watcher ").unwrap() < first_hook, "{out}");
}

#[test]
fn a_relative_hooks_path_is_cleaned_in_each_worktree() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    e.commit(&src, "one");
    e.git(&src, &["config", "core.hooksPath", ".hooks"]);
    e.init(&src);
    let wt2 = e.root().join("wt2");
    e.git(&src, &["worktree", "add", "-q", "-b", "b2", wt2.to_str().unwrap()]);
    ok(&e.giraph(&wt2, &["install"], &[]));
    assert!(giraph_line_in(&wt2.join(".hooks/post-commit")));

    ok(&uninstall(&e, &src, &[]));
    for top in [&src, &wt2] {
        for name in HOOKS {
            assert!(!top.join(".hooks").join(name).exists(), "{}: {name}", top.display());
        }
    }
}

#[test]
fn a_global_hooks_path_needs_force() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    let shared = e.root().join("shared-hooks");
    let gitconfig = e.root().join("home/.gitconfig");
    let mut cfg = fs::read_to_string(&gitconfig).unwrap();
    cfg.push_str(&format!("[core]\n\thooksPath = {}\n", shared.display()));
    fs::write(&gitconfig, cfg).unwrap();
    ok(&e.giraph(&src, &["install", "--force"], &[]));

    let out = uninstall(&e, &src, &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--force"));
    assert!(key(&e, &src).is_some(), "a refusal changes nothing");
    assert!(giraph_line_in(&shared.join("post-commit")));

    ok(&uninstall(&e, &src, &["--force"]));
    assert!(!shared.join("post-commit").exists());
}

#[test]
fn a_hook_worker_in_flight_writes_nothing_after_the_run() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    write(&src, "b.py", "def g():\n    return 2\n");
    e.git(&src, &["add", "-A"]);
    // The worker reads the key, then pauses before the graph lock.
    let mut commit = e.cmd("git", &src);
    commit
        .args(["commit", "-q", "-m", "two"])
        .env("GIRAPH_SYNC_PAUSE_BEFORE_LOCK_MS", "4000");
    let child = commit.spawn().unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    let out = ok(&uninstall(&e, &src, &["--delete-notes"]));
    let done = child.wait_with_output().unwrap();
    assert!(done.status.success());
    let sha = e.git(&src, &["rev-parse", "HEAD"]);
    assert!(!has_ref(&e, &src, "refs/notes/codegraph"), "{out}");
    assert_eq!(e.tag(&e.root().join("src-graph"), &sha), None, "no tag after the run");
}

/// Whether the read-only directory `dir` refuses a new entry. A root user
/// (the Linux CI container) ignores the mode, so a test that needs a failed
/// delete has no way to make one and skips.
fn refuses_writes(dir: &Path) -> bool {
    let probe = dir.join("probe");
    if fs::write(&probe, "x").is_err() {
        return true;
    }
    fs::remove_file(&probe).unwrap();
    eprintln!("skipped: {} accepts writes despite mode 0o555 (root?)", dir.display());
    false
}

#[test]
fn a_failed_delete_is_finished_by_the_next_run() {
    let e = Env::new();
    let (src, graph) = source(&e);
    // A read-only directory with an entry: `remove_dir_all` fails on it.
    let stuck = graph.join(".git/stuck");
    fs::create_dir(&stuck).unwrap();
    fs::write(stuck.join("f"), "x").unwrap();
    fs::set_permissions(&stuck, fs::Permissions::from_mode(0o555)).unwrap();
    if !refuses_writes(&stuck) {
        return;
    }

    let out = uninstall(&e, &src, &["--delete-graph"]);
    assert_eq!(out.status.code(), Some(1), "{}", String::from_utf8_lossy(&out.stdout));
    let pending = src.join(".git/giraph/uninstall-pending");
    assert!(pending.exists());
    assert_eq!(key(&e, &src), None, "the key goes before the delete");
    assert!(!graph.exists(), "the graph path is renamed away");
    let tomb = e.root().join("src-graph.giraph-deleting");
    assert!(tomb.exists());

    fs::set_permissions(tomb.join(".git/stuck"), fs::Permissions::from_mode(0o755)).unwrap();
    let again = ok(&uninstall(&e, &src, &[]));
    assert!(!tomb.exists() && !pending.exists(), "{again}");
    assert!(again.contains("deleted"), "{again}");
}

#[test]
fn an_unknown_option_is_a_usage_error() {
    let e = Env::new();
    let src = e.bare_source();
    let out = uninstall(&e, &src, &["--bogus"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).starts_with("giraph: usage: "));
}

#[test]
fn outside_a_git_repository_is_status_1() {
    let e = Env::new();
    let dir = e.root().join("plain");
    fs::create_dir(&dir).unwrap();
    assert_eq!(uninstall(&e, &dir, &[]).status.code(), Some(1));
}

#[test]
fn sync_run_writes_nothing_when_the_key_is_gone() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let repo = giraph::repo::marker::open(&src).unwrap().unwrap();
    write(&src, "b.py", "def g():\n    return 2\n");
    let sha = e.commit_nohook(&src, "two");
    e.git(&src, &["config", "--unset", "giraph.graphRepo"]);
    let mut created = Vec::new();
    let res = giraph::sync::run(&repo, std::slice::from_ref(&sha), false, &mut created).unwrap();
    assert_eq!(res, giraph::sync::Synced::KeyGone);
    assert!(created.is_empty());
    assert_eq!(e.tag(&graph, &sha), None);
    // The backfill loop and fetch take the lock through the same re-check.
    let lock = repo.lock_named(Duration::from_secs(1));
    assert!(matches!(lock, Err(giraph::repo::Error::KeyGone)), "{lock:?}");
}

#[test]
fn a_kept_created_hook_stays_in_the_record() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    let checkout = src.join(".git/hooks/post-checkout");
    let mut text = fs::read_to_string(&checkout).unwrap();
    text.push_str("echo mine\n");
    fs::write(&checkout, text).unwrap();
    let record = src.join(".git/giraph/installed-hooks");
    assert_eq!(fs::read_to_string(&record).unwrap().lines().count(), 4);

    ok(&uninstall(&e, &src, &[]));
    assert_eq!(fs::read_to_string(&checkout).unwrap(), "#!/bin/sh\necho mine\n");
    let left = fs::read_to_string(&record).unwrap();
    assert_eq!(
        left.lines().collect::<Vec<_>>(),
        [checkout.canonicalize().unwrap().to_str().unwrap()]
    );

    let again = ok(&uninstall(&e, &src, &[]));
    assert!(again.contains("nothing left to uninstall"), "{again}");
    assert_eq!(
        fs::read_to_string(&record).unwrap(),
        left,
        "a second run changes nothing"
    );
}

#[test]
fn delete_graph_refuses_other_worktrees_and_accepts_remote_refs() {
    type Spoil = fn(&Env, &Path, &Path);
    let cases: [(&str, Spoil); 2] = [
        ("worktree outside", |e, g, _| {
            let w = e.root().join("elsewhere");
            e.git(g, &["worktree", "add", "-q", "--detach", w.to_str().unwrap()]);
        }),
        ("extra entry", |e, _, _| {
            let junk = e.root().join("src-graph.worktrees/junk");
            fs::create_dir_all(&junk).unwrap();
            write(&junk, "keep.txt", "mine\n");
        }),
    ];
    for (what, spoil) in cases {
        let e = Env::new();
        let (src, graph) = source(&e);
        spoil(&e, &graph, &src);
        let out = uninstall(&e, &src, &["--delete-graph"]);
        assert_eq!(
            out.status.code(),
            Some(1),
            "{what}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(graph.join(".git").exists(), "{what}");
        assert!(key(&e, &src).is_some(), "{what}: the key stays");
    }

    let e = Env::new();
    let (src, graph) = source(&e);
    let sha = e.git(&src, &["rev-parse", "HEAD"]);
    let head = e.git(&graph, &["rev-parse", "HEAD"]);
    e.git(
        &graph,
        &["update-ref", &format!("refs/giraph/remotes/origin/src/{sha}"), &head],
    );
    let out = ok(&uninstall(&e, &src, &["--delete-graph"]));
    assert!(!graph.exists(), "{out}");
}

#[test]
fn a_running_watcher_whose_graph_does_not_open_is_a_refusal() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let d = Daemon::start(&e, &src, &[]);
    e.git(&graph, &["config", "--unset", "giraph.role"]);
    let out = uninstall(&e, &src, &[]);
    e.git(&graph, &["config", "giraph.role", "graph"]);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains(&format!("(pid {})", d.pid)) && err.contains("stop it by hand"),
        "{err}"
    );
    assert!(alive(d.pid) && key(&e, &src).is_some(), "a refusal changes nothing");
}

#[test]
fn a_record_that_giraph_did_not_write_is_a_refusal() {
    for bad in [
        "relative\trelative.giraph-deleting\n",
        "/abs/g\t/abs/other\n",
        "/abs/g\t",
    ] {
        let e = Env::new();
        let (src, graph) = source(&e);
        let pending = src.join(".git/giraph/uninstall-pending");
        fs::write(&pending, bad).unwrap();
        fs::set_permissions(&pending, fs::Permissions::from_mode(0o600)).unwrap();
        let out = uninstall(&e, &src, &[]);
        assert_eq!(out.status.code(), Some(1), "{bad:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("is not a giraph record"),
            "{bad:?}"
        );
        assert!(key(&e, &src).is_some() && graph.exists(), "{bad:?}");
    }
}

#[test]
fn a_path_made_again_after_the_rename_is_kept() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let stuck = graph.join(".git/stuck");
    fs::create_dir(&stuck).unwrap();
    fs::write(stuck.join("f"), "x").unwrap();
    fs::set_permissions(&stuck, fs::Permissions::from_mode(0o555)).unwrap();
    if !refuses_writes(&stuck) {
        return;
    }
    assert_eq!(uninstall(&e, &src, &["--delete-graph"]).status.code(), Some(1));
    let tomb = e.root().join("src-graph.giraph-deleting");
    assert!(tomb.exists() && !graph.exists());

    // Something makes the graph path again before the next run.
    fs::create_dir(&graph).unwrap();
    write(&graph, "keep.txt", "mine\n");
    fs::set_permissions(tomb.join(".git/stuck"), fs::Permissions::from_mode(0o755)).unwrap();
    let again = ok(&uninstall(&e, &src, &[]));
    assert!(!tomb.exists(), "{again}");
    assert_eq!(fs::read_to_string(graph.join("keep.txt")).unwrap(), "mine\n");
    assert!(again.contains(&format!("kept {}", graph.display())), "{again}");
}

/// The worker waits on the lock that `uninstall` holds (the uninstall-side
/// seam pauses under the lock), then finds the key gone and writes nothing:
/// no tag, no note, no `gc --auto`, nothing in the tombstone.
#[test]
fn a_hook_worker_waiting_on_the_lock_writes_nothing_with_delete_graph() {
    let e = Env::new();
    let (src, graph) = source(&e);
    write(&src, "b.py", "def g():\n    return 2\n");
    e.git(&src, &["add", "-A"]);
    let held = e.root().join("held");
    let mut un = e.cmd(env!("CARGO_BIN_EXE_giraph"), &src);
    un.args(["uninstall", "--delete-graph", "--delete-notes"])
        .env("GIRAPH_UNINSTALL_LOCKED_FILE", &held)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let un = un.spawn().unwrap();
    assert!(
        wait_until(common::WAIT, || held.exists()),
        "uninstall never took the lock"
    );
    let mut commit = e.cmd("git", &src);
    commit.args(["commit", "-q", "-m", "two"]);
    let commit = commit.spawn().unwrap();
    // The worker reaches the held lock (LOCK_TIMEOUT is 5 s).
    std::thread::sleep(Duration::from_millis(2000));
    fs::remove_file(&held).unwrap();
    let out = un.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(commit.wait_with_output().unwrap().status.success());
    let log = fs::read_to_string(src.join(".git/giraph/hook.log")).unwrap_or_default();
    assert!(
        log.is_empty(),
        "the worker failed instead of finding the key gone:\n{log}"
    );
    assert!(!graph.exists() && !e.root().join("src-graph.giraph-deleting").exists());
    assert!(!has_ref(&e, &src, "refs/notes/codegraph"));
}
