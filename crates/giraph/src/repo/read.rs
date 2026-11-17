//! Reads for `sync` (design D7 step 2, D8, D10, D14): graph tags, the delta
//! chain of a graph commit, changed paths, source `HEAD`, and the E3 state.
//! Effects-free; decides nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::thread::JoinHandle;

use super::{Error, GraphRepo, Result, check_sha, git, run, run_opt, run_records, run_str, valid_sha};
use crate::graph::affected::Changes;
use crate::graph::cache::Chain;
use crate::graph::codec;
use crate::graph::model::Delta;

impl GraphRepo {
    /// All `refs/tags/src/<sha>` → graph commit, one `for-each-ref`.
    pub fn tags(&self) -> Result<BTreeMap<String, String>> {
        let out = run_str(git(&self.path).args([
            "for-each-ref",
            "--format=%(refname:lstrip=3) %(objectname)",
            "refs/tags/src/",
        ]))?;
        Ok(out
            .lines()
            .filter_map(|l| l.split_once(' '))
            .filter(|(s, c)| valid_sha(s) && valid_sha(c))
            .map(|(s, c)| (s.to_owned(), c.to_owned()))
            .collect())
    }

    /// Source sha named by a graph commit message `src <sha>`, if it is one.
    pub fn graph_commit_source(&self, commit: &str) -> Result<Option<String>> {
        check_sha(commit)?;
        let Some(subject) =
            run_opt(git(&self.path).args(["log", "-1", "--format=%s", &format!("{commit}^{{commit}}"), "--"]))?
        else {
            return Ok(None);
        };
        Ok(subject_source(&subject))
    }

    /// [`Self::graph_commit_source`] of many graph commits in one `git log`
    /// (add-history-tool D7). A commit that git prints under another name,
    /// such as an annotated tag object, is absent from the map.
    // ponytail: the commits go as arguments, so ARG_MAX caps them near 25,000; use `--stdin` past that.
    pub fn graph_commit_sources(&self, commits: &[String]) -> Result<BTreeMap<String, Option<String>>> {
        if commits.is_empty() {
            return Ok(BTreeMap::new());
        }
        for c in commits {
            check_sha(c)?;
        }
        let out = run_str(
            git(&self.path)
                .args(["log", "--no-walk=unsorted", "--format=%H%x09%s"])
                .args(commits)
                .arg("--"),
        )?;
        Ok(out
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .map(|(c, s)| (c.to_owned(), subject_source(s)))
            .collect())
    }

    /// The delta blob `deltas/<sha>.jsonl` of each `(graph commit, sha)`, in
    /// one `cat-file --batch`, each inside the delta budget; `None` for a
    /// missing blob (add-history-tool D7).
    pub fn delta_blobs(&self, of: &[(String, String)]) -> Result<Vec<Option<Vec<u8>>>> {
        let names: Vec<String> = of.iter().map(|(c, sha)| format!("{c}:deltas/{sha}.jsonl")).collect();
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let mut cat = CatFile::with_names(&self.path, &names)?;
        let mut budget = ChainBudget::default();
        names
            .iter()
            .map(|n| {
                let Some(size) = cat.header_or_missing()? else {
                    return Ok(None);
                };
                budget.admit(size, n)?;
                cat.body(size).map(Some)
            })
            .collect()
    }

    /// Delta chain of graph commit `tip` back to the root or to the first
    /// commit with `stop(commit)` (D14). One `git log`, one `ls-tree` of the
    /// tip's `deltas/`, and one `cat-file --batch`, read lazily: the fold
    /// takes one delta at a time, inside the byte budgets of [`budget`]. A per-commit path lookup
    /// would be O(n) per tree lookup, O(n²) per chain.
    ///
    /// The tip tree is read as the delta of every link only after
    /// [`Self::check_trees`] proves it truthful (Codex B5): each link that no
    /// local tag reaches must add exactly `deltas/<its sha>.jsonl` to its
    /// parent tree. Each link is also checked, because adopted remote chains
    /// are untrusted data (D17): at most one git parent, a header that names
    /// the link's own source sha and that parent as `parent_graph_rev`, and no
    /// source sha twice.
    pub fn chain(&self, tip: &str, stop: &dyn Fn(&str) -> bool) -> Result<Chain<Error>> {
        check_sha(tip)?;
        // Streamed and capped before collection (Codex M3): an adopted chain
        // is untrusted, so its link count and tree size are too.
        let mut links = Vec::new();
        let mut seen = BTreeSet::new();
        let mut at = None;
        let log = &mut git(&self.path);
        log.args(["log", "--first-parent", "--format=%H%x09%P%x09%s", tip, "--"]);
        run_records(log, b'\n', budget::MAX_RECORD_BYTES, |line| {
            if at.is_some() {
                return Ok(());
            }
            let line = String::from_utf8_lossy(line);
            let mut f = line.splitn(3, '\t');
            let (commit, parents, subject) = (f.next().unwrap_or(""), f.next().unwrap_or(""), f.next().unwrap_or(""));
            if stop(commit) {
                at = Some(commit.to_owned());
                return Ok(());
            }
            let bad = |why: &str| Error::Refused(format!("graph commit {commit}: {why}"));
            if links.len() >= budget::MAX_CHAIN_LINKS {
                return Err(bad(&format!("chain has more than {} links", budget::MAX_CHAIN_LINKS)));
            }
            let sha = subject
                .strip_prefix("src ")
                .filter(|s| valid_sha(s))
                .ok_or_else(|| bad(&format!("subject {subject:?}")))?;
            if parents.contains(' ') {
                return Err(bad("more than one parent"));
            }
            if !seen.insert(sha.to_owned()) {
                return Err(bad(&format!("source sha {sha} appears twice in the chain")));
            }
            let parent = (!parents.is_empty()).then(|| parents.to_owned());
            links.push((commit.to_owned(), sha.to_owned(), parent));
            Ok(())
        })?;
        links.reverse();
        self.check_trees(tip)?;
        // Keep only the entries that a link needs; count all of them.
        let mut blobs: BTreeMap<String, Option<String>> =
            links.iter().map(|(_, sha, _)| (format!("{sha}.jsonl"), None)).collect();
        let mut entries = 0usize;
        let ls = &mut git(&self.path);
        ls.args(["ls-tree", "-z", &format!("{tip}:deltas")]);
        run_records(ls, 0, budget::MAX_RECORD_BYTES, |e| {
            entries += 1;
            if entries > budget::MAX_TREE_ENTRIES {
                return Err(Error::Refused(format!(
                    "graph commit {tip}: deltas/ has more than {} entries",
                    budget::MAX_TREE_ENTRIES
                )));
            }
            let e = String::from_utf8_lossy(e);
            if let Some((meta, name)) = e.split_once('\t')
                && let Some(slot) = blobs.get_mut(name)
            {
                *slot = meta.rsplit(' ').next().map(str::to_owned);
            }
            Ok(())
        })?;
        let oids = links
            .iter()
            .map(|(c, sha, _)| {
                blobs
                    .get(&format!("{sha}.jsonl"))
                    .cloned()
                    .flatten()
                    .ok_or_else(|| Error::Refused(format!("graph commit {c}: no delta for {sha}")))
            })
            .collect::<Result<Vec<_>>>()?;
        // One blob at a time: read, check, decode, hand to the fold, drop
        // (Codex B2). The iterator owns the `cat-file` child.
        let mut cat = CatFile::with_names(&self.path, &oids)?;
        let mut budget = ChainBudget::default();
        let mut links = links.into_iter();
        let deltas = std::iter::from_fn(move || {
            let (commit, sha, parent) = links.next()?;
            let mut one = || -> Result<Delta> {
                let size = cat.header()?;
                budget.admit(size, &format!("graph commit {commit}"))?;
                let bytes = cat.body(size)?;
                let d = codec::decode(&bytes).map_err(|e| Error::Refused(format!("graph commit {commit}: {e}")))?;
                if d.header.source_sha.as_deref() != Some(sha.as_str()) {
                    return Err(Error::Refused(format!(
                        "graph commit {commit}: delta header names another source sha"
                    )));
                }
                if d.header.parent_graph_rev != parent {
                    return Err(Error::Refused(format!(
                        "graph commit {commit}: parent_graph_rev is not the parent commit"
                    )));
                }
                Ok(d)
            };
            Some(one())
        });
        Ok(Chain {
            stop: at,
            deltas: Box::new(deltas),
        })
    }

    /// Proves the tip tree truthful for every delta of the chain of `tip`
    /// (Codex B5). Induction base: a commit that a local tag reaches is
    /// trusted, because `write_commit` builds it as the parent tree plus one
    /// entry, or `fetch` checked it before adoption. Step: every other link
    /// (`git log --raw <tip> --not --glob=refs/tags/src/*`) must change
    /// exactly one tree entry against its git parent, the add of
    /// `deltas/<sha>.jsonl` with `<sha>` from its subject. So no link rewrites
    /// an inherited blob, and the tip tree holds the blob that each link
    /// committed. Cost: a tree diff per untrusted link, in git; zero links
    /// for a local tag, so a hook pays one empty `git log`.
    fn check_trees(&self, tip: &str) -> Result<()> {
        let log = &mut git(&self.path);
        log.args([
            "log",
            "--first-parent",
            "--root",
            "-r",
            "--raw",
            "--no-abbrev",
            "--no-renames",
            "--no-relative",
            "--no-show-signature",
            "--format=#%H%x09%s",
            tip,
            "--not",
            "--glob=refs/tags/src/*",
            "--",
        ]);
        // (commit, source sha, raw lines seen, the one raw line), checked as
        // each link ends, so memory holds one link (Codex M3).
        let mut cur: Option<(String, String, usize, String)> = None;
        let mut count = 0usize;
        let check = |link: Option<(String, String, usize, String)>| -> Result<()> {
            let Some((commit, sha, n, raw)) = link else {
                return Ok(());
            };
            let one_add = |l: &str| {
                l.split_once('\t').is_some_and(|(meta, path)| {
                    path == format!("deltas/{sha}.jsonl")
                        && matches!(meta.split(' ').collect::<Vec<_>>()[..],
                            [":000000", "100644", z, b, "A"] if z.bytes().all(|c| c == b'0') && valid_sha(b))
                })
            };
            if !valid_sha(&sha) || n != 1 || !one_add(&raw) {
                return Err(Error::Refused(format!(
                    "graph commit {commit}: tree is not its parent tree plus deltas/{sha}.jsonl"
                )));
            }
            Ok(())
        };
        run_records(log, b'\n', budget::MAX_RECORD_BYTES, |line| {
            let line = String::from_utf8_lossy(line);
            if line.is_empty() {
                return Ok(());
            }
            if let Some(head) = line.strip_prefix('#') {
                check(cur.take())?;
                count += 1;
                if count > budget::MAX_CHAIN_LINKS {
                    return Err(Error::Refused(format!(
                        "graph commit {tip}: chain has more than {} links",
                        budget::MAX_CHAIN_LINKS
                    )));
                }
                let (commit, subject) = head.split_once('\t').unwrap_or((head, ""));
                cur = Some((
                    commit.to_owned(),
                    subject.strip_prefix("src ").unwrap_or("").to_owned(),
                    0,
                    String::new(),
                ));
                return Ok(());
            }
            let Some((_, _, n, raw)) = cur.as_mut() else {
                return Err(Error::Git(format!("log: unexpected line {line:?}")));
            };
            *n += 1;
            if *n == 1 {
                *raw = line.into_owned();
            }
            Ok(())
        })?;
        check(cur)
    }
}

/// One blob of the repository at `dir` by object id, with a size limit
/// (`add-rationale-and-section-nodes`; `add-document-ingest` reads its
/// documents through it). `Ok(None)` for a missing object. The size of the
/// header is checked against `max_bytes` before any byte is read, so an
/// object over the limit is `Error::Refused` with no allocation of its size.
/// Only a 40-hex id reaches `cat-file`, so no input can inject a request.
pub fn blob(dir: &Path, oid: &str, max_bytes: u64) -> Result<Option<Vec<u8>>> {
    if !valid_sha(oid) {
        return Err(Error::Refused(format!("bad object id {oid}")));
    }
    let mut c = CatFile::spawn(dir)?;
    c.ask(oid)?;
    let Some(size) = c.header_or_missing()? else {
        return Ok(None);
    };
    if size > max_bytes {
        return Err(Error::Refused(format!(
            "object {oid} of {size} bytes is over {max_bytes}"
        )));
    }
    c.body(size).map(Some)
}

/// One `git cat-file --batch` child (design D15, Codex B2). Object sizes in
/// its headers are untrusted: a caller checks the size from [`Self::header`]
/// against its budget before it calls [`Self::body`], which allocates
/// exactly that size, or it streams with [`Self::body_to`]. Drop kills, then
/// reaps, the child, so a stalled reader never blocks a drop or an early
/// return.
pub(crate) struct CatFile {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    /// Writer thread of [`Self::with_names`]: a long name list cannot
    /// deadlock against the output pipe.
    writer: Option<JoinHandle<std::io::Result<()>>>,
}

impl CatFile {
    /// An on-demand reader: [`Self::ask`] one object, then read it.
    pub(crate) fn spawn(dir: &Path) -> Result<CatFile> {
        let mut child = git(dir)
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().expect("piped"));
        Ok(CatFile {
            child,
            stdin,
            stdout,
            writer: None,
        })
    }

    /// A reader that streams `names` in order from a writer thread.
    pub(crate) fn with_names(dir: &Path, names: &[String]) -> Result<CatFile> {
        let mut c = CatFile::spawn(dir)?;
        let mut stdin = c.stdin.take().expect("piped");
        let input: String = names.iter().map(|n| format!("{n}\n")).collect();
        c.writer = Some(std::thread::spawn(move || stdin.write_all(input.as_bytes())));
        Ok(c)
    }

    pub(crate) fn ask(&mut self, oid: &str) -> Result<()> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| Error::Git("cat-file: no stdin".into()))?;
        writeln!(stdin, "{oid}")?;
        stdin.flush()?;
        Ok(())
    }

    /// Size from the next header `<oid> <type> <size>`. No allocation
    /// depends on it here.
    pub(crate) fn header(&mut self) -> Result<u64> {
        read_header(&mut self.stdout)
    }

    /// [`Self::header`], or `None` for a `<name> missing` line.
    pub(crate) fn header_or_missing(&mut self) -> Result<Option<u64>> {
        let mut header = Vec::new();
        (&mut self.stdout).take(256).read_until(b'\n', &mut header)?;
        let header = String::from_utf8_lossy(&header);
        if header.trim_end().ends_with(" missing") {
            return Ok(None);
        }
        header
            .split_whitespace()
            .nth(2)
            .and_then(|s| s.parse().ok())
            .map(Some)
            .ok_or_else(|| Error::Git(format!("cat-file: {}", header.trim())))
    }

    /// The object body of `size` bytes and its trailing LF. Check `size`
    /// against a budget first.
    pub(crate) fn body(&mut self, size: u64) -> Result<Vec<u8>> {
        let n = usize::try_from(size).map_err(|_| Error::Refused(format!("object of {size} bytes")))?;
        let mut buf = vec![0u8; n];
        self.stdout.read_exact(&mut buf)?;
        self.lf()?;
        Ok(buf)
    }

    /// Streams the body of `size` bytes into `f` (a hash or a sink), then
    /// reads the trailing LF.
    pub(crate) fn body_to<T>(&mut self, size: u64, f: impl FnOnce(&mut dyn Read) -> std::io::Result<T>) -> Result<T> {
        let mut r = (&mut self.stdout).take(size);
        let out = f(&mut r)?;
        if r.limit() != 0 {
            std::io::copy(&mut r, &mut std::io::sink())?;
        }
        if r.limit() != 0 {
            return Err(Error::Git("cat-file: short object".into()));
        }
        self.lf()?;
        Ok(out)
    }

    fn lf(&mut self) -> Result<()> {
        let mut lf = [0u8; 1];
        self.stdout.read_exact(&mut lf)?;
        if lf != *b"\n" {
            return Err(Error::Git("cat-file: no LF after object".into()));
        }
        Ok(())
    }

    /// Joins the writer of [`Self::with_names`] after the last object.
    pub(crate) fn finish(mut self) -> Result<()> {
        if let Some(w) = self.writer.take() {
            w.join().map_err(|_| Error::Git("cat-file writer panicked".into()))??;
        }
        Ok(())
    }
}

impl Drop for CatFile {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
        // The writer ends with EPIPE once the child is gone.
        if let Some(w) = self.writer.take() {
            let _ = w.join();
        }
    }
}

/// The source sha of a graph commit subject `src <sha>`.
pub(crate) fn subject_source(subject: &str) -> Option<String> {
    subject.strip_prefix("src ").filter(|s| valid_sha(s)).map(str::to_owned)
}

/// Parses one `cat-file --batch` header line and returns the size. The line
/// itself is bounded (an oid, a type, a number), so a hostile stream cannot
/// grow it.
fn read_header(r: &mut impl BufRead) -> Result<u64> {
    let mut header = Vec::new();
    r.take(256).read_until(b'\n', &mut header)?;
    let header = String::from_utf8_lossy(&header);
    header
        .split_whitespace()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| Error::Git(format!("cat-file: {}", header.trim())))
}

/// Byte budgets for untrusted graph data (design D17 budget table). Every
/// local write stays inside the per-delta limits too (`sync::ensure_tag`
/// calls `codec::check_limits`), so a chain that this engine writes stays
/// readable.
pub mod budget {
    /// One delta blob (owned by the codec, which also checks lines).
    pub use crate::graph::codec::MAX_DELTA_BYTES;
    /// All delta blobs of one chain read.
    pub const MAX_CHAIN_BYTES: u64 = 4 << 30;
    /// One note blob. A D8 note body is 89 bytes; a larger blob is not a
    /// D8 note and reads as an empty body.
    pub const MAX_NOTE_BYTES: u64 = 4 << 10;
    /// Links of one chain read, and so `cat-file` names (Codex M3).
    pub const MAX_CHAIN_LINKS: usize = 1 << 20;
    /// Entries of the `deltas/` tree of one chain tip (Codex M3).
    pub const MAX_TREE_ENTRIES: usize = 1 << 20;
    /// One record of streamed git output: a log line, a raw diff line, or a
    /// `ls-tree -z` entry (Codex M3).
    pub const MAX_RECORD_BYTES: usize = 4 << 10;
}

/// The byte budget of one chain read: a delta header over
/// [`budget::MAX_DELTA_BYTES`], or one that takes the chain total over
/// [`budget::MAX_CHAIN_BYTES`], is refused before any allocation (Codex B2).
#[derive(Default)]
pub(crate) struct ChainBudget {
    total: u64,
}

impl ChainBudget {
    pub(crate) fn admit(&mut self, size: u64, what: &str) -> Result<()> {
        if size > budget::MAX_DELTA_BYTES {
            return Err(Error::Refused(format!(
                "{what}: delta of {size} bytes is over the budget of {} bytes",
                budget::MAX_DELTA_BYTES
            )));
        }
        self.total = self.total.saturating_add(size);
        if self.total > budget::MAX_CHAIN_BYTES {
            return Err(Error::Refused(format!(
                "{what}: chain is over the budget of {} bytes",
                budget::MAX_CHAIN_BYTES
            )));
        }
        Ok(())
    }
}

/// Source `HEAD` commit, `None` on an unborn branch.
pub fn source_head(source: &Path) -> Result<Option<String>> {
    run_opt(git(source).args(["rev-parse", "-q", "--verify", "HEAD^{commit}"]))
}

/// First-parent chain of `rev`, newest first, `rev` included.
pub fn first_parents(source: &Path, rev: &str) -> Result<Vec<String>> {
    Ok(run_str(git(source).args(["rev-list", "--first-parent", rev, "--"]))?
        .lines()
        .map(str::to_owned)
        .collect())
}

/// Git parents of commit `sha`, in order (add-commit-changes-tool D2).
pub fn parents(dir: &Path, sha: &str) -> Result<Vec<String>> {
    check_sha(sha)?;
    Ok(run_str(git(dir).args(["rev-list", "--parents", "-n", "1", sha, "--"]))?
        .split_whitespace()
        .skip(1)
        .map(str::to_owned)
        .collect())
}

/// The merge base of commits `a` and `b` (add-branch-impact-tool D2): the
/// byte-smallest sha of `git merge-base --all`, so a criss-cross history
/// gives one deterministic base. `None`: no common ancestor (exit 1).
pub fn merge_base(source: &Path, a: &str, b: &str) -> Result<Option<String>> {
    check_sha(a)?;
    check_sha(b)?;
    Ok(run_opt(git(source).args(["merge-base", "--all", a, b]))?.and_then(|out| out.lines().map(str::to_owned).min()))
}

/// The source repository is a shallow clone.
pub fn is_shallow(source: &Path) -> Result<bool> {
    Ok(run_str(git(source).args(["rev-parse", "--is-shallow-repository"]))? == "true")
}

/// Commits reachable from `rev` with their first parent, oldest first in
/// topological order: no child before all of its parents (add-backfill-all
/// D1). `--topo-order` keeps each line of history contiguous; the default
/// order breaks under clock skew.
pub fn topo_order(source: &Path, rev: &str) -> Result<Vec<(String, Option<String>)>> {
    Ok(
        run_str(git(source).args(["rev-list", "--topo-order", "--reverse", "--parents", rev, "--"]))?
            .lines()
            .map(|l| {
                let mut f = l.split(' ');
                (f.next().unwrap_or("").to_owned(), f.next().map(str::to_owned))
            })
            .collect(),
    )
}

/// The committer date (`YYYY-MM-DD`) and the subject of a commit
/// (query-answer-economy D8).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommitMeta {
    pub date: String,
    pub subject: String,
}

/// The commits of [`walk_order`] and their [`CommitMeta`].
#[derive(Clone, Debug, Default)]
pub struct Walk {
    pub order: Vec<(String, Vec<String>)>,
    pub meta: BTreeMap<String, CommitMeta>,
}

/// Commits reachable from `rev` with all their parents, parents before
/// children, by commit date otherwise (add-history-tool D1), with the date
/// and the subject of each, from one `rev-list` call (query-answer-economy
/// D8). Merges stay: a merge can be the base of a later commit.
pub fn walk_order(source: &Path, rev: &str) -> Result<Walk> {
    let out = run_str(git(source).args([
        "rev-list",
        "--date-order",
        "--reverse",
        "--format=%H%x00%P%x00%cs%x00%s",
        rev,
        "--",
    ]))?;
    let mut w = Walk::default();
    // git 2.31 has no `--no-commit-header`: skip the `commit <sha>` lines,
    // which hold no NUL.
    for l in out.lines().filter(|l| l.contains('\0')) {
        let mut f = l.splitn(4, '\0');
        let (sha, parents, date, subject) = (
            f.next().unwrap_or_default(),
            f.next().unwrap_or_default(),
            f.next().unwrap_or_default(),
            f.next().unwrap_or_default(),
        );
        w.order
            .push((sha.to_owned(), parents.split_whitespace().map(str::to_owned).collect()));
        w.meta.insert(
            sha.to_owned(),
            CommitMeta {
                date: date.to_owned(),
                subject: subject.to_owned(),
            },
        );
    }
    Ok(w)
}

/// Changed paths from `base` to `target` with pinned rename detection (D7
/// step 2, D9). Renames and type changes count as delete + add.
pub fn changes(source: &Path, base: &str, target: &str) -> Result<Changes> {
    check_sha(base)?;
    check_sha(target)?;
    let out = run(
        git(source).args([
            "-c",
            "diff.renames=true",
            "-c",
            "diff.renameLimit=1000",
            "diff",
            "--no-relative",
            "--no-ext-diff",
            "--name-status",
            "-M50%",
            "-z",
            base,
            target,
            "--",
        ]),
        None,
    )?;
    let mut fields = out
        .split(|b| *b == 0)
        .filter(|f| !f.is_empty())
        .map(|f| String::from_utf8_lossy(f).into_owned());
    let mut c = Changes::default();
    while let Some(status) = fields.next() {
        let path = fields
            .next()
            .ok_or_else(|| Error::Git(format!("diff: no path after {status}")))?;
        match status.as_bytes()[0] {
            b'R' | b'C' => {
                let new = fields
                    .next()
                    .ok_or_else(|| Error::Git("diff: no rename target".into()))?;
                if status.starts_with('R') {
                    c.changed.insert(path.clone());
                    c.added_deleted.insert(path.clone());
                    c.renames.insert(path, new.clone());
                }
                c.changed.insert(new.clone());
                c.added_deleted.insert(new);
            }
            b'M' => {
                c.changed.insert(path);
            }
            _ => {
                c.changed.insert(path.clone());
                c.added_deleted.insert(path);
            }
        }
    }
    Ok(c)
}

/// Paths that differ between `HEAD`, the index, and the working tree of the
/// worktree at `top`, untracked files included, ignored files excluded (D12).
/// `--no-optional-locks` stops the index refresh write that races the user.
/// Non-UTF-8 paths are skipped with one log line (D15).
pub fn status_paths(top: &Path) -> Result<BTreeSet<String>> {
    let out = run(
        git(top).args([
            "--no-optional-locks",
            "-c",
            "status.showUntrackedFiles=all",
            "status",
            "--porcelain=v2",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=all",
        ]),
        None,
    )?;
    let mut paths = BTreeSet::new();
    let mut records = out.split(|b| *b == 0).filter(|r| !r.is_empty());
    let mut push = |p: &[u8]| match std::str::from_utf8(p) {
        Ok(p) => {
            paths.insert(p.to_owned());
        }
        Err(_) => crate::log_line(format_args!(
            "giraph: skipping non-UTF-8 path {}",
            String::from_utf8_lossy(p)
        )),
    };
    while let Some(r) = records.next() {
        // Fields before the path: `1` 8, `2` 9 (then origPath record), `u` 10, `?`/`!` 1.
        let fields = match r[0] {
            b'1' => 8,
            b'2' => 9,
            b'u' => 10,
            b'?' | b'!' => 1,
            _ => continue,
        };
        if let Some(p) = r.splitn(fields + 1, |b| *b == b' ').nth(fields) {
            push(p);
        }
        if r[0] == b'2'
            && let Some(orig) = records.next()
        {
            push(orig);
        }
    }
    Ok(paths)
}

/// E3 state: the worktree at `source` is in a bisect or a rebase (D10).
pub fn in_bisect_or_rebase(source: &Path) -> Result<bool> {
    for p in ["BISECT_LOG", "rebase-merge", "rebase-apply"] {
        let path = run_str(git(source).args(["rev-parse", "--path-format=absolute", "--git-path", p]))?;
        if Path::new(&path).exists() {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::time::{Duration, Instant};

    /// Codex B2: a header that claims 8 GiB is refused from the header
    /// alone. The stream holds no body, so any attempt to allocate and read
    /// it would fail differently (an EOF) or exhaust memory.
    #[test]
    fn delta_header_over_budget_is_refused_before_allocation() {
        let mut r = Cursor::new(b"0123456789012345678901234567890123456789 blob 8589934592\n".to_vec());
        let t = Instant::now();
        let size = read_header(&mut r).unwrap();
        let err = ChainBudget::default().admit(size, "graph commit x").unwrap_err();
        assert!(
            matches!(&err, Error::Refused(m) if m.contains("over the budget")),
            "{err}"
        );
        assert!(t.elapsed() < Duration::from_millis(100));
    }

    /// `blob(oid, max_bytes)`: the bytes, a missing object, the limit, and
    /// a bad id that never reaches `cat-file`.
    #[test]
    fn blob_by_id_with_a_limit() {
        let d = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| run(git(d.path()).args(args), None).unwrap();
        git(&["init", "-q"]);
        std::fs::write(d.path().join("a.txt"), "hello\n").unwrap();
        let oid = String::from_utf8(git(&["hash-object", "-w", "a.txt"])).unwrap();
        let oid = oid.trim();
        assert_eq!(blob(d.path(), oid, 6).unwrap(), Some(b"hello\n".to_vec()));
        assert!(matches!(blob(d.path(), oid, 5), Err(Error::Refused(m)) if m.contains("over 5")));
        assert_eq!(blob(d.path(), &"0".repeat(40), 6).unwrap(), None);
        assert!(matches!(blob(d.path(), "HEAD:a.txt", 6), Err(Error::Refused(m)) if m.contains("bad object id")));
    }

    #[test]
    fn chain_total_is_bounded() {
        let mut b = ChainBudget::default();
        let per = budget::MAX_DELTA_BYTES;
        let n = budget::MAX_CHAIN_BYTES / per;
        for _ in 0..n {
            b.admit(per, "x").unwrap();
        }
        assert!(b.admit(1, "x").is_err());
    }

    #[test]
    fn header_line_is_bounded() {
        // A header with no LF in its first 256 bytes does not parse.
        let mut r = Cursor::new(vec![b'7'; 1 << 20]);
        assert!(read_header(&mut r).is_err());
    }
}
