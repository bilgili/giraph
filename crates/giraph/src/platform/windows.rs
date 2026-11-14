//! Windows side of [`crate::platform`] (add-windows-target D1): Job Objects,
//! console control events, named pipes, and security descriptors. The only
//! module of the crate that calls `windows-sys`. The comments `m-…` name the
//! TLC mutant (`openspec/changes/add-windows-target/*.cfg`) that shows the
//! guard to be necessary (`review.md`).

use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Once, OnceLock, mpsc};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_BROKEN_PIPE, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED,
    ERROR_SHARING_VIOLATION, HANDLE, INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows_sys::Win32::Security::{
    ACE_HEADER, DACL_SECURITY_INFORMATION, GetAce, GetLengthSid, GetSecurityDescriptorControl, GetTokenInformation,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, RevertToSelf, SE_DACL_PROTECTED, SECURITY_ATTRIBUTES,
    TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, DELETE, DeleteFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_ATTRIBUTE_TAG_INFO, FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    FILE_DISPOSITION_INFO_EX, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_ID_INFO, FILE_READ_ATTRIBUTES, FileAttributeTagInfo, FileDispositionInfoEx, FileIdInfo,
    GetFileInformationByHandleEx, MoveFileExW, PIPE_ACCESS_DUPLEX, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND,
    READ_CONTROL, SECURITY_IDENTIFICATION, SetFileInformationByHandle,
};
use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, SetConsoleCtrlHandler};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::IO::CancelSynchronousIo;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, ImpersonateNamedPipeClient, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT, PeekNamedPipe, WaitNamedPipeW,
};
use windows_sys::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CREATE_SUSPENDED, GetCurrentProcess,
    GetCurrentThread, OpenProcessToken, OpenThread, OpenThreadToken, ResumeThread, THREAD_SUSPEND_RESUME,
    WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETHUNGAPPTIMEOUT, SystemParametersInfoW};

/// Names the base of the two pipes of a worker link (D4).
const LINK: &str = "GIRAPH_LINK";
/// Names the base of the readiness pipe of `watch --child` (D4, D6).
const READY: &str = "GIRAPH_READY";
/// How long [`Link::accept`] waits for the child to open its pipes. A worker
/// opens them first thing ([`crate::supervise::worker_init`]).
const CONNECT_LIMIT: Duration = Duration::from_secs(5);
/// `IsReparseTagNameSurrogate`: a symbolic link or a junction (D7).
const NAME_SURROGATE: u32 = 0x2000_0000;
/// `S-1-5-18`, `NT AUTHORITY\SYSTEM`, as a binary SID.
const SYSTEM: &[u8] = &[1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
/// `S-1-5-32-544`, `BUILTIN\Administrators`, as a binary SID.
const ADMINS: &[u8] = &[1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0];

fn check(ok: i32) -> io::Result<()> {
    if ok != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn owned(h: HANDLE) -> io::Result<OwnedHandle> {
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a valid handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(h) })
}

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn is_os(e: &io::Error, code: u32) -> bool {
    e.raw_os_error() == Some(code as i32)
}

/// The bytes of the SID at `sid`, or none for a null pointer.
///
/// # Safety
/// `sid` is null or points to a valid SID.
unsafe fn sid_bytes(sid: PSID) -> Vec<u8> {
    if sid.is_null() {
        return Vec::new();
    }
    // SAFETY: a valid SID of `GetLengthSid` bytes (caller).
    unsafe { std::slice::from_raw_parts(sid.cast::<u8>(), GetLengthSid(sid) as usize).to_vec() }
}

/// The user SID of the token `t`.
fn token_sid(t: &OwnedHandle) -> io::Result<Vec<u8>> {
    let mut len = 0;
    // SAFETY: a size query; the call fails and sets `len`.
    unsafe { GetTokenInformation(t.as_raw_handle(), TokenUser, null_mut(), 0, &mut len) };
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: `buf` holds `len` bytes, aligned for TOKEN_USER.
    check(unsafe { GetTokenInformation(t.as_raw_handle(), TokenUser, buf.as_mut_ptr().cast(), len, &mut len) })?;
    // SAFETY: the call filled a TOKEN_USER whose SID points into `buf`.
    Ok(unsafe { sid_bytes((*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid) })
}

/// The user SID of this process.
fn own_sid() -> &'static [u8] {
    static SID: OnceLock<Vec<u8>> = OnceLock::new();
    SID.get_or_init(|| {
        let mut t = null_mut();
        // SAFETY: the pseudo handle of this process; `t` is a valid out pointer.
        check(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t) })
            .and_then(|()| token_sid(&owned(t)?))
            .expect("the token of this process")
    })
}

/// `S-1-…` text of a binary SID.
fn sid_string(s: &[u8]) -> String {
    let auth = s[2..8].iter().fold(0u64, |a, b| a << 8 | u64::from(*b));
    s[8..].chunks(4).fold(format!("S-{}-{auth}", s[0]), |acc, c| {
        format!("{acc}-{}", u32::from_le_bytes(c.try_into().expect("4 bytes")))
    })
}

/// The security descriptor of D7: owner the user, a protected DACL with full
/// access for the user, `SYSTEM`, and `Administrators`, inherited by files
/// and directories (OI, CI). Pipes use it too (D4, D5): the default pipe DACL
/// lets Everyone read.
fn private_sa() -> SECURITY_ATTRIBUTES {
    static SD: OnceLock<usize> = OnceLock::new();
    let sd = *SD.get_or_init(|| {
        let me = sid_string(own_sid());
        let sddl = wide(format!("O:{me}D:P(A;OICI;FA;;;{me})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"));
        let mut sd = null_mut();
        // SAFETY: a valid SDDL string; the descriptor lives for the process.
        check(unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut sd, null_mut()) })
            .expect("the private security descriptor");
        sd as usize
    });
    // m-tree-inherit, D4: no handle that giraph makes is inheritable.
    SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd as PSECURITY_DESCRIPTOR,
        bInheritHandle: 0,
    }
}

/// The owner and the DACL of an open object.
struct Security {
    owner: Vec<u8>,
    protected: bool,
    /// The SIDs of the allow entries (inherit-only too); a type that is not
    /// a plain allow or a deny entry gives an empty SID. `None`: null DACL.
    allowed: Option<Vec<Vec<u8>>>,
}

fn security(h: &impl AsRawHandle) -> io::Result<Security> {
    let (mut owner, mut dacl, mut sd) = (null_mut(), null_mut(), null_mut());
    // SAFETY: valid out pointers; the handle has READ_CONTROL.
    let r = unsafe {
        GetSecurityInfo(
            h.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut sd,
        )
    };
    if r != 0 {
        return Err(io::Error::from_raw_os_error(r as i32));
    }
    let (mut control, mut rev) = (0, 0);
    // SAFETY: `sd` is the descriptor that the call allocated; `owner` and
    // `dacl` point into it, and it is freed after the last read.
    let res = unsafe {
        check(GetSecurityDescriptorControl(sd, &mut control, &mut rev)).map(|()| Security {
            owner: sid_bytes(owner),
            protected: control & SE_DACL_PROTECTED != 0,
            allowed: (!dacl.is_null()).then(|| {
                (0..u32::from((*dacl).AceCount))
                    .filter_map(|i| {
                        let mut ace = null_mut();
                        if GetAce(dacl, i, &mut ace) == 0 {
                            return Some(Vec::new());
                        }
                        // Allow (0): the SID follows the header and the mask.
                        // Deny (1, 6, 10, 12): ignored (F-14). Else refused.
                        match (*ace.cast::<ACE_HEADER>()).AceType {
                            0 => Some(sid_bytes(ace.cast::<u8>().add(8).cast())),
                            1 | 6 | 10 | 12 => None,
                            _ => Some(Vec::new()),
                        }
                    })
                    .collect()
            }),
        })
    };
    // SAFETY: allocated by GetSecurityInfo, freed once.
    unsafe { LocalFree(sd) };
    res
}

fn attr_tag(f: &File) -> io::Result<FILE_ATTRIBUTE_TAG_INFO> {
    let mut t = FILE_ATTRIBUTE_TAG_INFO {
        FileAttributes: 0,
        ReparseTag: 0,
    };
    // SAFETY: `t` is a valid buffer of its size.
    check(unsafe {
        GetFileInformationByHandleEx(
            f.as_raw_handle(),
            FileAttributeTagInfo,
            (&raw mut t).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    })?;
    Ok(t)
}

/// A symbolic link or a junction; other reparse points (cloud placeholders)
/// are not links (D7, F-14).
fn name_surrogate(t: &FILE_ATTRIBUTE_TAG_INFO) -> bool {
    t.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 && t.ReparseTag & NAME_SURROGATE != 0
}

/// Opens `p` itself, not the target of a link, for its metadata only.
fn open_meta(p: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(p)
}

/// A worker and every process that it starts: a Job Object (D2). `Drop`
/// ends the job, unless it was already ended or released. The open process
/// handle of the leader keeps its pid from reuse.
pub struct WorkerTree {
    child: Option<Child>,
    job: Option<OwnedHandle>,
    pid: u32,
}

impl WorkerTree {
    /// Spawns `cmd` as a supervised worker in a job of its own (D2).
    pub fn spawn(cmd: Command) -> io::Result<WorkerTree> {
        WorkerTree::start(cmd, false)
    }

    /// D2 steps 1 to 4; `breakaway` adds `CREATE_BREAKAWAY_FROM_JOB` and its
    /// fallback (D6).
    fn start(mut cmd: Command, breakaway: bool) -> io::Result<WorkerTree> {
        // m-tree-inherit: unnamed, with no SECURITY_ATTRIBUTES, so the handle
        // is not inheritable and no member keeps the job open.
        // SAFETY: plain call; the handle is owned below.
        let job = owned(unsafe { CreateJobObjectW(null(), null()) })?;
        // m-nokill, m-tree-nokill: the kernel ends the tree when the last
        // job handle closes, so when the supervisor dies.
        set_kill_on_close(&job, true)?;
        // m-tree-plainspawn: suspended, so the child starts nothing before
        // the assign. m-sharedconsole: CREATE_NO_WINDOW gives the tree a
        // hidden console of its own (F-03).
        let flags = CREATE_SUSPENDED | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW;
        let extra = if breakaway { CREATE_BREAKAWAY_FROM_JOB } else { 0 };
        let mut child = match cmd.creation_flags(flags | extra).spawn() {
            Err(e) if breakaway && is_os(&e, ERROR_ACCESS_DENIED) => {
                eprintln!(
                    "giraph: warning: the job of this terminal does not allow breakaway; \
                     the watcher ends when that job ends (for example when the terminal closes)"
                );
                cmd.creation_flags(flags).spawn()?
            }
            r => r?,
        };
        // SAFETY: two valid handles that this function owns.
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
            let e = io::Error::last_os_error();
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        let tree = WorkerTree {
            pid: child.id(),
            child: Some(child),
            job: Some(job),
        };
        // On an error `Drop` ends the job.
        resume_threads(tree.pid)?;
        Ok(tree)
    }

    /// Whether the leader has exited; the handle stays open (D2).
    pub fn leader_exited(&self) -> bool {
        self.child.as_ref().is_none_or(|c| {
            // SAFETY: a valid process handle; a zero timeout only checks.
            unsafe { WaitForSingleObject(c.as_raw_handle(), 0) == WAIT_OBJECT_0 }
        })
    }

    /// Whether the job has a live member; an exited leader does not count.
    pub fn alive(&self) -> bool {
        let Some(job) = &self.job else { return false };
        // SAFETY: plain data that the call fills.
        let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: `info` is a valid buffer of its size.
        let ok = unsafe {
            QueryInformationJobObject(
                job.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast(),
                size_of_val(&info) as u32,
                null_mut(),
            )
        };
        ok != 0 && info.ActiveProcesses > 0
    }

    /// Leaves the tree running and gives up ownership (a started daemon).
    pub fn release(mut self) -> Child {
        if let Some(job) = self.job.take() {
            // m-tree-release: clear kill-on-close before the handle closes,
            // or the close ends the daemon. A job of this process always
            // takes the call; if it ever fails, the daemon ends with the job.
            let _ = set_kill_on_close(&job, false);
        }
        self.child.take().expect("tree not ended")
    }

    /// Ends the tree: `TerminateJobObject`, then the wait for the leader.
    /// No grace on Windows (D2, F-03): no console event reaches the hidden
    /// console of the tree, and the grace carries no safety property.
    pub fn terminate(&mut self, _grace: Duration) -> io::Result<Option<ExitStatus>> {
        let Some(mut child) = self.child.take() else {
            return Ok(None);
        };
        if let Some(job) = &self.job {
            // SAFETY: a valid job handle that this value owns.
            check(unsafe { TerminateJobObject(job.as_raw_handle(), 1) })?;
        }
        child.wait().map(Some)
    }
}

impl Drop for WorkerTree {
    fn drop(&mut self) {
        let _ = self.terminate(crate::supervise::GRACE);
    }
}

fn set_kill_on_close(job: &OwnedHandle, on: bool) -> io::Result<()> {
    // SAFETY: plain data.
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    if on {
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    }
    // SAFETY: `info` is a valid buffer of its size.
    check(unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        )
    })
}

/// D2 step 4: resumes every thread of `pid`; fails when there is none.
// ponytail: a Toolhelp scan, because `ChildExt::main_thread_handle` is
// stable only since Rust 1.100. After a toolchain raise to >= 1.100, call
// `ResumeThread(child.main_thread_handle())` instead (F-10).
fn resume_threads(pid: u32) -> io::Result<()> {
    // SAFETY: plain call; the snapshot handle is owned below.
    let snap = owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) })?;
    // SAFETY: plain data.
    let mut e: THREADENTRY32 = unsafe { std::mem::zeroed() };
    e.dwSize = size_of::<THREADENTRY32>() as u32;
    let mut n = 0;
    // SAFETY: `e` is a valid THREADENTRY32 with its size set.
    let mut more = unsafe { Thread32First(snap.as_raw_handle(), &mut e) } != 0;
    while more {
        if e.th32OwnerProcessID == pid {
            // SAFETY: plain call; the handle is owned below.
            let t = owned(unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, e.th32ThreadID) })?;
            // SAFETY: a valid thread handle with THREAD_SUSPEND_RESUME.
            if unsafe { ResumeThread(t.as_raw_handle()) } == u32::MAX {
                return Err(io::Error::last_os_error());
            }
            n += 1;
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snap.as_raw_handle(), &mut e) } != 0;
    }
    if n == 0 {
        return Err(io::Error::other("no thread of the worker to resume"));
    }
    Ok(())
}

/// No watchdog on Windows: the kill-on-close limit of the job ends the tree
/// when the supervisor dies (D2).
pub fn watch_supervisor() {}

static CANCEL: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn on_ctrl(ctrl: u32) -> i32 {
    if !matches!(ctrl, CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT) {
        return 0;
    }
    CANCEL.store(true, Ordering::SeqCst);
    if ctrl == CTRL_CLOSE_EVENT {
        // Windows ends the process when this returns, or at the hang
        // timeout. Wait at most the timeout less 1 s; when `run` returns
        // first, the exit of `main` ends the process and this wait with it,
        // so no "done" report is needed (D3, F-04, m-close).
        let mut ms = 0u32;
        // SAFETY: `ms` is a valid u32 out pointer for this action.
        let ok = unsafe { SystemParametersInfoW(SPI_GETHUNGAPPTIMEOUT, 0, (&raw mut ms).cast(), 0) } != 0;
        let hang = Duration::from_millis(u64::from(if ok && ms > 0 { ms } else { 5000 }));
        std::thread::sleep(hang.saturating_sub(Duration::from_secs(1)));
    }
    1
}

/// Installs one console control handler that sets the process-wide cancel
/// flag for Ctrl+C, Ctrl+Break, and a console close, and returns the flag.
/// Logoff and shutdown reach services only (D3, F-04).
pub fn cancel_on_signals() -> &'static AtomicBool {
    static INSTALL: Once = Once::new();
    // SAFETY: the handler only stores to an atomic and sleeps.
    INSTALL.call_once(|| unsafe {
        SetConsoleCtrlHandler(Some(on_ctrl), 1);
    });
    &CANCEL
}

/// 128 random bits as hex, from the system RNG.
fn random_hex() -> io::Result<String> {
    let mut b = [0u8; 16];
    // SAFETY: a valid buffer; the system RNG needs no algorithm handle.
    let st = unsafe { BCryptGenRandom(null_mut(), b.as_mut_ptr(), 16, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if st != 0 {
        return Err(io::Error::other(format!("BCryptGenRandom: {st:#x}")));
    }
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// A byte-mode named pipe instance with the D7 descriptor, a
/// non-inheritable handle, and no remote clients.
fn pipe(name: &str, mode: u32, instances: u32) -> io::Result<OwnedHandle> {
    let sa = private_sa();
    // SAFETY: a valid name and attributes; the handle is owned below.
    owned(unsafe {
        CreateNamedPipeW(
            wide(name).as_ptr(),
            mode,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            instances,
            4096,
            4096,
            0,
            &sa,
        )
    })
}

/// Opens the client end `name` and checks that this user owns the pipe: the
/// pipe namespace is global (m-stop-nosid). `SECURITY_IDENTIFICATION`: the
/// server cannot act as this user (F-13).
fn open_client(name: &OsStr, read: bool, write: bool) -> io::Result<File> {
    let f = OpenOptions::new()
        .read(read)
        .write(write)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(name)?;
    if security(&f)?.owner != own_sid() {
        return Err(io::Error::other("the pipe belongs to another user"));
    }
    Ok(f)
}

/// The supervisor side of the link to one child (D4), before the spawn: two
/// one-way named pipes, opened by name, so no pipe handle crosses the spawn.
/// `-in` carries the phase bytes or the readiness line; `-out` the grants.
pub struct Link {
    inbound: OwnedHandle,
    grant: Option<OwnedHandle>,
}

impl Link {
    /// The phase pipe and the grant pipe of a supervised worker, named by
    /// `GIRAPH_LINK` in the environment of `cmd` ([`link_from_env`]).
    pub fn worker(cmd: &mut Command) -> io::Result<Link> {
        Link::create(cmd, LINK, true)
    }

    /// The readiness pipe of `watch --child` alone ([`ready_from_env`]).
    pub fn ready(cmd: &mut Command) -> io::Result<Link> {
        Link::create(cmd, READY, false)
    }

    fn create(cmd: &mut Command, var: &str, with_grant: bool) -> io::Result<Link> {
        // m-syncio: two one-way pipes, so the grant write never waits behind
        // a blocked read of the same handle (F-01).
        let base = format!(r"\\.\pipe\giraph-{}-{}", std::process::id(), random_hex()?);
        let one = |suffix, dir| pipe(&format!("{base}{suffix}"), dir | FILE_FLAG_FIRST_PIPE_INSTANCE, 1);
        let inbound = one("-in", PIPE_ACCESS_INBOUND)?;
        let grant = if with_grant {
            Some(one("-out", PIPE_ACCESS_OUTBOUND)?)
        } else {
            None
        };
        cmd.env(var, base);
        Ok(Link { inbound, grant })
    }

    /// After the spawn of `child`: waits until the child opens each pipe and
    /// checks that the client is the child pid (the open handle of the child
    /// pins the pid). A pipe that the child does not open before it exits or
    /// within [`CONNECT_LIMIT`], or that another process opened, is closed:
    /// the inbound side then reads end-of-file and no grant pipe is returned,
    /// and the worker fails closed (F-02).
    pub fn accept(self, child: &WorkerTree) -> io::Result<(File, Option<File>)> {
        let until = Instant::now() + CONNECT_LIMIT;
        if !child_connected(&self.inbound, child, until) {
            let (r, _) = io::pipe()?;
            return Ok((File::from(OwnedHandle::from(r)), None));
        }
        let grant = self.grant.filter(|g| child_connected(g, child, until));
        Ok((File::from(self.inbound), grant.map(File::from)))
    }
}

/// Whether the child of `tree` is the client of the server pipe `h`. A
/// thread waits in `ConnectNamedPipe`; when the leader exits or the limit
/// passes first, `CancelSynchronousIo` ends that wait, so no thread and no
/// handle leaks (F-21). The client pid is read only after the connect.
fn child_connected(h: &OwnedHandle, tree: &WorkerTree, until: Instant) -> bool {
    let raw = h.as_raw_handle() as usize;
    let (tx, rx) = mpsc::channel();
    let t = std::thread::spawn(move || {
        // SAFETY: `h` outlives this thread (joined below); synchronous.
        let ok = unsafe { ConnectNamedPipe(raw as HANDLE, null_mut()) } != 0
            || is_os(&io::Error::last_os_error(), ERROR_PIPE_CONNECTED);
        let _ = tx.send(ok);
    });
    let mut connected = None;
    while connected.is_none() {
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(ok) => connected = Some(ok),
            Err(mpsc::RecvTimeoutError::Disconnected) => connected = Some(false),
            Err(mpsc::RecvTimeoutError::Timeout) if tree.leader_exited() || Instant::now() >= until => {
                // Repeated until the thread reports: a cancel that comes
                // before the thread enters the wait finds no I/O.
                // SAFETY: the handle of a thread that is not yet joined.
                unsafe { CancelSynchronousIo(t.as_raw_handle()) };
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    let _ = t.join();
    let mut pid = 0;
    // SAFETY: a valid connected server pipe handle and out pointer.
    connected == Some(true)
        && unsafe { GetNamedPipeClientProcessId(h.as_raw_handle(), &mut pid) } != 0
        && pid == tree.pid
}

/// Worker side of [`Link::worker`]: `None` when no supervisor named a link,
/// else the write end of the phase pipe and the read end of the grant pipe,
/// or an error when they do not open (D4 fail closed).
pub fn link_from_env() -> Option<io::Result<(File, File)>> {
    let base = std::env::var_os(LINK)?;
    let end = |suffix: &str| {
        let mut n = base.clone();
        n.push(suffix);
        n
    };
    Some(open_client(&end("-in"), false, true).and_then(|p| Ok((p, open_client(&end("-out"), true, false)?))))
}

/// Worker side of [`Link::ready`]: the write end of the readiness pipe, when
/// it opens.
pub fn ready_from_env() -> Option<File> {
    let mut n = std::env::var_os(READY)?;
    n.push("-in");
    open_client(&n, false, true).ok()
}

/// Spawns `cmd` with a hidden console of its own, in a new process group,
/// and out of the job of the caller (D6, F-05: no `DETACHED_PROCESS`). When
/// the job of the caller denies the breakaway, it spawns without it and
/// prints a warning. The tree ends the child unless it is released.
pub fn detach(cmd: Command) -> io::Result<WorkerTree> {
    WorkerTree::start(cmd, true)
}

/// `\\.\pipe\giraph-watch-<32 hex>`: the one derivation of the stop channel
/// name, from the blake3 hash of the canonical state directory (F-16).
fn stop_channel_name(state_dir: &Path) -> io::Result<String> {
    let dir = canonical(state_dir)?;
    let hex = blake3::hash(dir.as_os_str().as_encoded_bytes()).to_hex();
    Ok(format!(r"\\.\pipe\giraph-watch-{}", &hex[..32]))
}

/// Whether the client of the connected server pipe `h` runs as this user:
/// its token, read through impersonation (F-13).
fn client_is_me(h: &OwnedHandle) -> bool {
    // SAFETY: a valid connected server pipe handle.
    if unsafe { ImpersonateNamedPipeClient(h.as_raw_handle()) } == 0 {
        return false;
    }
    let mut t = null_mut();
    // SAFETY: the pseudo handle of this thread; `t` is a valid out pointer.
    // OpenAsSelf: an identification-level token cannot open itself.
    let ok = unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut t) } != 0;
    // SAFETY: plain call. A thread that stays the client must not go on.
    if unsafe { RevertToSelf() } == 0 {
        std::process::abort();
    }
    ok && owned(t).and_then(|t| token_sid(&t)).is_ok_and(|s| s == own_sid())
}

/// The server side of the stop channel (D5): a named pipe whose name the
/// state directory gives. One instance always listens while the server
/// runs.
pub struct StopServer {
    name: String,
    next: RefCell<OwnedHandle>,
}

impl StopServer {
    /// Creates the first instance with `FILE_FLAG_FIRST_PIPE_INSTANCE`, so a
    /// name that another process holds fails the start (D5).
    pub fn bind(state_dir: &Path) -> io::Result<StopServer> {
        let name = stop_channel_name(state_dir)?;
        let first = pipe(
            &name,
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_UNLIMITED_INSTANCES,
        )?;
        Ok(StopServer {
            name,
            next: RefCell::new(first),
        })
    }

    /// The next connection whose client runs as this user; a connection of
    /// another user is closed.
    pub fn accept(&self) -> io::Result<VerifiedPeer> {
        loop {
            let h = self.next.borrow().as_raw_handle();
            // SAFETY: a valid pipe instance; synchronous, no OVERLAPPED.
            let connected = unsafe { ConnectNamedPipe(h, null_mut()) } != 0
                || is_os(&io::Error::last_os_error(), ERROR_PIPE_CONNECTED);
            // m-stop-lapse, m-stop-lapse-squat: the next instance listens
            // before this one is served, so the name never lapses (F-12).
            let s = self
                .next
                .replace(pipe(&self.name, PIPE_ACCESS_DUPLEX, PIPE_UNLIMITED_INSTANCES)?);
            if connected && client_is_me(&s) {
                return Ok(VerifiedPeer::new(File::from(s)));
            }
        }
    }

    /// A named pipe has no file to remove (D5).
    pub fn remove(_state_dir: &Path) {}
}

/// A connection of the stop channel whose peer runs as this user.
pub struct VerifiedPeer {
    pipe: File,
    timeout: Cell<Option<Duration>>,
}

impl VerifiedPeer {
    fn new(pipe: File) -> VerifiedPeer {
        VerifiedPeer {
            pipe,
            timeout: Cell::new(None),
        }
    }

    pub fn set_read_timeout(&self, d: Option<Duration>) -> io::Result<()> {
        self.timeout.set(d);
        Ok(())
    }
}

impl Read for VerifiedPeer {
    /// With a timeout, waits for data with `PeekNamedPipe` and then reads
    /// only what is there, so no read blocks past the timeout, and no thread
    /// sits in a read that would hold up a later write on this synchronous
    /// handle (F-01).
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(t) = self.timeout.get() {
            let end = Instant::now() + t;
            loop {
                let mut avail = 0u32;
                // SAFETY: a valid pipe handle; only the count is read.
                let ok = unsafe {
                    PeekNamedPipe(
                        self.pipe.as_raw_handle(),
                        null_mut(),
                        0,
                        null_mut(),
                        &mut avail,
                        null_mut(),
                    )
                } != 0;
                if !ok {
                    let e = io::Error::last_os_error();
                    return if is_os(&e, ERROR_BROKEN_PIPE) { Ok(0) } else { Err(e) };
                }
                if avail > 0 {
                    break;
                }
                if Instant::now() >= end {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        self.pipe.read(buf)
    }
}

impl Write for VerifiedPeer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.pipe.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.pipe.flush()
    }
}

/// The client side of the stop channel (D5).
pub enum StopClient {
    Live(VerifiedPeer),
    NotLive,
    /// The open itself failed, or another user owns the pipe; never "live".
    Error(String),
}

impl StopClient {
    /// Opens the stop channel of `state_dir` and checks that this user owns
    /// the pipe ([`open_client`]). No pipe: `NotLive`. All instances busy:
    /// waits at most 100 ms for one, else `NotLive`.
    pub fn connect(state_dir: &Path) -> StopClient {
        let name = match stop_channel_name(state_dir) {
            Ok(n) => n,
            Err(e) => return StopClient::Error(format!("{}: {e}", state_dir.display())),
        };
        let open = || open_client(name.as_ref(), true, true);
        let res = match open() {
            // SAFETY: a valid NUL-terminated name.
            Err(e) if is_os(&e, ERROR_PIPE_BUSY) && unsafe { WaitNamedPipeW(wide(&name).as_ptr(), 100) } != 0 => open(),
            r => r,
        };
        match res {
            Ok(f) => StopClient::Live(VerifiedPeer::new(f)),
            Err(e) if e.kind() == io::ErrorKind::NotFound || is_os(&e, ERROR_PIPE_BUSY) => StopClient::NotLive,
            Err(e) => StopClient::Error(format!("{name}: {e}")),
        }
    }
}

/// `d`, created with the D7 descriptor when missing (its parent must
/// exist). Refuses a directory that is a symbolic link or a junction, that
/// another user owns, whose DACL is null or not protected, or whose DACL
/// allows a SID other than the user, `SYSTEM`, and `Administrators` (an
/// inherit-only entry too; deny entries do not count) (D7, F-14).
pub fn private_dir(d: &Path) -> io::Result<PathBuf> {
    let sa = private_sa();
    // SAFETY: a valid path and attributes.
    if unsafe { CreateDirectoryW(wide(d).as_ptr(), &sa) } == 0 {
        let e = io::Error::last_os_error();
        if !is_os(&e, ERROR_ALREADY_EXISTS) {
            return Err(e);
        }
    }
    let f = open_meta(d)?;
    let (t, s) = (attr_tag(&f)?, security(&f)?);
    let me = own_sid();
    let ok = t.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0
        && !name_surrogate(&t)
        && s.owner == me
        && s.protected
        && s.allowed
            .is_some_and(|a| a.iter().all(|x| [me, SYSTEM, ADMINS].contains(&x.as_slice())));
    if !ok {
        return Err(io::Error::other(format!(
            "{} is not a private directory of this user (protected DACL of this user, SYSTEM, and Administrators)",
            d.display()
        )));
    }
    Ok(d.to_path_buf())
}

/// Opens `path` with `opts` and `FILE_FLAG_OPEN_REPARSE_POINT`, so a link is
/// opened itself, never its target, and fails when it is a link (D7). Never
/// truncates: a truncate of `opts` is cleared, because it would act before
/// the check (F-14); a caller that wants an empty file calls `set_len(0)`.
pub fn open_private(path: &Path, opts: &mut OpenOptions) -> io::Result<File> {
    let f = opts
        .truncate(false)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if name_surrogate(&attr_tag(&f)?) {
        return Err(io::Error::other(format!("{} is a link", path.display())));
    }
    Ok(f)
}

/// Whether `p` is a regular file (no directory, no link) whose owner is this
/// user or `Administrators` (an elevated run creates its files with that
/// owner, F-14), without following a link. An open error, `NotFound`
/// included, is the error.
pub fn check_owned_file(p: &Path) -> io::Result<bool> {
    let f = open_meta(p)?;
    let (t, owner) = (attr_tag(&f)?, security(&f)?.owner);
    Ok(t.FileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0
        && !name_surrogate(&t)
        && (owner == own_sid() || owner == ADMINS))
}

/// `(volume serial, 128-bit file id)` from `FileIdInfo` (F-11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileId(u64, u128);

/// The identity of the open file `f`.
pub fn file_id(f: &File) -> io::Result<FileId> {
    // SAFETY: plain data.
    let mut info: FILE_ID_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is a valid buffer of its size.
    check(unsafe {
        GetFileInformationByHandleEx(
            f.as_raw_handle(),
            FileIdInfo,
            (&raw mut info).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    })?;
    Ok(FileId(
        info.VolumeSerialNumber,
        u128::from_le_bytes(info.FileId.Identifier),
    ))
}

/// The identity of the file at `p`, not of the target of a link.
pub fn file_id_nofollow(p: &Path) -> io::Result<FileId> {
    file_id(&open_meta(p)?)
}

/// `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`: fails when `to` exists.
pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    // SAFETY: two valid NUL-terminated paths.
    check(unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), 0) })
}

/// Deletes the file at `p` (the link itself for a link), with POSIX delete
/// semantics, so the name goes at once also while another handle is open;
/// `DeleteFileW` where the file system has no POSIX delete (D14, F-20).
pub fn unlink(p: &Path) -> io::Result<()> {
    let f = match OpenOptions::new()
        .access_mode(DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(p)
    {
        Err(e) if is_os(&e, ERROR_SHARING_VIOLATION) => {
            return Err(io::Error::new(
                io::ErrorKind::ResourceBusy,
                "the file is open in another process (sharing violation)",
            ));
        }
        r => r?,
    };
    let info = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    };
    // SAFETY: `info` is a valid buffer of its size; the handle has DELETE.
    let posix = unsafe {
        SetFileInformationByHandle(
            f.as_raw_handle(),
            FileDispositionInfoEx,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        )
    } != 0;
    drop(f);
    if posix {
        return Ok(());
    }
    // SAFETY: a valid NUL-terminated path.
    check(unsafe { DeleteFileW(wide(p).as_ptr()) })
}

/// Hooks run through the `sh` of Git for Windows, which needs no mode (D11).
pub fn set_executable(_p: &Path) -> io::Result<()> {
    Ok(())
}

/// `dunce::canonicalize`: no verbatim prefix where the path stays valid
/// without it (D8).
pub fn canonical(p: &Path) -> io::Result<PathBuf> {
    dunce::canonicalize(p)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};

    use super::*;
    use crate::supervise::tests::{helper, wait_for};

    fn at(d: &Path, n: &str) -> String {
        d.join(n).display().to_string()
    }

    /// A tree whose grandchild touches `survived` 3 s after it starts.
    fn tree_with_grandchild(d: &Path) -> WorkerTree {
        let gc = format!("touch:{};sleep:3000;touch:{}", at(d, "gc"), at(d, "survived"));
        let t = WorkerTree::spawn(helper("spawn;sleep:60000", &gc)).unwrap();
        wait_for(&d.join("gc"));
        t
    }

    #[test]
    fn terminate_ends_the_grandchildren() {
        let d = tempfile::tempdir().unwrap();
        let mut t = tree_with_grandchild(d.path());
        assert!(t.alive());
        t.terminate(Duration::ZERO).unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while t.alive() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!t.alive(), "a member outlived TerminateJobObject");
        std::thread::sleep(Duration::from_millis(3500));
        assert!(!d.path().join("survived").exists(), "grandchild survived");
    }

    /// m-tree-nokill: the close of the last job handle (the death of the
    /// supervisor) ends the tree.
    #[test]
    fn closing_the_job_handle_ends_the_tree() {
        let d = tempfile::tempdir().unwrap();
        let mut t = tree_with_grandchild(d.path());
        drop(t.job.take());
        let start = Instant::now();
        t.child.as_mut().unwrap().wait().unwrap();
        assert!(start.elapsed() < Duration::from_secs(30), "the leader outlived its job");
        std::thread::sleep(Duration::from_millis(3500));
        assert!(!d.path().join("survived").exists(), "grandchild survived");
    }

    /// m-tree-release: a released tree runs on after the job handle closes.
    #[test]
    fn release_keeps_the_tree_alive() {
        let d = tempfile::tempdir().unwrap();
        let steps = format!(
            "touch:{};sleep:1000;touch:{}",
            at(d.path(), "up"),
            at(d.path(), "alive")
        );
        let t = WorkerTree::spawn(helper(&steps, "")).unwrap();
        wait_for(&d.path().join("up"));
        let mut c = t.release();
        wait_for(&d.path().join("alive"));
        assert!(c.wait().unwrap().success());
    }

    /// D4: a refusal closes the grant pipe, and the worker reads end-of-file
    /// at each later request.
    #[test]
    fn a_closed_grant_pipe_refuses_every_write() {
        let mut cmd = helper("init;deny;deny", "");
        let link = Link::worker(&mut cmd).unwrap();
        let mut t = WorkerTree::spawn(cmd).unwrap();
        let (_phase, grant) = link.accept(&t).unwrap();
        assert!(grant.is_some(), "the child did not open its link");
        drop(grant);
        let end = Instant::now() + Duration::from_secs(30);
        while !t.leader_exited() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            t.terminate(Duration::ZERO).unwrap().unwrap().success(),
            "a write was granted"
        );
    }

    fn set_dacl(p: &Path, sddl: &str) {
        use windows_sys::Win32::Security::{PROTECTED_DACL_SECURITY_INFORMATION, SetFileSecurityW};
        let mut sd = null_mut();
        // SAFETY: a valid SDDL string; the descriptor is freed below.
        check(unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(sddl).as_ptr(), 1, &mut sd, null_mut())
        })
        .unwrap();
        // SAFETY: a valid path and descriptor.
        let ok = unsafe {
            SetFileSecurityW(
                wide(p).as_ptr(),
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                sd,
            )
        };
        // SAFETY: allocated above, freed once.
        unsafe { LocalFree(sd) };
        check(ok).unwrap();
    }

    #[test]
    fn private_dir_refuses_a_junction_and_a_foreign_ace() {
        let d = tempfile::tempdir().unwrap();
        let ok = private_dir(&d.path().join("ok")).unwrap();
        private_dir(&ok).expect("a second check of a private directory");
        let j = d.path().join("j");
        let st = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&j)
            .arg(&ok)
            .status()
            .unwrap();
        assert!(st.success(), "mklink /J");
        assert!(private_dir(&j).is_err(), "a junction passed");
        let me = sid_string(own_sid());
        let base = format!("D:P(A;OICI;FA;;;{me})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)");
        for (i, (extra, pass)) in [
            ("(D;;FW;;;WD)", true),
            ("(A;;FR;;;WD)", false),
            ("(A;OICIIO;FR;;;WD)", false),
        ]
        .into_iter()
        .enumerate()
        {
            let p = private_dir(&d.path().join(i.to_string())).unwrap();
            set_dacl(&p, &format!("{base}{extra}"));
            assert_eq!(private_dir(&p).is_ok(), pass, "DACL {extra}");
        }
    }

    #[test]
    fn open_private_refuses_a_symlink() {
        let d = tempfile::tempdir().unwrap();
        let (target, link) = (d.path().join("t"), d.path().join("l"));
        std::fs::write(&target, "x").unwrap();
        if let Err(e) = std::os::windows::fs::symlink_file(&target, &link) {
            // ERROR_PRIVILEGE_NOT_HELD: no Developer Mode and no elevation.
            assert_eq!(e.raw_os_error(), Some(1314), "{e}");
            eprintln!("skipped: no privilege to create a symbolic link");
            return;
        }
        assert!(open_private(&link, OpenOptions::new().write(true)).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"x");
    }

    /// D5: a name that another process holds fails the start.
    #[test]
    #[cfg_attr(wine, ignore = "Wine ignores FILE_FLAG_FIRST_PIPE_INSTANCE")]
    fn stop_channel_refuses_a_squatted_name() {
        let d = tempfile::tempdir().unwrap();
        let squat = pipe(
            &stop_channel_name(d.path()).unwrap(),
            PIPE_ACCESS_DUPLEX,
            PIPE_UNLIMITED_INSTANCES,
        )
        .unwrap();
        assert!(StopServer::bind(d.path()).is_err(), "bind on a squatted name");
        drop(squat);
        assert!(StopServer::bind(d.path()).is_ok());
    }

    #[test]
    fn stop_channel_round_trips() {
        let d = tempfile::tempdir().unwrap();
        assert!(
            matches!(StopClient::connect(d.path()), StopClient::NotLive),
            "no server"
        );
        let server = StopServer::bind(d.path()).unwrap();
        let t = std::thread::spawn(move || {
            let mut p = server.accept().unwrap();
            p.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let mut line = String::new();
            BufReader::new(&mut p).read_line(&mut line).unwrap();
            writeln!(p, "ok {}", line.trim()).unwrap();
        });
        let StopClient::Live(mut c) = StopClient::connect(d.path()) else {
            panic!("the server is not live")
        };
        c.write_all(b"stop\n").unwrap();
        c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut reply = String::new();
        BufReader::new(&mut c).read_line(&mut reply).unwrap();
        assert_eq!(reply.trim(), "ok stop");
        t.join().unwrap();
    }

    /// F-21: a child that exits without opening its link ends the connect
    /// wait at once; the link reads end-of-file and gives no grant pipe.
    #[test]
    fn accept_returns_when_the_child_never_connects() {
        let mut cmd = helper("exit:0", "");
        let link = Link::worker(&mut cmd).unwrap();
        let t = WorkerTree::spawn(cmd).unwrap();
        let start = Instant::now();
        let (mut phase, grant) = link.accept(&t).unwrap();
        assert!(start.elapsed() < CONNECT_LIMIT, "waited for the limit");
        assert!(grant.is_none());
        assert_eq!(phase.read(&mut [0u8; 1]).unwrap(), 0);
    }

    #[test]
    fn file_id_rename_and_unlink() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        std::fs::write(&a, "x").unwrap();
        let f = File::open(&a).unwrap();
        let id = file_id(&f).unwrap();
        assert_eq!(file_id_nofollow(&a).unwrap(), id);
        rename_noreplace(&a, &b).unwrap();
        assert_eq!(file_id_nofollow(&b).unwrap(), id, "the id follows the file");
        std::fs::write(&a, "y").unwrap();
        assert_ne!(file_id_nofollow(&a).unwrap(), id);
        assert!(rename_noreplace(&a, &b).is_err(), "rename over an existing file");
        drop(f);
        unlink(&b).unwrap();
        assert!(!b.exists());
        assert_eq!(unlink(&b).unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn sid_text() {
        assert_eq!(sid_string(SYSTEM), "S-1-5-18");
        assert_eq!(sid_string(ADMINS), "S-1-5-32-544");
    }
}
