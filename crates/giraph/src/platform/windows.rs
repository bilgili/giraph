//! Windows side of [`crate::platform`] (add-windows-target D1). The same
//! items as `unix.rs`; the bodies follow in the next phase (tasks 3.3 to
//! 4.6), each named with its design decision.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

fn todo(item: &str) -> io::Error {
    io::Error::other(format!("windows: {item} is not implemented yet"))
}

/// A worker and every process that it starts: a Job Object (D2).
pub struct WorkerTree {
    _job: (),
}

impl WorkerTree {
    pub fn spawn(_cmd: Command) -> io::Result<WorkerTree> {
        Err(todo("WorkerTree::spawn, design D2"))
    }

    pub fn leader_exited(&self) -> bool {
        unimplemented!("windows: WorkerTree::leader_exited, design D2")
    }

    pub fn alive(&self) -> bool {
        unimplemented!("windows: WorkerTree::alive, design D2")
    }

    pub fn release(self) -> Child {
        unimplemented!("windows: WorkerTree::release, design D2")
    }

    pub fn terminate(&mut self, _grace: Duration) -> io::Result<Option<ExitStatus>> {
        Err(todo("WorkerTree::terminate, design D2"))
    }
}

/// No watchdog on Windows: the kill-on-close limit of the job ends the tree
/// when the supervisor dies (D2).
pub fn watch_supervisor() {}

pub fn cancel_on_signals() -> &'static AtomicBool {
    unimplemented!("windows: cancel_on_signals, design D3")
}

/// Two one-way named pipes, opened by name (D4).
pub struct Link {
    _pipes: (),
}

impl Link {
    pub fn worker(_cmd: &mut Command) -> io::Result<Link> {
        Err(todo("Link::worker, design D4"))
    }

    pub fn ready(_cmd: &mut Command) -> io::Result<Link> {
        Err(todo("Link::ready, design D4"))
    }

    pub fn accept(self, _child: &WorkerTree) -> io::Result<(File, Option<File>)> {
        Err(todo("Link::accept, design D4"))
    }
}

pub fn link_from_env() -> Option<io::Result<(File, File)>> {
    std::env::var_os("GIRAPH_LINK").map(|_| Err(todo("link_from_env, design D4")))
}

pub fn ready_from_env() -> Option<File> {
    unimplemented!("windows: ready_from_env, design D4")
}

pub fn detach(_cmd: Command) -> io::Result<WorkerTree> {
    Err(todo("detach, design D6"))
}

/// The named pipe of the stop channel (D5).
pub struct StopServer {
    _pipe: (),
}

impl StopServer {
    pub fn bind(_state_dir: &Path) -> io::Result<StopServer> {
        Err(todo("StopServer::bind, design D5"))
    }

    pub fn accept(&self) -> io::Result<VerifiedPeer> {
        Err(todo("StopServer::accept, design D5"))
    }

    /// A named pipe has no file to remove (D5).
    pub fn remove(_state_dir: &Path) {}
}

pub struct VerifiedPeer {
    _pipe: (),
}

impl VerifiedPeer {
    pub fn set_read_timeout(&self, _d: Option<Duration>) -> io::Result<()> {
        Err(todo("VerifiedPeer::set_read_timeout, design D5"))
    }
}

impl Read for VerifiedPeer {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(todo("VerifiedPeer::read, design D5"))
    }
}

impl Write for VerifiedPeer {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(todo("VerifiedPeer::write, design D5"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(todo("VerifiedPeer::flush, design D5"))
    }
}

pub enum StopClient {
    Live(VerifiedPeer),
    NotLive,
    Error(String),
}

impl StopClient {
    pub fn connect(_state_dir: &Path) -> StopClient {
        StopClient::Error("windows: StopClient::connect, design D5".into())
    }
}

pub fn private_dir(_d: &Path) -> io::Result<PathBuf> {
    Err(todo("private_dir, design D7"))
}

pub fn open_private(_path: &Path, _opts: &mut OpenOptions) -> io::Result<File> {
    Err(todo("open_private, design D7"))
}

pub fn check_owned_file(_p: &Path) -> io::Result<bool> {
    Err(todo("check_owned_file, design D7"))
}

/// `(volume serial, 128-bit file id)` from `FileIdInfo` (F-11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileId(u64, u128);

pub fn file_id(_f: &File) -> io::Result<FileId> {
    Err(todo("file_id, design D1"))
}

pub fn file_id_nofollow(_p: &Path) -> io::Result<FileId> {
    Err(todo("file_id_nofollow, design D1"))
}

pub fn rename_noreplace(_from: &Path, _to: &Path) -> io::Result<()> {
    Err(todo("rename_noreplace, design D1"))
}

pub fn unlink(_p: &Path) -> io::Result<()> {
    Err(todo("unlink, design D14"))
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
