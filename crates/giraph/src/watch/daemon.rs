//! Watcher lifecycle (design D12, Codex B1, B2, m2).
//!
//! Owner: the daemon owns its stop channel. No code path signals a pid read
//! from a file. Runtime files live in the state directory [`state::dir`]
//! (`<git dir>/giraph/`, mode 0700, every file opened with `O_NOFOLLOW`).
//!
//! - `watch.lock` with an exclusive lock is the single-instance guard.
//!   The file is permanent: no code path unlinks it, so two processes can
//!   never lock two different inodes of it. It holds no data.
//! - `watch.pid` holds the pid of the lock holder as text, for messages
//!   only (add-windows-target D9). The holder writes it after it takes the
//!   lock; a stale one is harmless, because no code path signals it.
//! - The stop channel ([`platform::StopServer`], on Unix the socket
//!   `watch.sock`) is bound only after the signal handlers are active. The
//!   server value owns the channel: its drop closes it, on every exit path,
//!   before the drop of the lock file (D5, `stop.tla`). `--stop` connects
//!   ([`platform::StopClient`]), which
//!   checks that the peer runs as this user, sends `stop`, and reads one
//!   reply line: `ok` or `error <why>` for the `WORKING.jsonl` cleanup. The
//!   daemon checks the peer user the same way.
//! - `watch -d` spawns `watch --child` detached ([`platform::detach`]) with
//!   a readiness link ([`platform::Link::ready`]). Only `--child` reads it.
//!   The child writes `ready` after the stop channel is bound, or
//!   `error <why>`. On a start timeout `watch -d` ends the child's tree.
//! - A drain thread per queue runs the drain loop (add-embedding-store D8,
//!   add-document-ingest D10): the document queue in every build, the embed
//!   queue only with the feature `embed`. It polls `queue::pending` and runs
//!   `giraph docs --queue` or `giraph embed --queue` as a supervised child.
//!   Each thread runs at most one child, so the two drains can run at the
//!   same time. A thread shares only the stop flag with the cycle loop.
//!   Every wait checks the flag every 100 ms, and the daemon joins each
//!   thread before it replies to `--stop`.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{delete_working, log, worktree_top};
use crate::platform::{self, Link, StopClient, StopServer, VerifiedPeer};
use crate::queue::{self, Files};
use crate::repo::GraphRepo;
use crate::repo::lock::LOCK_TIMEOUT;
use crate::state;
use crate::supervise::{self, GRACE, Outcome};
use crate::sync::Result;

const START_TIMEOUT: Duration = Duration::from_secs(5);
/// Wait for the stop channel of a watcher that holds the lock but is still
/// starting, and for its exit after the reply.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
/// Instance lock, relative to the state directory.
const LOCK: &str = "watch.lock";
/// The pid of the instance lock holder, relative to the state directory.
const PID: &str = "watch.pid";
/// Queue poll interval of the drain loop (D8 step 1).
const DRAIN_POLL: Duration = Duration::from_secs(5);
/// Wait after a failed drain, doubling up to `DRAIN_BACKOFF_MAX` (D8 step 3).
const DRAIN_BACKOFF_MIN: Duration = Duration::from_secs(1);
const DRAIN_BACKOFF_MAX: Duration = Duration::from_secs(300);
/// Default deadline of one drain child; `GIRAPH_EMBED_DEADLINE_SECS` and
/// `GIRAPH_DOCS_DEADLINE_SECS`.
const DRAIN_DEADLINE: Duration = Duration::from_secs(1800);
/// The longest step of a drain loop wait between two stop checks.
const STOP_CHECK: Duration = Duration::from_millis(100);

/// The state directory of the worktree of `repo` and its instance lock
/// file (created when missing, never unlinked).
fn enter(repo: &GraphRepo) -> Result<(PathBuf, File)> {
    let dir = state::dir(&worktree_top(repo)?)?;
    let f = state::open(
        &dir.join(LOCK),
        OpenOptions::new().read(true).write(true).create(true).truncate(false),
    )?;
    Ok((dir, f))
}

/// The pid text in `watch.pid`, for messages only (never signalled).
fn pid_text(dir: &Path) -> String {
    let mut s = String::new();
    let _ = state::open(&dir.join(PID), OpenOptions::new().read(true)).and_then(|mut f| f.read_to_string(&mut s));
    s.trim().parse::<u32>().map_or("unknown".into(), |p| p.to_string())
}

/// The readiness link of `watch --child` (absent in the foreground).
struct Ready(Option<File>);

impl Ready {
    /// The link of `watch -d`, only in the detached child (`child`) and only
    /// when it opens.
    fn new(child: bool) -> Ready {
        Ready(if child { platform::ready_from_env() } else { None })
    }

    fn send(&mut self, line: &str) {
        if let Some(mut f) = self.0.take() {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// The watcher process body (`watch` in the foreground, or `watch --child`
/// when `child`). Order: instance lock, `watch.pid`, signal handlers, stop
/// channel, `ready`. On SIGTERM, SIGINT, SIGHUP, or a `stop` request it
/// cancels a running cycle, deletes `WORKING.jsonl` under the graph lock,
/// closes the stop channel, replies to each stopper with the result, and
/// returns. The lock file stays; the lock goes with `f`, after the stop
/// channel (also on an early return or a panic: `server` drops first).
pub fn serve(repo: &GraphRepo, exe: &Path, child: bool) -> Result<()> {
    let mut ready = Ready::new(child);
    let res = serve_ready(repo, exe, &mut ready);
    if let Err(e) = &res {
        ready.send(&format!("error {e}"));
    }
    res
}

fn serve_ready(repo: &GraphRepo, exe: &Path, ready: &mut Ready) -> Result<()> {
    let (dir, f) = enter(repo)?;
    match f.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            return Err(format!("a watcher is already running (pid {})", pid_text(&dir)).into());
        }
        Err(TryLockError::Error(e)) => return Err(e.into()),
    }
    let mut pid = state::open(&dir.join(PID), OpenOptions::new().write(true).create(true))?;
    pid.set_len(0)?;
    writeln!(pid, "{}", std::process::id())?;
    if cfg!(feature = "test-seams")
        && let Some(ms) = std::env::var("GIRAPH_WATCH_PAUSE_STARTUP_MS")
            .ok()
            .and_then(|v| v.parse().ok())
    {
        std::thread::sleep(Duration::from_millis(ms));
    }
    let stop = supervise::cancel_on_signals();
    let stoppers: Arc<Mutex<Vec<VerifiedPeer>>> = Arc::default();
    let on_peer = {
        let stoppers = stoppers.clone();
        move |mut s: VerifiedPeer| {
            let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
            let mut line = String::new();
            if BufReader::new(&mut s).take(64).read_line(&mut line).is_ok() && line.trim() == "stop" {
                if let Ok(mut v) = stoppers.lock() {
                    v.push(s);
                }
                stop.store(true, Ordering::SeqCst);
            }
        }
    };
    // Declared after `f`, so it drops first on every path (D5).
    let server = StopServer::bind(&dir, on_peer)?;
    let top = worktree_top(repo)?;
    let mut drains = Vec::new();
    for (files, args, deadline) in [
        (&queue::DOCS, ["docs", "--queue"], "GIRAPH_DOCS_DEADLINE_SECS"),
        (&queue::EMBED, ["embed", "--queue"], "GIRAPH_EMBED_DEADLINE_SECS"),
    ] {
        if files == &queue::EMBED && !cfg!(feature = "embed") {
            continue;
        }
        let (top, dir, exe) = (top.clone(), dir.clone(), exe.to_owned());
        let d = Drain { files, args, deadline };
        drains.push(std::thread::spawn(move || drain_loop(&d, &top, &dir, &exe, stop)));
    }
    ready.send("ready");
    let res = super::run(repo, exe, stop);
    // The cycle loop can also end on an error: stop the drain loop too, and
    // wait for its child to end before the reply (D8, finding E3).
    stop.store(true, Ordering::SeqCst);
    for t in drains {
        let _ = t.join();
    }
    if let Err(e) = &res {
        log(&format!("stopped on error: {e}"));
    }
    let cleanup = delete_working(repo);
    let reply = match &cleanup {
        Ok(()) => "ok".to_owned(),
        Err(e) => format!("error deleting WORKING.jsonl: {e}"),
    };
    // Close before the replies and the unlock: no probe reaches this
    // watcher once a stopper may see it gone (`stop.tla`).
    drop(server);
    for mut s in stoppers.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default() {
        let _ = writeln!(s, "{reply}");
    }
    log("stopped");
    drop(f);
    res.and(cleanup)
}

/// Sleeps `d`, checking `stop` every [`STOP_CHECK`]. `false` when stopped.
fn wait(d: Duration, stop: &AtomicBool) -> bool {
    let end = Instant::now() + d;
    while !stop.load(Ordering::SeqCst) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }
        std::thread::sleep(left.min(STOP_CHECK));
    }
    false
}

/// One drain loop: the queue files, the child arguments, and the name of
/// the deadline variable (add-document-ingest D10).
struct Drain {
    files: &'static Files,
    args: [&'static str; 2],
    deadline: &'static str,
}

fn drain_deadline(var: &str) -> Duration {
    std::env::var(var)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|s| *s > 0)
        .map_or(DRAIN_DEADLINE, Duration::from_secs)
}

/// The drain loop (D8): while a queue file of `d` holds a byte, one drain
/// child (`giraph embed --queue` or `giraph docs --queue`) at a time under
/// the supervisor, in the worktree top with stdin closed. The child resolves
/// its configuration; a failure waits with a backoff. Returns when `stop`
/// is set.
fn drain_loop(d: &Drain, top: &Path, dir: &Path, exe: &Path, stop: &AtomicBool) {
    let mut backoff = DRAIN_BACKOFF_MIN;
    let name = d.files.name;
    loop {
        if queue::pending(d.files, dir) {
            let mut cmd = Command::new(exe);
            cmd.args(d.args).current_dir(top).stdin(Stdio::null());
            let deadline = drain_deadline(d.deadline);
            let why = match supervise::run(cmd, deadline, stop) {
                Ok(Outcome::Exited(s)) if s.success() => {
                    backoff = DRAIN_BACKOFF_MIN;
                    String::new()
                }
                Ok(Outcome::Cancelled) => return,
                Ok(Outcome::Exited(s)) => format!("{name} drain ended: {s}"),
                Ok(Outcome::TimedOut) => format!(
                    "{name} drain passed the deadline of {} s; killed it",
                    deadline.as_secs()
                ),
                Ok(Outcome::WriteTimedOut) => format!("{name} drain passed the write deadline; killed it"),
                Err(e) => format!("cannot start the {name} drain: {e}"),
            };
            if !why.is_empty() {
                log(&format!("{why}; retry in {} s", backoff.as_secs()));
                if !wait(backoff, stop) {
                    return;
                }
                backoff = (backoff * 2).min(DRAIN_BACKOFF_MAX);
                continue;
            }
        }
        if !wait(DRAIN_POLL, stop) {
            return;
        }
    }
}

/// `watch -d`: starts a detached child and returns its pid once the child
/// reports `ready` on the readiness link. A second start fails with the
/// running pid. On a timeout the child's whole tree ends.
pub fn detach(repo: &GraphRepo, exe: &Path) -> Result<u32> {
    let top = worktree_top(repo)?;
    let log_path = state::dir(&top)?.join("watch.log");
    let log_file = state::open(&log_path, OpenOptions::new().create(true).append(true))?;
    let mut cmd = Command::new(exe);
    cmd.args(["watch", "--child"])
        .current_dir(&top)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log_file);
    let link = Link::ready(&mut cmd)?;
    // The tree ends the child unless the start succeeds.
    let tree = platform::detach(cmd)?;
    let end = Instant::now() + START_TIMEOUT;
    let (reader, _) = link.accept(&tree, Some(end), &AtomicBool::new(false))?;
    match read_line_within(reader, end.saturating_duration_since(Instant::now()))
        .as_deref()
        .map(str::trim)
    {
        // A failed release ends the tree: no started watcher is reported.
        Some("ready") => Ok(tree.release()?.id()),
        Some(l) if l.starts_with("error ") => {
            Err(format!("{}; see {}", l.trim_start_matches("error "), log_path.display()).into())
        }
        Some(_) | None => Err(format!("watcher did not start within 5 s; see {}", log_path.display()).into()),
    }
}

/// One line from `r` within `timeout`, through the reader thread of the
/// supervisor link (D4); `None` on a timeout, an EOF, or a read error.
fn read_line_within(r: File, timeout: Duration) -> Option<String> {
    let bytes = supervise::read_bytes(r);
    let mut buf = Vec::new();
    let end = Instant::now() + timeout;
    loop {
        match bytes.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(b'\n') => return Some(String::from_utf8_lossy(&buf).into_owned()),
            Ok(b) => buf.push(b),
            Err(_) => return None,
        }
    }
}

/// `watch --stop`. A free instance lock means no watcher: the stale stop
/// channel and `WORKING.jsonl` go, and nothing is signalled. A held lock
/// means a watcher: `--stop` asks it through the stop channel and waits for
/// the lock to
/// become free. A failed cleanup is retried here after the watcher exits,
/// and a second failure is an error (m2). Every path ends with
/// `WORKING.jsonl` deleted or an error.
pub fn stop(repo: &GraphRepo) -> Result<String> {
    let (dir, f) = enter(repo)?;
    if hold(&f)? {
        return no_watcher(repo, &dir);
    }
    // The holder binds the stop channel after its handlers; allow for that
    // window. A peer of another user is never sent `stop`, and not waited
    // for: it does not go away.
    let start = Instant::now();
    let mut s = loop {
        let why = match StopClient::connect(&dir) {
            StopClient::Live(s) => break s,
            StopClient::NotLive => "not live".to_owned(),
            StopClient::OtherUser => return Err("the stop channel is served by another user; nothing sent".into()),
            StopClient::Error(e) => e,
        };
        if hold(&f)? {
            return no_watcher(repo, &dir);
        }
        if start.elapsed() >= STOP_TIMEOUT {
            return Err(format!(
                "{} is locked, but no watcher answers on its stop channel ({why}); nothing signalled",
                dir.join(LOCK).display()
            )
            .into());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let pid = pid_text(&dir);
    s.write_all(b"stop\n")?;
    // A running cycle ends within the grace period; the cleanup waits for
    // the graph lock at most `LOCK_TIMEOUT`.
    s.set_read_timeout(Some(GRACE + LOCK_TIMEOUT + STOP_TIMEOUT))?;
    let mut reply = String::new();
    let _ = BufReader::new(&mut s).take(4096).read_line(&mut reply);
    let start = Instant::now();
    while !hold(&f)? {
        if start.elapsed() > STOP_TIMEOUT {
            return Err(format!("watcher (pid {pid}) did not stop within 5 s").into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if reply.trim() != "ok" {
        // The watcher is gone; delete WORKING.jsonl here (m2).
        let why = if reply.trim().is_empty() {
            "no reply".to_owned()
        } else {
            reply.trim().to_owned()
        };
        delete_working(repo)
            .map_err(|e| format!("watcher (pid {pid}) stopped, but WORKING.jsonl is not deleted: {why}; retry: {e}"))?;
    }
    Ok(format!("stopped watcher (pid {pid})"))
}

/// Whether a watcher holds the instance lock in the state directory `dir`,
/// with the pid text of `watch.pid` (add-uninstall-command D2). Creates no
/// file: a missing `watch.lock` means no watcher.
pub fn running(dir: &Path) -> Result<Option<String>> {
    let f = match state::open(&dir.join(LOCK), OpenOptions::new().read(true)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        r => r?,
    };
    Ok((!hold(&f)?).then(|| pid_text(dir)))
}

/// Takes the instance lock if it is free and keeps it (until `f` drops), so
/// no new watcher can start while `--stop` cleans up.
fn hold(f: &File) -> Result<bool> {
    match f.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

/// Cleanup with the instance lock held: no watcher runs.
fn no_watcher(repo: &GraphRepo, dir: &Path) -> Result<String> {
    platform::remove_stale_stop_channel(dir);
    delete_working(repo).map_err(|e| format!("no watcher running, but WORKING.jsonl is not deleted: {e}"))?;
    Ok("no watcher running".into())
}
