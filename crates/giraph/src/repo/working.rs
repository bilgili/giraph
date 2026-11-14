//! `deltas/WORKING.jsonl` of one graph worktree (AC-9, design D8, D12, D16,
//! findings F1, F6). The single owner of the file: `sync` (stale delete) and
//! `watch` (write, empty delete, stop delete) call only this. Callers hold
//! the graph lock. The file stays untracked: graph commits are built with
//! plumbing from explicit tree entries (D8), never from the worktree.

use std::path::PathBuf;

use super::{Error, GraphRepo, Result};
use crate::graph::codec::{MAX_DELTA_BYTES, check_limits};

/// `deltas/WORKING.jsonl` of the graph worktree of the calling source worktree.
pub struct Working {
    path: PathBuf,
}

impl GraphRepo {
    pub fn working(&self) -> Working {
        Working {
            path: self.worktree.join("deltas").join("WORKING.jsonl"),
        }
    }
}

impl Working {
    /// Header `base_source_sha`; `None` when the file is absent or its
    /// header does not parse.
    pub fn base(&self) -> Option<String> {
        let text = std::fs::read_to_string(&self.path).ok()?;
        let h: serde_json::Value = serde_json::from_str(text.lines().next()?).ok()?;
        h.get("base_source_sha")?.as_str().map(str::to_owned)
    }

    /// The bytes of the file and their blake3 hash, from one open and one
    /// read; `None` when the file is absent. A reader keys its cache by the
    /// hash, never by the file identity (add-mcp-query-server D4, R3). A
    /// file over the codec limit is refused.
    pub fn read(&self) -> Result<Option<(Vec<u8>, [u8; 32])>> {
        use std::io::Read;
        let f = match std::fs::File::open(&self.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            other => other?,
        };
        let mut bytes = Vec::new();
        f.take(MAX_DELTA_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_DELTA_BYTES {
            return Err(Error::Refused("WORKING.jsonl is over the delta limit".into()));
        }
        let hash = *blake3::hash(&bytes).as_bytes();
        Ok(Some((bytes, hash)))
    }

    /// Writes `deltas/WORKING.jsonl.tmp` in the same directory, then renames
    /// it over the file, so a reader never sees a partial file. The one
    /// owner of the working-delta limits (D17): a delta over the codec
    /// limits is refused here, so every reader can decode the file.
    pub(crate) fn write_atomic(&self, bytes: &[u8]) -> Result<()> {
        check_limits(bytes).map_err(|e| Error::Refused(format!("WORKING.jsonl not written: {e}")))?;
        let tmp = self.path.with_extension("jsonl.tmp");
        std::fs::create_dir_all(self.path.parent().expect("has parent"))?;
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    /// Deletes the file; an absent file is not an error.
    pub(crate) fn remove(&self) -> Result<()> {
        match crate::platform::unlink(&self.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Task 5.8: the watcher replaces the file while a reader holds it open.
    /// The open handle keeps the old bytes; a new open reads the new bytes.
    /// Unix-runnable; Windows rename-while-open is checked by hand (7.4).
    #[test]
    #[cfg_attr(
        wine,
        ignore = "Wine refuses the rename of an open file (review F-19); task 7.4 checks Windows"
    )]
    fn replace_while_a_reader_holds_the_file_open() {
        use std::io::Read;
        let t = tempfile::TempDir::new().unwrap();
        let w = Working {
            path: t.path().join("deltas").join("WORKING.jsonl"),
        };
        w.write_atomic(b"old\n").unwrap();
        let mut held = std::fs::File::open(&w.path).unwrap();
        w.write_atomic(b"new\n").unwrap();
        let mut old = String::new();
        held.read_to_string(&mut old).unwrap();
        assert_eq!(old, "old\n");
        assert_eq!(w.read().unwrap().unwrap().0, b"new\n");
    }
}
