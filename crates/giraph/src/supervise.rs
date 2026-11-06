//! Supervisor (design D10, D12): the one owner of worker process lifetimes.
//!
//! The hook and each watcher cycle run as a child process in a new process
//! group. Every git child of that worker inherits the group. [`Group`] owns
//! that group: on the deadline, on a cancel request, and on every other exit
//! path of the supervisor (an early return, an error, a panic) its `Drop`
//! ends the group: SIGTERM to the group, at most [`GRACE`], then SIGKILL,
//! then the reap. The leader stays unreaped until after the SIGKILL, so the
//! group id cannot be reused by another process before it. When the leader
//! exits first, `run` still ends the group, so no descendant outlives it;
//! an open write section first runs to its end or the write deadline. The
//! kernel then drops the worker's graph lock (`flock`). The supervisor
//! itself runs no git, so it cannot stall.
//!
//! Write sections (revision 7, Codex round 4): a git command that takes a
//! git lock file runs inside [`begin_write`], a request and grant handshake
//! over two inherited pipes. The worker sends `w` on the phase pipe and
//! blocks on the grant pipe; it starts the git command only on `g`, and on
//! `n` or EOF it starts nothing. It sends `c` when the command ends. The
//! supervisor is the one decision point: when it reads `w` it answers `g`
//! iff no cancel is pending and the deadline has not passed, and records
//! the open section in the same step; it reads the cancel flag and the
//! clock at that decision, not before. Otherwise it answers `n`, drops the
//! grant pipe (closed: no later `w` can be granted), and ends the group.
//! So a worker runs a lock-taking git command only inside a section that
//! the supervisor knows of, and the supervisor never kills inside a section
//! before the write deadline ([`WRITE_FACTOR`] x the deadline). Only a write
//! past the write deadline can leave a git lock file; giraph never
//! removes it (D10). Model: `supervise.tla`.
//!
//! Signals (Codex M1): [`cancel_on_signals`] turns SIGINT, SIGTERM, and
//! SIGHUP into the cancel flag, so a signalled supervisor ends its worker
//! group before it exits. A supervisor killed with SIGKILL cannot do that,
//! so each worker watches its parent ([`worker_init`]): when the parent is
//! gone, the worker sends SIGKILL to its own group at once (Codex B4).
//! macOS has no `PR_SET_PDEATHSIG`, so the worker polls `getppid`.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Default hard deadline of one hook run or one watcher cycle.
pub const DEFAULT_DEADLINE: Duration = Duration::from_secs(20);
/// Time between SIGTERM and SIGKILL to a worker group (Codex M2).
pub const GRACE: Duration = Duration::from_secs(2);
/// The write deadline is this many times the deadline (60 s by default).
pub const WRITE_FACTOR: u32 = 3;
/// How often a worker checks that its supervisor is alive.
const PARENT_POLL: Duration = Duration::from_millis(100);
/// Names the supervisor pid in the environment of its worker.
const SUPERVISOR_PID: &str = "GIRAPH_SUPERVISOR_PID";
/// Names the write end of the phase pipe (worker to supervisor).
const PHASE_FD: &str = "GIRAPH_PHASE_FD";
/// Names the read end of the grant pipe (supervisor to worker).
const GRANT_FD: &str = "GIRAPH_GRANT_FD";

/// `CLOCK_MONOTONIC` in milliseconds.
fn now_ms() -> u64 {
    // SAFETY: `ts` is a valid out pointer; CLOCK_MONOTONIC always exists.
    let mut ts: libc::timespec = unsafe { std::mem::zeroed() };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    u64::try_from(ts.tv_sec).unwrap_or(0) * 1000 + u64::try_from(ts.tv_nsec).unwrap_or(0) / 1_000_000
}

/// Takes ownership of an inherited fd named in the environment variable
/// `var`, if it is an open pipe, and marks it close-on-exec so no git child
/// inherits it.
pub(crate) fn inherited_pipe(var: &str) -> Option<File> {
    let fd = std::env::var(var).ok()?.parse::<i32>().ok().filter(|fd| *fd > 2)?;
    // SAFETY: `st` is a valid out pointer; fstat only reads the fd table.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd, &mut st) } != 0 || st.st_mode & libc::S_IFMT != libc::S_IFIFO {
        return None;
    }
    // SAFETY: the parent passed this open pipe fd for this process alone.
    unsafe {
        libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        Some(File::from_raw_fd(fd))
    }
}

/// The deadline: `GIRAPH_DEADLINE_SECS` (whole seconds, at least 1) when
/// set, else [`DEFAULT_DEADLINE`]. An environment variable, because the
/// supervisor must not run git to read a config key.
pub fn deadline() -> Duration {
    std::env::var("GIRAPH_DEADLINE_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|s| *s > 0)
        .map_or(DEFAULT_DEADLINE, Duration::from_secs)
}

static CANCEL: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    CANCEL.store(true, Ordering::SeqCst);
}

/// Installs the SIGINT, SIGTERM, and SIGHUP handlers that set the
/// process-wide cancel flag, and returns the flag. The watcher stop socket
/// sets it too.
pub fn cancel_on_signals() -> &'static AtomicBool {
    // SAFETY: the handler only stores to an atomic, which is async-signal-safe.
    unsafe {
        let h = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        for s in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            libc::signal(s, h);
        }
    }
    &CANCEL
}

#[derive(Debug)]
pub enum Outcome {
    Exited(ExitStatus),
    /// Killed at the deadline, outside a write section: no git lock is left.
    TimedOut,
    /// Killed inside a write section at the write deadline: a git lock file
    /// can be left, which the next git write reports.
    WriteTimedOut,
    Cancelled,
}

/// A worker process group: the leader is the child, the group id is its pid.
/// `Drop` ends the group (SIGTERM, grace, SIGKILL) and reaps the leader,
/// unless the group was already ended or released. Nothing else reaps the
/// leader, so an exited leader does not end the ownership (Codex round 5).
pub struct Group {
    child: Option<Child>,
    pgid: i32,
}

impl Group {
    /// Spawns `cmd` in a new process group as a supervised worker: the
    /// worker learns the supervisor pid, so it can watch for its death.
    pub fn spawn(mut cmd: Command) -> io::Result<Group> {
        cmd.process_group(0).env(SUPERVISOR_PID, std::process::id().to_string());
        Group::adopt(cmd.spawn()?)
    }

    /// Takes ownership of a child that leads its own group already (for
    /// example after `setsid`).
    pub fn adopt(child: Child) -> io::Result<Group> {
        let pgid = i32::try_from(child.id()).map_err(io::Error::other)?;
        Ok(Group {
            child: Some(child),
            pgid,
        })
    }

    /// Leaves the group running and gives up ownership (a started daemon).
    pub fn release(mut self) -> Child {
        self.child.take().expect("group not reaped")
    }

    /// Ends the group: SIGTERM, up to `grace` for every member to exit (the
    /// worker dies on SIGTERM at once; its git children may need the time
    /// to remove their lock files, Codex M2), then SIGKILL, then the reap. The leader is reaped last, so the group id
    /// stays ours until the SIGKILL is sent. Returns the leader's status,
    /// or `None` when the group was already ended or released.
    pub fn terminate(&mut self, grace: Duration) -> io::Result<Option<ExitStatus>> {
        let Some(mut child) = self.child.take() else {
            return Ok(None);
        };
        // SAFETY: plain syscall on the group this value owns; the unreaped
        // leader pins the group id.
        unsafe { libc::kill(-self.pgid, libc::SIGTERM) };
        // ponytail: the worker, and with it its B4 watchdog, dies on SIGTERM.
        // A member that ignores SIGTERM outlives a supervisor that gets
        // SIGKILL during the grace. Upgrade: a watchdog process outside the
        // group, if such a member shows up.
        let end = Instant::now() + grace;
        while !exited_unreaped(self.pgid) || group_alive(self.pgid) {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            std::thread::sleep(left.min(Duration::from_millis(10)));
        }
        // SAFETY: as above; the leader is still unreaped.
        unsafe { libc::kill(-self.pgid, libc::SIGKILL) };
        child.wait().map(Some)
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        let _ = self.terminate(GRACE);
    }
}

/// Whether the child `pid` has exited, without reaping it (`WNOWAIT`).
fn exited_unreaped(pid: i32) -> bool {
    // SAFETY: `siginfo_t` is plain data that `waitid` fills.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is a valid out pointer; WNOWAIT leaves the child unreaped.
    let r = unsafe {
        libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    // SAFETY: `waitid` succeeded, so `info` is initialised.
    r == 0 && unsafe { info.si_pid() } != 0
}

/// Whether a Linux `/proc/<pid>/stat` line is a live (not zombie) member of
/// group `pgid`: `pid (comm) state ppid pgrp …`, where `comm` can hold
/// spaces and `)`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn live_member(stat: &str, pgid: i32) -> bool {
    let mut f = stat.rsplit_once(')').map_or("", |(_, r)| r).split_whitespace();
    let (state, pgrp) = (f.next(), f.nth(1));
    pgrp.and_then(|g| g.parse::<i32>().ok()) == Some(pgid) && !matches!(state, Some("Z" | "X"))
}

/// Whether the group `pgid` has a live member besides its exited leader.
/// macOS answers EPERM to a signal for a group of one zombie, so signal 0 is
/// exact there. Linux counts the zombie, so it scans `/proc` for a member
/// that is not a zombie.
fn group_alive(pgid: i32) -> bool {
    #[cfg(target_os = "linux")]
    if let Ok(dir) = std::fs::read_dir("/proc") {
        return dir
            .flatten()
            .any(|e| std::fs::read_to_string(e.path().join("stat")).is_ok_and(|stat| live_member(&stat, pgid)));
    }
    // SAFETY: signal 0 only checks; the unreaped leader pins the group id.
    unsafe { libc::kill(-pgid, 0) == 0 }
}

/// Runs `cmd` as a [`Group`] until it exits, or until the deadline or
/// `cancel` with no write section open, or until a write section passes the
/// write deadline. A late or cancelled worker group is terminated. Grants
/// write sections (see the module note).
pub fn run(cmd: Command, deadline: Duration, cancel: &AtomicBool) -> io::Result<Outcome> {
    run_with(cmd, deadline, cancel, || {})
}

/// [`run`] with a test seam: `on_request` runs after the supervisor reads a
/// `w` and before it decides on it.
fn run_with(mut cmd: Command, deadline: Duration, cancel: &AtomicBool, on_request: impl Fn()) -> io::Result<Outcome> {
    let (mut phase, phase_w) = std::io::pipe()?;
    let (grant_r, grant_w) = std::io::pipe()?;
    let (pfd, gfd) = (phase_w.as_raw_fd(), grant_r.as_raw_fd());
    let ms = |d: Duration| u64::try_from(d.as_millis()).unwrap_or(u64::MAX);
    let end = now_ms().saturating_add(ms(deadline));
    let write_limit = ms(deadline * WRITE_FACTOR);
    cmd.env(PHASE_FD, pfd.to_string()).env(GRANT_FD, gfd.to_string());
    // SAFETY: `fcntl` is async-signal-safe; clearing FD_CLOEXEC lets the
    // worker's pipe ends cross the exec.
    unsafe {
        cmd.pre_exec(move || {
            libc::fcntl(pfd, libc::F_SETFD, 0);
            libc::fcntl(gfd, libc::F_SETFD, 0);
            Ok(())
        });
    }
    let mut g = Group::spawn(cmd)?;
    drop((phase_w, grant_r));
    // `None` is the closed state: no later request can be granted.
    let mut grant = Some(grant_w);
    // SAFETY: plain fcntl on an fd this function owns.
    unsafe { libc::fcntl(phase.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
    let mut writing_since: Option<u64> = None;
    let mut buf = [0u8; 64];
    loop {
        // Probe first, drain second: a `c` sent just before the exit is read.
        // The leader stays unreaped, so the group stays ours (Codex round 5).
        let exited = exited_unreaped(g.pgid);
        loop {
            match phase.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    for b in &buf[..n] {
                        if *b != b'w' {
                            writing_since = None;
                            continue;
                        }
                        on_request();
                        // The one decision point: grant and record the
                        // section in one step, or refuse and close. Cancel
                        // and the clock are read here, per request (Codex
                        // round 5), not once per loop.
                        let now = now_ms();
                        let ok = !exited && !cancel.load(Ordering::SeqCst) && now < end;
                        match grant.as_ref() {
                            Some(gw) if ok && (&*gw).write_all(b"g").is_ok() => {
                                writing_since = Some(now);
                            }
                            _ => {
                                if let Some(mut gw) = grant.take() {
                                    let _ = gw.write_all(b"n");
                                }
                            }
                        }
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        let now = now_ms();
        let out = match writing_since.map(|t| now.saturating_sub(t) < write_limit) {
            Some(false) => Some(Outcome::WriteTimedOut),
            // D10: no kill inside an open section before the write deadline,
            // also when the leader is gone but its git child is not.
            Some(true) if !exited || group_alive(g.pgid) => None,
            _ if exited => {
                drop(grant.take());
                let status = g.terminate(GRACE)?.expect("run owns the leader");
                return Ok(Outcome::Exited(status));
            }
            _ if cancel.load(Ordering::SeqCst) => Some(Outcome::Cancelled),
            _ if now >= end => Some(Outcome::TimedOut),
            _ => None,
        };
        if let Some(out) = out {
            drop(grant.take());
            g.terminate(GRACE)?;
            return Ok(out);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The phase pipe and the grant pipe of a supervised worker.
static PHASE: OnceLock<Option<(File, File)>> = OnceLock::new();

/// Worker side, first thing in a supervised worker: takes the phase pipe
/// and the grant pipe from the environment, then watches the supervisor.
/// When the supervisor named in the environment is no longer the parent,
/// the worker sends SIGKILL to its own group at once (Codex B4): no grace,
/// because nobody waits for a graceful end. A no-op for a process that no
/// supervisor started.
pub fn worker_init() {
    PHASE.get_or_init(|| Some((inherited_pipe(PHASE_FD)?, inherited_pipe(GRANT_FD)?)));
    let Some(sup) = std::env::var(SUPERVISOR_PID)
        .ok()
        .and_then(|v| v.parse::<libc::pid_t>().ok())
    else {
        return;
    };
    std::thread::spawn(move || {
        // SAFETY: `getppid` cannot fail.
        while unsafe { libc::getppid() } == sup {
            std::thread::sleep(PARENT_POLL);
        }
        // SAFETY: plain syscall on this process's own group.
        unsafe { libc::kill(0, libc::SIGKILL) };
    });
}

/// An open write section; dropping it closes the section.
pub struct Writing(Option<&'static File>);

/// Opens a write section around one git command that takes a git lock file
/// (see the module note): asks the supervisor and blocks for its answer.
/// Fails, and starts nothing, unless the supervisor grants it. A no-op
/// outside a supervised worker.
pub fn begin_write() -> io::Result<Writing> {
    let Some((phase, grant)) = PHASE.get().and_then(Option::as_ref) else {
        return Ok(Writing(None));
    };
    (&*phase).write_all(b"w")?;
    if cfg!(feature = "test-seams")
        && let Some(ms) = std::env::var("GIRAPH_PAUSE_IN_WRITE_MS")
            .ok()
            .and_then(|v| v.parse().ok())
    {
        std::thread::sleep(Duration::from_millis(ms));
    }
    let mut answer = [0u8; 1];
    match (&*grant).read_exact(&mut answer) {
        Ok(()) if answer == *b"g" => Ok(Writing(Some(phase))),
        _ => Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "supervisor refused the git write (deadline or cancel); not started",
        )),
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        if let Some(mut f) = self.0 {
            let _ = f.write_all(b"c");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_member_reads_linux_stat() {
        assert!(live_member("4242 (git) S 4200 4200 4200 0 -1", 4200));
        // A `comm` with spaces and `)`.
        assert!(live_member("4243 (a b) c) R 1 4200 4200 0", 4200));
        assert!(!live_member("4200 (giraph) Z 1 4200 4200 0", 4200));
        assert!(!live_member("4244 (git) S 4200 4300 4300 0", 4200));
        assert!(!live_member("garbage", 4200));
    }

    #[test]
    fn kills_the_whole_group_at_the_deadline() {
        let mut c = Command::new("sh");
        // The grandchild `sleep` would outlive a kill of `sh` alone.
        c.args(["-c", "sleep 987653 & wait"]);
        let start = Instant::now();
        let out = run(c, Duration::from_millis(300), &AtomicBool::new(false)).unwrap();
        assert!(matches!(out, Outcome::TimedOut), "{out:?}");
        assert!(start.elapsed() < Duration::from_secs(4));
        std::thread::sleep(Duration::from_millis(200));
        let left = Command::new("pgrep").args(["-f", "sleep 987653"]).output().unwrap();
        assert!(!left.status.success(), "grandchild survived");
    }

    #[test]
    fn returns_the_exit_status() {
        let mut c = Command::new("sh");
        c.args(["-c", "exit 3"]);
        let out = run(c, Duration::from_secs(5), &AtomicBool::new(false)).unwrap();
        assert!(matches!(out, Outcome::Exited(s) if s.code() == Some(3)), "{out:?}");
    }

    /// A shell worker of the handshake: `pre` before `w`, `mid` between `w`
    /// and the grant read, then `touch <dir>/started` and `post` on `g` only.
    /// The pipes open through `/dev/fd/N`: dash rejects `>&N` for N above 9,
    /// and parallel tests push the pipe fds past 9.
    fn worker(dir: &std::path::Path, pre: &str, mid: &str, post: &str) -> Command {
        let mut c = Command::new("sh");
        c.args([
            "-c",
            &format!(
                "{pre}; printf w >\"/dev/fd/${PHASE_FD}\"; {mid}; \
                 a=$(dd bs=1 count=1 <\"/dev/fd/${GRANT_FD}\" 2>/dev/null); \
                 [ \"$a\" = g ] || exit 9; touch '{}/started'; {post}",
                dir.display()
            ),
        ]);
        c
    }

    /// Codex round 4 race: the request is sent before the deadline, and the
    /// worker reads the grant and runs its git write after it. The granted
    /// write runs to its end; nothing kills it before the write deadline.
    #[test]
    fn granted_write_runs_across_the_deadline() {
        let dir = tempfile::tempdir().unwrap();
        let c = worker(dir.path(), "true", "sleep 0.6", "sleep 0.3; exit 0");
        // Deadline 0.4 s, write deadline 1.2 s: the write ends at about 0.9 s.
        let out = run(c, Duration::from_millis(400), &AtomicBool::new(false)).unwrap();
        assert!(matches!(out, Outcome::Exited(s) if s.success()), "{out:?}");
        assert!(dir.path().join("started").exists());
    }

    /// Cancel pending while the request is in flight: no grant, no git, in
    /// every order of the request and the supervisor's first read.
    #[test]
    fn cancel_during_a_request_starts_no_write() {
        let dir = tempfile::tempdir().unwrap();
        let c = worker(dir.path(), "true", "sleep 0.2", "sleep 5");
        let out = run(c, Duration::from_secs(5), &AtomicBool::new(true)).unwrap();
        assert!(matches!(out, Outcome::Cancelled), "{out:?}");
        std::thread::sleep(Duration::from_millis(400));
        assert!(!dir.path().join("started").exists(), "write started after cancel");
    }

    /// Codex round 5: cancel set after the supervisor reads the request and
    /// before it decides. The decision reads the flag then: `n`, no git.
    #[test]
    fn cancel_between_request_and_decision_refuses() {
        let dir = tempfile::tempdir().unwrap();
        let c = worker(dir.path(), "true", "true", "sleep 5");
        let cancel = AtomicBool::new(false);
        let out = run_with(c, Duration::from_secs(5), &cancel, || {
            cancel.store(true, Ordering::SeqCst)
        })
        .unwrap();
        assert!(matches!(out, Outcome::Cancelled), "{out:?}");
        std::thread::sleep(Duration::from_millis(200));
        assert!(!dir.path().join("started").exists(), "write started after cancel");
    }

    /// Codex round 5: the leader exits and leaves a descendant in its group.
    /// `run` ends the group before it returns.
    #[test]
    fn leader_exit_ends_the_group() {
        let mut c = Command::new("sh");
        c.args(["-c", "sleep 987655 & exit 0"]);
        let start = Instant::now();
        let out = run(c, Duration::from_secs(60), &AtomicBool::new(false)).unwrap();
        assert!(matches!(out, Outcome::Exited(s) if s.success()), "{out:?}");
        // No open section: the group ends at once. The bound is far below the
        // 60 s deadline, so a supervisor that waits it out fails, while a
        // slow, loaded machine does not.
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "run took {:?}",
            start.elapsed()
        );
        std::thread::sleep(Duration::from_millis(200));
        let left = Command::new("pgrep").args(["-f", "sleep 987655"]).output().unwrap();
        let _ = Command::new("pkill").args(["-f", "sleep 987655"]).status();
        assert!(!left.status.success(), "descendant outlived the leader");
    }

    /// D10 after a leader exit: a granted section whose git outlives the
    /// worker runs to its end (or to the write deadline); it is not killed
    /// at once.
    #[test]
    fn leader_exit_respects_an_open_section() {
        let dir = tempfile::tempdir().unwrap();
        let post = format!("(sleep 0.5; touch '{}/done') & exit 0", dir.path().display());
        let c = worker(dir.path(), "true", "true", &post);
        // Deadline 0.3 s, write deadline 0.9 s.
        let out = run(c, Duration::from_millis(300), &AtomicBool::new(false)).unwrap();
        assert!(matches!(out, Outcome::Exited(_) | Outcome::WriteTimedOut), "{out:?}");
        assert!(
            dir.path().join("done").exists(),
            "run returned before the open section ended"
        );
    }

    /// The guard ends the group on an early exit path (here: a panic).
    #[test]
    fn drop_ends_the_group_on_panic() {
        let r = std::panic::catch_unwind(|| {
            let mut c = Command::new("sh");
            c.args(["-c", "sleep 987654 & wait"]);
            let _g = Group::spawn(c).unwrap();
            std::thread::sleep(Duration::from_millis(200));
            panic!("supervisor bug");
        });
        assert!(r.is_err());
        std::thread::sleep(Duration::from_millis(200));
        let left = Command::new("pgrep").args(["-f", "sleep 987654"]).output().unwrap();
        assert!(!left.status.success(), "group survived a panic");
    }
}
