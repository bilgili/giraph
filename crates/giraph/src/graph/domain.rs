//! The tree domain and its exclude file (`add-index-exclude-file` D1–D4).
//!
//! # Design note
//!
//! Owner: `graph` (pure). This module is the one owner of the exclude rule:
//! [`Exclude`] reads `.giraphignore` through [`TreeView::blob`] of the tree
//! that is indexed, so a commit uses its committed blob and the watcher
//! overlay its working copy (D3). [`files`] is the domain that `build` and
//! `incremental` use; `TreeView::files` keeps its contract (the indexable
//! regular blobs), so no `TreeView` implementation repeats the filter.
//! [`widen`] gives a delta that edits the file the paths that move in or out
//! of the domain (D4). The document domain of `add-document-ingest` calls
//! [`Exclude::load`] and [`Exclude::matches`] for its document paths.

use std::collections::BTreeSet;
use std::io;

use gg_extract::Kind;
use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};

use super::affected::Changes;
use super::build::{Blob, TreeView};
use super::model::Graph;

/// The exclude file, at the root of the indexed tree only (D1).
pub const EXCLUDE_FILE: &str = ".giraphignore";

/// The version of the domain pass (D5): `graph::build::PASSES` holds it.
/// Bump it when the exclude rule or the `ignore` / `globset` versions change.
pub const VERSION: u32 = 1;

/// The exclude predicate of one tree (D2).
pub struct Exclude(Option<Gitignore>);

impl Exclude {
    /// Reads `.giraphignore` of `tree`: no file (or a symbolic link) and a
    /// file over the size cap give no filter. A leading UTF-8 BOM is removed,
    /// lines split at `\n` with one trailing `\r` removed, and an invalid
    /// pattern line is skipped with one log line (D1).
    pub fn load(tree: &dyn TreeView) -> io::Result<Exclude> {
        let bytes = match tree.blob(EXCLUDE_FILE)? {
            None => return Ok(Exclude(None)),
            Some(Blob::Large(_)) => {
                log(format_args!("giraph: {EXCLUDE_FILE} is over 1 MiB, not used"));
                return Ok(Exclude(None));
            }
            Some(Blob::Bytes(b)) => b,
        };
        Ok(Exclude(Some(parse(&bytes))))
    }

    /// Whether the patterns exclude `path` (relative, `/`-separated): the
    /// path or one of its parent folders gives `Ignore`, so a `!` pattern
    /// cannot re-include a file of an excluded folder, as in git (D1).
    /// Case-sensitive on every host.
    pub fn matches(&self, path: &str) -> bool {
        let Some(gi) = &self.0 else { return false };
        let ignored = |p: &str, dir: bool| matches!(gi.matched(p, dir), Match::Ignore(_));
        path.match_indices('/').any(|(i, _)| ignored(&path[..i], true)) || ignored(path, false)
    }
}

fn parse(bytes: &[u8]) -> Gitignore {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut b = GitignoreBuilder::new("");
    for (n, line) in bytes.split(|c| *c == b'\n').enumerate() {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if let Err(e) = b.add_line(None, &literal_braces(&String::from_utf8_lossy(line))) {
            log(format_args!("giraph: {EXCLUDE_FILE} line {} skipped: {e}", n + 1));
        }
    }
    // `add_line` checks each glob alone; the combined set can still fail
    // (for example over the regex size limit).
    b.build().unwrap_or_else(|e| {
        log(format_args!("giraph: {EXCLUDE_FILE} not used: {e}"));
        Gitignore::empty()
    })
}

/// Escapes each `{` and `}` outside a `[...]` class: git's wildmatch has no
/// `{a,b}` alternation, but `globset` does. A class is kept as is, because
/// `globset` reads a `\` in it as a member; an unclosed `[` is a literal.
fn literal_braces(line: &str) -> String {
    let c: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < c.len() {
        let end = match c[i] {
            '\\' => (i + 1).min(c.len() - 1),
            '[' => class_end(&c, i).unwrap_or(i),
            '{' | '}' => {
                out.push('\\');
                i
            }
            _ => i,
        };
        out.extend(&c[i..=end]);
        i = end + 1;
    }
    out
}

/// The `]` that closes the class at `c[open]`, by `globset`'s rule: after
/// an optional `!` or `^`, a first `]` is a member.
fn class_end(c: &[char], open: usize) -> Option<usize> {
    let mut j = open + 1;
    if matches!(c.get(j), Some('!' | '^')) {
        j += 1;
    }
    if c.get(j) == Some(&']') {
        j += 1;
    }
    (j..c.len()).find(|&k| c[k] == ']')
}

/// The domain of `tree` (D2): `tree.files()` without the paths that
/// [`Exclude::load`] of `tree` excludes. Sorted, as `files()` is.
pub fn files(tree: &dyn TreeView) -> io::Result<Vec<String>> {
    let ex = Exclude::load(tree)?;
    let mut files = tree.files()?;
    files.retain(|p| !ex.matches(p));
    Ok(files)
}

/// `changes` plus each path whose membership in the domain differs between
/// the File nodes of `base` and `files`, in `changed` and `added_deleted`
/// (D4). The base fold equals a full index, so its File nodes are the old
/// domain.
pub(crate) fn widen(base: &Graph, files: &[String], changes: &Changes) -> Changes {
    let old: BTreeSet<&str> = base
        .nodes
        .values()
        .filter(|n| n.kind == Kind::File)
        .map(|n| n.file.as_str())
        .collect();
    let new: BTreeSet<&str> = files.iter().map(String::as_str).collect();
    let mut out = changes.clone();
    for p in old.symmetric_difference(&new) {
        out.changed.insert((*p).to_owned());
        out.added_deleted.insert((*p).to_owned());
    }
    out
}

#[cfg(test)]
thread_local! {
    /// Log lines of this thread, so a test can count them.
    static LOGGED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn log(line: std::fmt::Arguments) {
    #[cfg(test)]
    LOGGED.with(|c| c.set(c.get() + 1));
    crate::log_line(line);
}

#[cfg(test)]
pub(crate) fn logged() -> usize {
    LOGGED.with(std::cell::Cell::get)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;

    use super::*;

    pub(crate) struct Mem(pub BTreeMap<String, Vec<u8>>);

    impl TreeView for Mem {
        fn files(&self) -> io::Result<Vec<String>> {
            Ok(self.0.keys().filter(|p| gg_extract::is_indexable(p)).cloned().collect())
        }
        fn blob(&self, path: &str) -> io::Result<Option<Blob>> {
            Ok(self.0.get(path).cloned().map(Blob::of))
        }
    }

    const PATHS: &[&str] = &[
        "src/app.py",
        "Main.py",
        "vendor/lib.py",
        "vendor/sub/x.py",
        "VENDOR/v.py",
        "gen/api.py",
        "gen/other.py",
        "out/keep.py",
        "out/drop.py",
        "build/a.py",
        "src/build/b.py",
        "deep/d.py",
        "src/deep/c.py",
        "a/fixtures/f.py",
        "fixtures/g.py",
        "src/m.gen.py",
    ];

    fn tree(ignore: &[u8], extra: &[(&str, &str)]) -> Mem {
        let mut m: BTreeMap<String, Vec<u8>> = PATHS.iter().map(|p| (p.to_string(), b"x = 1\n".to_vec())).collect();
        m.insert(EXCLUDE_FILE.into(), ignore.to_vec());
        for (p, b) in extra {
            m.insert(p.to_string(), b.as_bytes().to_vec());
        }
        Mem(m)
    }

    /// The paths of `PATHS` that the domain drops.
    fn dropped(ignore: &[u8]) -> Vec<&'static str> {
        let kept = files(&tree(ignore, &[])).unwrap();
        PATHS.iter().copied().filter(|p| !kept.iter().any(|k| k == p)).collect()
    }

    #[test]
    fn no_file_is_no_filter() {
        let mut m = tree(b"", &[]);
        m.0.remove(EXCLUDE_FILE);
        assert_eq!(files(&m).unwrap(), m.files().unwrap());
    }

    #[test]
    fn folder_pattern_drops_the_folder() {
        assert_eq!(dropped(b"vendor/\n"), ["vendor/lib.py", "vendor/sub/x.py"]);
    }

    #[test]
    fn star_with_negation_keeps_the_file() {
        assert_eq!(dropped(b"gen/*\n!gen/api.py\n"), ["gen/other.py"]);
    }

    #[test]
    fn excluded_folder_wins_over_negation() {
        // git: no file is re-included below an excluded parent folder.
        assert_eq!(dropped(b"gen/\n!gen/api.py\n"), ["gen/api.py", "gen/other.py"]);
    }

    #[test]
    fn anchored_and_unanchored() {
        assert_eq!(dropped(b"/build\n"), ["build/a.py"]);
        assert_eq!(dropped(b"build\n"), ["build/a.py", "src/build/b.py"]);
        assert_eq!(dropped(b"**/fixtures/**\n"), ["a/fixtures/f.py", "fixtures/g.py"]);
    }

    #[test]
    fn comments_blank_lines_and_crlf() {
        assert_eq!(
            dropped(b"# vendor/\r\n\r\ngen/\r\n  \r\n"),
            ["gen/api.py", "gen/other.py"]
        );
    }

    #[test]
    fn leading_bom_is_removed() {
        assert_eq!(dropped(b"\xEF\xBB\xBFvendor/\n"), ["vendor/lib.py", "vendor/sub/x.py"]);
    }

    #[test]
    fn exclude_file_below_the_root_has_no_effect() {
        let mut m = tree(b"", &[("src/.giraphignore", "*.py\n")]);
        m.0.remove(EXCLUDE_FILE);
        assert_eq!(files(&m).unwrap(), m.files().unwrap());
    }

    #[test]
    fn invalid_line_is_skipped_with_one_log_line() {
        let before = logged();
        // A dangling escape is broken in git too: it matches no path.
        assert_eq!(dropped(b"q\\\nvendor/\n"), ["vendor/lib.py", "vendor/sub/x.py"]);
        assert_eq!(logged() - before, 1);
    }

    #[test]
    fn braces_are_literals_outside_a_class() {
        assert_eq!(literal_braces("*.{js,ts}"), r"*.\{js,ts\}");
        assert_eq!(literal_braces(r"\{a}"), r"\{a\}");
        assert_eq!(literal_braces("[{]x[]{]"), "[{]x[]{]");
        assert_eq!(literal_braces("[!]{]"), "[!]{]");
        assert_eq!(literal_braces("[{"), r"[\{");
        assert_eq!(literal_braces("a\\"), "a\\");
    }

    #[test]
    fn match_is_case_sensitive() {
        assert_eq!(dropped(b"VENDOR/\n"), ["VENDOR/v.py"]);
    }

    #[test]
    fn matches_a_non_indexable_path() {
        let ex = Exclude::load(&tree(b"vendor/\n*.pdf\n!keep.pdf\n", &[])).unwrap();
        assert!(ex.matches("vendor/spec.pdf"));
        assert!(ex.matches("docs/a.pdf"));
        assert!(!ex.matches("keep.pdf"));
        assert!(!ex.matches("docs/a.docx"));
    }

    #[test]
    fn large_file_is_no_filter() {
        let mut big = b"vendor/\n".to_vec();
        big.resize(crate::graph::build::MAX_FILE_BYTES + 1, b'\n');
        assert!(dropped(&big).is_empty());
    }

    #[test]
    fn widen_adds_the_symmetric_difference() {
        let old = tree(b"vendor/\n", &[]);
        let base = crate::graph::build::build(&old).unwrap();
        let new = files(&tree(b"gen/\n", &[])).unwrap();
        let w = widen(&base, &new, &Changes::default());
        let want = ["gen/api.py", "gen/other.py", "vendor/lib.py", "vendor/sub/x.py"];
        assert_eq!(w.changed.iter().collect::<Vec<_>>(), want);
        assert_eq!(w.added_deleted.iter().collect::<Vec<_>>(), want);
    }

    /// D1 golden check: git, with the same patterns in `.gitignore`, ignores
    /// the same paths as [`Exclude::matches`] (BOM, braces as literals, an
    /// dangling escape and trailing spaces included).
    #[test]
    #[cfg_attr(wine, ignore = "Wine has no Git for Windows")]
    fn same_answer_as_git() {
        let patterns: &[u8] = b"\xEF\xBB\xBF# c\n\nvendor/\ngen/\n!gen/api.py\nout/*\n!out/keep.py\n/build\ndeep   \n**/fixtures/**\n*.gen.py\n*.{js,ts}\n{a\nq\\\n";
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .current_dir(dir.path())
                .env("HOME", dir.path())
                .env("XDG_CONFIG_HOME", dir.path())
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .env_remove("GIT_INDEX_FILE")
                .args(["-c", "core.ignorecase=false"])
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8(out.stdout).unwrap()
        };
        git(&["init", "-q"]);
        // A case-insensitive disk folds `VENDOR/` into `vendor/`; the case
        // rule has its own test.
        let extra = ["a.js", "b.ts", "x.{js,ts}", "{a", "q"];
        let paths: Vec<&str> = PATHS
            .iter()
            .copied()
            .filter(|p| *p != "VENDOR/v.py")
            .chain(extra)
            .collect();
        for p in &paths {
            let f = dir.path().join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "x = 1\n").unwrap();
        }
        std::fs::write(dir.path().join(".gitignore"), patterns).unwrap();
        let out = git(&["ls-files", "--others", "--ignored", "--exclude-standard"]);
        let mut by_git: Vec<&str> = out.lines().collect();
        by_git.sort_unstable();
        let ex = Exclude::load(&tree(patterns, &[])).unwrap();
        let mut ours: Vec<&str> = paths.iter().copied().filter(|p| ex.matches(p)).collect();
        ours.sort_unstable();
        assert_eq!(ours, by_git);
        for p in ["gen/api.py", "vendor/lib.py", "deep/d.py", "x.{js,ts}", "{a"] {
            assert!(by_git.contains(&p), "{p}: {by_git:?}");
        }
    }

    /// D5: the glob semantics live in `ignore` and `globset`. An update of
    /// either crate must bump [`VERSION`]; then update these constants.
    #[test]
    fn ignore_and_globset_versions_are_pinned() {
        const IGNORE_VERSION: &str = "0.4.33";
        const GLOBSET_VERSION: &str = "0.4.21";
        let lock = include_str!("../../../../Cargo.lock");
        for (name, v) in [("ignore", IGNORE_VERSION), ("globset", GLOBSET_VERSION)] {
            let entry = format!("name = \"{name}\"\nversion = \"{v}\"\n");
            assert!(
                lock.contains(&entry),
                "{name} is not {v} in Cargo.lock: bump graph::domain::VERSION and the pin"
            );
        }
        assert_eq!(VERSION, 1);
    }
}
