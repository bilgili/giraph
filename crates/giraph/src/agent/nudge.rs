//! The nudge hook (add-agent-install D8): `giraph agent nudge` runs as a
//! Claude Code `PreToolUse` hook on `Grep` and `Glob`. It prints one
//! reminder, at most 3 times for each session, and never blocks the tool.

use std::fs::OpenOptions;
use std::io::{Read, Seek, Write};
use std::path::Path;

use serde_json::Value;

/// Reminders for each session.
const LIMIT: u32 = 3;
/// Sessions that the counter file keeps.
const SESSIONS: usize = 16;

/// The one line of hook output.
pub const REMINDER: &str = r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","additionalContext":"giraph: this repository has a code graph. Use the giraph MCP tools callers, impact, and commit_changes before Grep or Glob for who calls X, what breaks if X changes, and what commit Z changed."}}"#;

/// The counter file after a search of session `id`, and whether to print.
/// A line is `<id> <count>`; the newest session is last.
pub fn bump(state: &str, id: &str) -> (String, bool) {
    let mut rows: Vec<(&str, u32)> = state
        .lines()
        .filter_map(|l| l.split_once(' ').and_then(|(i, c)| Some((i, c.parse().ok()?))))
        .collect();
    let count = rows.iter().find(|r| r.0 == id).map_or(0, |r| r.1);
    if count >= LIMIT {
        return (state.to_owned(), false);
    }
    rows.retain(|r| r.0 != id);
    rows.push((id, count + 1));
    let skip = rows.len().saturating_sub(SESSIONS);
    let text = rows[skip..].iter().map(|(i, c)| format!("{i} {c}\n")).collect();
    (text, true)
}

fn reminder(cwd: &Path, session: &str) -> Option<()> {
    use crate::repo::{git, run_opt, toplevel};
    run_opt(git(cwd).args(["config", "--get", "giraph.graphRepo"])).ok()??;
    let top = toplevel(cwd).ok()??;
    let path = crate::state::dir(&top).ok()?.join("nudge");
    let mut f = crate::state::open(&path, OpenOptions::new().read(true).write(true).create(true)).ok()?;
    f.lock().ok()?;
    let mut state = String::new();
    (&f).take(1 << 16).read_to_string(&mut state).ok()?;
    let id = &blake3::hash(session.as_bytes()).to_hex()[..16];
    let (new, print) = bump(&state, id);
    if !print {
        return None;
    }
    f.set_len(0).ok()?;
    f.rewind().ok()?;
    f.write_all(new.as_bytes()).ok()?;
    Some(())
}

/// The body of `giraph agent nudge`. Every error ends with no output.
pub fn main(cwd: &Path) {
    let mut buf = Vec::new();
    if std::io::stdin().take(1 << 16).read_to_end(&mut buf).is_err() {
        return;
    }
    let Ok(input) = serde_json::from_slice::<Value>(&buf) else {
        return;
    };
    let Some(session) = input["session_id"].as_str().filter(|s| !s.is_empty() && s.len() <= 256) else {
        return;
    };
    let Some(dir) = input["cwd"]
        .as_str()
        .map(Path::new)
        .or(Some(cwd))
        .filter(|d| d.is_dir())
    else {
        return;
    };
    if reminder(dir, session).is_some() {
        let _ = writeln!(std::io::stdout(), "{REMINDER}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_searches_print_three_times() {
        let (mut state, mut printed) = (String::new(), 0);
        for _ in 0..4 {
            let (s, p) = bump(&state, "aaaa");
            state = s;
            printed += u32::from(p);
        }
        assert_eq!(printed, 3);
        assert!(bump(&state, "bbbb").1, "a second session has its own budget");
    }

    #[test]
    fn the_file_keeps_the_newest_sessions() {
        let mut state = String::new();
        for i in 0..20 {
            state = bump(&state, &format!("s{i:02}")).0;
        }
        assert_eq!(state.lines().count(), SESSIONS);
        assert!(state.starts_with("s04 1\n") && state.ends_with("s19 1\n"));
    }

    #[test]
    fn the_reminder_is_one_json_line_with_real_tools() {
        let v: Value = serde_json::from_str(REMINDER).unwrap();
        let ctx = v["hookSpecificOutput"]["additionalContext"].as_str().unwrap();
        for name in ["callers", "impact", "commit_changes"] {
            assert!(ctx.contains(name));
        }
        assert!(!REMINDER.contains('\n'));
    }
}
