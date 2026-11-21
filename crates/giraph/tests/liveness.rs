//! Hook and watcher liveness (design D10, D12 supervisor): a git child that
//! never exits must not hang the user's git command or hold the graph lock.
//! A fake `git` first on `PATH` hangs (`sleep <marker>`) on one subcommand;
//! everything else goes to the real git. All processes stay in temp dirs.
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::{DEADLINE_SECS, Daemon, Env, KillOnDrop, WAIT, wait_until, write};

/// A directory with a fake `git` that runs `sleep <marker>` when its argv
/// holds `word` (and `flag` exists, if given), else the real git.
fn fake_git(e: &Env, word: &str, flag: Option<&Path>, marker: u32) -> String {
    let real = String::from_utf8(
        Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let bin = e.root().join(format!("fakebin-{marker}"));
    fs::create_dir_all(&bin).unwrap();
    let gate = flag.map_or(String::new(), |f| format!("[ -f '{}' ] && ", f.display()));
    let script = format!(
        "#!/bin/sh\ncase \" $* \" in *\" {word} \"*) {gate}exec sleep {marker};; esac\nexec '{}' \"$@\"\n",
        real.trim()
    );
    fs::write(bin.join("git"), script).unwrap();
    fs::set_permissions(bin.join("git"), fs::Permissions::from_mode(0o755)).unwrap();
    format!("{}:{}", bin.display(), std::env::var("PATH").unwrap())
}

fn sleepers(marker: u32) -> bool {
    Command::new("pgrep")
        .args(["-f", &format!("sleep {marker}")])
        .output()
        .unwrap()
        .status
        .success()
}

fn kill_sleepers(marker: u32) {
    let _ = Command::new("pkill")
        .args(["-9", "-f", &format!("sleep {marker}")])
        .status();
}

fn source(e: &Env) -> (PathBuf, PathBuf) {
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    e.commit(&src, "one");
    let graph = e.init(&src);
    (src, graph)
}

#[test]
fn hook_with_a_stalled_git_child_exits_zero_at_the_deadline_and_frees_the_lock() {
    const MARK: u32 = 987_651;
    let e = Env::new();
    let (src, graph) = source(&e);
    write(&src, "b.py", "def g():\n    pass\n");
    let sha = e.commit_nohook(&src, "two");
    let path = fake_git(&e, "ls-tree", None, MARK);

    let start = Instant::now();
    let mut c = e.cmd(env!("CARGO_BIN_EXE_giraph"), &src);
    c.args(["hook", "post-commit"])
        .env("PATH", &path)
        .env("GIRAPH_DEADLINE_SECS", DEADLINE_SECS.to_string());
    let mut child = KillOnDrop(c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap());
    let done = wait_until(WAIT, || child.0.try_wait().unwrap().is_some());
    let elapsed = start.elapsed();
    if !done {
        kill_sleepers(MARK);
    }
    assert!(done, "hook still running after {WAIT:?}");
    let out = std::mem::replace(&mut child.0, Command::new("true").spawn().unwrap())
        .wait_with_output()
        .unwrap();
    assert!(out.status.success(), "hook must exit 0");
    // The hook exits at the deadline; it does not wait for the stalled child.
    assert!(
        elapsed < Duration::from_secs(DEADLINE_SECS + 10),
        "hook took {elapsed:?}"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    let log = fs::read_to_string(src.join(".git/giraph/hook.log")).unwrap();
    assert!(log.contains("deadline"), "{log}");
    assert!(wait_until(WAIT, || !sleepers(MARK)), "stalled git child survived");

    // The lock is free: the next invocation with the real git repairs HEAD.
    let out = e.giraph(&src, &["hook", "post-checkout", &sha, &sha, "0"], &[]);
    assert!(
        out.status.success() && out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        e.git(&graph, &["rev-parse", "HEAD"]),
        e.tag(&graph, &sha).expect("HEAD repaired")
    );
}

#[test]
fn watcher_cycle_with_a_stalled_git_child_is_killed_and_frees_the_lock() {
    const MARK: u32 = 987_652;
    let e = Env::new();
    let (src, graph) = source(&e);
    let flag = e.root().join("hang");
    // `--git-path BISECT_LOG` runs inside `sync::run`, under the graph lock.
    let path = fake_git(&e, "BISECT_LOG", Some(&flag), MARK);
    let d = Daemon::start(
        &e,
        &src,
        &[("PATH", &path), ("GIRAPH_DEADLINE_SECS", &DEADLINE_SECS.to_string())],
    );

    fs::write(&flag, "").unwrap();
    write(&src, "a.py", "def f():\n    return 2\n");
    let killed = wait_until(WAIT, || d.log().contains("deadline"));
    if !killed {
        kill_sleepers(MARK);
    }
    assert!(killed, "cycle not killed at the deadline:\n{}", d.log());
    assert!(wait_until(WAIT, || !sleepers(MARK)), "stalled git child survived");
    fs::remove_file(&flag).unwrap();

    // The lock is free for a hook, and the retry timer brings WORKING back.
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    let out = e.giraph(&src, &["hook", "post-checkout", &head, &head, "0"], &[]);
    assert!(
        out.status.success() && out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        wait_until(WAIT, || graph.join("deltas/WORKING.jsonl").exists()),
        "no WORKING after the retry:\n{}",
        d.log()
    );
}

/// Every git lock file under `dirs` (not the graph lock `giraph.lock`,
/// a permanent `flock` file).
fn git_locks(dirs: &[&Path]) -> Vec<PathBuf> {
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "lock") && !p.ends_with("giraph.lock") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    dirs.iter().for_each(|d| walk(d, &mut out));
    out
}

/// Codex round 4 race (D10 write handshake): the worker sends its write
/// request before the deadline and pauses (test seam) across the deadline
/// before it reads the grant and starts git. The supervisor granted the
/// write when it read the request, so the write runs to its end and no
/// kill hits it; the next request after the deadline is refused. No git
/// lock file is left.
#[test]
fn write_requested_before_the_deadline_completes_across_it() {
    let e = Env::new();
    let (src, graph) = source(&e);
    write(&src, "b.py", "def g():\n    pass\n");
    let sha = e.commit_nohook(&src, "two");
    // The worker must send its request before the deadline: `DEADLINE_SECS` leaves a debug
    // build on a busy machine room to get there. The pause runs 1.5 s past the deadline.
    let out = e.giraph(
        &src,
        &["hook", "post-commit"],
        &[
            ("GIRAPH_DEADLINE_SECS", &DEADLINE_SECS.to_string()),
            ("GIRAPH_PAUSE_IN_WRITE_MS", &(DEADLINE_SECS * 1000 + 1500).to_string()),
        ],
    );
    assert!(out.status.success(), "hook must exit 0");
    let log = fs::read_to_string(src.join(".git/giraph/hook.log")).unwrap();
    assert!(log.contains("deadline"), "{log}");
    assert!(
        e.tag(&graph, &sha).is_some(),
        "granted tag write did not complete:\n{log}"
    );
    assert_eq!(git_locks(&[&graph, &src.join(".git")]), Vec::<PathBuf>::new());
}
