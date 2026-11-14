//! Queue from `sync` to the drain (add-embedding-store D6, D7). Standard
//! library and [`crate::platform`] only. `design.tla` of the change models
//! this protocol.
//!
//! Files in the state directory ([`state::dir`]: mode 0700, every open with
//! `O_NOFOLLOW` and `O_CLOEXEC`, new files mode 0600):
//!
//! - `embed.queue`: the open file; [`append`] writes to it.
//! - `embed.queue.draining`: the sealed file; only [`drain`] reads it.
//! - `embed.lock`: one drain at a time holds its `flock`. No process deletes
//!   it (finding E7).
//!
//! A line is a 40-character graph commit id and a newline.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::platform;
use crate::repo::valid_sha;
use crate::state;

pub const QUEUE: &str = "embed.queue";
pub const DRAINING: &str = "embed.queue.draining";
pub const LOCK: &str = "embed.lock";
/// The append bound (D6): a full queue skips the line, so the file stays
/// small when no drain runs.
pub const MAX_BYTES: u64 = 1 << 20;
/// The longest wait of [`append`] for the `flock` of `embed.queue`.
pub const LOCK_WAIT: Duration = Duration::from_secs(1);
/// The longest wait of [`drain`] for the `flock` of the sealed file. An appender
/// holds it for one inode check, so a longer wait means a hung appender.
const DRAIN_LOCK_WAIT: Duration = Duration::from_secs(30);
/// Opens of `embed.queue` per line before [`append`] gives up (D7 step 3).
const TRIES: u32 = 3;

/// Whether `path` names the file of `f`. An `lstat` error, `ENOENT`
/// included, is a mismatch (finding E6).
fn same_inode(f: &File, path: &Path) -> io::Result<bool> {
    let id = platform::file_id(f)?;
    Ok(platform::file_id_nofollow(path).is_ok_and(|p| p == id))
}

fn lock_within(f: &File, wait: Duration) -> io::Result<()> {
    let end = Instant::now() + wait;
    loop {
        match f.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
            Err(TryLockError::WouldBlock) => {
                return Err(io::Error::new(
                    ErrorKind::TimedOut,
                    format!("flock held for over {wait:?}"),
                ));
            }
            Err(TryLockError::Error(e)) => return Err(e),
        }
    }
}

/// D7 append of `graph_commit` to `embed.queue` in `dir`. The caller logs
/// an error and goes on: a lost line costs only the coverage row of that
/// commit (D4).
pub fn append(dir: &Path, graph_commit: &str) -> io::Result<()> {
    if !valid_sha(graph_commit) {
        return Err(io::Error::other(format!("not a graph commit id: {graph_commit:?}")));
    }
    let path = dir.join(QUEUE);
    for _ in 0..TRIES {
        // Read access too, for the last-byte check of step 4.
        let f = state::open(&path, OpenOptions::new().read(true).append(true).create(true))?;
        lock_within(&f, LOCK_WAIT)?;
        if !same_inode(&f, &path)? {
            // A drain sealed this inode: close (unlock) and open the path again.
            continue;
        }
        let len = f.metadata()?.len();
        if len >= MAX_BYTES {
            return Err(io::Error::other(format!(
                "{QUEUE} holds 1 MiB; line {graph_commit} not queued"
            )));
        }
        let mut line = Vec::with_capacity(42);
        let mut last = [0u8];
        if len > 0 {
            (&f).seek(SeekFrom::Start(len - 1))?;
            (&f).read_exact(&mut last)?;
            if last[0] != b'\n' {
                // A short write left a partial line (finding E8).
                line.push(b'\n');
            }
        }
        line.extend_from_slice(graph_commit.as_bytes());
        line.push(b'\n');
        let n = (&f).write(&line)?;
        if n != line.len() {
            return Err(io::Error::other(format!(
                "short write to {QUEUE}: {n} of {} bytes",
                line.len()
            )));
        }
        return Ok(());
    }
    Err(io::Error::other(format!(
        "{QUEUE} was renamed {TRIES} times during the append"
    )))
}

/// Whether a queue file of `dir` holds a byte (D7 drain step 2). The
/// watcher drain loop polls this (finding E16).
pub fn pending(dir: &Path) -> bool {
    [QUEUE, DRAINING]
        .iter()
        .any(|n| fs::symlink_metadata(dir.join(n)).is_ok_and(|m| m.is_file() && m.len() > 0))
}

/// The failure of the embed step of one line (D7 drain step 4).
#[derive(Debug)]
pub enum LineError {
    /// Bad input, a missing object, a fold, model, or data error: log the
    /// line and go to the next one.
    Permanent(String),
    /// A connection-level store error: stop and keep the sealed file.
    Transient(String),
}

/// The embed step for one graph commit (D4). Phase B gives the real one
/// (fold, keys, vector store).
pub trait EmbedCommit {
    fn embed(&mut self, graph_commit: &str) -> Result<(), LineError>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Drained {
    /// Another drain holds `embed.lock`.
    Busy,
    /// Both queue files are gone or empty.
    Done { embedded: usize, skipped: usize },
}

/// D7 drain step 3: renames `embed.queue` to `embed.queue.draining` under
/// the `flock` of `embed.queue`. `Ok(false)` when `embed.queue` is absent.
/// Any other failure changes nothing.
fn seal(dir: &Path) -> io::Result<bool> {
    let q = dir.join(QUEUE);
    let f = match state::open(&q, OpenOptions::new().read(true)) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    // An appender holds the lock for one write only.
    f.lock()?;
    if !same_inode(&f, &q)? {
        return Err(io::Error::other(format!(
            "{QUEUE} changed during the seal; nothing renamed"
        )));
    }
    platform::rename_noreplace(&q, &dir.join(DRAINING))
        .map_err(|e| io::Error::other(format!("seal of {QUEUE}: {e}")))?;
    Ok(true)
}

/// D7 drain (`giraph embed --queue`) over the queue files of `dir`. An
/// error is an exit with a non-zero status; the queue files keep every line
/// that is not done. The caller loads no model and opens no store before
/// `step` gets its first line (finding E9).
pub fn drain(dir: &Path, step: &mut impl EmbedCommit) -> io::Result<Drained> {
    drain_within(dir, step, DRAIN_LOCK_WAIT)
}

/// [`drain`] with a bound on the wait for the lock of the sealed file. On a
/// timeout the error is `TimedOut` and `embed.queue.draining` stays for the next drain.
fn drain_within(dir: &Path, step: &mut impl EmbedCommit, lock_wait: Duration) -> io::Result<Drained> {
    // Step 1.
    let lock = state::open(
        &dir.join(LOCK),
        OpenOptions::new().read(true).write(true).create(true).truncate(false),
    )?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(Drained::Busy),
        Err(TryLockError::Error(e)) => return Err(e),
    }
    let (mut embedded, mut skipped) = (0, 0);
    // Step 2.
    if !pending(dir) {
        return Ok(Drained::Done { embedded, skipped });
    }
    let sealed = dir.join(DRAINING);
    loop {
        // Step 3: the sealed file first, so lines run in write order.
        match fs::symlink_metadata(&sealed) {
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {
                if !seal(dir)? {
                    return Ok(Drained::Done { embedded, skipped });
                }
            }
            Err(e) => return Err(e),
        }
        // Step 4. An appender that opened `embed.queue` before the seal can
        // hold the lock of this file for its inode check: wait for it, so no
        // read meets a mandatory lock (add-windows-target D9, F-15).
        let f = state::open(&sealed, OpenOptions::new().read(true))?;
        lock_within(&f, lock_wait)
            .map_err(|e| io::Error::new(e.kind(), format!("{DRAINING} is not readable yet: {e}")))?;
        for line in BufReader::new(f).split(b'\n') {
            let line = line?;
            let s = String::from_utf8_lossy(&line);
            if s.is_empty() {
                continue;
            }
            let res = if valid_sha(&s) {
                step.embed(&s)
            } else {
                Err(LineError::Permanent("not a graph commit id".into()))
            };
            match res {
                Ok(()) => embedded += 1,
                Err(LineError::Permanent(e)) => {
                    eprintln!("giraph embed: line {s:?} skipped: {e}");
                    skipped += 1;
                }
                Err(LineError::Transient(e)) => {
                    return Err(io::Error::other(format!("line {s}: {e}; {DRAINING} kept")));
                }
            }
        }
        // Step 5.
        platform::unlink(&sealed)?;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    fn dir() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::TempDir::new().unwrap();
        let d = t.path().join("giraph");
        fs::create_dir(&d).unwrap();
        (t, d)
    }

    fn sha(i: usize) -> String {
        format!("{i:040x}")
    }

    /// Records each embedded line; `fail` maps a line to its error.
    #[derive(Default)]
    struct Fake {
        seen: Vec<String>,
        permanent: BTreeSet<String>,
        transient: BTreeSet<String>,
        /// Called before each line: models an append during the drain.
        during: Option<Box<dyn FnMut()>>,
    }

    impl EmbedCommit for Fake {
        fn embed(&mut self, c: &str) -> Result<(), LineError> {
            if let Some(f) = self.during.as_mut() {
                f();
            }
            if self.transient.contains(c) {
                return Err(LineError::Transient("store down".into()));
            }
            if self.permanent.contains(c) {
                return Err(LineError::Permanent("bad data".into()));
            }
            self.seen.push(c.to_owned());
            Ok(())
        }
    }

    fn read(d: &Path, name: &str) -> String {
        fs::read_to_string(d.join(name)).unwrap_or_default()
    }

    #[test]
    fn append_then_drain_in_order() {
        let (_t, d) = dir();
        assert!(!pending(&d));
        for i in 0..3 {
            append(&d, &sha(i)).unwrap();
        }
        assert!(pending(&d));
        assert_eq!(read(&d, QUEUE), format!("{}\n{}\n{}\n", sha(0), sha(1), sha(2)));
        let mut f = Fake::default();
        assert_eq!(
            drain(&d, &mut f).unwrap(),
            Drained::Done {
                embedded: 3,
                skipped: 0
            }
        );
        assert_eq!(f.seen, [sha(0), sha(1), sha(2)]);
        assert!(!d.join(QUEUE).exists() && !d.join(DRAINING).exists());
        assert!(d.join(LOCK).exists());
        // A second drain exits 0 and changes nothing.
        assert_eq!(
            drain(&d, &mut f).unwrap(),
            Drained::Done {
                embedded: 0,
                skipped: 0
            }
        );
        assert_eq!(f.seen.len(), 3);
    }

    #[test]
    #[cfg(unix)]
    fn append_refuses_bad_ids_and_a_symlink() {
        let (_t, d) = dir();
        assert!(append(&d, "HEAD").is_err());
        assert!(append(&d, &sha(0xab).to_uppercase()).is_err());
        let target = d.join("elsewhere");
        symlink(&target, d.join(QUEUE)).unwrap();
        assert!(append(&d, &sha(1)).is_err());
        assert!(!target.exists());
        assert!(!pending(&d));
    }

    #[test]
    fn append_stops_at_one_mib() {
        let (_t, d) = dir();
        fs::write(d.join(QUEUE), vec![b'\n'; MAX_BYTES as usize]).unwrap();
        let e = append(&d, &sha(1)).unwrap_err();
        assert!(e.to_string().contains("1 MiB"), "{e}");
        assert_eq!(fs::metadata(d.join(QUEUE)).unwrap().len(), MAX_BYTES);
    }

    #[test]
    fn append_times_out_on_a_held_lock() {
        let (_t, d) = dir();
        append(&d, &sha(0)).unwrap();
        let held = File::open(d.join(QUEUE)).unwrap();
        held.lock().unwrap();
        let start = Instant::now();
        let e = append(&d, &sha(1)).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::TimedOut);
        assert!(start.elapsed() >= LOCK_WAIT && start.elapsed() < LOCK_WAIT * 3);
    }

    #[test]
    fn drain_times_out_on_a_held_sealed_file_and_keeps_it() {
        let (_t, d) = dir();
        append(&d, &sha(0)).unwrap();
        assert!(seal(&d).unwrap());
        let held = File::open(d.join(DRAINING)).unwrap();
        held.lock().unwrap();
        let e = drain_within(&d, &mut Fake::default(), Duration::from_millis(100)).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::TimedOut);
        drop(held);
        assert_eq!(read(&d, DRAINING), format!("{}\n", sha(0)));
        let mut f = Fake::default();
        assert_eq!(
            drain(&d, &mut f).unwrap(),
            Drained::Done {
                embedded: 1,
                skipped: 0
            }
        );
    }

    #[test]
    fn glued_partial_line_is_repaired_by_the_next_append() {
        let (_t, d) = dir();
        fs::write(d.join(QUEUE), format!("{}\n{}", sha(0), &sha(1)[..7])).unwrap();
        append(&d, &sha(2)).unwrap();
        let mut f = Fake::default();
        assert_eq!(
            drain(&d, &mut f).unwrap(),
            Drained::Done {
                embedded: 2,
                skipped: 1
            }
        );
        assert_eq!(f.seen, [sha(0), sha(2)]);
    }

    #[test]
    fn permanent_error_skips_the_line() {
        let (_t, d) = dir();
        for i in 0..3 {
            append(&d, &sha(i)).unwrap();
        }
        let mut f = Fake {
            permanent: [sha(1)].into(),
            ..Fake::default()
        };
        assert_eq!(
            drain(&d, &mut f).unwrap(),
            Drained::Done {
                embedded: 2,
                skipped: 1
            }
        );
        assert_eq!(f.seen, [sha(0), sha(2)]);
    }

    #[test]
    fn transient_error_keeps_the_sealed_file_and_resumes_it_first() {
        let (_t, d) = dir();
        for i in 0..2 {
            append(&d, &sha(i)).unwrap();
        }
        let mut f = Fake {
            transient: [sha(1)].into(),
            ..Fake::default()
        };
        assert!(drain(&d, &mut f).is_err());
        assert_eq!(read(&d, DRAINING), format!("{}\n{}\n", sha(0), sha(1)));
        // A line appended after the seal waits behind the sealed file.
        append(&d, &sha(2)).unwrap();
        f.transient.clear();
        f.seen.clear();
        assert_eq!(
            drain(&d, &mut f).unwrap(),
            Drained::Done {
                embedded: 3,
                skipped: 0
            }
        );
        assert_eq!(f.seen, [sha(0), sha(1), sha(2)]);
    }

    #[test]
    fn append_during_a_drain_runs_after_the_sealed_lines() {
        let (_t, d) = dir();
        append(&d, &sha(0)).unwrap();
        let d2 = d.clone();
        let mut n = 0;
        let mut f = Fake {
            during: Some(Box::new(move || {
                n += 1;
                if n == 1 {
                    append(&d2, &sha(1)).unwrap();
                }
            })),
            ..Fake::default()
        };
        assert_eq!(
            drain(&d, &mut f).unwrap(),
            Drained::Done {
                embedded: 2,
                skipped: 0
            }
        );
        assert_eq!(f.seen, [sha(0), sha(1)]);
    }

    #[test]
    fn busy_drain_exits_and_changes_nothing() {
        let (_t, d) = dir();
        append(&d, &sha(0)).unwrap();
        let held = state::open(&d.join(LOCK), OpenOptions::new().write(true).create(true)).unwrap();
        held.lock().unwrap();
        assert_eq!(drain(&d, &mut Fake::default()).unwrap(), Drained::Busy);
        assert_eq!(read(&d, QUEUE), format!("{}\n", sha(0)));
    }

    #[test]
    fn seal_refuses_to_replace_a_sealed_file() {
        let (_t, d) = dir();
        append(&d, &sha(0)).unwrap();
        fs::write(d.join(DRAINING), "x").unwrap();
        assert!(seal(&d).is_err());
        assert_eq!(read(&d, QUEUE), format!("{}\n", sha(0)));
        assert_eq!(read(&d, DRAINING), "x");
    }

    #[test]
    fn seal_with_no_queue_is_done() {
        let (_t, d) = dir();
        assert!(!seal(&d).unwrap());
        // An empty sealed file is deleted, then the queue is sealed.
        fs::write(d.join(DRAINING), "").unwrap();
        append(&d, &sha(3)).unwrap();
        let mut f = Fake::default();
        assert_eq!(
            drain(&d, &mut f).unwrap(),
            Drained::Done {
                embedded: 1,
                skipped: 0
            }
        );
        assert!(!d.join(DRAINING).exists());
    }

    #[test]
    #[cfg(unix)]
    fn symlinked_sealed_file_is_refused() {
        let (_t, d) = dir();
        fs::write(d.join("real"), format!("{}\n", sha(0))).unwrap();
        symlink(d.join("real"), d.join(DRAINING)).unwrap();
        append(&d, &sha(1)).unwrap();
        let mut f = Fake::default();
        assert!(drain(&d, &mut f).is_err());
        assert!(f.seen.is_empty());
    }

    /// Task 5.5: appenders race a drain that seals in a loop. Every line
    /// whose append succeeded is embedded or still in a queue file.
    #[test]
    #[cfg_attr(windows, ignore = "the embed feature is not supported on Windows (design Non-Goals)")]
    fn stress_concurrent_appends_and_drains() {
        let (_t, d) = dir();
        let stop = Arc::new(AtomicBool::new(false));
        let writers: Vec<_> = (0..4)
            .map(|w| {
                let d = d.clone();
                std::thread::spawn(move || {
                    let mut ok = Vec::new();
                    for i in 0..200 {
                        let s = sha(w * 1000 + i);
                        if append(&d, &s).is_ok() {
                            ok.push(s);
                        }
                    }
                    ok
                })
            })
            .collect();
        let drainer = {
            let (d, stop) = (d.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut f = Fake::default();
                while !stop.load(Ordering::SeqCst) {
                    drain(&d, &mut f).unwrap();
                }
                f.seen
            })
        };
        let written: Vec<String> = writers.into_iter().flat_map(|w| w.join().unwrap()).collect();
        stop.store(true, Ordering::SeqCst);
        let mut seen = drainer.join().unwrap();
        let left = read(&d, QUEUE) + &read(&d, DRAINING);
        seen.extend(left.lines().map(str::to_owned));
        let seen: BTreeSet<String> = seen.into_iter().collect();
        assert!(written.len() > 700, "too many appends failed: {}", written.len());
        for s in &written {
            assert!(seen.contains(s), "lost line {s}");
        }
    }
}
