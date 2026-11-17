//! Unix side of [`crate::platform`] (add-windows-target D1): process groups,
//! signals, inherited pipes, the stop socket, and file modes and owners. The
//! only module of the crate that calls `libc`.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant};

/// Names the supervisor pid in the environment of its worker.
const SUPERVISOR_PID: &str = "GIRAPH_SUPERVISOR_PID";
/// How often a worker checks that its supervisor is alive.
const PARENT_POLL: Duration = Duration::from_millis(100);
/// Names the write end of the phase pipe (worker to supervisor).
const PHASE_FD: &str = "GIRAPH_PHASE_FD";
/// Names the read end of the grant pipe (supervisor to worker).
const GRANT_FD: &str = "GIRAPH_GRANT_FD";
/// Names the readiness pipe of `watch --child`.
const READY_FD: &str = "GIRAPH_READY_FD";
/// The stop socket, relative to the state directory.
const SOCK: &str = "watch.sock";
/// Every variable of the supervisor link. The git runner removes them, so no
/// git child (and no giraph that a git child starts) takes the link of its
/// worker (MINOR 1 of the pre-merge review).
pub const LINK_ENV: &[&str] = &[SUPERVISOR_PID, PHASE_FD, GRANT_FD, READY_FD];
/// Extra arguments of every git child (D2): none on Unix.
pub const GIT_ARGS: &[&str] = &[];

fn euid() -> libc::uid_t {
    // SAFETY: `geteuid` cannot fail.
    unsafe { libc::geteuid() }
}

/// A worker process group: the leader is the child, the group id is its pid.
/// `Drop` ends the group (SIGTERM, grace, SIGKILL) and reaps the leader,
/// unless the group was already ended or released. Nothing else reaps the
/// leader, so an exited leader does not end the ownership (Codex round 5).
pub struct WorkerTree {
    child: Option<Child>,
    pgid: i32,
}

impl WorkerTree {
    /// Spawns `cmd` in a new process group as a supervised worker: the
    /// worker learns the supervisor pid, so [`watch_supervisor`] can watch
    /// for its death.
    pub fn spawn(mut cmd: Command) -> io::Result<WorkerTree> {
        cmd.process_group(0).env(SUPERVISOR_PID, std::process::id().to_string());
        WorkerTree::adopt(cmd.spawn()?)
    }

    /// Spawns the document extractor `cmd` in a new process group
    /// (add-document-ingest D3). Not a supervised worker: the environment
    /// has no link variable, so a giraph inside the extractor does not
    /// watch this process. The group id goes to the extractor slot, so the
    /// signal handler of [`end_extractor_on_signals`] and
    /// [`watch_supervisor`] can end the group when this process ends.
    pub fn spawn_extractor(mut cmd: Command) -> io::Result<WorkerTree> {
        for v in LINK_ENV {
            cmd.env_remove(v);
        }
        cmd.process_group(0);
        // ponytail: a signal between the spawn and the store leaves the
        // extractor without an owner; block signals around the spawn if that
        // window shows up.
        let tree = WorkerTree::adopt(cmd.spawn()?)?;
        EXTRACTOR.store(tree.pgid, Ordering::SeqCst);
        Ok(tree)
    }

    /// The pipes of the leader that the spawn made (`Stdio::piped`).
    pub fn take_pipes(
        &mut self,
    ) -> (
        Option<std::process::ChildStdin>,
        Option<std::process::ChildStdout>,
        Option<std::process::ChildStderr>,
    ) {
        match self.child.as_mut() {
            Some(c) => (c.stdin.take(), c.stdout.take(), c.stderr.take()),
            None => (None, None, None),
        }
    }

    /// Takes ownership of a child that leads its own group already.
    fn adopt(child: Child) -> io::Result<WorkerTree> {
        let pgid = i32::try_from(child.id()).map_err(io::Error::other)?;
        Ok(WorkerTree {
            child: Some(child),
            pgid,
        })
    }

    /// Whether the leader has exited, without reaping it (`WNOWAIT`).
    pub fn leader_exited(&self) -> bool {
        // SAFETY: `siginfo_t` is plain data that `waitid` fills.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: `info` is a valid out pointer; WNOWAIT leaves the child unreaped.
        let r = unsafe {
            libc::waitid(
                libc::P_PID,
                self.pgid as libc::id_t,
                &mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            )
        };
        // SAFETY: `waitid` succeeded, so `info` is initialised.
        r == 0 && unsafe { info.si_pid() } != 0
    }

    /// Whether the group has a live member besides its exited leader.
    /// macOS answers EPERM to a signal for a group of one zombie, so signal 0
    /// is exact there. Linux counts the zombie, so it scans `/proc` for a
    /// member that is not a zombie.
    pub fn alive(&self) -> bool {
        #[cfg(target_os = "linux")]
        if let Ok(dir) = std::fs::read_dir("/proc") {
            return dir.flatten().any(|e| {
                std::fs::read_to_string(e.path().join("stat")).is_ok_and(|stat| live_member(&stat, self.pgid))
            });
        }
        // SAFETY: signal 0 only checks; the unreaped leader pins the group id.
        unsafe { libc::kill(-self.pgid, 0) == 0 }
    }

    /// Leaves the group running and gives up ownership (a started daemon).
    /// Never fails on Unix; the `Result` is the Windows contract.
    pub fn release(mut self) -> io::Result<Child> {
        Ok(self.child.take().expect("group not reaped"))
    }

    /// Ends the group: SIGTERM, up to `grace` for every member to exit (the
    /// worker dies on SIGTERM at once; its git children may need the time
    /// to remove their lock files, Codex M2), then SIGKILL, then the reap.
    /// The leader is reaped last, so the group id stays ours until the
    /// SIGKILL is sent. Returns the leader's status, or `None` when the
    /// group was already ended or released.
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
        while !self.leader_exited() || self.alive() {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            std::thread::sleep(left.min(Duration::from_millis(10)));
        }
        // SAFETY: as above; the leader is still unreaped.
        unsafe { libc::kill(-self.pgid, libc::SIGKILL) };
        let _ = EXTRACTOR.compare_exchange(self.pgid, 0, Ordering::SeqCst, Ordering::SeqCst);
        child.wait().map(Some)
    }
}

impl Drop for WorkerTree {
    fn drop(&mut self) {
        let _ = self.terminate(super::GRACE);
    }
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

/// Worker side of the tree rule (Codex B4): when the supervisor named in the
/// environment is no longer the parent, the worker sends SIGKILL to its own
/// group at once, with no grace, because nobody waits for a graceful end.
/// macOS has no `PR_SET_PDEATHSIG`, so a thread polls `getppid`. A no-op for
/// a process that no supervisor started.
pub fn watch_supervisor() {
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
        // The extractor leads a group of its own (add-document-ingest D3).
        kill_extractor();
        // SAFETY: plain syscall on this process's own group.
        unsafe { libc::kill(0, libc::SIGKILL) };
    });
}

/// The group id of the running document extractor of this process, or 0
/// (add-document-ingest D3). [`WorkerTree::spawn_extractor`] sets it, and
/// the end of that tree clears it.
static EXTRACTOR: AtomicI32 = AtomicI32::new(0);

/// SIGKILL to the extractor group, when one runs. Async-signal-safe.
fn kill_extractor() {
    let g = EXTRACTOR.load(Ordering::SeqCst);
    if g > 0 {
        // SAFETY: plain syscall; `g` is the group of a tree of this process.
        unsafe { libc::kill(-g, libc::SIGKILL) };
    }
}

extern "C" fn on_end_signal(sig: libc::c_int) {
    kill_extractor();
    // SAFETY: `_exit` is async-signal-safe.
    unsafe { libc::_exit(128 + sig) };
}

/// Installs the SIGTERM, SIGINT, SIGHUP, and SIGQUIT handler of a process
/// that runs the document extractor (`giraph docs`, add-document-ingest
/// D3): it kills the extractor group, then exits. No grace: an extractor
/// holds no git lock. SIGHUP covers a closed terminal: the extractor leads
/// its own group, so the terminal does not reach it.
pub fn end_extractor_on_signals() {
    // SAFETY: the handler calls only `kill` and `_exit`, both async-signal-safe.
    unsafe {
        let h = on_end_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        for s in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGQUIT] {
            libc::signal(s, h);
        }
    }
}

/// The command that runs the shell line `line`, as git runs `core.editor`
/// (add-document-ingest D3).
pub fn shell(line: &str) -> Command {
    let mut c = Command::new("/bin/sh");
    c.arg("-c").arg(line);
    c
}

static CANCEL: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    CANCEL.store(true, Ordering::SeqCst);
}

/// Installs the SIGINT, SIGTERM, and SIGHUP handlers that set the
/// process-wide cancel flag, and returns the flag. The watcher stop channel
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

/// The supervisor side of the link to one child (D4), before the spawn: the
/// inbound pipe (the phase pipe of a worker, or the readiness pipe) and, for
/// a worker, the grant pipe. The child inherits its ends by number.
pub struct Link {
    inbound: (io::PipeReader, io::PipeWriter),
    grant: Option<(io::PipeReader, io::PipeWriter)>,
}

impl Link {
    /// The phase pipe and the grant pipe of a supervised worker, named in the
    /// environment of `cmd` ([`link_from_env`]).
    pub fn worker(cmd: &mut Command) -> io::Result<Link> {
        Link::create(cmd, true)
    }

    /// The readiness pipe of `watch --child` alone ([`ready_from_env`]).
    pub fn ready(cmd: &mut Command) -> io::Result<Link> {
        Link::create(cmd, false)
    }

    fn create(cmd: &mut Command, with_grant: bool) -> io::Result<Link> {
        let inbound = io::pipe()?;
        let grant = if with_grant { Some(io::pipe()?) } else { None };
        let pfd = inbound.1.as_raw_fd();
        let gfd = grant.as_ref().map(|(r, _)| r.as_raw_fd());
        cmd.env(if with_grant { PHASE_FD } else { READY_FD }, pfd.to_string());
        if let Some(g) = gfd {
            cmd.env(GRANT_FD, g.to_string());
        }
        // SAFETY: `fcntl` is async-signal-safe; clearing FD_CLOEXEC lets the
        // child's pipe ends cross the exec.
        unsafe {
            cmd.pre_exec(move || {
                libc::fcntl(pfd, libc::F_SETFD, 0);
                if let Some(g) = gfd {
                    libc::fcntl(g, libc::F_SETFD, 0);
                }
                Ok(())
            });
        }
        Ok(Link { inbound, grant })
    }

    /// After the spawn of `child`: closes the ends of the child and returns
    /// the read end of the inbound pipe and, for a worker, the write end of
    /// the grant pipe. The child inherits its ends, so nothing waits here:
    /// `end` and `cancel` bound the connect wait of Windows only.
    pub fn accept(
        self,
        _child: &WorkerTree,
        _end: Option<Instant>,
        _cancel: &AtomicBool,
    ) -> io::Result<(File, Option<File>)> {
        let Link { inbound: (r, w), grant } = self;
        drop(w);
        let grant = grant.map(|(gr, gw)| {
            drop(gr);
            File::from(OwnedFd::from(gw))
        });
        Ok((File::from(OwnedFd::from(r)), grant))
    }
}

/// Takes ownership of an inherited fd named in the environment variable
/// `var`, if it is an open pipe, and marks it close-on-exec so no git child
/// inherits it.
fn inherited_pipe(var: &str) -> Option<File> {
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

/// Worker side of [`Link::worker`]: `None` when no supervisor named a link,
/// else the write end of the phase pipe and the read end of the grant pipe,
/// or an error when the variables name no open pipes (D4 fail closed).
pub fn link_from_env() -> Option<io::Result<(File, File)>> {
    if std::env::var_os(PHASE_FD).is_none() && std::env::var_os(GRANT_FD).is_none() {
        return None;
    }
    Some(
        inherited_pipe(PHASE_FD)
            .zip(inherited_pipe(GRANT_FD))
            .ok_or_else(|| io::Error::other(format!("{PHASE_FD} and {GRANT_FD} name no open pipes"))),
    )
}

/// Worker side of [`Link::ready`]: the write end of the readiness pipe, when
/// the variable names an open pipe.
pub fn ready_from_env() -> Option<File> {
    inherited_pipe(READY_FD)
}

/// Spawns `cmd` as the leader of a new session (`setsid`), so it leaves the
/// terminal of the caller. The tree ends the child's group unless it is
/// released.
pub fn detach(mut cmd: Command) -> io::Result<WorkerTree> {
    // SAFETY: `setsid` is async-signal-safe and touches no parent state.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    WorkerTree::adopt(cmd.spawn()?)
}

/// The user id of the process at the other end of `s`.
fn peer_uid(s: &UnixStream) -> io::Result<libc::uid_t> {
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
            return Err(io::Error::last_os_error());
        }
        Ok(c.uid)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let (mut uid, mut gid) = (0, 0);
        // SAFETY: valid out pointers; the fd is a connected Unix socket.
        if unsafe { libc::getpeereid(s.as_raw_fd(), &mut uid, &mut gid) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(uid)
    }
}

/// The server side of the stop channel (D5): the Unix domain socket
/// `watch.sock` in the state directory, served by a thread of its own.
/// Dropping the value closes the channel: it unlinks the socket, so no
/// client connects after the drop. The caller drops it before it releases
/// `watch.lock` (`stop.tla`, `m-stop-unlock-first.cfg`).
pub struct StopServer {
    sock: PathBuf,
    closed: Arc<AtomicBool>,
}

impl StopServer {
    /// `chdir` into `state_dir`, then binds `watch.sock` by its relative
    /// path, so a deep path cannot pass the `sun_path` limit. The caller
    /// holds `watch.lock`, so no live watcher owns a socket file there: a
    /// stale one goes first. The state directory has mode 0700, so only this
    /// user reaches the socket. A thread accepts the connections and gives
    /// each one whose peer runs as this user to `on_peer`.
    pub fn bind(state_dir: &Path, on_peer: impl FnMut(VerifiedPeer) + Send + 'static) -> io::Result<StopServer> {
        std::env::set_current_dir(state_dir)?;
        let _ = fs::remove_file(SOCK);
        let listener = UnixListener::bind(SOCK)?;
        let closed = Arc::new(AtomicBool::new(false));
        let c = closed.clone();
        // ponytail: not joined. No portable call wakes a blocked `accept`;
        // after the unlink no client reaches the socket, and the thread ends
        // with the process. Upgrade: a self-pipe and `poll`, if a caller ever
        // binds a second server in one process.
        std::thread::spawn(move || super::serve_stop(&c, || accept(&listener), on_peer));
        Ok(StopServer {
            sock: state_dir.join(SOCK),
            closed,
        })
    }
}

/// The next connection on `l` whose peer runs as this user; a connection of
/// another user is closed.
fn accept(l: &UnixListener) -> io::Result<VerifiedPeer> {
    loop {
        let (s, _) = l.accept()?;
        if peer_uid(&s).is_ok_and(|u| u == euid()) {
            return Ok(VerifiedPeer(s));
        }
    }
}

impl Drop for StopServer {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        let _ = fs::remove_file(&self.sock);
    }
}

/// Removes the socket file that a killed watcher left in `state_dir`. The
/// caller holds `watch.lock`, so no live watcher owns it. A stale socket
/// already reads `NotLive`; this keeps the state directory clean.
pub fn remove_stale_stop_channel(state_dir: &Path) {
    let _ = fs::remove_file(state_dir.join(SOCK));
}

/// A connection of the stop channel whose peer runs as this user.
pub struct VerifiedPeer(UnixStream);

impl VerifiedPeer {
    pub fn set_read_timeout(&self, d: Option<Duration>) -> io::Result<()> {
        self.0.set_read_timeout(d)
    }
}

impl Read for VerifiedPeer {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Write for VerifiedPeer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// The client side of the stop channel (D5). Only the holder of
/// `watch.lock` binds `watch.sock`, so a connection proves a live watcher.
pub enum StopClient {
    Live(VerifiedPeer),
    NotLive,
    /// The peer runs as another user; never "live", and never retried.
    OtherUser,
    /// The connect itself failed; never "live".
    Error(String),
}

impl StopClient {
    /// Connects to the stop channel of `state_dir` and checks that the peer
    /// runs as this user. A client cannot `chdir` like the daemon, because
    /// the MCP server has threads. On Linux it connects through
    /// `/proc/self/fd/<fd of the state directory>`. Elsewhere it connects to
    /// the absolute path when that fits, else through a symbolic link to the
    /// state directory inside a new private (0700) `mkdtemp` directory under
    /// the per-user temporary directory. (`connectat` is not exported by the
    /// macOS SDK; implementation finding of N5.)
    pub fn connect(state_dir: &Path) -> StopClient {
        let dir = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(state_dir)
        {
            Ok(d) => d,
            Err(e) => return StopClient::Error(format!("{}: {e}", state_dir.display())),
        };
        match connect(&dir, state_dir) {
            Ok(s) => match peer_uid(&s) {
                Ok(uid) if uid == euid() => StopClient::Live(VerifiedPeer(s)),
                Ok(_) => StopClient::OtherUser,
                Err(e) => StopClient::Error(format!("{SOCK} peer: {e}")),
            },
            Err(e) if matches!(e.raw_os_error(), Some(libc::ENOENT | libc::ECONNREFUSED)) => StopClient::NotLive,
            Err(e) => StopClient::Error(format!("{SOCK}: {e}")),
        }
    }
}

#[cfg(target_os = "linux")]
fn connect(dir: &File, _state_dir: &Path) -> io::Result<UnixStream> {
    UnixStream::connect(format!("/proc/self/fd/{}/{SOCK}", dir.as_raw_fd()))
}

/// Longest socket path, with its NUL: `sun_path` holds 104 bytes on macOS.
#[cfg(not(target_os = "linux"))]
const SUN_PATH: usize = 104;

#[cfg(not(target_os = "linux"))]
fn connect(dir: &File, state_dir: &Path) -> io::Result<UnixStream> {
    let _ = dir;
    let direct = state_dir.join(SOCK);
    if direct.as_os_str().len() < SUN_PATH {
        return UnixStream::connect(direct);
    }
    let tmp = std::env::temp_dir().join("giraph-probe.XXXXXX");
    let mut template = std::ffi::CString::new(tmp.as_os_str().as_encoded_bytes())
        .map_err(io::Error::other)?
        .into_bytes_with_nul();
    // SAFETY: `template` is a writable NUL-terminated buffer; `mkdtemp`
    // replaces the X characters and creates the directory with mode 0700.
    if unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) }.is_null() {
        return Err(io::Error::last_os_error());
    }
    template.pop();
    let short = PathBuf::from(std::ffi::OsString::from(
        String::from_utf8(template).map_err(io::Error::other)?,
    ));
    let link = short.join("s");
    let res = std::os::unix::fs::symlink(state_dir, &link).and_then(|()| UnixStream::connect(link.join(SOCK)));
    let _ = fs::remove_file(&link);
    let _ = fs::remove_dir(&short);
    res
}

/// `d`, created with mode 0700 when missing (its parent must exist).
/// Refuses a directory that is a symbolic link, that another user owns, or
/// that others can open. The one owner of this rule: the state directory
/// and the index store directory (add-mcp-query-server D7) both use it.
pub fn private_dir(d: &Path) -> io::Result<PathBuf> {
    let d = d.to_path_buf();
    match DirBuilder::new().mode(0o700).create(&d) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let m = fs::symlink_metadata(&d)?;
    if !m.is_dir() || m.uid() != euid() || m.mode() & 0o077 != 0 {
        return Err(io::Error::other(format!(
            "{} is not a private directory of this user (mode 0700)",
            d.display()
        )));
    }
    Ok(d)
}

/// Opens `path` with `opts`, `O_NOFOLLOW`, and `O_NONBLOCK` (so a FIFO at
/// the path cannot block the open; a regular file ignores the flag); new
/// files get mode 0600. Never truncates: a truncate of `opts` is cleared,
/// because on Windows it would act before the link check (F-14); a caller
/// that wants an empty file calls `set_len(0)`.
pub fn open_private(path: &Path, opts: &mut OpenOptions) -> io::Result<File> {
    opts.truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

/// Whether `p` is a regular file of this user, without following a symbolic
/// link. An `lstat` error, `NotFound` included, is the error.
pub fn check_owned_file(p: &Path) -> io::Result<bool> {
    let m = fs::symlink_metadata(p)?;
    Ok(m.is_file() && m.uid() == euid())
}

/// The identity of a file: `(dev, ino)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileId(u64, u64);

/// The identity of the open file `f`.
pub fn file_id(f: &File) -> io::Result<FileId> {
    let m = f.metadata()?;
    Ok(FileId(m.dev(), m.ino()))
}

/// The identity of the file at `p`, not of the target of a symbolic link.
pub fn file_id_nofollow(p: &Path) -> io::Result<FileId> {
    let m = fs::symlink_metadata(p)?;
    Ok(FileId(m.dev(), m.ino()))
}

/// `rename(from, to)` that fails when `to` exists (add-embedding-store
/// finding E7).
pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(io::Error::other);
    let (from, to) = (c(from)?, c(to)?);
    // SAFETY: two valid NUL-terminated paths.
    #[cfg(target_os = "macos")]
    let r = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    // SAFETY: two valid NUL-terminated paths, relative to the cwd.
    #[cfg(target_os = "linux")]
    let r = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let r: libc::c_int = {
        let _ = (from, to);
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "no rename without replace here",
        ));
    };
    if r == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Deletes the file at `p`.
pub fn unlink(p: &Path) -> io::Result<()> {
    fs::remove_file(p)
}

/// The peak memory of this process, in bytes. On macOS `ru_maxrss` leaves
/// out compressed pages, so it reads low; the lifetime peak footprint
/// counts them.
#[cfg(all(feature = "embed", target_os = "macos"))]
pub fn peak_rss() -> u64 {
    // SAFETY: `proc_pid_rusage` writes a `rusage_info_v4` into the zeroed
    // struct it gets.
    let mut u: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
    let rc = unsafe {
        libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V4,
            (&raw mut u).cast::<libc::rusage_info_t>(),
        )
    };
    if rc == 0 { u.ri_lifetime_max_phys_footprint } else { 0 }
}

/// The peak resident memory of this process, in bytes.
#[cfg(all(feature = "embed", not(target_os = "macos")))]
pub fn peak_rss() -> u64 {
    // SAFETY: `getrusage` writes into the zeroed struct it gets.
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
    u.ru_maxrss.max(0) as u64 * 1024
}

/// Runs the housekeeping command `cmd` (`git gc --auto`) to its end. Git
/// daemonizes the long part itself, out of the worker group (D15).
pub fn spawn_housekeeping(mut cmd: Command) -> io::Result<()> {
    let out = cmd.stdin(Stdio::null()).output()?;
    if out.status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    )))
}

/// Mode 0755 (a hook file).
pub fn set_executable(p: &Path) -> io::Result<()> {
    fs::set_permissions(p, fs::Permissions::from_mode(0o755))
}

/// The canonical form of `p` (D8).
pub fn canonical(p: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(p)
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
}
