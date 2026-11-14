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
}

impl Overlay {
    /// Runs `git check-attr` and reads `core.autocrlf` once for the cycle (D10).
    pub fn new(top: PathBuf, head: GitTree, dirty: BTreeSet<String>) -> Result<Overlay> {
        let rules = clean_rules(&top, &dirty)?;
        Ok(Overlay {
            top,
            head,
            dirty,
            rules,
        })
    }

    /// The bytes `git add` would store for `path` (D10): CRLF becomes LF.
    fn clean(&self, path: &str, mut b: Vec<u8>) -> Vec<u8> {
        let Some(&always) = self.rules.get(path) else {
            return b;
        };
        if !always && !(is_text(&b) && !self.index_has_crlf(path)) {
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

    /// The index blob of `path` has CRLF. No index blob (untracked) counts as no.
    fn index_has_crlf(&self, path: &str) -> bool {
        run(git(&self.top).args(["cat-file", "blob", &format!(":{path}")]), None)
            .is_ok_and(|b| b.windows(2).any(|w| w == b"\r\n"))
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

/// No NUL and no CR that is not followed by LF (git's `text=auto` test).
fn is_text(b: &[u8]) -> bool {
    !b.contains(&0)
        && b.iter()
            .enumerate()
            .all(|(i, &c)| c != b'\r' || b.get(i + 1) == Some(&b'\n'))
}

/// One rule per dirty path that git may convert (D10), from `git check-attr -z
/// --stdin text eol` and `core.autocrlf`. `-text` and unspecified-without-autocrlf
/// give no rule.
fn clean_rules(top: &std::path::Path, dirty: &BTreeSet<String>) -> Result<Rules> {
    let mut rules = Rules::new();
    if dirty.is_empty() {
        return Ok(rules);
    }
    let auto = run_opt(git(top).args(["config", "--get", "core.autocrlf"]))?
        .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "true" | "input" | "yes" | "on" | "1"));
    let mut c = git(top);
    c.args(["check-attr", "-z", "--stdin", "text", "eol"])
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
        let rule = match (get(b"text"), get(b"eol")) {
            (b"unset", _) => None,
            (b"set", _) | (b"unspecified", b"lf" | b"crlf") => Some(true),
            (b"auto", _) => Some(false),
            _ => auto.then_some(false),
        };
        if let Some(r) = rule {
            rules.insert(p.clone(), r);
        }
    }
    Ok(rules)
}
