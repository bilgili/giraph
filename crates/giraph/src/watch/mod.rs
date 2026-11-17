//! `giraph watch` (design D12, D10 F4, findings F2 and F5).
//!
//! # Design note (slice 11)
//!
//! `watch` owns the loop and `deltas/WORKING.jsonl` of the graph worktree.
//! `sync` owns the `HEAD` repair, `graph` computes, `repo` reads git.
//! The daemon loop holds no lock and runs no cycle itself: each cycle is a
//! `watch --cycle` child under [`supervise::run`], so the hard deadline kills
//! a stalled cycle and its git children and frees the graph lock (D12).
//! One cycle: (1) `sync::run([])` under the lock: repair with the E3 gate;
//! queue a graph commit of a repaired tag for embedding, then `gc --auto`
//! (add-embedding-store D6).
//! (2) Read `h0` and `tag(h0)`. (3) Without the lock: `git status` paths →
//! [`overlay::Overlay`] → `graph::affected::incremental` against the fold of
//! `tag(h0)` (a cold fold per cycle). (4) Under the lock: read `HEAD` again;
//! a moved `HEAD` discards the result and runs a new cycle (F2). Otherwise
//! write `WORKING.jsonl` (tmp + rename), or delete it when the delta is empty.
//!
//! [`daemon`] owns the process lifecycle: instance lock, detach, stop.
//! Test seam (feature `test-seams` only): `GIRAPH_WATCH_PAUSE_BEFORE_LOCK_MS`
//! sleeps between steps 3 and 4.
//!
//! Slice 12 (D16): a watcher serves the source worktree it runs in. It
//! writes the `WORKING.jsonl` of that worktree's graph worktree and watches
//! the worktree top, its own git dir (`HEAD`), and the common dir
//! (`packed-refs`, `refs/heads`), as `--git-path` resolves them.

pub mod daemon;
pub mod overlay;
pub mod probe;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use notify::{EventKind, RecursiveMode, Watcher};

use crate::graph::affected::incremental;
use crate::graph::build::{engine, fingerprint};
use crate::graph::cache::FoldCache;
use crate::graph::codec::encode;
use crate::graph::model::{Delta, DeltaKind, Header, Records};
use crate::repo::lock::LOCK_TIMEOUT;
use crate::repo::read::{source_head, status_paths};
use crate::repo::tree::GitTree;
use crate::repo::{GraphRepo, common_dir, git, run_str, toplevel};
use crate::supervise::{self, Outcome};
use crate::sync::{self, Result, fold_at};
use overlay::Overlay;

/// Quiet time that groups file events into one cycle (D12).
pub const DEBOUNCE: Duration = Duration::from_millis(200);
/// Upper bound on the debounce wait since the first pending event, so a
/// nonstop event stream still gets a cycle within the AC-9 2 s (W2).
pub const DEBOUNCE_MAX: Duration = Duration::from_secs(1);
/// Retry delay after a failed cycle (lock timeout, sync error, untagged
/// `HEAD`), doubling up to `RETRY_MAX`, so the F5 repair happens with no file
/// event while the watcher runs (W1).
pub const RETRY_MIN: Duration = Duration::from_secs(5);
pub const RETRY_MAX: Duration = Duration::from_secs(60);

pub(crate) fn log(msg: &str) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    eprintln!("{secs:.3} giraph watch: {msg}");
}

/// Canonical top directory of the source worktree of `repo.source`.
pub fn worktree_top(repo: &GraphRepo) -> Result<PathBuf> {
    let top = toplevel(&repo.source)?.ok_or("watch needs a worktree")?;
    Ok(crate::platform::canonical(&top)?)
}

/// Deletes `WORKING.jsonl` under the graph lock (watcher stop).
pub fn delete_working(repo: &GraphRepo) -> Result<()> {
    let _lock = match repo.lock_named(LOCK_TIMEOUT) {
        Err(crate::repo::Error::KeyGone) => return Ok(()),
        l => l?,
    };
    Ok(repo.working().remove()?)
}

/// Exit status of a `watch --cycle` child whose `HEAD` moved under it (F2).
pub const CYCLE_RERUN: u8 = 3;

/// `giraph watch --cycle`: one cycle in a worker process that the daemon
/// supervises (D12). Exit 0 when done, [`CYCLE_RERUN`] when `HEAD` moved,
/// 1 on failure (logged).
pub fn cycle_main(repo: &GraphRepo) -> std::process::ExitCode {
    match cycle(repo) {
        Ok(true) => std::process::ExitCode::SUCCESS,
        Ok(false) => std::process::ExitCode::from(CYCLE_RERUN),
        Err(e) => {
            log(&format!("cycle failed: {e}"));
            std::process::ExitCode::FAILURE
        }
    }
}

/// One cycle. `Ok(false)` means `HEAD` moved under it: run again (F2).
/// Each cycle folds `tag(h0)` afresh (no cache across cycles): the cycle
/// process ends after it.
fn cycle(repo: &GraphRepo) -> Result<bool> {
    let mut created = Vec::new();
    let res = sync::run(repo, &[], false, &mut created);
    if matches!(res, Ok(sync::Synced::KeyGone)) {
        return Ok(true);
    }
    let top = worktree_top(repo)?;
    for e in crate::embed::enqueue(repo, &top, &created) {
        log(&e);
    }
    // add-document-ingest D7: also heads that no hook reports (`reset --hard`).
    if !created.is_empty()
        && let Some(e) = crate::docs::enqueue(repo, &top)
    {
        log(&e);
    }
    res?.done()?;
    repo.gc_auto();
    let src = &repo.source;
    let Some(h0) = source_head(src)? else { return Ok(true) };
    // Untagged only under the E3 gate: nothing to compute against yet, so
    // fail the cycle and let the retry timer come back (W1).
    let Some(gb) = repo.tag_target(&h0)? else {
        return Err(format!("HEAD {h0} has no tag yet").into());
    };
    // F7: a tag that fails the D8 rule counts as no tag. It is a permanent
    // conflict, so log it and stay idle until the next event.
    if let Some(why) = sync::tag_mismatch(repo, &h0, &gb) {
        log(&format!("tag src/{h0} -> {gb} not used: {why}"));
        return Ok(true);
    }
    let mut cache = FoldCache::default();
    let base = fold_at(repo, &mut cache, &gb)?;
    let fp = fingerprint();
    let dirty = status_paths(&top)?;
    let records = if dirty.is_empty() && base.fingerprint == fp {
        Records::default()
    } else {
        let tree = Overlay::new(top.clone(), GitTree::open(src, &h0)?, dirty)?;
        incremental(base, fp, &tree.changes(), &tree)?
    };
    if cfg!(feature = "test-seams")
        && let Some(ms) = std::env::var("GIRAPH_WATCH_PAUSE_BEFORE_LOCK_MS")
            .ok()
            .and_then(|v| v.parse().ok())
    {
        log(&format!("computed against {h0}, pausing {ms} ms"));
        std::thread::sleep(Duration::from_millis(ms));
    }
    let _lock = match repo.lock_named(LOCK_TIMEOUT) {
        Err(crate::repo::Error::KeyGone) => return Ok(true),
        l => l?,
    };
    if source_head(src)?.as_deref() != Some(h0.as_str()) {
        log(&format!("discarded result computed against {h0}: HEAD moved"));
        return Ok(false);
    }
    let working = repo.working();
    if records.is_empty() {
        working.remove()?;
        return Ok(true);
    }
    let delta = Delta {
        header: Header {
            kind: DeltaKind::Working,
            source_sha: None,
            base_source_sha: Some(h0),
            parent_graph_rev: Some(gb),
            engine: engine(),
            fingerprint: fp,
        },
        records,
    };
    working.write_atomic(&encode(&delta))?;
    log("wrote deltas/WORKING.jsonl");
    Ok(true)
}

/// Runs one cycle as a `watch --cycle` child of `exe` under the supervisor
/// (D12): the hard deadline kills a stalled cycle with all its git children,
/// which frees the graph lock. `stop` cancels it the same way.
fn supervised_cycle(top: &Path, exe: &Path, stop: &AtomicBool) -> Result<Option<bool>> {
    let mut cmd = Command::new(exe);
    cmd.args(["watch", "--cycle"]).current_dir(top).stdin(Stdio::null());
    let limit = supervise::deadline();
    match supervise::run(cmd, limit, stop)? {
        Outcome::Exited(s) if s.success() => Ok(Some(true)),
        Outcome::Exited(s) if s.code() == Some(i32::from(CYCLE_RERUN)) => Ok(Some(false)),
        Outcome::Exited(s) => Err(format!("cycle ended: {s}").into()),
        Outcome::TimedOut => Err(format!(
            "cycle passed the deadline of {} s; killed it and its git children",
            limit.as_secs()
        )
        .into()),
        Outcome::WriteTimedOut => Err("a git write of the cycle passed the write deadline; killed it".into()),
        Outcome::Cancelled => Ok(None),
    }
}

/// Whether an event at `path` can change the working tree or `HEAD` (D12):
/// any worktree path; in the worktree's git dir only `HEAD`; in the common
/// dir only `packed-refs` and branch refs. The state directory
/// (`<git dir>/giraph`) is in the git dir, so its log writes start no cycle.
fn relevant(path: &Path, top: &Path, git_dir: &Path, common: &Path) -> bool {
    if path.strip_prefix(git_dir).is_ok_and(|rel| rel == Path::new("HEAD")) {
        return true;
    }
    match path.strip_prefix(common) {
        Ok(rel) => rel == Path::new("packed-refs") || rel.starts_with("refs/heads"),
        Err(_) => path.starts_with(top),
    }
}

/// Runs cycles until `stop` is set. A failed cycle is logged and retried on
/// the next event or the retry timer, whichever comes first. The daemon
/// itself never holds the graph lock: each cycle is a supervised child.
pub fn run(repo: &GraphRepo, exe: &Path, stop: &AtomicBool) -> Result<()> {
    let top = worktree_top(repo)?;
    let git_dir = crate::platform::canonical(Path::new(&run_str(
        git(&top).args(["rev-parse", "--absolute-git-dir"]),
    )?))?;
    let common = crate::platform::canonical(&common_dir(&top)?)?;
    let (tx, rx) = channel();
    let mut watcher = notify::recommended_watcher(tx)?;
    watcher.watch(&top, RecursiveMode::Recursive)?;
    // A linked worktree keeps `HEAD` in its own git dir and branch refs and
    // `packed-refs` in the common dir, both outside `top` (D12, D16). The
    // main worktree's git dir is inside `top`, so the top watch covers it.
    if !git_dir.starts_with(&top) {
        watcher.watch(&git_dir, RecursiveMode::NonRecursive)?;
        watcher.watch(&common, RecursiveMode::NonRecursive)?;
        watcher.watch(&common.join("refs/heads"), RecursiveMode::Recursive)?;
    }
    let (mut pending, mut retry_at, mut backoff) = (true, None, RETRY_MIN);
    log(&format!("watching {}", top.display()));
    while !stop.load(Ordering::SeqCst) {
        if pending {
            match supervised_cycle(&top, exe, stop) {
                Ok(None) => break,
                Ok(Some(true)) => {
                    (pending, retry_at, backoff) = (false, None, RETRY_MIN);
                    log("idle");
                }
                Ok(Some(false)) => {}
                Err(e) => {
                    log(&format!("cycle failed: {e}; retry in {} s", backoff.as_secs()));
                    (pending, retry_at) = (false, Some(Instant::now() + backoff));
                    backoff = (backoff * 2).min(RETRY_MAX);
                }
            }
            continue;
        }
        if retry_at.is_some_and(|t| Instant::now() >= t) {
            pending = true;
            continue;
        }
        let ev = match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(ev)) => ev,
            // A dropped or overflowed event stream: rescan with a cycle.
            Ok(Err(e)) => {
                log(&format!("watch event error: {e}"));
                pending = true;
                continue;
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Err("file watcher stopped".into()),
        };
        if matches!(ev.kind, EventKind::Access(_)) || !ev.paths.iter().any(|p| relevant(p, &top, &git_dir, &common)) {
            continue;
        }
        // Debounce: wait for a quiet period, at most `DEBOUNCE_MAX` in all (W2).
        let first = Instant::now();
        let mut quiet_since = first;
        while quiet_since.elapsed() < DEBOUNCE && first.elapsed() < DEBOUNCE_MAX && !stop.load(Ordering::SeqCst) {
            let wait = DEBOUNCE
                .saturating_sub(quiet_since.elapsed())
                .min(DEBOUNCE_MAX.saturating_sub(first.elapsed()));
            if rx.recv_timeout(wait).is_ok() {
                quiet_since = Instant::now();
            }
        }
        pending = true;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::relevant;
    use std::path::Path;

    #[test]
    fn relevant_filters_git_dir_and_state_dir() {
        let (top, git) = (Path::new("/w"), Path::new("/w/.git"));
        for p in [
            "/w/a.py",
            "/w/x/y.ts",
            "/w/.git/HEAD",
            "/w/.git/packed-refs",
            "/w/.git/refs/heads/main",
        ] {
            assert!(relevant(Path::new(p), top, git, git), "{p}");
        }
        for p in [
            "/w/.git/index",
            "/w/.git/objects/ab/cd",
            "/w/.git/refs/notes/codegraph",
            "/w/.git/giraph/watch.log",
        ] {
            assert!(!relevant(Path::new(p), top, git, git), "{p}");
        }
    }

    #[test]
    fn relevant_in_linked_worktree() {
        let (top, git, common) = (Path::new("/l"), Path::new("/w/.git/worktrees/l"), Path::new("/w/.git"));
        for p in [
            "/l/a.py",
            "/w/.git/worktrees/l/HEAD",
            "/w/.git/packed-refs",
            "/w/.git/refs/heads/b",
        ] {
            assert!(relevant(Path::new(p), top, git, common), "{p}");
        }
        for p in [
            "/w/.git/HEAD",
            "/w/.git/worktrees/x/HEAD",
            "/w/.git/worktrees/l/index",
            "/w/a.py",
            "/w/.git/worktrees/l/giraph/watch.log",
        ] {
            assert!(!relevant(Path::new(p), top, git, common), "{p}");
        }
    }
}
