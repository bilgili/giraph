//! Overlay [`TreeView`] (design D12, D15): the `HEAD` tree with disk bytes for
//! the paths that `git status` lists. A listed path counts only when it is a
//! regular file on disk (`symlink_metadata`), so symbolic links, directories,
//! and deleted files are absent, the same domain as `GitTree`.

use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;

use crate::graph::TreeView;
use crate::graph::affected::Changes;
use crate::graph::build::{Blob, read_blob};
use crate::repo::tree::GitTree;

pub struct Overlay {
    top: PathBuf,
    head: GitTree,
    dirty: BTreeSet<String>,
}

impl Overlay {
    pub fn new(top: PathBuf, head: GitTree, dirty: BTreeSet<String>) -> Overlay {
        Overlay { top, head, dirty }
    }

    fn on_disk(&self, path: &str) -> bool {
        std::fs::symlink_metadata(self.top.join(path)).is_ok_and(|m| m.is_file())
    }

    /// Changed paths from `HEAD` to the working tree (D7 step 2). A path whose
    /// presence in the tree domain differs is added or deleted. Renames are
    /// not detected; lineage still pairs by body hash (D9 case 2).
    pub fn changes(&self) -> Changes {
        Changes {
            changed: self.dirty.clone(),
            added_deleted: self
                .dirty
                .iter()
                .filter(|p| self.head.contains(p) != self.on_disk(p))
                .cloned()
                .collect(),
            renames: Default::default(),
        }
    }
}

impl TreeView for Overlay {
    fn files(&self) -> io::Result<Vec<String>> {
        let mut files: BTreeSet<String> = self
            .head
            .files()?
            .into_iter()
            .filter(|p| !self.dirty.contains(p))
            .collect();
        files.extend(
            self.dirty
                .iter()
                .filter(|p| gg_extract::is_indexable(p) && self.on_disk(p))
                .cloned(),
        );
        Ok(files.into_iter().collect())
    }

    fn blob(&self, path: &str) -> io::Result<Option<Blob>> {
        if !self.dirty.contains(path) {
            return self.head.blob(path);
        }
        if !self.on_disk(path) {
            return Ok(None);
        }
        // Capped read (Codex B2): a large working file is hashed, not loaded.
        match std::fs::File::open(self.top.join(path)) {
            Ok(f) => {
                let hint = f.metadata().map_or(0, |m| m.len());
                read_blob(f, hint).map(Some)
            }
            // Deleted since `files()`: absent, the next cycle sees the event.
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}
