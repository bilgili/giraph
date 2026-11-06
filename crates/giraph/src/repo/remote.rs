//! Push and fetch plumbing (design D17). Effects only; `sync::share` decides
//! what to adopt, keep, or report. The graph remote and the source remote
//! share one name.

use super::read::{CatFile, budget};
use super::write::{NOTES_REF, pin_identity};
use std::collections::BTreeMap;

use super::{Error, GraphRepo, Result, check_sha, git, run, run_opt, run_str, run_write, trimmed, valid_sha};

const NOTES: &str = "refs/notes/codegraph";

/// A remote name safe to splice into a refspec: `[A-Za-z0-9._-]`, no leading
/// `-` or `.`.
pub fn check_remote(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && !name.starts_with(['-', '.'])
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    if ok {
        Ok(())
    } else {
        Err(Error::Refused(format!("bad remote name {name:?}")))
    }
}

fn tracking_prefix(remote: &str) -> String {
    format!("refs/giraph/remotes/{remote}/src/")
}

pub fn tracking_ref(remote: &str, sha: &str) -> String {
    format!("{}{sha}", tracking_prefix(remote))
}

pub fn remote_notes(remote: &str) -> String {
    format!("refs/notes/remotes/{remote}/codegraph")
}

impl GraphRepo {
    /// D17 fetch step 1: remote `refs/tags/src/*` into the tracking namespace.
    /// `--prune` drops a tracking ref whose remote tag is gone, so a tag that
    /// the remote deleted is never adopted later (Codex m1). Returns every
    /// tracked (source sha, graph commit), oldest graph commit first, so
    /// chains fold forward through the cache.
    pub(crate) fn fetch_tracking(&self, remote: &str) -> Result<Vec<(String, String)>> {
        check_remote(remote)?;
        let prefix = tracking_prefix(remote);
        let spec = format!("+refs/tags/src/*:{prefix}*");
        run(
            git(&self.path).args(["fetch", "-q", "--prune", "--no-tags", remote, &spec]),
            None,
        )?;
        let out = run_str(git(&self.path).args([
            "for-each-ref",
            "--sort=committerdate",
            "--format=%(refname) %(objectname)",
            &prefix,
        ]))?;
        Ok(out
            .lines()
            .filter_map(|l| l.split_once(' '))
            .filter_map(|(r, c)| Some((r.strip_prefix(&prefix)?.to_owned(), c.to_owned())))
            .filter(|(s, c)| valid_sha(s) && valid_sha(c))
            .collect())
    }

    /// D17 fetch step 3: the source notes ref of `remote` into
    /// `refs/notes/remotes/<remote>/codegraph`. `false` when the remote has none.
    pub(crate) fn fetch_notes(&self, remote: &str) -> Result<bool> {
        check_remote(remote)?;
        if run_str(git(&self.source).args(["ls-remote", remote, NOTES]))?.is_empty() {
            return Ok(false);
        }
        let spec = format!("+{NOTES}:{}", remote_notes(remote));
        run(
            git(&self.source).args(["fetch", "-q", "--no-tags", remote, &spec]),
            None,
        )?;
        Ok(true)
    }

    /// D17 fetch step 4: `notes merge -s ours`, so local notes win. Call under the lock.
    pub(crate) fn merge_notes_ours(&self, remote: &str) -> Result<()> {
        let mut c = git(&self.source);
        c.args([
            "notes",
            "--ref",
            NOTES_REF,
            "merge",
            "-q",
            "-s",
            "ours",
            &remote_notes(remote),
        ]);
        pin_identity(&mut c, None);
        run_write(&mut c, None).map(drop)
    }

    /// Every note of `refs/notes/codegraph` as (source sha, body), one
    /// `notes list` and one `cat-file --batch` (D17 fetch step 5 input).
    pub fn notes(&self) -> Result<Vec<(String, Vec<u8>)>> {
        Ok(self
            .notes_in(NOTES)?
            .into_iter()
            .map(|(sha, _, body)| (sha, body))
            .collect())
    }

    /// Every note of the notes ref `notes_ref` as (source sha, blob, body).
    pub fn notes_in(&self, notes_ref: &str) -> Result<Vec<(String, String, Vec<u8>)>> {
        let list = run_str(git(&self.source).args(["notes", "--ref", notes_ref, "list"]))?;
        let pairs: Vec<(String, String)> = list
            .lines()
            .filter_map(|l| l.split_once(' '))
            .map(|(b, o)| (b.to_owned(), o.to_owned()))
            .filter(|(b, o)| valid_sha(b) && valid_sha(o))
            .collect();
        if pairs.is_empty() {
            return Ok(Vec::new());
        }
        let blobs: Vec<String> = pairs.iter().map(|(b, _)| b.clone()).collect();
        let mut cat = CatFile::with_names(&self.source, &blobs)?;
        let mut out = Vec::with_capacity(pairs.len());
        for (blob, sha) in pairs {
            // A note blob over the budget is not a D8 note: an empty body,
            // which no tag matches, so verify rewrites it and push drops it.
            let size = cat.header()?;
            let body = if size > budget::MAX_NOTE_BYTES {
                cat.body_to(size, |_| Ok(()))?;
                Vec::new()
            } else {
                cat.body(size)?
            };
            out.push((sha, blob, body));
        }
        cat.finish()?;
        Ok(out)
    }

    /// `refs/tags/src/*` of the graph remote → graph commit, one `ls-remote`.
    pub fn remote_tags(&self, remote: &str) -> Result<BTreeMap<String, String>> {
        check_remote(remote)?;
        let out = run_str(git(&self.path).args(["ls-remote", "--refs", remote, "refs/tags/src/*"]))?;
        Ok(out
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .filter_map(|(c, r)| Some((r.strip_prefix("refs/tags/src/")?.to_owned(), c.to_owned())))
            .filter(|(s, c)| valid_sha(s) && valid_sha(c))
            .collect())
    }

    /// Commit of the fetched remote notes ref (D17 fetch step 3), if any.
    pub fn fetched_notes_commit(&self, remote: &str) -> Result<Option<String>> {
        check_remote(remote)?;
        run_opt(git(&self.source).args([
            "rev-parse",
            "-q",
            "--verify",
            &format!("{}^{{commit}}", remote_notes(remote)),
        ]))
    }

    /// D17 push of notes: one notes commit whose flat tree holds exactly
    /// `notes` (source sha → note blob), with `parent` as its parent, pushed
    /// to `refs/notes/codegraph` of the source remote without force. A remote
    /// ref that moved since `parent` was fetched rejects the push. Skips when
    /// the tree equals the tree of `parent`. Returns whether it pushed.
    pub(crate) fn push_notes(
        &self,
        remote: &str,
        notes: &BTreeMap<String, String>,
        parent: Option<&str>,
    ) -> Result<bool> {
        check_remote(remote)?;
        let mut entries = Vec::new();
        for (sha, blob) in notes {
            check_sha(sha)?;
            check_sha(blob)?;
            entries.extend_from_slice(format!("100644 blob {blob}\t{sha}\0").as_bytes());
        }
        let tree = trimmed(&run(git(&self.source).args(["mktree", "-z"]), Some(&entries))?);
        if let Some(p) = parent {
            check_sha(p)?;
            if run_str(git(&self.source).args(["rev-parse", &format!("{p}^{{tree}}")]))? == tree {
                return Ok(false);
            }
        }
        let mut c = git(&self.source);
        c.args(["commit-tree", "--no-gpg-sign"]);
        if let Some(p) = parent {
            c.args(["-p", p]);
        }
        c.args(["-F", "-", &tree]);
        pin_identity(&mut c, None);
        let commit = trimmed(&run(&mut c, Some(b"giraph push\n"))?);
        run(
            git(&self.source).args(["push", "-q", remote, &format!("{commit}:{NOTES}")]),
            None,
        )?;
        Ok(true)
    }

    /// Removes the notes of `shas` in one `notes remove`. Call under the lock.
    pub(crate) fn remove_notes(&self, shas: &[String]) -> Result<()> {
        if shas.is_empty() {
            return Ok(());
        }
        let mut c = git(&self.source);
        c.args(["notes", "--ref", NOTES_REF, "remove", "--ignore-missing"])
            .args(shas);
        pin_identity(&mut c, None);
        run_write(&mut c, None).map(drop)
    }

    /// D17 push: `refs/tags/src/*` without force, minus `skip` (tags the remote
    /// already holds with another value, which it would refuse anyway).
    pub(crate) fn push_tags(&self, remote: &str, skip: &[String]) -> Result<()> {
        check_remote(remote)?;
        let mut c = git(&self.path);
        c.args(["push", "-q", remote, "refs/tags/src/*:refs/tags/src/*"]);
        for s in skip {
            check_sha(s)?;
            c.arg(format!("^refs/tags/src/{s}"));
        }
        run(&mut c, None).map(drop)
    }
}

/// Whether source commit `a` is an ancestor of (or equal to) `b`.
pub fn is_ancestor(source: &std::path::Path, a: &str, b: &str) -> Result<bool> {
    check_sha(a)?;
    check_sha(b)?;
    let st = git(source)
        .args(["merge-base", "--is-ancestor", a, b])
        .stdin(std::process::Stdio::null())
        .output()?;
    match st.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(Error::Git(format!(
            "merge-base {a} {b}: {}",
            String::from_utf8_lossy(&st.stderr).trim()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::check_remote;

    #[test]
    fn remote_names() {
        for ok in ["origin", "up-stream", "a.b_c"] {
            assert!(check_remote(ok).is_ok(), "{ok}");
        }
        for bad in ["", "-x", ".x", "a/b", "a*", "a:b", "a b"] {
            assert!(check_remote(bad).is_err(), "{bad}");
        }
    }
}
