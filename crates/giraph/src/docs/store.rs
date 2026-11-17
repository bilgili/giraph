//! The document store (add-document-ingest D1, D4, D7):
//! `<graph common dir>/giraph/docs/v1/` with `current`, `<fp>/<blob>.json`,
//! `<fp>/<blob>.failed`, and `tmp/`. An entry never changes after it
//! exists: an exclusive temporary file, `sync_all`, then a rename with no
//! replace. Directories mode 0700, files mode 0600, every open with
//! `O_NOFOLLOW` (through [`platform`]).

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use super::entry::Entry;
use crate::platform;

/// The `current` list keeps this many fingerprints, newest first.
pub const CURRENT_MAX: usize = 4;
/// The drain skips a blob whose failure marker is younger.
pub const FAIL_TTL: Duration = Duration::from_secs(24 * 3600);
/// A temporary file older than this is from a killed writer.
const TMP_TTL: Duration = Duration::from_secs(24 * 3600);
/// The size limit of a file that the store reads.
const MAX_READ: u64 = 4 << 20;

static SEQ: AtomicU64 = AtomicU64::new(0);

/// The store directory of the graph common directory `common`.
pub fn dir_of(common: &Path) -> PathBuf {
    common.join("giraph").join("docs").join("v1")
}

fn hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `fp` and `blob` can name store files.
pub fn valid_key(fp: &str, blob: &str) -> bool {
    hex(fp, 32) && hex(blob, 40)
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// The store at `dir` for reads: it creates nothing.
    pub fn at(dir: &Path) -> Store {
        Store { dir: dir.to_owned() }
    }

    /// The store at `dir` for writes: it creates `dir` and `tmp/` (and the
    /// two parents) with mode 0700.
    pub fn open(dir: &Path) -> io::Result<Store> {
        let docs = dir
            .parent()
            .ok_or_else(|| io::Error::other("store path has no parent"))?;
        if let Some(giraph) = docs.parent() {
            platform::private_dir(giraph)?;
        }
        platform::private_dir(docs)?;
        platform::private_dir(dir)?;
        platform::private_dir(&dir.join("tmp"))?;
        Ok(Store::at(dir))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn file(&self, fp: &str, blob: &str, ext: &str) -> PathBuf {
        self.dir.join(fp).join(format!("{blob}.{ext}"))
    }

    fn read_small(path: &Path) -> io::Result<Option<Vec<u8>>> {
        match platform::open_private(path, OpenOptions::new().read(true)) {
            Ok(f) => {
                let mut v = Vec::new();
                f.take(MAX_READ).read_to_end(&mut v)?;
                Ok(Some(v))
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Whether `<fp>/<blob>.json` exists.
    pub fn has_entry(&self, fp: &str, blob: &str) -> bool {
        fs::symlink_metadata(self.file(fp, blob, "json")).is_ok_and(|m| m.is_file())
    }

    /// The modification time and size of `<fp>/<blob>.json`, `None` when
    /// absent. A reader cache checks it on each hit: a user can delete the
    /// store, and a new run can write another entry at the same key (D9).
    pub fn entry_stamp(&self, fp: &str, blob: &str) -> Option<(Option<SystemTime>, u64)> {
        fs::symlink_metadata(self.file(fp, blob, "json"))
            .ok()
            .filter(|m| m.is_file())
            .map(|m| (m.modified().ok(), m.len()))
    }

    /// The bytes of `<fp>/<blob>.json`, `None` when absent.
    pub fn read_entry(&self, fp: &str, blob: &str) -> io::Result<Option<Vec<u8>>> {
        Store::read_small(&self.file(fp, blob, "json"))
    }

    /// The file names in `<fp>/`; an absent directory gives an empty set.
    pub fn names(&self, fp: &str) -> io::Result<BTreeSet<String>> {
        match fs::read_dir(self.dir.join(fp)) {
            Ok(d) => Ok(d.flatten().filter_map(|e| e.file_name().into_string().ok()).collect()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(BTreeSet::new()),
            Err(e) => Err(e),
        }
    }

    /// A new temporary file `tmp/<pid>-<n>`: the exclusive create gives it
    /// one writer, so a name of a killed writer is never written again.
    fn tmp(&self) -> io::Result<(PathBuf, fs::File)> {
        loop {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let p = self.dir.join("tmp").join(format!("{}-{n}", std::process::id()));
            match platform::create_private(&p) {
                Ok(f) => return Ok((p, f)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }

    /// Writes `bytes` to a new temporary file and syncs it.
    fn staged(&self, bytes: &[u8]) -> io::Result<PathBuf> {
        let (p, mut f) = self.tmp()?;
        let res = f.write_all(bytes).and_then(|()| f.sync_all());
        if let Err(e) = res {
            let _ = fs::remove_file(&p);
            return Err(e);
        }
        Ok(p)
    }

    /// Writes `e` as `<fp>/<blob>.json` unless it exists. An existing entry
    /// counts as done. Deletes the failure marker of the blob.
    pub fn write_entry(&self, e: &Entry) -> io::Result<()> {
        if !valid_key(&e.fp, &e.blob) {
            return Err(io::Error::other("bad entry key"));
        }
        platform::private_dir(&self.dir.join(&e.fp))?;
        let tmp = self.staged(&e.to_bytes())?;
        match platform::rename_noreplace(&tmp, &self.file(&e.fp, &e.blob, "json")) {
            Ok(()) => {}
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&tmp);
            }
            Err(err) => {
                let _ = fs::remove_file(&tmp);
                return Err(err);
            }
        }
        match fs::remove_file(self.file(&e.fp, &e.blob, "failed")) {
            Err(err) if err.kind() != ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        }
    }

    /// Creates `<fp>/<blob>.failed`, or sets its modification time to now.
    pub fn mark_failed(&self, fp: &str, blob: &str) -> io::Result<()> {
        if !valid_key(fp, blob) {
            return Err(io::Error::other("bad marker key"));
        }
        platform::private_dir(&self.dir.join(fp))?;
        let f = platform::open_private(
            &self.file(fp, blob, "failed"),
            OpenOptions::new().write(true).create(true),
        )?;
        f.set_modified(SystemTime::now())
    }

    /// Whether `<fp>/<blob>.failed` exists and is younger than `ttl`.
    pub fn failed_within(&self, fp: &str, blob: &str, ttl: Duration) -> bool {
        fs::symlink_metadata(self.file(fp, blob, "failed"))
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < ttl) || t > SystemTime::now())
    }

    /// The `current` list: `(fp, version)`, newest first. `None` when absent.
    pub fn current(&self) -> io::Result<Option<Vec<(String, String)>>> {
        let Some(bytes) = Store::read_small(&self.dir.join("current"))? else {
            return Ok(None);
        };
        Ok(Some(
            String::from_utf8_lossy(&bytes)
                .lines()
                .filter_map(|l| l.split_once(' '))
                .filter(|(fp, _)| hex(fp, 32))
                .map(|(a, b)| (a.to_owned(), b.to_owned()))
                .take(CURRENT_MAX)
                .collect(),
        ))
    }

    /// Moves `fp` to the front of `current` (D4), adds it when new, and
    /// keeps [`CURRENT_MAX`] lines. Returns whether `fp` was first before.
    /// The last writer wins: a lost fingerprint comes back at its next probe.
    pub fn put_current(&self, fp: &str, version: &str) -> io::Result<bool> {
        let mut list = self.current()?.unwrap_or_default();
        let was_first = list.first().is_some_and(|(f, _)| f == fp);
        list.retain(|(f, _)| f != fp);
        list.insert(0, (fp.to_owned(), version.to_owned()));
        list.truncate(CURRENT_MAX);
        let text: String = list.iter().map(|(f, v)| format!("{f} {v}\n")).collect();
        let tmp = self.staged(text.as_bytes())?;
        fs::rename(&tmp, self.dir.join("current")).inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })?;
        Ok(was_first)
    }

    /// Deletes the files in `tmp/` older than 24 hours.
    pub fn sweep_tmp(&self) {
        let Ok(d) = fs::read_dir(self.dir.join("tmp")) else {
            return;
        };
        for e in d.flatten() {
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|a| a > TMP_TTL));
            if old {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docs::entry::SCHEMA;

    fn store() -> (tempfile::TempDir, Store) {
        let t = tempfile::tempdir().unwrap();
        let s = Store::open(&dir_of(t.path())).unwrap();
        (t, s)
    }

    fn entry(fp: &str, blob: &str, name: &str) -> Entry {
        Entry {
            schema: SCHEMA,
            blob: blob.into(),
            fp: fp.into(),
            media_type: "text/plain".into(),
            concepts: vec![crate::docs::entry::Concept {
                name: name.into(),
                summary: String::new(),
                span: [0, 0],
                mentions: vec![],
            }],
        }
    }

    #[test]
    fn a_stale_temporary_file_makes_the_writer_take_the_next_name() {
        let (_t, s) = store();
        let (fp, blob) = ("a".repeat(32), "b".repeat(40));
        let next = SEQ.load(Ordering::Relaxed);
        for n in next..next + 3 {
            fs::write(s.dir.join("tmp").join(format!("{}-{n}", std::process::id())), "torn").unwrap();
        }
        s.write_entry(&entry(&fp, &blob, "x")).unwrap();
        let got = Entry::parse(&s.read_entry(&fp, &blob).unwrap().unwrap(), &fp, &blob).unwrap();
        assert_eq!(got.concepts[0].name, "x");
        // The stale files stay; only the sweep removes old ones.
        assert_eq!(fs::read_dir(s.dir.join("tmp")).unwrap().count(), 3);
    }

    #[test]
    fn an_entry_never_changes_and_the_write_deletes_the_marker() {
        let (_t, s) = store();
        let (fp, blob) = ("a".repeat(32), "c".repeat(40));
        s.mark_failed(&fp, &blob).unwrap();
        assert!(s.failed_within(&fp, &blob, FAIL_TTL));
        s.write_entry(&entry(&fp, &blob, "first")).unwrap();
        assert!(!s.failed_within(&fp, &blob, FAIL_TTL));
        s.write_entry(&entry(&fp, &blob, "second")).unwrap();
        let got = Entry::parse(&s.read_entry(&fp, &blob).unwrap().unwrap(), &fp, &blob).unwrap();
        assert_eq!(got.concepts[0].name, "first");
        assert_eq!(fs::read_dir(s.dir.join("tmp")).unwrap().count(), 0);
        assert!(s.names(&fp).unwrap().contains(&format!("{blob}.json")));
        assert!(s.write_entry(&entry("../x", &blob, "y")).is_err());
    }

    #[test]
    fn current_keeps_four_newest_first() {
        let (_t, s) = store();
        assert_eq!(s.current().unwrap(), None);
        let fp = |i: u8| format!("{i:032x}");
        assert!(!s.put_current(&fp(1), "v 1").unwrap());
        assert!(s.put_current(&fp(1), "v 1").unwrap());
        for i in 2..=5 {
            assert!(!s.put_current(&fp(i), &format!("v {i}")).unwrap());
        }
        let list: Vec<String> = s.current().unwrap().unwrap().into_iter().map(|(f, _)| f).collect();
        assert_eq!(list, [fp(5), fp(4), fp(3), fp(2)]);
        // A known fingerprint moves to the front.
        assert!(!s.put_current(&fp(3), "v 3").unwrap());
        let list = s.current().unwrap().unwrap();
        assert_eq!(list[0], (fp(3), "v 3".to_owned()));
        assert_eq!(list.len(), 4);
    }

    #[cfg(unix)]
    #[test]
    fn modes_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let (_t, s) = store();
        let (fp, blob) = ("d".repeat(32), "e".repeat(40));
        s.write_entry(&entry(&fp, &blob, "x")).unwrap();
        let mode = |p: PathBuf| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(s.dir.clone()), 0o700);
        assert_eq!(mode(s.dir.join(&fp)), 0o700);
        assert_eq!(mode(s.file(&fp, &blob, "json")), 0o600);
    }
}
