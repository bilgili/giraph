//! Windows side of [`crate::platform`] (add-windows-target D1): Job Objects,
//! console control events, named pipes, and security descriptors. The only
//! module of the crate that calls `windows-sys`. The comments `m-…` name the
//! TLC mutant (`openspec/changes/add-windows-target/*.cfg`) that shows the
//! guard to be necessary (`review.md`).

use std::cell::Cell;
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once, OnceLock, mpsc};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_BROKEN_PIPE, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED,
    ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, ERROR_SHARING_VIOLATION, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE,
    LocalFree, SetHandleInformation, WAIT_OBJECT_0,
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
    GetFileInformationByHandleEx, GetFullPathNameW, MoveFileExW, PIPE_ACCESS_DUPLEX, PIPE_ACCESS_INBOUND,
    PIPE_ACCESS_OUTBOUND, READ_CONTROL, SECURITY_IDENTIFICATION, SetFileInformationByHandle,
};
use windows_sys::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
    STD_OUTPUT_HANDLE, SetConsoleCtrlHandler,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::IO::CancelSynchronousIo;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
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
/// Every variable of the supervisor link. The git runner removes them, so no
/// git child (and no giraph that a git child starts) takes the link of its
/// worker (MINOR 1 of the pre-merge review).
pub const LINK_ENV: &[&str] = &[LINK, READY];
/// Extra arguments of every git child (D2): the job of a cycle ends at the
/// end of the cycle, and with it an fsmonitor daemon that `git status`
/// starts. So no git child starts one.
pub const GIT_ARGS: &[&str] = &["-c", "core.fsmonitor=false"];
/// How long [`StopServer::bind`] retries a name whose instances a watcher
/// that exits still holds (D5).
const BIND_RETRY: Duration = Duration::from_secs(2);
/// How long [`WorkerTree::terminate`] waits for the members of a terminated
/// job to go.
const TERMINATE_WAIT: Duration = Duration::from_secs(10);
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

/// NUL-terminated wide text (a pipe name, an SDDL string). A file path goes
/// through [`wide_path`].
fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

/// A file path for a raw Win32 call, built the way the standard library
/// builds one (`maybe_verbatim`): a short absolute drive path or UNC path
/// as it is; else `GetFullPathNameW` normalizes it and adds the `\\?\`
/// (or `\\?\UNC\`) prefix, so a path longer than `MAX_PATH` works.
fn wide_path(p: &Path) -> io::Result<Vec<u16>> {
    const LEGACY_MAX_PATH: usize = 248;
    let (sep, alt, q, colon, dot) = (
        u16::from(b'\\'),
        u16::from(b'/'),
        u16::from(b'?'),
        u16::from(b':'),
        u16::from(b'.'),
    );
    let verbatim = [sep, sep, q, sep];
    let unc: Vec<u16> = r"\\?\UNC\".encode_utf16().collect();
    let path = wide(p);
    if path[..path.len() - 1].contains(&0) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "a path with a NUL"));
    }
    if path.starts_with(&verbatim) || path.starts_with(&[sep, q, q, sep]) || path == [0] {
        return Ok(path);
    }
    let is_sep = |c: u16| c == sep || c == alt;
    if path.len() < LEGACY_MAX_PATH {
        match path.as_slice() {
            [d, c, 0] if *c == colon && !is_sep(*d) => return Ok(path),
            [d, c, s, ..] if *c == colon && !is_sep(*d) && is_sep(*s) => return Ok(path),
            [a, b, ..] if is_sep(*a) && is_sep(*b) => return Ok(path),
            _ => {}
        }
    }
    let mut buf = vec![0u16; 512];
    let n = loop {
        // SAFETY: `path` is NUL-terminated; `buf` holds `buf.len()` units.
        let n = unsafe { GetFullPathNameW(path.as_ptr(), buf.len() as u32, buf.as_mut_ptr(), null_mut()) } as usize;
        if n == 0 {
            return Err(io::Error::last_os_error());
        }
        if n < buf.len() {
            break n;
        }
        buf.resize(n, 0);
    };
    let abs = &buf[..n];
    let mut out = Vec::with_capacity(n + 8);
    match abs {
        [a, b, d, c, ..] if *a == sep && *b == sep && *d == dot && *c == sep => {
            out.extend_from_slice(&verbatim);
            out.extend_from_slice(&abs[4..]);
        }
        [a, b, d, c, ..] if *a == sep && *b == sep && *d == q && *c == sep => out.extend_from_slice(abs),
        [a, b, ..] if *a == sep && *b == sep => {
            out.extend_from_slice(&unc);
            out.extend_from_slice(&abs[2..]);
        }
        _ => {
            out.extend_from_slice(&verbatim);
            out.extend_from_slice(abs);
        }
    }
    out.push(0);
    Ok(out)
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
    pub fn spawn(mut cmd: Command) -> io::Result<WorkerTree> {
        WorkerTree::start(&mut cmd, 0)
    }

    /// Spawns the document extractor `cmd` in a job of its own
    /// (add-document-ingest D3), with no link variable in its environment.
    /// The job ends when this process ends, because the job handle closes.
    pub fn spawn_extractor(mut cmd: Command) -> io::Result<WorkerTree> {
        for v in LINK_ENV {
            cmd.env_remove(v);
        }
        WorkerTree::start(&mut cmd, 0)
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

    /// D2 steps 1 to 4, with the creation flags `extra` (D6, D15:
    /// `CREATE_BREAKAWAY_FROM_JOB`).
    fn start(cmd: &mut Command, extra: u32) -> io::Result<WorkerTree> {
        // m-tree-inherit: unnamed, with no SECURITY_ATTRIBUTES, so the handle
        // is not inheritable and no member keeps the job open.
        // SAFETY: plain call; the handle is owned below.
        let job = owned(unsafe { CreateJobObjectW(null(), null()) })?;
        // m-nokill, m-tree-nokill: the kernel ends the tree when the last
        // job handle closes, so when the supervisor dies.
        set_limits(&job, true)?;
        // m-tree-plainspawn: suspended, so the child starts nothing before
        // the assign. m-sharedconsole: CREATE_NO_WINDOW gives the tree a
        // hidden console of its own (F-03).
        let flags = CREATE_SUSPENDED | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW;
        let mut child = cmd.creation_flags(flags | extra).spawn()?;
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
    /// m-tree-release: it clears kill-on-close before the job handle closes,
    /// or the close ends the daemon. When the clear fails, the value keeps
    /// the tree, its `Drop` ends it, and the error goes to the caller: no
    /// caller reports a started daemon that the job would end later.
    pub fn release(mut self) -> io::Result<Child> {
        if let Some(job) = &self.job {
            set_limits(job, false)?;
        }
        drop(self.job.take());
        Ok(self.child.take().expect("tree not ended"))
    }

    /// Ends the tree: `TerminateJobObject`, a wait of at most
    /// [`TERMINATE_WAIT`] until no member is alive (`NoOrphan`), then the
    /// wait for the leader. No grace on Windows (D2, F-03): no console event
    /// reaches the hidden console of the tree, and the grace carries no
    /// safety property.
    pub fn terminate(&mut self, _grace: Duration) -> io::Result<Option<ExitStatus>> {
        let Some(mut child) = self.child.take() else {
            return Ok(None);
        };
        if let Some(job) = &self.job {
            // SAFETY: a valid job handle that this value owns.
            check(unsafe { TerminateJobObject(job.as_raw_handle(), 1) })?;
            let end = Instant::now() + TERMINATE_WAIT;
            while self.alive() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        child.wait().map(Some)
    }
}

impl Drop for WorkerTree {
    fn drop(&mut self) {
        let _ = self.terminate(super::GRACE);
    }
}

/// The limits of a job of giraph: `JOB_OBJECT_LIMIT_BREAKAWAY_OK`, so a
/// detached housekeeping child can leave the tree (D15), and kill-on-close
/// when `kill_on_close`. No git child asks for a breakaway, so the tree
/// rule holds for every other member.
fn set_limits(job: &OwnedHandle, kill_on_close: bool) -> io::Result<()> {
    // SAFETY: plain data.
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_BREAKAWAY_OK;
    if kill_on_close {
        info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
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

/// A no-op: the job of an extractor ends with its owner
/// (add-document-ingest D3).
pub fn end_extractor_on_signals() {}

/// The command that runs the shell line `line` through `cmd.exe`, as git
/// runs `core.editor` (add-document-ingest D3). `raw_arg`: the quoting of
/// `Command::arg` writes `\"`, which `cmd.exe` does not read.
pub fn shell(line: &str) -> Command {
    let mut c = Command::new("cmd.exe");
    c.raw_arg(format!("/d /s /c \"{line}\""));
    c
}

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
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the pipe belongs to another user",
        ));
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
    /// pins the pid). The wait ends at the leader exit, at `end` (the
    /// deadline of the caller; `None`: no deadline), or at `cancel`. A pipe
    /// that the child does not open by then, or that another process opened,
    /// is closed: the inbound side then reads end-of-file and no grant pipe
    /// is returned, and the worker fails closed (F-02).
    pub fn accept(
        self,
        child: &WorkerTree,
        end: Option<Instant>,
        cancel: &AtomicBool,
    ) -> io::Result<(File, Option<File>)> {
        if !child_connected(&self.inbound, child, end, cancel) {
            let (r, _) = io::pipe()?;
            return Ok((File::from(OwnedHandle::from(r)), None));
        }
        let grant = self.grant.filter(|g| child_connected(g, child, end, cancel));
        Ok((File::from(self.inbound), grant.map(File::from)))
    }
}

/// Whether the child of `tree` is the client of the server pipe `h`. A
/// thread waits in `ConnectNamedPipe`; when the leader exits, `end` passes,
/// or `cancel` is set first, `CancelSynchronousIo` ends that wait, so no
/// thread and no handle leaks (F-21). The client pid is read only after the
/// connect.
fn child_connected(h: &OwnedHandle, tree: &WorkerTree, end: Option<Instant>, cancel: &AtomicBool) -> bool {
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
            Err(mpsc::RecvTimeoutError::Timeout)
                if tree.leader_exited()
                    || cancel.load(Ordering::SeqCst)
                    || end.is_some_and(|e| Instant::now() >= e) =>
            {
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
pub fn detach(mut cmd: Command) -> io::Result<WorkerTree> {
    match WorkerTree::start(&mut cmd, CREATE_BREAKAWAY_FROM_JOB) {
        Err(e) if is_os(&e, ERROR_ACCESS_DENIED) => {
            eprintln!(
                "giraph: warning: the job of this terminal does not allow breakaway; \
                 the watcher ends when that job ends (for example when the terminal closes)"
            );
            WorkerTree::start(&mut cmd, 0)
        }
        r => r,
    }
}

/// Starts the housekeeping command `cmd` (`git gc --auto`) detached and
/// returns at once (D15). Git for Windows cannot daemonize, so the child
/// leaves the worker tree here: a job of its own out of the job of the
/// caller, released. Its standard handles are null, and the standard
/// handles of this process stop being inheritable, so the child holds no
/// pipe of the caller (a client that reads the stderr of git to its end).
/// When the job of the caller denies the breakaway, the command runs here
/// to its end, inside the write section of the caller.
pub fn spawn_housekeeping(mut cmd: Command) -> io::Result<()> {
    for id in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: plain calls; a missing handle is skipped. The standard
        // library duplicates a standard handle for each child that inherits
        // it, so later spawns keep their stdio.
        unsafe {
            let h = GetStdHandle(id);
            if !h.is_null() && h != INVALID_HANDLE_VALUE {
                SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    match WorkerTree::start(&mut cmd, CREATE_BREAKAWAY_FROM_JOB) {
        Ok(tree) => tree.release().map(drop),
        Err(e) if is_os(&e, ERROR_ACCESS_DENIED) => {
            let st = cmd.creation_flags(CREATE_NO_WINDOW).status()?;
            if st.success() {
                Ok(())
            } else {
                Err(io::Error::other(format!("{cmd:?}: {st}")))
            }
        }
        Err(e) => Err(e),
    }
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
/// state directory gives, served by a thread of its own. One instance
/// always listens while the server runs. Dropping the value closes the
/// channel: it cancels the accept thread and waits for its end, and the
/// thread closes the listening instance. The caller drops it before it
/// releases `watch.lock` (`stop.tla`, `m-stop-unlock-first.cfg`).
pub struct StopServer {
    closed: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl StopServer {
    /// Creates the first instance with `FILE_FLAG_FIRST_PIPE_INSTANCE`, so a
    /// name that another process holds fails the start (D5). The caller
    /// holds `watch.lock`, so `ERROR_ACCESS_DENIED` can also be a watcher
    /// that exits and a client that still holds an instance: the create is
    /// retried for at most [`BIND_RETRY`]. A thread accepts the connections
    /// and gives each one whose client runs as this user to `on_peer`.
    pub fn bind(state_dir: &Path, on_peer: impl FnMut(VerifiedPeer) + Send + 'static) -> io::Result<StopServer> {
        let name = stop_channel_name(state_dir)?;
        let until = Instant::now() + BIND_RETRY;
        let first = loop {
            match pipe(
                &name,
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_UNLIMITED_INSTANCES,
            ) {
                Err(e) if is_os(&e, ERROR_ACCESS_DENIED) && Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                r => break r?,
            }
        };
        let closed = Arc::new(AtomicBool::new(false));
        let c = closed.clone();
        let mut l = Listener { name, next: first };
        let thread = std::thread::spawn(move || super::serve_stop(&c, || l.accept(&c), on_peer));
        Ok(StopServer {
            closed,
            thread: Some(thread),
        })
    }
}

impl Drop for StopServer {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        let Some(t) = self.thread.take() else { return };
        // Repeated until the thread ends: a cancel that comes before the
        // thread enters `ConnectNamedPipe` finds no I/O. The thread blocks in
        // no other call: `on_peer` reads with a timeout.
        while !t.is_finished() {
            // SAFETY: the handle of a thread that is not yet joined.
            unsafe { CancelSynchronousIo(t.as_raw_handle()) };
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = t.join();
    }
}

/// The listening instance of a stop channel, owned by its accept thread.
struct Listener {
    name: String,
    next: OwnedHandle,
}

impl Listener {
    /// The next connection whose client runs as this user; a connection of
    /// another user is closed. Fails at a failed connect (after the next
    /// instance listens) and when `closed` is set.
    fn accept(&mut self, closed: &AtomicBool) -> io::Result<VerifiedPeer> {
        loop {
            // SAFETY: a valid pipe instance; synchronous, no OVERLAPPED.
            let ok = unsafe { ConnectNamedPipe(self.next.as_raw_handle(), null_mut()) } != 0;
            let err = (!ok).then(io::Error::last_os_error);
            if closed.load(Ordering::SeqCst) {
                return Err(io::Error::other("the stop channel is closed"));
            }
            // m-stop-lapse, m-stop-lapse-squat: the next instance listens
            // before this one is served, so the name never lapses (F-12).
            let s = std::mem::replace(
                &mut self.next,
                pipe(&self.name, PIPE_ACCESS_DUPLEX, PIPE_UNLIMITED_INSTANCES)?,
            );
            if let Some(e) = err.filter(|e| !is_os(e, ERROR_PIPE_CONNECTED)) {
                return Err(e);
            }
            if client_is_me(&s) {
                return Ok(VerifiedPeer::new(File::from(s)));
            }
        }
    }
}

/// A named pipe has no file, so a killed watcher leaves nothing (D5).
pub fn remove_stale_stop_channel(_state_dir: &Path) {}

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
    /// Another user owns the pipe, or its DACL denies this user; never
    /// "live", and never retried.
    OtherUser,
    /// The open itself failed; never "live".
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
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => StopClient::OtherUser,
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
    if unsafe { CreateDirectoryW(wide_path(d)?.as_ptr(), &sa) } == 0 {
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
    check(unsafe { MoveFileExW(wide_path(from)?.as_ptr(), wide_path(to)?.as_ptr(), 0) })
}

/// Deletes the file at `p` (the link itself for a link), with POSIX delete
/// semantics, so the name goes at once also while another handle is open;
/// `DeleteFileW` only where the file system has no POSIX delete
/// (`ERROR_INVALID_PARAMETER` or `ERROR_NOT_SUPPORTED`; D14, F-20).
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
    let posix = check(unsafe {
        SetFileInformationByHandle(
            f.as_raw_handle(),
            FileDispositionInfoEx,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        )
    });
    drop(f);
    match posix {
        Err(e) if is_os(&e, ERROR_INVALID_PARAMETER) || is_os(&e, ERROR_NOT_SUPPORTED) => {
            // SAFETY: a valid NUL-terminated path.
            check(unsafe { DeleteFileW(wide_path(p)?.as_ptr()) })
        }
        r => r,
    }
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
        let mut c = t.release().unwrap();
        wait_for(&d.path().join("alive"));
        assert!(c.wait().unwrap().success());
    }

    /// MINOR 6: a clear of kill-on-close that fails is an error, and the
    /// tree still ends (here the job handle has no right to set limits).
    #[test]
    fn a_failed_release_is_an_error_and_ends_the_tree() {
        use windows_sys::Win32::Foundation::DuplicateHandle;
        /// `JOB_OBJECT_QUERY`.
        const QUERY: u32 = 4;
        let d = tempfile::tempdir().unwrap();
        let mut t = tree_with_grandchild(d.path());
        let mut h = null_mut();
        // SAFETY: valid handles of this process and a valid out pointer.
        check(unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                t.job.as_ref().unwrap().as_raw_handle(),
                GetCurrentProcess(),
                &mut h,
                QUERY,
                0,
                0,
            )
        })
        .unwrap();
        t.job = Some(owned(h).unwrap());
        assert!(t.release().is_err(), "release without the clear succeeded");
        std::thread::sleep(Duration::from_millis(3500));
        assert!(
            !d.path().join("survived").exists(),
            "the tree outlived a failed release"
        );
    }

    /// D15: the housekeeping command runs on after the call returns.
    #[test]
    fn spawn_housekeeping_returns_before_the_child_exits() {
        let d = tempfile::tempdir().unwrap();
        let start = Instant::now();
        spawn_housekeeping(helper(&format!("sleep:3000;touch:{}", at(d.path(), "done")), "")).unwrap();
        assert!(start.elapsed() < Duration::from_secs(2), "waited for the child");
        assert!(!d.path().join("done").exists());
        wait_for(&d.path().join("done"));
    }

    /// D4: a refusal closes the grant pipe, and the worker reads end-of-file
    /// at each later request.
    #[test]
    fn a_closed_grant_pipe_refuses_every_write() {
        let mut cmd = helper("init;deny;deny", "");
        let link = Link::worker(&mut cmd).unwrap();
        let mut t = WorkerTree::spawn(cmd).unwrap();
        let (_phase, grant) = link.accept(&t, None, &AtomicBool::new(false)).unwrap();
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
                wide_path(p).unwrap().as_ptr(),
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
        assert!(StopServer::bind(d.path(), drop).is_err(), "bind on a squatted name");
        drop(squat);
        assert!(StopServer::bind(d.path(), drop).is_ok());
    }

    /// M3: `bind` waits while an instance of a watcher that exits is still
    /// open.
    #[test]
    #[cfg_attr(wine, ignore = "Wine ignores FILE_FLAG_FIRST_PIPE_INSTANCE")]
    fn bind_retries_while_an_old_instance_closes() {
        let d = tempfile::tempdir().unwrap();
        let old = pipe(
            &stop_channel_name(d.path()).unwrap(),
            PIPE_ACCESS_DUPLEX,
            PIPE_UNLIMITED_INSTANCES,
        )
        .unwrap();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(old);
        });
        let start = Instant::now();
        let server = StopServer::bind(d.path(), drop);
        t.join().unwrap();
        assert!(server.is_ok(), "bind gave up while the old instance closed");
        assert!(start.elapsed() >= Duration::from_millis(400), "bind did not wait");
    }

    /// D5, M3: a round trip, and a dropped server is closed at once.
    #[test]
    fn stop_channel_round_trips_and_closes_on_drop() {
        let d = tempfile::tempdir().unwrap();
        assert!(
            matches!(StopClient::connect(d.path()), StopClient::NotLive),
            "no server"
        );
        let server = StopServer::bind(d.path(), |mut p: VerifiedPeer| {
            p.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let mut line = String::new();
            BufReader::new(&mut p).read_line(&mut line).unwrap();
            writeln!(p, "ok {}", line.trim()).unwrap();
        })
        .unwrap();
        let StopClient::Live(mut c) = StopClient::connect(d.path()) else {
            panic!("the server is not live")
        };
        c.write_all(b"stop\n").unwrap();
        c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut reply = String::new();
        BufReader::new(&mut c).read_line(&mut reply).unwrap();
        assert_eq!(reply.trim(), "ok stop");
        drop(c);
        drop(server);
        assert!(
            matches!(StopClient::connect(d.path()), StopClient::NotLive),
            "the channel outlived its server"
        );
    }

    /// F-21: a child that exits without opening its link ends the connect
    /// wait at once; the link reads end-of-file and gives no grant pipe.
    #[test]
    fn accept_returns_when_the_child_never_connects() {
        let mut cmd = helper("exit:0", "");
        let link = Link::worker(&mut cmd).unwrap();
        let t = WorkerTree::spawn(cmd).unwrap();
        let start = Instant::now();
        let end = start + Duration::from_secs(60);
        let (mut phase, grant) = link.accept(&t, Some(end), &AtomicBool::new(false)).unwrap();
        assert!(start.elapsed() < Duration::from_secs(30), "waited for the deadline");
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

    /// MINOR 2: a cancel ends the connect wait of a child that never opens
    /// its link.
    #[test]
    fn accept_returns_at_a_cancel() {
        let mut cmd = helper("sleep:60000", "");
        let link = Link::worker(&mut cmd).unwrap();
        let t = WorkerTree::spawn(cmd).unwrap();
        let start = Instant::now();
        let (_, grant) = link.accept(&t, None, &AtomicBool::new(true)).unwrap();
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the cancel did not end the wait"
        );
        assert!(grant.is_none());
    }

    /// MINOR 8: raw path calls work past `MAX_PATH`.
    #[test]
    fn long_paths_work() {
        let d = tempfile::tempdir().unwrap();
        let mut p = d.path().to_path_buf();
        for c in ['a', 'b', 'c'] {
            p = private_dir(&p.join(c.to_string().repeat(100))).unwrap();
        }
        assert!(p.as_os_str().len() > 300);
        assert!(wide_path(&p).unwrap().starts_with(&wide(r"\\?\")[..4]));
        let short = d.path().join("x");
        assert_eq!(wide_path(&short).unwrap(), wide(&short));
        let (a, b) = (p.join("a"), p.join("b"));
        std::fs::write(&a, "x").unwrap();
        rename_noreplace(&a, &b).unwrap();
        unlink(&b).unwrap();
        assert!(!b.exists());
    }

    #[test]
    fn sid_text() {
        assert_eq!(sid_string(SYSTEM), "S-1-5-18");
        assert_eq!(sid_string(ADMINS), "S-1-5-32-544");
    }
}
