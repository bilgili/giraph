//! `giraph install` (design D13). Owns the hook files only.
//!
//! Rules: hooks go to `core.hooksPath` if set, else `<common dir>/hooks`. A
//! `global` or `system` `core.hooksPath` needs `force`. An absent hook gets a
//! new `#!/bin/sh` script. An existing hook gets the line appended only when
//! its shebang names sh, bash, dash, or zsh. Any other existing file is
//! refused. No file is ever replaced. All four hooks are checked before any
//! file is written, so a refusal leaves every hook untouched.
//!
//! `install` records each hook file that it creates in
//! `<common dir>/giraph/installed-hooks` (add-uninstall-command D4). The
//! reverse, [`plan_removal`] and [`remove_hooks`], lives here too, so one
//! module writes the hook line and removes it.

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use crate::repo::marker::canonical_lenient;
use crate::repo::{Error, Result, common_dir, git, run_opt, toplevel};
use crate::state;

/// The record of the hook files that `install` created, in `<common dir>/giraph/`.
pub const RECORD: &str = "installed-hooks";
/// The content of a created hook file after the removal of its giraph line.
const SHEBANG_ONLY: &[u8] = b"#!/bin/sh\n";

pub const HOOKS: [&str; 4] = ["post-commit", "post-merge", "post-rewrite", "post-checkout"];

/// The hook line (D13): absolute binary path, `PATH` fallback, `|| true`.
pub fn hook_line(gg_bin: &Path, name: &str) -> String {
    let shown = forward_slashes(&gg_bin.display().to_string(), std::path::MAIN_SEPARATOR);
    let quoted = shown.replace('\'', r"'\''");
    format!(
        r#"GG='{quoted}'; [ -x "$GG" ] || GG=giraph; command -v "$GG" >/dev/null 2>&1 && "$GG" hook {name} "$@" || true"#
    )
}

/// The hook runs under sh, where `\` escapes. When the platform separator is
/// `\` (Windows), write the path with `/` (D11).
fn forward_slashes(path: &str, sep: char) -> String {
    if sep == '\\' {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    }
}

/// True when the first line is a `#!` line for sh, bash, dash, or zsh,
/// directly or through `env`.
pub fn is_shell_shebang(first_line: &str) -> bool {
    let Some(rest) = first_line.strip_prefix("#!") else {
        return false;
    };
    let base = |s: &str| s.rsplit('/').next().unwrap_or("").to_string();
    let mut words = rest.split_whitespace();
    let mut prog = base(words.next().unwrap_or(""));
    if prog == "env" {
        prog = base(words.find(|w| !w.starts_with('-')).unwrap_or(""));
    }
    matches!(prog.as_str(), "sh" | "bash" | "dash" | "zsh")
}

enum Plan {
    Create,
    Append(String),
    Skip,
}

/// Installs the four hooks for the source repository at `source`. Returns
/// informational and warning lines for the user.
pub fn install(source: &Path, gg_bin: &Path, force: bool) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    let dir = hooks_dir(source, force, &mut notes)?;
    let common = common_dir(source)?;
    let mut plans = Vec::new();
    for name in HOOKS {
        let path = dir.join(name);
        let plan = match fs::read(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Plan::Create,
            Err(e) => return Err(e.into()),
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                if text
                    .lines()
                    .any(|l| l.contains("giraph") && l.contains(&format!(" hook {name}")))
                {
                    Plan::Skip
                } else if is_shell_shebang(text.lines().next().unwrap_or("")) {
                    if text
                        .lines()
                        .rev()
                        .find(|l| !l.trim().is_empty())
                        .is_some_and(|l| l.trim_start().starts_with("exit"))
                    {
                        notes.push(format!(
                            "warning: {} ends with `exit`; the giraph line will not run",
                            path.display()
                        ));
                    }
                    if name == "post-rewrite" {
                        notes.push(format!(
                            "warning: {} exists; if it reads stdin first, giraph gets no rewritten shas",
                            path.display()
                        ));
                    }
                    Plan::Append(text)
                } else {
                    return Err(Error::Refused(format!(
                        "{} exists and is not a sh/bash/dash/zsh script; add the line by hand: {}",
                        path.display(),
                        hook_line(gg_bin, name)
                    )));
                }
            }
        };
        plans.push((name, path, plan));
    }
    // A refused record directory stops the install before the first write.
    let mut record = if plans.iter().any(|(_, _, p)| matches!(p, Plan::Create)) {
        state::private_dir(&common.join("giraph"))?;
        read_record(&common)?
    } else {
        BTreeSet::new()
    };
    fs::create_dir_all(&dir)?;
    for (name, path, plan) in plans {
        match plan {
            Plan::Skip => {}
            Plan::Create => {
                fs::write(&path, format!("#!/bin/sh\n{}\n", hook_line(gg_bin, name)))?;
                crate::platform::set_executable(&path)?;
                // After the write: a crash between the two keeps the file
                // out of the record, so `uninstall` keeps it (D4).
                record.insert(record_key(&path));
                write_record(&common, &record)?;
            }
            Plan::Append(mut text) => {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(&hook_line(gg_bin, name));
                text.push('\n');
                fs::write(&path, text)?;
            }
        }
    }
    Ok(notes)
}

/// Hook directory with the `core.hooksPath` scope check (D13).
pub(crate) fn hooks_dir(source: &Path, force: bool, notes: &mut Vec<String>) -> Result<PathBuf> {
    let got = run_opt(git(source).args(["config", "--type=path", "--show-scope", "--get", "core.hooksPath"]))?;
    let Some(line) = got.filter(|l| !l.is_empty()) else {
        return Ok(common_dir(source)?.join("hooks"));
    };
    let (scope, value) = line.split_once('\t').unwrap_or(("", line.as_str()));
    if matches!(scope, "global" | "system") && !force {
        return Err(Error::Refused(format!(
            "core.hooksPath={value} has {scope} scope and serves other repositories; use --force"
        )));
    }
    let p = PathBuf::from(value);
    // git runs hooks from the worktree top, so a relative path is relative to it.
    let p = if p.is_absolute() {
        p
    } else {
        toplevel(source)?.unwrap_or_else(|| source.to_path_buf()).join(p)
    };
    notes.push(format!("installing into core.hooksPath {} ({scope})", p.display()));
    Ok(p)
}

/// The text of a record line for the hook file `path`.
fn record_key(path: &Path) -> String {
    canonical_lenient(path).to_string_lossy().into_owned()
}

fn record_path(common: &Path) -> PathBuf {
    common.join("giraph").join(RECORD)
}

/// The paths of the record; empty when the record does not exist.
fn read_record(common: &Path) -> Result<BTreeSet<String>> {
    let mut text = String::new();
    match state::open(&record_path(common), OpenOptions::new().read(true)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        r => {
            r?.read_to_string(&mut text)?;
        }
    }
    Ok(text.lines().filter(|l| !l.is_empty()).map(str::to_owned).collect())
}

/// Writes the record: sorted, unique lines that end with `\n`. An empty
/// record is deleted.
fn write_record(common: &Path, record: &BTreeSet<String>) -> Result<()> {
    let path = record_path(common);
    if record.is_empty() {
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    state::private_dir(&common.join("giraph"))?;
    let mut f = state::open(&path, OpenOptions::new().write(true).create(true))?;
    f.set_len(0)?;
    f.write_all(record.iter().map(|l| format!("{l}\n")).collect::<String>().as_bytes())?;
    Ok(())
}

/// Whether `line` has the shape of [`hook_line`] for `name`, for any binary
/// path (add-uninstall-command D3). A trailing `\r` is ignored. The tail
/// comes from `hook_line` itself, so the two cannot drift.
pub fn is_hook_line(line: &str, name: &str) -> bool {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let empty = hook_line(Path::new(""), name);
    let (head, tail) = empty.split_at(4);
    line.len() >= empty.len() && line.starts_with(head) && line.ends_with(tail)
}

/// `bytes` without the giraph lines of hook `name`: the new bytes, the
/// number of removed lines, and the 1-based numbers, in the new bytes, of the
/// kept lines that name giraph hook but do not have the shape. Every other
/// byte stays.
fn strip(bytes: &[u8], name: &str) -> (Vec<u8>, usize, Vec<usize>) {
    let (mut out, mut removed, mut odd) = (Vec::with_capacity(bytes.len()), 0, Vec::new());
    let named = format!(" hook {name}");
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        let body = String::from_utf8_lossy(line.strip_suffix(b"\n").unwrap_or(line));
        if is_hook_line(&body, name) {
            removed += 1;
            continue;
        }
        if body.contains("giraph") && body.contains(&named) {
            odd.push(out.split_inclusive(|b| *b == b'\n').count() + 1);
        }
        out.extend_from_slice(line);
    }
    (out, removed, odd)
}

/// One planned change of a hook file.
struct Edit {
    path: PathBuf,
    /// The bytes that the plan read; the act step checks them again.
    old: Vec<u8>,
    /// The new bytes; `None` deletes the file.
    new: Option<Vec<u8>>,
    /// The file holds only its shebang line and the record does not name it.
    unrecorded: bool,
}

/// The planned hook step of `giraph uninstall` (add-uninstall-command D4).
/// It reads only; [`remove_hooks`] writes.
pub struct Removal {
    common: PathBuf,
    record: BTreeSet<String>,
    edits: Vec<Edit>,
    warnings: Vec<String>,
}

impl Removal {
    /// True when no hook file changes.
    pub fn is_empty(&self) -> bool {
        self.edits.is_empty()
    }
}

/// Plans the removal of the giraph lines from the four hook files of each
/// directory in `dirs` and from each hook file of the record in `common`.
pub fn plan_removal(dirs: &[PathBuf], common: &Path) -> Result<Removal> {
    let record = read_record(common)?;
    let mut seen = BTreeSet::new();
    let mut files = Vec::new();
    let recorded = record.iter().map(PathBuf::from);
    for path in dirs.iter().flat_map(|d| HOOKS.map(|n| d.join(n))).chain(recorded) {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if let Some(name) = HOOKS.into_iter().find(|h| *h == name)
            && seen.insert(record_key(&path))
        {
            files.push((name, path));
        }
    }
    let (mut edits, mut warnings) = (Vec::new(), Vec::new());
    for (name, path) in files {
        let old = match fs::read(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            r => r?,
        };
        let (new, removed, odd) = strip(&old, name);
        for n in odd {
            warnings.push(format!(
                "{}:{n}: kept a line that names giraph hook; remove it by hand",
                path.display()
            ));
        }
        if removed == 0 {
            continue;
        }
        let shebang_only = new == SHEBANG_ONLY;
        let delete = shebang_only && record.contains(&record_key(&path));
        edits.push(Edit {
            path,
            old,
            new: (!delete).then_some(new),
            unrecorded: shebang_only && !delete,
        });
    }
    Ok(Removal {
        common: common.to_path_buf(),
        record,
        edits,
        warnings,
    })
}

/// Applies `plan`: each write goes through [`crate::platform::write_atomic`].
/// A file that changed since the plan stops the step. Then the record loses
/// the deleted files. Returns the output lines.
pub fn remove_hooks(plan: Removal) -> Result<Vec<String>> {
    let Removal {
        common,
        mut record,
        edits,
        warnings: mut lines,
    } = plan;
    // The record as the plan read it: the edit loop removes entries, so a
    // length taken after the loop misses them (pre-merge review).
    let read = record.clone();
    for e in edits {
        if fs::read(&e.path)? != e.old {
            return Err(Error::Refused(format!(
                "{} changed during the uninstall; run the command again",
                e.path.display()
            )));
        }
        match e.new {
            None => {
                fs::remove_file(&e.path)?;
                record.remove(&record_key(&e.path));
                lines.push(format!("{}: deleted", e.path.display()));
            }
            Some(bytes) => {
                crate::platform::write_atomic(&e.path, |w| w.write_all(&bytes))?;
                lines.push(format!("{}: removed the giraph line", e.path.display()));
                if e.unrecorded {
                    lines.push(format!("kept {}: no record that giraph created it", e.path.display()));
                }
            }
        }
    }
    record.retain(|p| fs::symlink_metadata(p).is_ok());
    if record != read || record.is_empty() {
        write_record(&common, &record)?;
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::{forward_slashes, hook_line, is_hook_line, strip};
    use std::path::Path;

    #[test]
    fn the_hook_line_matches_for_any_path_and_only_its_name() {
        for bin in ["/usr/bin/giraph", "/opt/it's/giraph"] {
            let line = hook_line(Path::new(bin), "post-commit");
            assert!(is_hook_line(&line, "post-commit"), "{line}");
            assert!(is_hook_line(&format!("{line}\r"), "post-commit"));
            assert!(!is_hook_line(&line, "post-merge"));
        }
        assert!(!is_hook_line("giraph hook post-commit", "post-commit"));
        // The overlap of the head and the tail is no match.
        let empty = hook_line(Path::new(""), "post-commit");
        assert!(!is_hook_line(&format!("GG={}", &empty[4..]), "post-commit"));
    }

    #[test]
    fn strip_keeps_every_other_byte() {
        let line = hook_line(Path::new("/b/giraph"), "post-commit");
        let text = format!("#!/bin/sh\necho user\n{line}\ngiraph hook post-commit\n");
        let (out, removed, odd) = strip(text.as_bytes(), "post-commit");
        assert_eq!(out, b"#!/bin/sh\necho user\ngiraph hook post-commit\n");
        assert_eq!((removed, odd), (1, vec![3]), "the line number in the new bytes");
        let (out, removed, _) = strip(format!("#!/bin/sh\n{line}").as_bytes(), "post-commit");
        assert_eq!((out.as_slice(), removed), (&b"#!/bin/sh\n"[..], 1));
        let (out, removed, odd) = strip(b"#!/bin/sh\necho\n", "post-commit");
        assert_eq!((out.as_slice(), removed, odd.len()), (&b"#!/bin/sh\necho\n"[..], 0, 0));
    }

    #[test]
    fn windows_path_uses_forward_slashes_in_the_hook() {
        let got = forward_slashes(r"C:\Users\a\bin\giraph.exe", '\\');
        assert_eq!(got, "C:/Users/a/bin/giraph.exe");
        assert_eq!(forward_slashes("/usr/bin/giraph", '/'), "/usr/bin/giraph");
    }
}
