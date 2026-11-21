//! Process lifecycle (Codex re-reviews B1-B4, M1, M2, m2): the watcher stop
//! channel and state directory, supervisor signals, orphaned workers,
//! graceful termination, write sections, and git lock files left by a kill.
//! Every process a test starts stays in its temp dir and is killed on drop.
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use common::{DEADLINE_SECS, Env, KillOnDrop, NO_DEADLINE_SECS, WAIT, wait_until, write};

fn source(e: &Env) -> (PathBuf, PathBuf) {
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    e.commit(&src, "one");
    let graph = e.init(&src);
    (src, graph)
}

/// A directory with a fake `git` that runs `script` when its argv holds
/// `word`, else the real git. Returns a `PATH` value.
fn fake_git(e: &Env, word: &str, script: &str, name: &str) -> String {
    let real = String::from_utf8(
        Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let bin = e.root().join(format!("fakebin-{name}"));
    fs::create_dir_all(&bin).unwrap();
    let body = format!(
        "#!/bin/sh\ncase \" $* \" in *\" {word} \"*) {script};; esac\nexec '{}' \"$@\"\n",
        real.trim()
    );
    fs::write(bin.join("git"), body).unwrap();
    fs::set_permissions(bin.join("git"), fs::Permissions::from_mode(0o755)).unwrap();
    format!("{}:{}", bin.display(), std::env::var("PATH").unwrap())
}

fn running(pattern: &str) -> bool {
    Command::new("pgrep")
        .args(["-f", pattern])
        .output()
        .unwrap()
        .status
        .success()
}

fn kill_all(pattern: &str) {
    let _ = Command::new("pkill").args(["-9", "-f", pattern]).status();
}

fn signal(pid: u32, sig: &str) {
    assert!(
        Command::new("kill")
            .args([sig, &pid.to_string()])
            .status()
            .unwrap()
            .success()
    );
}

// ---- B1: watcher stop channel -------------------------------------------

/// `--stop` while the watcher holds the instance lock but is still starting.
/// The watcher must stop cleanly (exit 0, its cleanup run), never die from
/// a signal it had no handler for.
#[test]
fn stop_during_startup_stops_cleanly() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    let mut c = e.cmd(env!("CARGO_BIN_EXE_giraph"), &src);
    c.args(["watch"])
        .env("GIRAPH_WATCH_PAUSE_STARTUP_MS", "1500")
        .stderr(Stdio::null());
    let mut w = KillOnDrop(c.spawn().unwrap());
    let pidfile = src.join(".git/giraph/watch.pid");
    assert!(wait_until(WAIT, || fs::read_to_string(&pidfile)
        .is_ok_and(|s| !s.trim().is_empty())));
    let out = e.giraph(&src, &["watch", "--stop"], &[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(wait_until(WAIT, || w.0.try_wait().unwrap().is_some()));
    let st = w.0.wait().unwrap();
    assert!(st.success(), "watcher ended with {st:?}, not a clean stop");
    assert!(
        src.join(".git/giraph/watch.lock").exists(),
        "the instance lock file is permanent"
    );
}

/// A pid file that names a live, unrelated process, and a stale socket file:
/// `--stop` finds no lock holder and signals nothing.
#[test]
fn stale_lock_file_and_socket_with_reused_pid_kill_nothing() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    let mut bystander = KillOnDrop(Command::new("sleep").arg("31").spawn().unwrap());
    let pid = bystander.0.id();
    let dir = common::state_dir(&src);
    fs::write(dir.join("watch.pid"), format!("{pid}\n")).unwrap();
    {
        // A socket file that no process serves any more.
        let _l = std::os::unix::net::UnixListener::bind(dir.join("watch.sock")).unwrap();
    }
    // A forking test thread can hold a copy of the listener for a moment: wait until it is gone.
    assert!(
        common::wait_until(WAIT, || {
            std::os::unix::net::UnixStream::connect(dir.join("watch.sock")).is_err()
        }),
        "the socket still has a listener"
    );
    let out = e.giraph(&src, &["watch", "--stop"], &[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    std::thread::sleep(Duration::from_millis(200));
    // `try_wait`, not `kill -0`: a signalled child stays a zombie until reaped.
    assert!(
        bystander.0.try_wait().unwrap().is_none(),
        "a process named by a stale pidfile was signalled"
    );
    assert!(!dir.join("watch.sock").exists());
}

/// The instance lock is held by a process that is no watcher (here: this
/// test) and the pid file names a bystander. `--stop` fails; nothing is signalled.
#[test]
fn locked_instance_lock_without_stop_socket_signals_nothing() {
    let e = Env::new();
    let (src, _graph) = source(&e);
    let mut bystander = KillOnDrop(Command::new("sleep").arg("32").spawn().unwrap());
    let pid = bystander.0.id();
    let pidfile = common::state_dir(&src).join("watch.pid");
    fs::write(&pidfile, format!("{pid}\n")).unwrap();
    let f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(common::state_dir(&src).join("watch.lock"))
        .unwrap();
    f.lock().unwrap();
    let out = e.giraph(&src, &["watch", "--stop"], &[]);
    assert!(
        !out.status.success(),
        "stop must fail: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        bystander.0.try_wait().unwrap().is_none(),
        "a pid read from the pidfile was signalled"
    );
    drop(f);
}

// ---- m2: stop reports a failed cleanup ----------------------------------

#[test]
fn stop_fails_when_working_cleanup_fails() {
    let e = Env::new();
    let (src, graph) = source(&e);
    let d = common::Daemon::start(&e, &src, &[]);
    write(&src, "b.py", "def g():\n    pass\n");
    assert!(
        wait_until(WAIT, || graph.join("deltas/WORKING.jsonl").exists()),
        "{}",
        d.log()
    );
    // Hold the graph lock across the stop: no cleanup can succeed.
    let lock = fs::OpenOptions::new()
        .write(true)
        .open(graph.join(".git/giraph.lock"))
        .unwrap();
    lock.lock().unwrap();
    let out = d.stop();
    assert!(
        !out.status.success(),
        "stop reported success: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("WORKING"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(graph.join("deltas/WORKING.jsonl").exists());
    drop(lock);
}

/// m2 residual: with no watcher and no lock file, `--stop` still deletes
/// `WORKING.jsonl` and reports a failed delete.
#[test]
fn stop_without_watcher_reports_failed_cleanup() {
    let e = Env::new();
    let (src, graph) = source(&e);
    fs::write(graph.join("deltas/WORKING.jsonl"), "stale").unwrap();
    let lock = fs::OpenOptions::new()
        .write(true)
        .open(graph.join(".git/giraph.lock"))
        .unwrap();
    lock.lock().unwrap();
    let out = e.giraph(&src, &["watch", "--stop"], &[]);
    assert!(
        !out.status.success(),
        "stop reported success: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("WORKING"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    drop(lock);
    let out = e.giraph(&src, &["watch", "--stop"], &[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!graph.join("deltas/WORKING.jsonl").exists());
}

// ---- B2: runtime state outside the worktree, no symbolic links -----------

/// The state directory is in the git dir, has mode 0700, and no file in it
/// follows a symbolic link: a planted `watch.log` link fails the start and
/// leaves its target untouched. A state directory that is itself a link is
/// refused.
#[test]
fn state_files_refuse_symbolic_links() {
    use std::os::unix::fs::symlink;
    let e = Env::new();
    let (src, _graph) = source(&e);
    let dir = common::state_dir(&src);
    let victim = e.root().join("victim");
    fs::write(&victim, "keep").unwrap();
    symlink(&victim, dir.join("watch.log")).unwrap();
    let out = e.giraph(&src, &["watch", "-d"], &[]);
    assert!(
        !out.status.success(),
        "start through a symbolic link: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");

    fs::remove_file(dir.join("watch.log")).unwrap();
    // The main worktree's state directory also holds `installed-hooks`
    // (add-uninstall-command D4).
    fs::remove_dir_all(&dir).unwrap();
    let elsewhere = e.root().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::set_permissions(&elsewhere, fs::Permissions::from_mode(0o700)).unwrap();
    symlink(&elsewhere, &dir).unwrap();
    let out = e.giraph(&src, &["watch", "-d"], &[]);
    assert!(!out.status.success(), "state directory link accepted");
    assert!(
        fs::read_dir(&elsewhere).unwrap().next().is_none(),
        "a file was written through the link"
    );
    assert!(!src.join(".giraph").exists(), "runtime state in the worktree");
}

// ---- M1: supervisor signals and orphaned workers ------------------------

fn stalled_hook(e: &Env, src: &Path, mark: u32, deadline: &str) -> KillOnDrop {
    write(src, "b.py", "def g():\n    pass\n");
    e.commit_nohook(src, "two");
    let path = fake_git(e, "ls-tree", &format!("exec sleep {mark}"), &mark.to_string());
    let mut c = e.cmd(env!("CARGO_BIN_EXE_giraph"), src);
    c.args(["hook", "post-commit"])
        .env("PATH", &path)
        .env("GIRAPH_DEADLINE_SECS", deadline);
    let h = KillOnDrop(c.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    let pat = format!("sleep {mark}");
    assert!(wait_until(WAIT, || running(&pat)), "git child never stalled");
    h
}

#[test]
fn sigterm_to_hook_supervisor_leaves_no_worker() {
    const MARK: u32 = 987_661;
    let pat = format!("sleep {MARK}");
    let e = Env::new();
    let (src, _graph) = source(&e);
    let mut h = stalled_hook(&e, &src, MARK, &NO_DEADLINE_SECS.to_string());
    // This supervisor's worker; other tests run workers with the same argv.
    let out = Command::new("pgrep")
        .args(["-P", &h.0.id().to_string()])
        .output()
        .unwrap();
    let worker = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert!(!worker.is_empty(), "no worker");
    signal(h.0.id(), "-TERM");
    let ended = wait_until(WAIT, || h.0.try_wait().unwrap().is_some());
    let worker_alive = || {
        Command::new("kill")
            .args(["-0", &worker])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    let gone = wait_until(WAIT, || !running(&pat) && !worker_alive());
    kill_all(&pat);
    assert!(ended, "supervisor still running after SIGTERM");
    assert!(gone, "worker group survived the supervisor");
}

#[test]
fn orphaned_worker_group_exits() {
    const MARK: u32 = 987_662;
    let pat = format!("sleep {MARK}");
    let e = Env::new();
    let (src, _graph) = source(&e);
    let mut h = stalled_hook(&e, &src, MARK, &NO_DEADLINE_SECS.to_string());
    // SIGKILL cannot be handled: the supervisor dies with no cleanup.
    signal(h.0.id(), "-KILL");
    let _ = h.0.wait();
    let gone = wait_until(WAIT, || !running(&pat));
    kill_all(&pat);
    assert!(gone, "orphaned worker group still running");
}

// ---- M2: graceful termination -------------------------------------------

/// At the deadline the group gets SIGTERM first, so git can remove its own
/// lock files; SIGKILL follows after the grace period.
#[test]
fn deadline_sends_sigterm_before_sigkill() {
    const MARK: u32 = 987_663;
    let pat = format!("sleep {MARK}");
    let e = Env::new();
    let (src, _graph) = source(&e);
    let flag = e.root().join("got-term");
    let script = format!("trap 'touch {}; exit 143' TERM; sleep {MARK} & wait", flag.display());
    write(&src, "b.py", "def g():\n    pass\n");
    e.commit_nohook(&src, "two");
    let path = fake_git(&e, "ls-tree", &script, "term");
    // The deadline must pass after `ls-tree` starts: the hook runs about
    // twenty git calls first. `DEADLINE_SECS` leaves room for them under a
    // heavy test load.
    let out = e.giraph(
        &src,
        &["hook", "post-commit"],
        &[("PATH", &path), ("GIRAPH_DEADLINE_SECS", &DEADLINE_SECS.to_string())],
    );
    assert!(out.status.success());
    let gone = wait_until(WAIT, || !running(&pat));
    kill_all(&pat);
    assert!(flag.exists(), "the git child got no SIGTERM before SIGKILL");
    assert!(gone);
}

/// The grace period covers the whole group, not only the worker: the worker
/// dies on SIGTERM at once, and a git child that needs time to clean up
/// still gets up to the grace period before SIGKILL.
#[test]
fn grace_waits_for_the_git_children_not_only_the_worker() {
    const MARK: u32 = 987_667;
    let pat = format!("sleep {MARK}");
    let e = Env::new();
    let (src, _graph) = source(&e);
    let flag = e.root().join("cleaned-up");
    let script = format!(
        "trap 'sleep 0.3; touch {}; exit 143' TERM; sleep {MARK} & wait",
        flag.display()
    );
    write(&src, "b.py", "def g():\n    pass\n");
    e.commit_nohook(&src, "two");
    let path = fake_git(&e, "ls-tree", &script, "slowterm");
    // The deadline must pass after `ls-tree` starts: the hook runs about
    // twenty git calls first. `DEADLINE_SECS` leaves room for them under a
    // heavy test load.
    let out = e.giraph(
        &src,
        &["hook", "post-commit"],
        &[("PATH", &path), ("GIRAPH_DEADLINE_SECS", &DEADLINE_SECS.to_string())],
    );
    assert!(out.status.success());
    let gone = wait_until(WAIT, || !running(&pat));
    kill_all(&pat);
    assert!(
        flag.exists(),
        "SIGKILL came before the git child finished its SIGTERM cleanup"
    );
    assert!(gone);
}

// ---- B3: write sections and git lock files ------------------------------

/// The compute deadline does not interrupt a git write: an `update-ref`
/// that runs past the deadline (but inside the write deadline) completes,
/// then the worker is killed before its next step. No lock file is left.
#[test]
fn deadline_waits_for_a_git_write_in_progress() {
    let e = Env::new();
    let (src, graph) = source(&e);
    write(&src, "b.py", "def g():\n    pass\n");
    let sha = e.commit_nohook(&src, "two");
    let path = fake_git(&e, "update-ref", &format!("sleep {}", DEADLINE_SECS + 1), "slow");
    let out = e.giraph(
        &src,
        &["hook", "post-commit"],
        &[("PATH", &path), ("GIRAPH_DEADLINE_SECS", &DEADLINE_SECS.to_string())],
    );
    assert!(out.status.success());
    assert!(
        tag_of(&e, &graph, &sha).is_some(),
        "the git write was killed at the deadline"
    );
    assert!(!graph.join(format!(".git/refs/tags/src/{sha}.lock")).exists());
    let log = fs::read_to_string(src.join(".git/giraph/hook.log")).unwrap();
    assert!(log.contains(&format!("deadline of {DEADLINE_SECS} s passed")), "{log}");
}

/// A git write that hangs while it holds its lock file is killed at the
/// write deadline. The lock file stays, also when it is old: giraph never
/// removes a git lock file. The next run fails, names the file and the `rm`
/// command. After the user removes it, the next invocation repairs: tag,
/// note (`NoteMirrorsTag`), graph `HEAD`, and `FoldEqualsIndex`.
#[test]
fn git_lock_left_by_a_kill_is_reported_and_never_removed() {
    use giraph::graph::build::build;
    use giraph::graph::cache::FoldCache;
    use giraph::repo::{marker, tree::GitTree, write::note_body};
    use giraph::supervise::WRITE_FACTOR;
    const MARK: u32 = 987_664;
    let e = Env::new();
    let (src, graph) = source(&e);
    write(&src, "b.py", "def g():\n    pass\n");
    let sha = e.commit_nohook(&src, "two");
    let lock = graph.join(format!(".git/refs/tags/src/{sha}.lock"));
    let hang = format!(
        "mkdir -p '{}'; touch '{}'; exec sleep {MARK}",
        lock.parent().unwrap().display(),
        lock.display()
    );
    let path = fake_git(&e, "update-ref", &hang, "hang");
    let out = e.giraph(
        &src,
        &["hook", "post-commit"],
        &[("PATH", &path), ("GIRAPH_DEADLINE_SECS", &DEADLINE_SECS.to_string())],
    );
    assert!(out.status.success());
    let gone = wait_until(WAIT, || !running(&format!("sleep {MARK}")));
    kill_all(&format!("sleep {MARK}"));
    assert!(gone, "hung git write survived the write deadline");
    let hook_log = src.join(".git/giraph/hook.log");
    let log = fs::read_to_string(&hook_log).unwrap();
    assert!(
        log.contains(&format!(
            "write deadline of {} s",
            DEADLINE_SECS * u64::from(WRITE_FACTOR)
        )),
        "{log}"
    );
    assert!(lock.exists(), "the kill left no lock file");

    // An old lock file stays too: no age rule removes it.
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(&lock)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let out = e.giraph(&src, &["hook", "post-checkout", &sha, &sha, "0"], &[]);
    assert!(out.status.success());
    assert!(lock.exists(), "giraph removed a git lock file");
    let log = fs::read_to_string(&hook_log).unwrap();
    assert!(log.contains(&format!("rm '{}'", lock.display())), "{log}");

    // The user removes it; the next invocation repairs.
    fs::remove_file(&lock).unwrap();
    let out = e.giraph(&src, &["hook", "post-checkout", &sha, &sha, "0"], &[]);
    assert!(
        out.status.success() && out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let t = tag_of(&e, &graph, &sha).expect("no tag");
    let note = e.git(&src, &["notes", "--ref", "codegraph", "show", &sha]);
    assert_eq!(format!("{note}\n"), note_body(&t, &sha), "NoteMirrorsTag");
    assert_eq!(e.git(&graph, &["rev-parse", "HEAD"]), t, "graph HEAD");
    let repo = marker::open(&src).unwrap().unwrap();
    let mut cache = FoldCache::default();
    let folded = giraph::sync::fold_at(&repo, &mut cache, &t).unwrap().graph.clone();
    assert_eq!(
        folded,
        build(&GitTree::open(&src, &sha).unwrap()).unwrap(),
        "FoldEqualsIndex"
    );
}

fn tag_of(e: &Env, graph: &Path, sha: &str) -> Option<String> {
    let out = e.try_git(graph, &["rev-parse", "-q", "--verify", &format!("refs/tags/src/{sha}")]);
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}
