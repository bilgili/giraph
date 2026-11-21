//! Graph repository writes (design D8). Write order is the caller's (D10):
//! object, tag, note, graph `HEAD`. Each step is idempotent and skips when the
//! target state already holds, so a rerun after a crash repairs.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::read::{CatFile, budget};
use super::{Error, GraphRepo, Result, check_sha, common_dir, git, marker, run, run_opt, run_str, run_write, trimmed};
use crate::graph::codec::check_limits;

pub const NOTES_REF: &str = "codegraph";
const IDENT_NAME: &str = "giraph";
const IDENT_EMAIL: &str = "giraph@invalid";

/// Fixed author and committer identity (D8). `date` pins both dates when given.
pub(crate) fn pin_identity(c: &mut Command, date: Option<&str>) {
    for k in ["GIT_AUTHOR_NAME", "GIT_COMMITTER_NAME"] {
        c.env(k, IDENT_NAME);
    }
    for k in ["GIT_AUTHOR_EMAIL", "GIT_COMMITTER_EMAIL"] {
        c.env(k, IDENT_EMAIL);
    }
    if let Some(d) = date {
        c.env("GIT_AUTHOR_DATE", d).env("GIT_COMMITTER_DATE", d);
    }
}

/// Exact note body (D8, finding F3): line 1 graph commit, line 2 `source <sha>`.
pub fn note_body(graph_commit: &str, source_sha: &str) -> String {
    format!("{graph_commit}\nsource {source_sha}\n")
}

impl GraphRepo {
    /// Writes the delta blob, the trees, and a deterministic graph commit
    /// (D8). The tree is the parent tree plus `deltas/<source_sha>.jsonl`.
    /// Returns the graph commit id. Equal inputs give an equal id on every
    /// machine, so a rerun after a crash writes the same object. The one
    /// owner of the committed-delta limits (D17): a delta over them is
    /// refused here, so every chain this engine writes stays readable.
    pub(crate) fn write_commit(&self, source_sha: &str, parent: Option<&str>, delta: &[u8]) -> Result<String> {
        check_sha(source_sha)?;
        check_limits(delta).map_err(|e| Error::Refused(format!("delta for {source_sha} not written: {e}")))?;
        if let Some(p) = parent {
            check_sha(p)?;
        }
        // Committer date and offset of the source commit, raw format.
        let date = run_str(git(&self.source).args(["show", "-s", "--format=%cd", "--date=raw", source_sha, "--"]))?;
        let blob = hash_blob(&self.path, delta)?;
        let name = format!("{source_sha}.jsonl");
        let mut entries = Vec::new();
        if let Some(p) = parent
            && let Some(tree) = run_opt(git(&self.path).args(["rev-parse", "-q", "--verify", &format!("{p}:deltas")]))?
        {
            let listing = run(git(&self.path).args(["ls-tree", "-z", &tree]), None)?;
            for e in listing.split(|b| *b == 0).filter(|e| !e.is_empty()) {
                if !e.ends_with(format!("\t{name}").as_bytes()) {
                    entries.extend_from_slice(e);
                    entries.push(0);
                }
            }
        }
        entries.extend_from_slice(format!("100644 blob {blob}\t{name}\0").as_bytes());
        let deltas = trimmed(&run(git(&self.path).args(["mktree", "-z"]), Some(&entries))?);
        let root_entry = format!("040000 tree {deltas}\tdeltas\0");
        let root = trimmed(&run(
            git(&self.path).args(["mktree", "-z"]),
            Some(root_entry.as_bytes()),
        )?);
        let mut c = git(&self.path);
        c.args(["-c", "i18n.commitEncoding=UTF-8", "commit-tree", "--no-gpg-sign"]);
        if let Some(p) = parent {
            c.args(["-p", p]);
        }
        c.args(["-F", "-", &root]);
        pin_identity(&mut c, Some(&date));
        Ok(trimmed(&run(&mut c, Some(format!("src {source_sha}\n").as_bytes()))?))
    }

    /// Graph commit named by `refs/tags/src/<sha>`, if the tag exists.
    pub fn tag_target(&self, source_sha: &str) -> Result<Option<String>> {
        check_sha(source_sha)?;
        run_opt(git(&self.path).args([
            "rev-parse",
            "-q",
            "--verify",
            &format!("refs/tags/src/{source_sha}^{{commit}}"),
        ]))
    }

    /// Create-only tag (D8): `update-ref <ref> <new> ""`. Same target again is
    /// a no-op; another target is `Error::TagExists` and the tag keeps its value.
    pub(crate) fn create_tag(&self, source_sha: &str, graph_commit: &str) -> Result<bool> {
        check_sha(source_sha)?;
        check_sha(graph_commit)?;
        let tag = format!("refs/tags/src/{source_sha}");
        match run_write(git(&self.path).args(["update-ref", &tag, graph_commit, ""]), None) {
            Ok(_) => return Ok(true),
            Err(e @ (Error::Locked(_) | Error::Io(_))) => return Err(e),
            Err(_) => {}
        }
        match self.tag_target(source_sha)? {
            Some(existing) if existing == graph_commit => Ok(false),
            Some(existing) => Err(Error::TagExists { tag, existing }),
            None => Err(Error::Git(format!("update-ref {tag} failed"))),
        }
    }

    /// Creates every tag `refs/tags/src/<sha> -> <commit>` of `tags` in one
    /// atomic `update-ref --stdin` transaction (Codex M3). `create` fails if
    /// a ref exists, and then no ref of the batch is written; the caller
    /// revalidates under the graph lock first. Call under the lock.
    pub(crate) fn create_tags(&self, tags: &[(String, String)]) -> Result<()> {
        if tags.is_empty() {
            return Ok(());
        }
        let mut input = String::from("start\n");
        for (sha, commit) in tags {
            check_sha(sha)?;
            check_sha(commit)?;
            input.push_str(&format!("create refs/tags/src/{sha} {commit}\n"));
        }
        input.push_str("commit\n");
        run_write(git(&self.path).args(["update-ref", "--stdin"]), Some(input.as_bytes())).map(drop)
    }

    /// Raw note bytes of `source_sha` in `refs/notes/codegraph`, if any.
    /// The blob size is untrusted (a fetched note): a blob over
    /// `budget::MAX_NOTE_BYTES` is not a D8 note and reads as an empty body,
    /// unread (Codex round 4), as in `notes_in`.
    pub fn note(&self, source_sha: &str) -> Result<Option<Vec<u8>>> {
        check_sha(source_sha)?;
        let Some(blob) = run_opt(git(&self.source).args(["notes", "--ref", NOTES_REF, "list", source_sha]))? else {
            return Ok(None);
        };
        let mut cat = CatFile::with_names(&self.source, &[blob])?;
        let size = cat.header()?;
        if size > budget::MAX_NOTE_BYTES {
            // Drop kills the reader; the body is never read.
            return Ok(Some(Vec::new()));
        }
        let body = cat.body(size)?;
        cat.finish()?;
        Ok(Some(body))
    }

    /// Writes the note with exact bytes through `notes add -f -F -` (D8).
    /// Skips when the bytes are already equal. Returns whether it wrote.
    pub(crate) fn write_note(&self, source_sha: &str, graph_commit: &str) -> Result<bool> {
        check_sha(graph_commit)?;
        let body = note_body(graph_commit, source_sha);
        if self.note(source_sha)?.as_deref() == Some(body.as_bytes()) {
            return Ok(false);
        }
        let mut c = git(&self.source);
        c.args(["notes", "--ref", NOTES_REF, "add", "-f", "-F", "-", source_sha]);
        pin_identity(&mut c, None);
        run_write(&mut c, Some(body.as_bytes()))?;
        Ok(true)
    }

    /// Empty hooks directory for graph checkouts (D8), created on demand.
    pub fn empty_hooks_dir(&self) -> Result<PathBuf> {
        empty_hooks_dir(&self.path)
    }

    /// Moves the graph `HEAD` of the current graph worktree (D16) with
    /// `checkout -f --detach` and no hooks (D8). Skips when `HEAD` already
    /// names `graph_commit`. Untracked files such as `WORKING.jsonl` survive.
    /// Returns whether it moved.
    pub(crate) fn move_head(&self, graph_commit: &str) -> Result<bool> {
        check_sha(graph_commit)?;
        if run_opt(git(&self.worktree).args(["rev-parse", "-q", "--verify", "HEAD"]))?.as_deref() == Some(graph_commit)
        {
            return Ok(false);
        }
        let hooks = format!("core.hooksPath={}", self.empty_hooks_dir()?.display());
        run_write(
            git(&self.worktree).args(["-c", &hooks, "checkout", "-f", "-q", "--detach", graph_commit]),
            None,
        )?;
        Ok(true)
    }

    /// Whether the current graph worktree is a linked one that does not exist.
    pub fn worktree_missing(&self) -> bool {
        self.worktree != self.path && !self.worktree.join(".git").exists()
    }

    /// Creates the current linked graph worktree at `graph_commit` (D16), with
    /// no hooks. `-f` reuses the registration of a graph worktree whose
    /// directory is gone. A new graph worktree has no `WORKING.jsonl`.
    pub(crate) fn add_worktree(&self, graph_commit: &str) -> Result<()> {
        check_sha(graph_commit)?;
        let hooks = format!("core.hooksPath={}", self.empty_hooks_dir()?.display());
        std::fs::create_dir_all(marker::linked_root(&self.path))?;
        let mut c = git(&self.path);
        c.args(["-c", &hooks, "worktree", "add", "-f", "-q", "--detach"])
            .arg(&self.worktree)
            .arg(graph_commit);
        run_write(&mut c, None).map(drop)
    }

    /// Each entry of `<graph>.worktrees/` with the state of its source
    /// worktree (D16): live while the admin directory `<common>/worktrees/<id>`
    /// has a `locked` file or a `gitdir` file that names an existing path,
    /// the `prunable` rule of `git worktree list`, read without a process.
    /// Unreadable entries are left out.
    pub fn linked_worktrees(&self) -> Result<Vec<(PathBuf, bool)>> {
        let Ok(entries) = std::fs::read_dir(marker::linked_root(&self.path)) else {
            return Ok(Vec::new());
        };
        let admin = common_dir(&self.source)?.join("worktrees");
        Ok(entries
            .flatten()
            .map(|e| {
                let d = admin.join(e.file_name());
                let live = d.join("locked").exists()
                    || std::fs::read_to_string(d.join("gitdir")).is_ok_and(|g| Path::new(g.trim()).exists());
                (e.path(), live)
            })
            .collect())
    }

    /// `git worktree remove --force <path>` in the graph repository.
    pub(crate) fn remove_worktree(&self, path: &Path) -> Result<()> {
        run_write(git(&self.path).args(["worktree", "remove", "--force"]).arg(path), None).map(drop)
    }

    /// `git worktree prune` in the graph repository.
    pub(crate) fn prune_worktree_registrations(&self) -> Result<()> {
        run_write(git(&self.path).args(["worktree", "prune"]), None).map(drop)
    }

    /// `git gc --auto`. Call after the lock is released (D8). Housekeeping
    /// only: a failure is logged and ignored, so it never fails a command.
    /// It starts inside a write section, which covers the part that runs
    /// before the long part leaves the worker tree
    /// ([`crate::platform::spawn_housekeeping`], add-windows-target D15).
    pub fn gc_auto(&self) {
        let mut c = git(&self.path);
        c.args(["gc", "--auto", "--quiet"]);
        let res = crate::supervise::begin_write().and_then(|_w| crate::platform::spawn_housekeeping(c));
        if let Err(e) = res {
            eprintln!("giraph: gc --auto failed (ignored): {e}");
        }
    }
}

pub(crate) fn empty_hooks_dir(graph: &Path) -> Result<PathBuf> {
    let dir = common_dir(graph)?.join("giraph-empty-hooks");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn hash_blob(graph: &Path, bytes: &[u8]) -> Result<String> {
    Ok(trimmed(&run(
        git(graph).args(["hash-object", "-w", "--stdin"]),
        Some(bytes),
    )?))
}
