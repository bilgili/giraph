//! Overlay [`TreeView`] (design D12, D15): the `HEAD` tree with disk bytes for
//! the paths that `git status` lists. A listed path counts only when it is a
//! regular file on disk (`symlink_metadata`), so symbolic links, directories,
//! and deleted files are absent, the same domain as `GitTree`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::Stdio;

use crate::graph::TreeView;
use crate::graph::affected::Changes;
use crate::graph::build::{Blob, read_blob};
use crate::repo::tree::GitTree;
use crate::repo::{Result, git, run, run_opt};

/// Where git's clean conversion applies (D10): `true` converts always (`text`,
/// `eol=`), `false` only for content git sees as text and an index blob
/// without CRLF (`text=auto`, `core.autocrlf`). Paths with no rule stay raw.
type Rules = BTreeMap<String, bool>;

pub struct Overlay {
    top: PathBuf,
    head: GitTree,
    dirty: BTreeSet<String>,
    rules: Rules,
    /// Dirty paths whose index blob has CRLF (`i/crlf`, `i/mixed`), read once per cycle.
    index_crlf: BTreeSet<String>,
}

impl Overlay {
    /// Runs `git check-attr`, `git ls-files --eol`, and reads `core.autocrlf`
    /// once for the cycle (D10). `blob` then starts no process.
    pub fn new(top: PathBuf, head: GitTree, dirty: BTreeSet<String>) -> Result<Overlay> {
        let rules = clean_rules(&top, &dirty)?;
        let auto: Vec<&str> = rules.iter().filter(|(_, a)| !**a).map(|(p, _)| p.as_str()).collect();
        let index_crlf = index_crlf(&top, &auto)?;
        Ok(Overlay {
            top,
            head,
            dirty,
            rules,
            index_crlf,
        })
    }

    /// The `HEAD` tree back, so a caller can keep it (`get_text` caches one
    /// tree per source commit, `add-rationale-and-section-nodes` D6).
    pub fn into_head(self) -> GitTree {
        self.head
    }

    /// The bytes `git add` would store for `path` (D10): CRLF becomes LF.
    fn clean(&self, path: &str, mut b: Vec<u8>) -> Vec<u8> {
        let Some(&always) = self.rules.get(path) else {
            return b;
        };
        if !always && !(is_text(&b) && !self.index_crlf.contains(path)) {
            return b;
        }
        let mut out = Vec::with_capacity(b.len());
        for (i, &c) in b.iter().enumerate() {
            if c != b'\r' || b.get(i + 1) != Some(&b'\n') {
                out.push(c);
            }
        }
        std::mem::swap(&mut b, &mut out);
        b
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
                // ponytail: a Large blob (over the cap) is hashed raw, so CRLF is not
                // converted there; stream the conversion if big CRLF files matter.
                Ok(Some(match read_blob(f, hint)? {
                    Blob::Bytes(b) => Blob::of(self.clean(path, b)),
                    large => large,
                }))
            }
            // Deleted since `files()`: absent, the next cycle sees the event.
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// git's `convert_is_binary` negated (`convert.c`, git 2.x, from memory): no lone
/// CR, no NUL, and `printable >> 7 >= nonprintable`. CR and LF count as neither;
/// BS, TAB, ESC, FF are printable; other bytes below 0x20 and DEL are not.
fn is_text(b: &[u8]) -> bool {
    let (mut printable, mut nonprintable) = (0usize, 0usize);
    for (i, &c) in b.iter().enumerate() {
        match c {
            b'\r' if b.get(i + 1) != Some(&b'\n') => return false,
            0 => return false,
            b'\r' | b'\n' => {}
            0x08 | b'\t' | 0x1b | 0x0c => printable += 1,
            0..0x20 | 127 => nonprintable += 1,
            _ => printable += 1,
        }
    }
    (printable >> 7) >= nonprintable
}

/// The paths among `paths` whose index blob has CRLF, from `git ls-files --eol
/// -z` (git's `has_crlf_in_index`): `i/crlf` and `i/mixed`. An untracked path is
/// absent from the output. Argv chunks keep Windows under its command-line limit.
fn index_crlf(top: &std::path::Path, paths: &[&str]) -> Result<BTreeSet<String>> {
    let mut found = BTreeSet::new();
    let mut rest = paths;
    while !rest.is_empty() {
        let (mut n, mut bytes) = (0, 0);
        while n < rest.len() && (n == 0 || bytes + rest[n].len() < 16_000) {
            bytes += rest[n].len() + 1;
            n += 1;
        }
        let (chunk, tail) = rest.split_at(n);
        rest = tail;
        let out = run(
            git(top)
                .args(["--literal-pathspecs", "ls-files", "--eol", "-z", "--"])
                .args(chunk),
            None,
        )?;
        // Records: `i/<class> w/<class> attr/<attr>` TAB path NUL.
        for rec in out.split(|b| *b == 0) {
            let Some(t) = rec.iter().position(|b| *b == b'\t') else {
                continue;
            };
            if matches!(
                rec.strip_prefix(b"i/").and_then(|r| r.split(|b| *b == b' ').next()),
                Some(b"crlf" | b"mixed")
            ) {
                found.insert(String::from_utf8_lossy(&rec[t + 1..]).into_owned());
            }
        }
    }
    Ok(found)
}

/// One rule per dirty path that git may convert (D10), from `git check-attr -z
/// --stdin text eol crlf` and `core.autocrlf`. `-text` and unspecified-without-autocrlf
/// give no rule.
fn clean_rules(top: &std::path::Path, dirty: &BTreeSet<String>) -> Result<Rules> {
    let mut rules = Rules::new();
    if dirty.is_empty() {
        return Ok(rules);
    }
    let auto = run_opt(git(top).args(["config", "--get", "core.autocrlf"]))?
        .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "true" | "input" | "yes" | "on" | "1"));
    let mut c = git(top);
    c.args(["check-attr", "-z", "--stdin", "text", "eol", "crlf"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn()?;
    let mut stdin = child.stdin.take().expect("piped");
    // A writer thread: git answers while it reads, so one thread could fill both pipes.
    let input: Vec<u8> = dirty.iter().flat_map(|p| p.bytes().chain([0])).collect();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let out = child.wait_with_output()?;
    let _ = writer.join();
    if !out.status.success() {
        return Err(crate::repo::Error::Git(format!(
            "check-attr: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    // Records: path NUL attr NUL value NUL.
    let mut attrs: BTreeMap<(&[u8], &[u8]), &[u8]> = BTreeMap::new();
    let mut f = out.stdout.split(|b| *b == 0);
    while let (Some(p), Some(a), Some(v)) = (f.next(), f.next(), f.next()) {
        attrs.insert((p, a), v);
    }
    for p in dirty {
        let get = |a: &[u8]| attrs.get(&(p.as_bytes(), a)).copied().unwrap_or(b"unspecified");
        let rule = decide(get(b"text"), get(b"crlf"), get(b"eol"), auto);
        if let Some(r) = rule {
            rules.insert(p.clone(), r);
        }
    }
    Ok(rules)
}

/// The one rule of git's attribute precedence: `text` first, then the legacy
/// `crlf` (`-crlf` is `-text`, `crlf` is `text`, `crlf=input` is `eol=lf`),
/// then `eol=`, then `core.autocrlf`. `text=input` converts always.
fn decide(text: &[u8], crlf: &[u8], eol: &[u8], autocrlf: bool) -> Option<bool> {
    match (text, crlf, eol) {
        (b"unset", ..) => None,
        (b"set" | b"input", ..) => Some(true),
        (b"auto", ..) => Some(false),
        (_, b"unset", _) => None,
        (_, b"set" | b"input", _) => Some(true),
        (_, b"auto", _) => Some(false),
        (_, _, b"lf" | b"crlf") => Some(true),
        _ => autocrlf.then_some(false),
    }
}
