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

#[test]
fn a_failed_delete_is_finished_by_the_next_run() {
    let e = Env::new();
    let (src, graph) = source(&e);
    // A read-only directory with an entry: `remove_dir_all` fails on it.
    let stuck = graph.join(".git/stuck");
    fs::create_dir(&stuck).unwrap();
    fs::write(stuck.join("f"), "x").unwrap();
    fs::set_permissions(&stuck, fs::Permissions::from_mode(0o555)).unwrap();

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
    giraph::sync::run(&repo, std::slice::from_ref(&sha), false, &mut created).unwrap();
    assert!(created.is_empty());
    assert_eq!(e.tag(&graph, &sha), None);
}
