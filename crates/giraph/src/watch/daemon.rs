//! Watcher lifecycle (design D12, Codex B1, B2, m2).
//!
//! Owner: the daemon owns its stop channel. No code path signals a pid read
//! from a file. Runtime files live in the state directory [`state::dir`]
//! (`<git dir>/giraph/`, mode 0700, every file opened with `O_NOFOLLOW`).
//!
//! - `watch.lock` with an exclusive `flock` is the single-instance guard.
//!   The file is permanent: no code path unlinks it, so two processes can
//!   never lock two different inodes of it. It holds the pid of the holder
//!   as text, for messages only.
//! - `watch.sock` is the stop channel: a Unix domain socket that the daemon
//!   binds only after its signal handlers and its cleanup guard are active.
//!   `--stop` connects, checks that the peer runs as this user, sends
//!   `stop`, and reads one reply line: `ok` or `error <why>` for the
//!   `WORKING.jsonl` cleanup. The daemon checks the peer user the same way.
//!   Both sides `chdir` into the state directory and use the relative path,
//!   so a deep path cannot pass the `sun_path` limit.
//! - `watch -d` spawns `watch --child` with `setsid` and an inherited pipe.
//!   Only `--child` reads the pipe fd, and only when it is an open pipe. The
//!   child writes `ready` after the socket is bound, or `error <why>`. On a
//!   start timeout `watch -d` ends the child's whole process group.
//! - With the feature `embed`, a second thread runs the drain loop
//!   (add-embedding-store D8): it polls `embed::queue::pending` and runs
//!   `giraph embed --queue` as a supervised child. It shares only the stop
//!   flag with the cycle loop. Every wait checks the flag every 100 ms, and
//!   the daemon joins the thread before it replies to `--stop`.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{BufRead, BufReader, Read, Seek, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{delete_working, log, worktree_top};
use crate::repo::GraphRepo;
use crate::repo::lock::LOCK_TIMEOUT;
use crate::state;
use crate::supervise::{self, GRACE, Group, Outcome};
use crate::sync::Result;

const START_TIMEOUT: Duration = Duration::from_secs(5);
/// Wait for the stop socket of a watcher that holds the lock but is still
/// starting, and for its exit after the reply.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
/// Names the readiness pipe of `watch --child` in its environment.
const READY_FD: &str = "GIRAPH_READY_FD";
/// Socket path relative to the state directory.
const SOCK: &str = "watch.sock";
/// Instance lock, relative to the state directory.
const LOCK: &str = "watch.lock";
/// Queue poll interval of the drain loop (D8 step 1).
const DRAIN_POLL: Duration = Duration::from_secs(5);
/// Wait after a failed drain, doubling up to `DRAIN_BACKOFF_MAX` (D8 step 3).
const DRAIN_BACKOFF_MIN: Duration = Duration::from_secs(1);
const DRAIN_BACKOFF_MAX: Duration = Duration::from_secs(300);
/// Default deadline of one drain child; `GIRAPH_EMBED_DEADLINE_SECS`.
const DRAIN_DEADLINE: Duration = Duration::from_secs(1800);
/// The longest step of a drain loop wait between two stop checks.
const STOP_CHECK: Duration = Duration::from_millis(100);

/// `chdir` into the state directory of the worktree of `repo` and open the
/// instance lock file (created when missing, never unlinked).
fn enter(repo: &GraphRepo) -> Result<(PathBuf, File)> {
    let dir = state::dir(&worktree_top(repo)?)?;
    std::env::set_current_dir(&dir)?;
    let f = state::open(
        Path::new(LOCK),
        OpenOptions::new().read(true).write(true).create(true).truncate(false),
    )?;
    Ok((dir, f))
}

/// The pid text in the lock file, for messages only (never signalled).
fn pid_text(f: &mut File) -> String {
    let mut s = String::new();
    let _ = f.rewind().and_then(|()| f.read_to_string(&mut s));
    s.trim().parse::<u32>().map_or("unknown".into(), |p| p.to_string())
}

/// The user id of the process at the other end of `s`.
pub(crate) fn peer_uid(s: &UnixStream) -> std::io::Result<libc::uid_t> {
    #[cfg(target_os = "linux")]
    {
        let mut c: libc::ucred = unsafe { std::mem::zeroed() };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: `c` and `len` are valid out pointers for SO_PEERCRED.
        let r = unsafe {
            libc::getsockopt(
                s.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut c).cast(),
                &mut len,
            )
        };
        if r != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(c.uid)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let (mut uid, mut gid) = (0, 0);
        // SAFETY: valid out pointers; the fd is a connected Unix socket.
        if unsafe { libc::getpeereid(s.as_raw_fd(), &mut uid, &mut gid) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(uid)
    }
}

fn same_user(s: &UnixStream) -> bool {
    // SAFETY: `geteuid` cannot fail.
    peer_uid(s).is_ok_and(|u| u == unsafe { libc::geteuid() })
}

/// The readiness pipe of `watch --child` (absent in the foreground).
struct Ready(Option<File>);

impl Ready {
    /// The pipe of `watch -d`, only in the detached child (`child`) and only
    /// when the fd is an open pipe.
    fn new(child: bool) -> Ready {
        Ready(if child {
            supervise::inherited_pipe(READY_FD)
        } else {
            None
        })
    }

    fn send(&mut self, line: &str) {
        if let Some(mut f) = self.0.take() {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// Removes the socket file on every exit path of the daemon (also a panic).
struct SockGuard;

impl Drop for SockGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(SOCK);
    }
}

/// The watcher process body (`watch` in the foreground, or `watch --child`
/// when `child`). Order: instance lock, signal handlers, cleanup guard,
/// socket, `ready`. On SIGTERM, SIGINT, SIGHUP, or a `stop` request it
/// cancels a running cycle, deletes `WORKING.jsonl` under the graph lock,
/// replies to each stopper with the result, removes the socket, and returns.
/// The lock file stays; the kernel drops the lock at exit.
pub fn serve(repo: &GraphRepo, exe: &Path, child: bool) -> Result<()> {
    let mut ready = Ready::new(child);
    let res = serve_ready(repo, exe, &mut ready);
    if let Err(e) = &res {
        ready.send(&format!("error {e}"));
    }
    res
}

fn serve_ready(repo: &GraphRepo, exe: &Path, ready: &mut Ready) -> Result<()> {
    let (dir, mut f) = enter(repo)?;
    match f.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            return Err(format!("a watcher is already running (pid {})", pid_text(&mut f)).into());
        }
        Err(TryLockError::Error(e)) => return Err(e.into()),
    }
    f.set_len(0)?;
    f.rewind()?;
    writeln!(f, "{}", std::process::id())?;
    if cfg!(feature = "test-seams")
        && let Some(ms) = std::env::var("GIRAPH_WATCH_PAUSE_STARTUP_MS")
            .ok()
            .and_then(|v| v.parse().ok())
    {
        std::thread::sleep(Duration::from_millis(ms));
    }
    let stop = supervise::cancel_on_signals();
    let guard = SockGuard;
    // We hold the lock, so no live watcher of this worktree owns a socket file.
    let _ = std::fs::remove_file(SOCK);
    // The state directory has mode 0700, so only this user reaches the socket.
    let listener = UnixListener::bind(SOCK)?;
    let stoppers: Arc<Mutex<Vec<UnixStream>>> = Arc::default();
    {
        let stoppers = stoppers.clone();
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                if !same_user(&s) {
                    continue;
                }
                let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
                let mut line = String::new();
                if BufReader::new(&mut s).take(64).read_line(&mut line).is_ok() && line.trim() == "stop" {
                    if let Ok(mut v) = stoppers.lock() {
                        v.push(s);
                    }
                    stop.store(true, Ordering::SeqCst);
                }
            }
        });
    }
    let drain = if cfg!(feature = "embed") {
        let (top, exe) = (worktree_top(repo)?, exe.to_owned());
        Some(std::thread::spawn(move || drain_loop(&top, &dir, &exe, stop)))
    } else {
        None
    };
    ready.send("ready");
    let res = super::run(repo, exe, stop);
    // The cycle loop can also end on an error: stop the drain loop too, and
    // wait for its child to end before the reply (D8, finding E3).
    stop.store(true, Ordering::SeqCst);
    if let Some(t) = drain {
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
    drop(guard);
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

fn drain_deadline() -> Duration {
    std::env::var("GIRAPH_EMBED_DEADLINE_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|s| *s > 0)
        .map_or(DRAIN_DEADLINE, Duration::from_secs)
}

/// The drain loop (D8): while a queue file holds a byte, one
/// `giraph embed --queue` child at a time under the supervisor, in the
/// worktree top with stdin closed. The child resolves the URL and the model;
/// a failure waits with a backoff. Returns when `stop` is set.
fn drain_loop(top: &Path, dir: &Path, exe: &Path, stop: &AtomicBool) {
    let mut backoff = DRAIN_BACKOFF_MIN;
    loop {
        if crate::embed::queue::pending(dir) {
            let mut cmd = Command::new(exe);
            cmd.args(["embed", "--queue"]).current_dir(top).stdin(Stdio::null());
            let why = match supervise::run(cmd, drain_deadline(), stop) {
                Ok(Outcome::Exited(s)) if s.success() => {
                    backoff = DRAIN_BACKOFF_MIN;
                    String::new()
                }
                Ok(Outcome::Cancelled) => return,
                Ok(Outcome::Exited(s)) => format!("drain ended: {s}"),
                Ok(Outcome::TimedOut) => format!(
                    "drain passed the deadline of {} s; killed it",
                    drain_deadline().as_secs()
                ),
                Ok(Outcome::WriteTimedOut) => "drain passed the write deadline; killed it".into(),
                Err(e) => format!("cannot start the drain: {e}"),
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
/// reports `ready` on the inherited pipe. A second start fails with the
/// running pid. On a timeout the child's whole process group ends.
pub fn detach(repo: &GraphRepo, exe: &Path) -> Result<u32> {
    let top = worktree_top(repo)?;
    let log_path = state::dir(&top)?.join("watch.log");
    let log_file = state::open(&log_path, OpenOptions::new().create(true).append(true))?;
    let (reader, writer) = std::io::pipe()?;
    let wfd = writer.as_raw_fd();
    let mut cmd = Command::new(exe);
    cmd.args(["watch", "--child"])
        .current_dir(&top)
        .env(READY_FD, wfd.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log_file);
    // SAFETY: `setsid` and `fcntl` are async-signal-safe and touch no parent
    // state. Clearing FD_CLOEXEC lets the write end cross the exec.
    unsafe {
        cmd.pre_exec(move || {
            libc::setsid();
            libc::fcntl(wfd, libc::F_SETFD, 0);
            Ok(())
        });
    }
    // The child leads its own group (`setsid`); the guard ends that group
    // unless the start succeeds.
    let group = Group::adopt(cmd.spawn()?)?;
    drop(writer);
    let line = read_line_within(reader, START_TIMEOUT)?;
    match line.as_deref().map(str::trim) {
        Some("ready") => Ok(group.release().id()),
        Some(l) if l.starts_with("error ") => {
            Err(format!("{}; see {}", l.trim_start_matches("error "), log_path.display()).into())
        }
        Some(_) | None => Err(format!("watcher did not start within 5 s; see {}", log_path.display()).into()),
    }
}

/// One line from `r` within `timeout`; `None` on a timeout or an EOF.
fn read_line_within(mut r: impl Read + AsRawFd, timeout: Duration) -> Result<Option<String>> {
    let fd = r.as_raw_fd();
    let mut buf = Vec::new();
    let end = Instant::now() + timeout;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(None);
        }
        let mut p = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = libc::c_int::try_from(left.as_millis())
            .unwrap_or(libc::c_int::MAX)
            .max(1);
        // SAFETY: one valid pollfd.
        if unsafe { libc::poll(&mut p, 1, ms) } <= 0 {
            continue;
        }
        let mut byte = [0u8; 1];
        match r.read(&mut byte)? {
            0 => return Ok(None),
            _ if byte[0] == b'\n' => return Ok(Some(String::from_utf8_lossy(&buf).into_owned())),
            _ => buf.push(byte[0]),
        }
    }
}

/// `watch --stop`. A free instance lock means no watcher: the stale socket
/// and `WORKING.jsonl` go, and nothing is signalled. A held lock means a
/// watcher: `--stop` asks it through the socket and waits for the lock to
/// become free. A failed cleanup is retried here after the watcher exits,
/// and a second failure is an error (m2). Every path ends with
/// `WORKING.jsonl` deleted or an error.
pub fn stop(repo: &GraphRepo) -> Result<String> {
    let (dir, mut f) = enter(repo)?;
    if hold(&f)? {
        return no_watcher(repo);
    }
    // The holder binds the socket after its handlers; allow for that window.
    let start = Instant::now();
    let mut s = loop {
        match UnixStream::connect(SOCK) {
            Ok(s) => break s,
            Err(_) if hold(&f)? => return no_watcher(repo),
            Err(_) if start.elapsed() < STOP_TIMEOUT => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => {
                return Err(format!(
                    "{} is locked, but no watcher answers on {SOCK} ({e}); nothing signalled",
                    dir.join(LOCK).display()
                )
                .into());
            }
        }
    };
    if !same_user(&s) {
        return Err(format!("{SOCK} is served by another user; nothing sent").into());
    }
    let pid = pid_text(&mut f);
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
fn no_watcher(repo: &GraphRepo) -> Result<String> {
    let _ = std::fs::remove_file(SOCK);
    delete_working(repo).map_err(|e| format!("no watcher running, but WORKING.jsonl is not deleted: {e}"))?;
    Ok("no watcher running".into())
}
