//! `giraph install` (design D13). Owns the hook files only.
//!
//! Rules: hooks go to `core.hooksPath` if set, else `<common dir>/hooks`. A
//! `global` or `system` `core.hooksPath` needs `force`. An absent hook gets a
//! new `#!/bin/sh` script. An existing hook gets the line appended only when
//! its shebang names sh, bash, dash, or zsh. Any other existing file is
//! refused. No file is ever replaced. All four hooks are checked before any
//! file is written, so a refusal leaves every hook untouched.

use std::fs;
use std::path::{Path, PathBuf};

use crate::repo::{Error, Result, common_dir, git, run_opt, toplevel};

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
    fs::create_dir_all(&dir)?;
    for (name, path, plan) in plans {
        match plan {
            Plan::Skip => {}
            Plan::Create => {
                fs::write(&path, format!("#!/bin/sh\n{}\n", hook_line(gg_bin, name)))?;
                crate::platform::set_executable(&path)?;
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
fn hooks_dir(source: &Path, force: bool, notes: &mut Vec<String>) -> Result<PathBuf> {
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

#[cfg(test)]
mod tests {
    use super::forward_slashes;

    #[test]
    fn windows_path_uses_forward_slashes_in_the_hook() {
        let got = forward_slashes(r"C:\Users\a\bin\giraph.exe", '\\');
        assert_eq!(got, "C:/Users/a/bin/giraph.exe");
        assert_eq!(forward_slashes("/usr/bin/giraph", '/'), "/usr/bin/giraph");
    }
}
