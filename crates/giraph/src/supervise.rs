//! Supervisor (design D10, D12): the one owner of worker process lifetimes.
//!
//! The hook and each watcher cycle run as a child process in a
//! [`WorkerTree`]: the worker and every git child that it starts (on Unix a
//! new process group). The tree owns them: on the deadline, on a cancel
//! request, and on every other exit path of the supervisor (an early return,
//! an error, a panic) its `Drop` ends the tree (on Unix SIGTERM to the
//! group, at most [`GRACE`], then SIGKILL, then the reap; the leader stays
//! unreaped until after the SIGKILL, so the group id cannot be reused by
//! another process before it). When the leader exits first, `run` still
//! ends the tree, so no descendant outlives it; an open write section first
//! runs to its end or the write deadline. The kernel then drops the
//! worker's graph lock. The supervisor itself runs no git, so it cannot
//! stall.
//!
//! Write sections (revision 7, Codex round 4): a git command that takes a
//! git lock file runs inside [`begin_write`], a request and grant handshake
//! over the worker link ([`Link`], add-windows-target D4): a phase stream
//! from the worker and a grant stream to it. The worker sends `w` on the
//! phase stream and blocks on the grant stream; it starts the git command
//! only on `g`, and on `n` or EOF it starts nothing. It sends `c` when the
//! command ends. A reader thread of the supervisor moves each phase byte
//! into a channel, which `run` drains without blocking. The supervisor is
//! the one decision point: when it reads `w` it answers `g` iff no cancel is
//! pending and the deadline has not passed, and records the open section in
//! the same step; it reads the cancel flag and the clock at that decision,
//! not before. Otherwise it answers `n`, drops the grant stream (closed: no
//! later `w` can be granted), and ends the tree. So a worker runs a
//! lock-taking git command only inside a section that the supervisor knows
//! of, and the supervisor never kills inside a section before the write
//! deadline ([`WRITE_FACTOR`] x the deadline). Only a write past the write
//! deadline can leave a git lock file; giraph never removes it (D10).
//! Model: `supervise.tla`.
//!
//! Fail closed (add-windows-target D4, F-02): a process that calls
//! [`worker_init`] while its environment names a link is a supervised
//! worker. When that link does not open, every [`begin_write`] fails and
//! starts nothing. Only [`worker_init`] reads the environment: a process
//! that never calls it (a giraph that a git child starts) treats
//! `begin_write` as a no-op, and the git runner removes the link variables
//! from every git child ([`platform::LINK_ENV`]).
//!
//! Signals (Codex M1): [`cancel_on_signals`] turns SIGINT, SIGTERM, and
//! SIGHUP into the cancel flag, so a signalled supervisor ends its worker
//! tree before it exits. A supervisor killed with SIGKILL cannot do that,
//! so each worker watches its parent ([`worker_init`],
//! [`platform::watch_supervisor`]): when the parent is gone, the worker
//! sends SIGKILL to its own group at once (Codex B4).

use std::fs::File;
use std::io::{self, Read, Write};
use std::process::{Command, ExitStatus};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::platform::{self, Link, WorkerTree};
pub use crate::platform::{GRACE, cancel_on_signals};

/// Default hard deadline of one hook run or one watcher cycle.
pub const DEFAULT_DEADLINE: Duration = Duration::from_secs(20);
/// The write deadline is this many times the deadline (60 s by default).
pub const WRITE_FACTOR: u32 = 3;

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

/// Reads `r` on a thread of its own and sends each byte into the returned
/// channel (D4). The thread ends at end-of-file or at an error, which drops
/// the sender, so the channel then reports `Disconnected`.
pub(crate) fn read_bytes(mut r: File) -> mpsc::Receiver<u8> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = [0u8; 64];
        loop {
            match r.read(&mut buf) {
                Ok(0) => return,
                Ok(n) => {
                    if buf[..n].iter().any(|b| tx.send(*b).is_err()) {
                        return;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return,
            }
        }
    });
    rx
}

/// Runs `cmd` as a [`WorkerTree`] until it exits, or until the deadline or
/// `cancel` with no write section open, or until a write section passes the
/// write deadline. A late or cancelled worker tree is terminated. Grants
/// write sections (see the module note).
pub fn run(cmd: Command, deadline: Duration, cancel: &AtomicBool) -> io::Result<Outcome> {
    run_with(cmd, deadline, cancel, || {})
}

/// [`run`] with a test seam: `on_request` runs after the supervisor reads a
/// `w` and before it decides on it.
fn run_with(mut cmd: Command, deadline: Duration, cancel: &AtomicBool, on_request: impl Fn()) -> io::Result<Outcome> {
    let link = Link::worker(&mut cmd)?;
    // `None`: the deadline is past the end of the clock, so it never comes.
    let end = Instant::now().checked_add(deadline);
    let write_limit = deadline * WRITE_FACTOR;
    let mut g = WorkerTree::spawn(cmd)?;
    // The connect wait ends at the leader exit, the deadline, or a cancel;
    // the loop below then decides with no link.
    let (phase, grant) = link.accept(&g, end, cancel)?;
    let phase = read_bytes(phase);
    // `None` is the closed state: no later request can be granted.
    let mut grant = grant;
    let mut writing_since: Option<Instant> = None;
    loop {
        // Probe first, drain second, so a byte that reached the channel
        // before the exit is read in this pass. A byte can still be in the
        // pipe and not yet in the channel (the reader thread moves it). That
        // is benign: a late `w` of a dead leader is refused (`exited`), and
        // a late `c` only leaves `writing_since` set, which delays the
        // return while `alive()` is true and never past the write deadline.
        // The leader stays unreaped, so the tree stays ours (Codex round 5).
        let exited = g.leader_exited();
        // `Empty` or `Disconnected` (end-of-file): nothing more to read now.
        while let Ok(b) = phase.try_recv() {
            if b != b'w' {
                writing_since = None;
                continue;
            }
            on_request();
            // The one decision point: grant and record the section in one
            // step, or refuse and close. Cancel and the clock are read here,
            // per request (Codex round 5), not once per loop.
            let now = Instant::now();
            let ok = !exited && !cancel.load(Ordering::SeqCst) && end.is_none_or(|e| now < e);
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
        let now = Instant::now();
        let out = match writing_since.map(|t| now.duration_since(t) < write_limit) {
            Some(false) => Some(Outcome::WriteTimedOut),
            // D10: no kill inside an open section before the write deadline,
            // also when the leader is gone but its git child is not.
            Some(true) if !exited || g.alive() => None,
            _ if exited => {
                drop(grant.take());
                let status = g.terminate(GRACE)?.expect("run owns the leader");
                return Ok(Outcome::Exited(status));
            }
            _ if cancel.load(Ordering::SeqCst) => Some(Outcome::Cancelled),
            _ if end.is_some_and(|e| now >= e) => Some(Outcome::TimedOut),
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

/// The link of this process to its supervisor: `None` outside a supervised
/// worker, an error when the environment names a link that did not open.
static PHASE: OnceLock<Option<io::Result<(File, File)>>> = OnceLock::new();

/// Worker side, first thing in a supervised worker: takes the link from the
/// environment, then watches the supervisor
/// ([`platform::watch_supervisor`]). The one place that decides
/// "supervised". A no-op for a process that no supervisor started.
pub fn worker_init() {
    PHASE.get_or_init(platform::link_from_env);
    platform::watch_supervisor();
}

/// An open write section; dropping it closes the section.
pub struct Writing(Option<&'static File>);

/// Opens a write section around one git command that takes a git lock file
/// (see the module note): asks the supervisor and blocks for its answer.
/// Fails, and starts nothing, unless the supervisor grants it, also when
/// the link of a supervised worker did not open. A no-op outside a
/// supervised worker, and in a process that never called [`worker_init`].
pub fn begin_write() -> io::Result<Writing> {
    begin_on(PHASE.get().and_then(Option::as_ref))
}

/// [`begin_write`] over `link`, the link of this process.
fn begin_on(link: Option<&'static io::Result<(File, File)>>) -> io::Result<Writing> {
    let (phase, grant) = match link {
        None => return Ok(Writing(None)),
        Some(Ok((phase, grant))) => (phase, grant),
        Some(Err(e)) => {
            return Err(io::Error::other(format!(
                "the supervisor link did not open ({e}); git write not started"
            )));
        }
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
pub(crate) mod tests {
    use std::path::Path;
    use std::process::Stdio;

    use super::*;

    /// The steps of the self-exec worker ([`worker_helper`]).
    const STEPS: &str = "GIRAPH_TEST_STEPS";
    /// The steps of the process that a `spawn` step starts.
    const CHILD_STEPS: &str = "GIRAPH_TEST_CHILD_STEPS";

    /// The test binary itself as a worker that runs `steps`, `;`-separated
    /// (see [`worker_helper`]). `child` are the steps of the process that a
    /// `spawn` step starts. No `sh`, so the tests run on every platform.
    pub(crate) fn helper(steps: &str, child: &str) -> Command {
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args(["--exact", "supervise::tests::worker_helper", "--ignored"])
            .env(STEPS, steps)
            .env(CHILD_STEPS, child)
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        c
    }

    /// Waits at most 20 s for the file `p`.
    pub(crate) fn wait_for(p: &Path) {
        let end = Instant::now() + Duration::from_secs(20);
        while !p.exists() {
            assert!(Instant::now() < end, "{} did not appear", p.display());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn at(d: &Path, n: &str) -> String {
        d.join(n).display().to_string()
    }

    /// The worker of the self-exec tests. Steps: `init` ([`worker_init`]),
    /// `sleep:<ms>`, `touch:<path>`, `wait:<path>`, `write` (a granted
    /// [`begin_write`], else exit 9), `end` (closes the section), `deny` (a
    /// refused `begin_write`), `free` (a `begin_write` that is a no-op),
    /// `spawn` (the `child` steps, not waited for), `exit:<code>` (no
    /// destructors, so no `c`).
    #[test]
    #[ignore = "the worker of the self-exec tests; runs only through `helper`"]
    fn worker_helper() {
        let Ok(steps) = std::env::var(STEPS) else { return };
        let mut section = None;
        for step in steps.split(';') {
            let (op, arg) = step.split_once(':').unwrap_or((step, ""));
            match op {
                "init" => worker_init(),
                "sleep" => std::thread::sleep(Duration::from_millis(arg.parse().unwrap())),
                "touch" => drop(File::create(arg).unwrap()),
                "wait" => wait_for(Path::new(arg)),
                "write" => match begin_write() {
                    Ok(w) => section = Some(w),
                    Err(_) => std::process::exit(9),
                },
                "end" => section = None,
                "deny" => assert!(begin_write().is_err(), "a write was granted"),
                "free" => assert!(
                    matches!(begin_write(), Ok(Writing(None))),
                    "begin_write was not a no-op"
                ),
                "spawn" => drop(
                    helper(&std::env::var(CHILD_STEPS).unwrap(), "")
                        .stderr(Stdio::null())
                        .spawn()
                        .unwrap(),
                ),
                "exit" => std::process::exit(arg.parse().unwrap()),
                _ => panic!("unknown step {op}"),
            }
        }
        drop(section);
    }

    /// The steps of a grandchild that touches `gc` at its start and
    /// `survived` after `ms`.
    fn grandchild(d: &Path, ms: u32) -> String {
        format!("touch:{};sleep:{ms};touch:{}", at(d, "gc"), at(d, "survived"))
    }

    #[test]
    fn kills_the_whole_tree_at_the_deadline() {
        let d = tempfile::tempdir().unwrap();
        // The grandchild would outlive a kill of the worker alone.
        let steps = format!("init;spawn;wait:{};sleep:60000", at(d.path(), "gc"));
        let start = Instant::now();
        let out = run(
            helper(&steps, &grandchild(d.path(), 5000)),
            Duration::from_secs(3),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(matches!(out, Outcome::TimedOut), "{out:?}");
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(
            d.path().join("gc").exists(),
            "the grandchild did not start before the deadline"
        );
        std::thread::sleep(Duration::from_millis(5500));
        assert!(!d.path().join("survived").exists(), "grandchild survived");
    }

    #[test]
    fn returns_the_exit_status() {
        let out = run(
            helper("init;exit:3", ""),
            Duration::from_secs(20),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(matches!(out, Outcome::Exited(s) if s.code() == Some(3)), "{out:?}");
    }

    /// Codex round 4 race: the request is sent before the deadline, and the
    /// worker reads the grant and runs its git write after it. The granted
    /// write runs to its end; nothing kills it before the write deadline.
    #[test]
    fn granted_write_runs_across_the_deadline() {
        let d = tempfile::tempdir().unwrap();
        // The worker exits inside its section, as a git write that ends the
        // worker would: a `c` before the exit would race the deadline check.
        let mut c = helper(
            &format!("init;write;touch:{};sleep:500;exit:0", at(d.path(), "started")),
            "",
        );
        // Deadline 3 s (room for a slow start of the worker under Wine),
        // write deadline 9 s: the grant is read after 3.5 s, the write ends
        // 0.5 s later.
        c.env("GIRAPH_PAUSE_IN_WRITE_MS", "3500");
        let out = run(c, Duration::from_secs(3), &AtomicBool::new(false)).unwrap();
        assert!(matches!(out, Outcome::Exited(s) if s.success()), "{out:?}");
        assert!(d.path().join("started").exists());
    }

    /// Cancel pending while the request is in flight: no grant, no git, in
    /// every order of the request and the supervisor's first read.
    #[test]
    fn cancel_during_a_request_starts_no_write() {
        let d = tempfile::tempdir().unwrap();
        let mut c = helper(&format!("init;write;touch:{};sleep:5000", at(d.path(), "started")), "");
        c.env("GIRAPH_PAUSE_IN_WRITE_MS", "200");
        let out = run(c, Duration::from_secs(20), &AtomicBool::new(true)).unwrap();
        assert!(matches!(out, Outcome::Cancelled), "{out:?}");
        std::thread::sleep(Duration::from_millis(400));
        assert!(!d.path().join("started").exists(), "write started after cancel");
    }

    /// Codex round 5: cancel set after the supervisor reads the request and
    /// before it decides. The decision reads the flag then: `n`, no git.
    #[test]
    fn cancel_between_request_and_decision_refuses() {
        let d = tempfile::tempdir().unwrap();
        let c = helper(&format!("init;write;touch:{};sleep:5000", at(d.path(), "started")), "");
        let cancel = AtomicBool::new(false);
        let out = run_with(c, Duration::from_secs(20), &cancel, || {
            cancel.store(true, Ordering::SeqCst)
        })
        .unwrap();
        assert!(matches!(out, Outcome::Cancelled), "{out:?}");
        std::thread::sleep(Duration::from_millis(200));
        assert!(!d.path().join("started").exists(), "write started after cancel");
    }

    /// Codex round 5: the leader exits and leaves a descendant in its tree.
    /// `run` ends the tree before it returns.
    #[test]
    fn leader_exit_ends_the_tree() {
        let d = tempfile::tempdir().unwrap();
        let steps = format!("init;spawn;wait:{};exit:0", at(d.path(), "gc"));
        let start = Instant::now();
        let out = run(
            helper(&steps, &grandchild(d.path(), 3000)),
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(matches!(out, Outcome::Exited(s) if s.success()), "{out:?}");
        // No open section: the tree ends at once. The bound is far below the
        // 60 s deadline, so a supervisor that waits it out fails, while a
        // slow, loaded machine does not.
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "run took {:?}",
            start.elapsed()
        );
        std::thread::sleep(Duration::from_millis(3500));
        assert!(!d.path().join("survived").exists(), "descendant outlived the leader");
    }

    /// D10 after a leader exit: a granted section whose git outlives the
    /// worker runs to its end (or to the write deadline); it is not killed
    /// at once.
    #[test]
    fn leader_exit_respects_an_open_section() {
        let d = tempfile::tempdir().unwrap();
        let child = format!("sleep:500;touch:{}", at(d.path(), "done"));
        // Deadline 5 s (room for a slow start), write deadline 15 s.
        let out = run(
            helper("init;write;spawn;exit:0", &child),
            Duration::from_secs(5),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(matches!(out, Outcome::Exited(_) | Outcome::WriteTimedOut), "{out:?}");
        assert!(
            d.path().join("done").exists(),
            "run returned before the open section ended"
        );
    }

    /// D4, F-02: a worker whose link variables name no open link refuses
    /// every write.
    #[test]
    fn a_worker_whose_link_does_not_open_fails_closed() {
        let st = helper("init;deny;deny", "")
            .env("GIRAPH_PHASE_FD", "1000")
            .env("GIRAPH_GRANT_FD", "1001")
            .env("GIRAPH_LINK", r"\\.\pipe\giraph-no-such-link")
            .status()
            .unwrap();
        assert!(st.success(), "the worker wrote with no link");
        // No link variable: not a supervised worker, so a no-op.
        assert!(begin_on(None).is_ok());
    }

    /// MINOR 1: a process that inherited the link variables but never called
    /// [`worker_init`] (a giraph that a git child starts) is not a worker.
    #[test]
    fn begin_write_without_worker_init_is_a_no_op() {
        let st = helper("free;free", "")
            .env("GIRAPH_PHASE_FD", "1000")
            .env("GIRAPH_GRANT_FD", "1001")
            .env("GIRAPH_LINK", r"\\.\pipe\giraph-no-such-link")
            .status()
            .unwrap();
        assert!(st.success(), "begin_write read the environment");
    }

    /// The guard ends the tree on an early exit path (here: a panic).
    #[test]
    fn drop_ends_the_tree_on_panic() {
        let d = tempfile::tempdir().unwrap();
        let steps = format!("spawn;wait:{};sleep:60000", at(d.path(), "gc"));
        let r = std::panic::catch_unwind(|| {
            let _g = WorkerTree::spawn(helper(&steps, &grandchild(d.path(), 3000))).unwrap();
            wait_for(&d.path().join("gc"));
            panic!("supervisor bug");
        });
        assert!(r.is_err());
        std::thread::sleep(Duration::from_millis(3500));
        assert!(!d.path().join("survived").exists(), "tree survived a panic");
    }
}
