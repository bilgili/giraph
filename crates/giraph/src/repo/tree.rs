//! Read-only [`TreeView`] over a source repository (design D1 `repo`, D15).
//!
//! `git ls-tree -r -z --full-tree <rev>` lists the tree once; `git cat-file
//! --batch` streams blob bytes on demand. Every child goes through
//! [`super::git`], the single runner that scrubs `GIT_*` (D8).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use super::read::{self, CatFile, Limited};
use super::{Error, Result, git, run};
use crate::graph::build::{Blob, TreeView, read_blob};

/// A commit tree: regular blobs by path, blob bytes through `cat-file --batch`.
pub struct GitTree {
    dir: PathBuf,
    /// Regular blobs (`100644`, `100755`) with UTF-8 paths → object id.
    blobs: BTreeMap<String, String>,
    batch: RefCell<Option<CatFile>>,
}

impl GitTree {
    /// List the tree of `rev`. Skips symbolic links (`120000`), gitlinks
    /// (`160000`), and non-UTF-8 paths (one log line each).
    pub fn open(dir: &Path, rev: &str) -> Result<GitTree> {
        let out = run(git(dir).args(["ls-tree", "-r", "-z", "--full-tree", rev]), None)?;
        let mut blobs = BTreeMap::new();
        for entry in out.split(|b| *b == 0).filter(|e| !e.is_empty()) {
            // "<mode> SP <type> SP <oid> TAB <path>"
            let tab = entry
                .iter()
                .position(|b| *b == b'\t')
                .ok_or_else(|| Error::Git("malformed ls-tree entry".into()))?;
            let meta = String::from_utf8_lossy(&entry[..tab]);
            let mut f = meta.split(' ');
            let (mode, oid) = (f.next().unwrap_or(""), f.nth(1).unwrap_or(""));
            if mode != "100644" && mode != "100755" {
                continue;
            }
            match std::str::from_utf8(&entry[tab + 1..]) {
                Ok(p) => {
                    blobs.insert(p.to_owned(), oid.to_owned());
                }
                Err(_) => crate::log_line(format_args!(
                    "giraph: skipping non-UTF-8 path {}",
                    String::from_utf8_lossy(&entry[tab + 1..])
                )),
            }
        }
        Ok(GitTree {
            dir: dir.to_owned(),
            blobs,
            batch: RefCell::new(None),
        })
    }

    /// Every regular blob of this tree: path to object id
    /// (add-document-ingest D2).
    pub fn blobs(&self) -> &BTreeMap<String, String> {
        &self.blobs
    }

    /// The blob `oid` of this repository with at most `max_bytes` bytes in
    /// memory ([`read::blob`]), through the batch of this tree.
    pub fn blob_limited(&self, oid: &str, max_bytes: u64) -> Result<Limited> {
        let mut slot = self.batch.borrow_mut();
        if slot.is_none() {
            *slot = Some(CatFile::spawn(&self.dir)?);
        }
        let res = read::blob(slot.as_mut().expect("batch started"), oid, max_bytes);
        if res.is_err() {
            *slot = None;
        }
        res
    }

    /// Whether `path` is a regular blob of this tree (D15 domain).
    pub fn contains(&self, path: &str) -> bool {
        self.blobs.contains_key(path)
    }

    /// One blob through the persistent `cat-file --batch`. The size in the
    /// header is untrusted, so [`read_blob`] holds at most the 1 MiB cap
    /// plus one byte and hashes the rest (Codex B2).
    fn read_object(&self, oid: &str) -> Result<Blob> {
        let mut slot = self.batch.borrow_mut();
        if slot.is_none() {
            *slot = Some(CatFile::spawn(&self.dir)?);
        }
        let b = slot.as_mut().expect("batch started");
        let res = b
            .ask(oid)
            .and_then(|()| b.header())
            .and_then(|size| b.body_to(size, |r| read_blob(r, size)));
        if res.is_err() {
            // The stream position is unknown now: start a new child next time.
            *slot = None;
        }
        res
    }
}

impl TreeView for GitTree {
    fn files(&self) -> io::Result<Vec<String>> {
        Ok(self
            .blobs
            .keys()
            .filter(|p| gg_extract::is_indexable(p))
            .cloned()
            .collect())
    }

    fn blob(&self, path: &str) -> io::Result<Option<Blob>> {
        match self.blobs.get(path) {
            Some(oid) => self.read_object(oid).map(Some).map_err(io::Error::other),
            None => Ok(None),
        }
    }
}
