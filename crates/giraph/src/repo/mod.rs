//! Graph repository (design D1 `repo`, D8, D11). Owns every effect on the
//! graph repository and on the source notes ref. Decides nothing: callers
//! (`init`, `sync`, `backfill`, `watch`) pick what to write.
//!
//! Every git child goes through [`git`], which removes all `GIT_*` variables
//! and passes `-C <dir>` (D8, D17). Paths come from
//! `rev-parse --path-format=absolute` (D16).

pub mod lock;
pub mod marker;
pub mod read;
pub mod remote;
#[cfg(feature = "test-seams")]
pub mod seams;
pub mod tree;
pub mod working;
pub mod write;

use std::fmt;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub use marker::GraphRepo;

#[derive(Debug)]
pub enum Error {
    /// The graph lock was not free within the timeout (D10 step 1).
    LockTimeout,
    /// A create-only tag already names another graph commit (D8).
    TagExists {
        tag: String,
        existing: String,
    },
    /// A safety rule refused the operation (marker, path, hook file, scope).
    Refused(String),
    /// A git write met an existing git lock file (Codex B3). giraph never
    /// removes it: a live git process can own it.
    Locked(String),
    /// A git child failed.
    Git(String),
    Io(std::io::Error),
    /// `giraph.graphRepo` no longer names this graph repository, so a writer
    /// that took the lock writes nothing (add-uninstall-command D5).
    KeyGone,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::LockTimeout => write!(f, "graph lock busy (timeout)"),
            Error::TagExists { tag, existing } => write!(f, "{tag} already points at {existing}"),
            Error::Refused(m) => write!(f, "refused: {m}"),
            Error::Locked(p) => write!(
                f,
                "git lock file {p} exists; if no git process runs, remove it: rm '{p}'"
            ),
            Error::Git(m) => write!(f, "git: {m}"),
            Error::Io(e) => write!(f, "io: {e}"),
            Error::KeyGone => write!(
                f,
                "giraph.graphRepo no longer names this graph repository (giraph uninstall?); nothing written"
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// A `git -C <dir>` command with every `GIT_*` variable and every variable
/// of the supervisor link ([`crate::platform::LINK_ENV`]) removed (D8), then
/// `GIT_NO_LAZY_FETCH=1`, so a partial clone never fetches a missing object
/// from a promisor remote behind a hook's back, and `GIT_NO_REPLACE_OBJECTS=1`,
/// so a local `refs/replace/*` never changes the tree or date that a graph
/// commit is built from (E2 determinism), and the platform git arguments
/// ([`crate::platform::GIT_ARGS`]). The single git runner.
pub fn git(dir: &Path) -> Command {
    let mut c = Command::new("git");
    for (k, _) in std::env::vars_os() {
        if k.as_encoded_bytes().starts_with(b"GIT_") {
            c.env_remove(k);
        }
    }
    for k in crate::platform::LINK_ENV {
        c.env_remove(k);
    }
    c.env("GIT_NO_LAZY_FETCH", "1").env("GIT_NO_REPLACE_OBJECTS", "1");
    c.args(crate::platform::GIT_ARGS).arg("-C").arg(dir);
    c
}

/// Commit id of `rev` (40 hex).
pub fn resolve_commit(dir: &Path, rev: &str) -> Result<String> {
    run_str(git(dir).args([
        "rev-parse",
        "--verify",
        "--end-of-options",
        &format!("{rev}^{{commit}}"),
    ]))
}

/// Runs `c`, feeds `stdin`, returns stdout. Non-zero exit is `Error::Git`.
pub(crate) fn run(c: &mut Command, stdin: Option<&[u8]>) -> Result<Vec<u8>> {
    c.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn()?;
    if let Some(bytes) = stdin {
        // Inputs are small (one delta, one note), so no writer thread.
        child.stdin.take().expect("piped").write_all(bytes)?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(git_error(c, &out.stderr));
    }
    Ok(out.stdout)
}

/// The error of a failed git child: [`Error::Locked`] when git reports an
/// existing lock file (`Unable to create '<path>.lock': File exists`), else
/// [`Error::Git`] with its stderr.
fn git_error(c: &Command, stderr: &[u8]) -> Error {
    let err = String::from_utf8_lossy(stderr);
    let locked = err
        .split("Unable to create '")
        .nth(1)
        .and_then(|r| r.split_once('\''))
        .filter(|(p, rest)| p.ends_with(".lock") && rest.starts_with(": File exists"));
    match locked {
        Some((p, _)) => Error::Locked(p.to_owned()),
        None => Error::Git(format!("{c:?}: {}", err.trim())),
    }
}

/// [`run`] for a git command that takes a git lock file: it runs inside a
/// supervisor write section (D10, Codex B3), so the deadline never kills it
/// while it holds the lock file.
pub(crate) fn run_write(c: &mut Command, stdin: Option<&[u8]>) -> Result<Vec<u8>> {
    let _w = crate::supervise::begin_write()?;
    run(c, stdin)
}

/// Runs `c` and hands each `sep`-terminated record of its stdout to `f`,
/// without buffering the whole output (Codex M3). A record over `max`
/// bytes is refused. An error from `f` (a cap) stops the read and kills the
/// child. Stderr is read after stdout ends; the callers' git commands write
/// little to it.
pub(crate) fn run_records(c: &mut Command, sep: u8, max: usize, mut f: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn()?;
    let mut out = std::io::BufReader::new(child.stdout.take().expect("piped"));
    let mut read = || -> Result<()> {
        let mut rec = Vec::new();
        loop {
            rec.clear();
            if std::io::BufRead::read_until(&mut (&mut out).take(max as u64 + 1), sep, &mut rec)? == 0 {
                return Ok(());
            }
            if rec.last() == Some(&sep) {
                rec.pop();
            } else if rec.len() > max {
                return Err(Error::Refused(format!("git output record over {max} bytes")));
            }
            f(&rec)?;
        }
    };
    let res = read();
    if res.is_err() {
        let _ = child.kill();
    }
    let done = child.wait_with_output()?;
    res?;
    if !done.status.success() {
        return Err(git_error(c, &done.stderr));
    }
    Ok(())
}

/// Git stdout as trimmed text.
pub(crate) fn trimmed(stdout: &[u8]) -> String {
    String::from_utf8_lossy(stdout).trim().to_string()
}

/// `run` with trimmed UTF-8 stdout.
pub(crate) fn run_str(c: &mut Command) -> Result<String> {
    Ok(trimmed(&run(c, None)?))
}

/// `run_str`, but exit status 1 (not found) is `None`.
pub(crate) fn run_opt(c: &mut Command) -> Result<Option<String>> {
    let out = c.stdin(Stdio::null()).output()?;
    match out.status.code() {
        Some(0) => Ok(Some(trimmed(&out.stdout))),
        Some(1) => Ok(None),
        _ => Err(git_error(c, &out.stderr)),
    }
}

/// 40 lowercase hex (D8: checked before any path or ref is built).
pub fn valid_sha(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(crate) fn check_sha(s: &str) -> Result<()> {
    if valid_sha(s) {
        Ok(())
    } else {
        Err(Error::Refused(format!("not a 40-hex sha: {s:?}")))
    }
}

/// Absolute common git directory of the repository at `dir` (D16).
pub fn common_dir(dir: &Path) -> Result<PathBuf> {
    Ok(PathBuf::from(run_str(git(dir).args([
        "rev-parse",
        "--path-format=absolute",
        "--git-common-dir",
    ]))?))
}

/// Absolute top directory of the worktree at `dir`; `None` for a bare repository.
pub(crate) fn toplevel(dir: &Path) -> Result<Option<PathBuf>> {
    let out = git(dir)
        .args(["rev-parse", "--show-toplevel"])
        .stdin(Stdio::null())
        .output()?;
    Ok(out
        .status
        .success()
        .then(|| PathBuf::from(String::from_utf8_lossy(&out.stdout).trim())))
}
