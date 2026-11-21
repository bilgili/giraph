//! `giraph docs [--rev <rev>]` and `giraph docs --queue` (add-document-ingest
//! D7, D12). Both probe the extractor version first, put the fingerprint
//! first in `current`, then extract the documents with no entry, one at a
//! time, in path order.
//!
//! Each store write takes the graph lock and reads `giraph.graphRepo` again
//! (`GraphRepo::lock_named`, the uninstall key rule): the store is inside
//! the graph repository, so after `giraph uninstall` unsets the key no run
//! writes into it. The lock covers the file write only, never an extractor
//! run.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::domain::{DOC_MAX_BYTES, Doc, is_lfs_pointer};
use super::entry::{Entry, SCHEMA};
use super::extract::{Extractor, fingerprint};
use super::store::{self, FAIL_TTL, Store};
use super::{EXTRACTOR_KEY, extractor_line};
use crate::queue::{self, Drained, LineError, Step};
use crate::repo::read::{Limited, source_head};
use crate::repo::tree::GitTree;
use crate::repo::{self, GraphRepo, common_dir};
use crate::{platform, state, supervise};

const USAGE: &str = "usage: giraph docs [--rev <rev>] | giraph docs --queue";
/// The longest wait for the graph lock of one store write.
const STORE_LOCK_WAIT: Duration = Duration::from_secs(30);

/// Why a store write did not happen.
enum StoreErr {
    /// `giraph.graphRepo` no longer names the graph repository.
    Gone,
    Io(String),
}

/// The result of one document.
enum One {
    Extracted,
    Skipped(String),
    Failed(String),
    VersionChanged,
    Store(StoreErr),
}

/// One probed extractor and its store.
struct Work<'r> {
    repo: &'r GraphRepo,
    store: Store,
    ex: Extractor,
    fp: String,
    version: String,
    /// Whether `fp` was not first in `current` before the probe.
    new_fp: bool,
}

impl<'r> Work<'r> {
    /// The version request, then `current` (D4). `Err` is the message.
    fn probe(repo: &'r GraphRepo, line: &str, top: &Path) -> Result<Work<'r>, (bool, String)> {
        let common = common_dir(&repo.path).map_err(|e| (false, e.to_string()))?;
        let ex = Extractor::new(line, top);
        let version = ex
            .version()
            .map_err(|e| (false, format!("the version request failed: {e}")))?;
        let fp = fingerprint(line, &version);
        let mut w = Work {
            repo,
            store: Store::at(&store::dir_of(&common)),
            ex,
            fp,
            version,
            new_fp: false,
        };
        let (fp, version) = (w.fp.clone(), w.version.clone());
        let first = w
            .locked(|s| {
                s.sweep_tmp();
                s.put_current(&fp, &version)
            })
            .map_err(|e| match e {
                StoreErr::Gone => (true, gone()),
                StoreErr::Io(m) => (false, m),
            })?;
        w.new_fp = !first;
        Ok(w)
    }

    /// `f` on the store under the graph lock, after the key check. A busy
    /// lock is not a store failure: the wait goes on, so a paid extractor
    /// answer is kept until the lock is free, the drain deadline, or a
    /// signal (I1). Only a gone key drops the answer.
    fn locked<T>(&mut self, f: impl FnOnce(&Store) -> std::io::Result<T>) -> Result<T, StoreErr> {
        let _lock = loop {
            match self.repo.lock_named(STORE_LOCK_WAIT) {
                Ok(l) => break l,
                Err(repo::Error::KeyGone) => return Err(StoreErr::Gone),
                Err(repo::Error::LockTimeout) => {
                    crate::log_line(format_args!("giraph docs: the graph lock is busy; waiting"));
                }
                Err(e) => return Err(StoreErr::Io(e.to_string())),
            }
        };
        self.store = Store::open(self.store.dir()).map_err(|e| StoreErr::Io(e.to_string()))?;
        f(&self.store).map_err(|e| StoreErr::Io(format!("document store: {e}")))
    }

    /// Extracts one document and writes its entry or its failure marker.
    fn one(&mut self, tree: &GitTree, d: &Doc) -> One {
        let bytes = match tree.blob_limited(&d.blob, DOC_MAX_BYTES) {
            Ok(Limited::Over(n)) => return One::Skipped(format!("{n} bytes, over 8 MiB")),
            Ok(Limited::Bytes(b)) if is_lfs_pointer(&b) => return One::Skipped("a Git LFS pointer".into()),
            Ok(Limited::Bytes(b)) => Ok(b),
            // A blob that cannot be read (a missing object of a partial
            // clone, a corrupt object) is a document failure, not a store
            // failure: it gets a marker, so the drain goes past it (D7).
            Err(e) => Err(format!("cannot read the blob: {e}")),
        };
        let (fp, blob) = (self.fp.clone(), d.blob.clone());
        let answer = match bytes.and_then(|b| self.ex.extract(d, &b).map_err(|e| e.to_string())) {
            Ok(a) => a,
            Err(why) => {
                return match self.locked(|s| s.mark_failed(&fp, &blob)) {
                    Ok(()) => One::Failed(why),
                    Err(s) => One::Store(s),
                };
            }
        };
        if answer.version != self.version {
            return One::VersionChanged;
        }
        let e = Entry {
            schema: SCHEMA,
            blob,
            fp,
            media_type: d.media_type.to_owned(),
            concepts: answer.concepts,
        };
        match self.locked(|s| s.write_entry(&e)) {
            Ok(()) => One::Extracted,
            Err(s) => One::Store(s),
        }
    }
}

fn gone() -> String {
    "giraph.graphRepo no longer names this graph repository; nothing written".into()
}

fn log_doc(d: &Doc, why: &str) {
    crate::log_line(format_args!("giraph docs: {} ({}): {why}", d.path, d.blob));
}

fn tree_docs(repo: &GraphRepo, sha: &str) -> Result<(GitTree, Vec<Doc>), String> {
    super::tree_documents(&repo.source, sha).map_err(|e| e.to_string())
}

fn open_repo(cwd: &Path) -> Result<GraphRepo, String> {
    repo::marker::open(cwd)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "no graph repository; run `giraph init`".into())
}

fn worktree_top(cwd: &Path, repo: &GraphRepo) -> PathBuf {
    repo::toplevel(cwd)
        .ok()
        .flatten()
        .unwrap_or_else(|| repo.source.clone())
}

/// `giraph docs [--rev <rev>]` (D12).
fn docs(cwd: &Path, rev: &str) -> Result<(), String> {
    let repo = open_repo(cwd)?;
    let sha = repo::resolve_commit(&repo.source, rev).map_err(|e| e.to_string())?;
    let Some(line) = extractor_line(&repo)? else {
        return Err(format!("no document extractor: set git config {EXTRACTOR_KEY}"));
    };
    platform::end_extractor_on_signals();
    let top = worktree_top(cwd, &repo);
    let mut w = Work::probe(&repo, &line, &top).map_err(|(_, m)| m)?;
    let (tree, all) = tree_docs(&repo, &sha)?;
    let cached = all.iter().filter(|d| w.store.has_entry(&w.fp, &d.blob)).count();
    let todo: Vec<&Doc> = all.iter().filter(|d| !w.store.has_entry(&w.fp, &d.blob)).collect();
    if w.new_fp {
        println!("new extractor fingerprint: {} documents to extract", todo.len());
    }
    let (mut extracted, mut skipped, mut failed) = (0, 0, 0);
    for d in todo {
        // One blob at two paths: the first path wrote the entry.
        if w.store.has_entry(&w.fp, &d.blob) {
            continue;
        }
        match w.one(&tree, d) {
            One::Extracted => extracted += 1,
            One::Skipped(why) => {
                log_doc(d, &format!("skipped: {why}"));
                skipped += 1;
            }
            One::Failed(why) => {
                log_doc(d, &why);
                failed += 1;
            }
            One::VersionChanged => {
                return Err("extractor version changed during the run; run giraph docs again".into());
            }
            One::Store(StoreErr::Gone) => return Err(gone()),
            One::Store(StoreErr::Io(m)) => return Err(m),
        }
    }
    println!("extracted {extracted}, cached {cached}, skipped {skipped}, failed {failed}");
    if failed > 0 {
        return Err(format!("{failed} documents failed"));
    }
    Ok(())
}

/// The queue step (D7): the first line of a drain child extracts the
/// documents of `HEAD`; each later line is done at once.
struct Drainer<'r> {
    repo: &'r GraphRepo,
    top: PathBuf,
    done: bool,
}

impl Step for Drainer<'_> {
    fn run(&mut self, line: &str) -> Result<(), LineError> {
        if self.done {
            return Ok(());
        }
        let Some(ex_line) = extractor_line(self.repo).map_err(LineError::Transient)? else {
            return Err(LineError::Permanent(format!("{EXTRACTOR_KEY} is not set")));
        };
        let mut w = Work::probe(self.repo, &ex_line, &self.top).map_err(|(gone, m)| {
            if gone {
                LineError::Permanent(m)
            } else {
                LineError::Transient(m)
            }
        })?;
        let Some(head) = source_head(&self.repo.source).map_err(|e| LineError::Transient(e.to_string()))? else {
            self.done = true;
            return Ok(());
        };
        let (tree, all) = tree_docs(self.repo, &head).map_err(LineError::Transient)?;
        if w.new_fp {
            println!("new extractor fingerprint for line {line}");
        }
        let (mut extracted, mut failed) = (0, 0);
        for d in &all {
            if w.store.has_entry(&w.fp, &d.blob) || w.store.failed_within(&w.fp, &d.blob, FAIL_TTL) {
                continue;
            }
            match w.one(&tree, d) {
                One::Extracted => extracted += 1,
                One::Skipped(why) => log_doc(d, &format!("skipped: {why}")),
                One::Failed(why) => {
                    log_doc(d, &why);
                    failed += 1;
                }
                One::VersionChanged => {
                    return Err(LineError::Transient(
                        "extractor version changed during the drain".into(),
                    ));
                }
                One::Store(StoreErr::Gone) => return Err(LineError::Permanent(gone())),
                One::Store(StoreErr::Io(m)) => return Err(LineError::Transient(m)),
            }
        }
        println!("{head}: extracted {extracted}, failed {failed}");
        self.done = true;
        Ok(())
    }
}

/// `giraph docs --queue`: the drain child of the watcher, or a manual run.
/// Exit 0 when the queue is empty, another drain runs, or the lines are done.
fn drain(cwd: &Path) -> Result<(), String> {
    // An orphaned drain ends its own group, and the extractor group first.
    supervise::worker_init();
    platform::end_extractor_on_signals();
    let top = repo::toplevel(cwd)
        .map_err(|e| e.to_string())?
        .ok_or("docs --queue needs a worktree")?;
    let dir = state::dir(&top).map_err(|e| e.to_string())?;
    if !queue::pending(&queue::DOCS, &dir) {
        return Ok(());
    }
    let repo = open_repo(cwd)?;
    let mut step = Drainer {
        repo: &repo,
        top,
        done: false,
    };
    match queue::drain(&queue::DOCS, &dir, &mut step).map_err(|e| e.to_string())? {
        Drained::Busy => println!("another drain runs"),
        Drained::Done { done, skipped } if done + skipped > 0 => {
            println!("drained {done} lines, skipped {skipped}");
        }
        Drained::Done { .. } => {}
    }
    Ok(())
}

/// The `giraph docs` command line. An error text that starts with
/// `usage: ` is a usage error.
pub fn main(cwd: &Path, args: &[String]) -> Result<(), String> {
    let res = match args {
        [] => docs(cwd, "HEAD"),
        [f, rev] if f == "--rev" => docs(cwd, rev),
        [f] if f == "--queue" => drain(cwd),
        _ => return Err(USAGE.into()),
    };
    res.map_err(|e| format!("docs: {e}"))
}
