//! `giraph agent install`, `uninstall`, and `nudge` through the binary
//! (add-agent-install task 2.6, 2.7).

mod common;

use std::fs;
use std::io::Write;
use std::process::Stdio;

use common::{Env, write};

fn text(o: &std::process::Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn claude_project_install_twice_then_uninstall() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "CLAUDE.md", "# Mine\n");
    let o = e.giraph(&src, &["agent", "install", "--platform", "claude"], &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(
        text(&o),
        "wrote .mcp.json\nwrote .claude/skills/giraph/SKILL.md\nwrote CLAUDE.md\n"
    );
    let o = e.giraph(&src, &["agent", "install", "--platform", "claude"], &[]);
    assert_eq!(text(&o), "no change\n");
    let o = e.giraph(&src, &["agent", "uninstall"], &[]);
    assert!(o.status.success());
    assert_eq!(fs::read_to_string(src.join("CLAUDE.md")).unwrap(), "# Mine\n");
    assert!(!src.join(".mcp.json").exists() && !src.join(".claude").exists());
}

#[test]
fn exit_codes() {
    let e = Env::new();
    let src = e.bare_source();
    let o = e.giraph(
        &src,
        &["agent", "install", "--scope", "user", "--platform", "agents"],
        &[],
    );
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("usage: "));
    assert_eq!(e.giraph(&src, &["agent"], &[]).status.code(), Some(2));
    write(&src, ".mcp.json", "{ nope");
    let o = e.giraph(&src, &["agent", "install", "--platform", "claude"], &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(!src.join("CLAUDE.md").exists(), "a refusal changes no file");
    let o = e.giraph(&e.root().join("home"), &["agent", "install"], &[]);
    assert_eq!(o.status.code(), Some(1), "outside a worktree");
    #[cfg(feature = "embed")]
    assert_eq!(
        e.giraph(&src, &["search"], &[]).status.code(),
        Some(2),
        "search needs text"
    );
}

/// A fake `claude` that records its arguments (D6).
#[cfg(unix)]
#[test]
fn claude_user_scope_runs_claude_mcp_add() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new();
    let src = e.bare_source();
    let bin = e.root().join("bin");
    fs::create_dir(&bin).unwrap();
    let log = e.root().join("claude.log");
    let fake = bin.join("claude");
    fs::write(&fake, format!("#!/bin/sh\necho \"$@\" >> '{}'\n", log.display())).unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let args = ["agent", "install", "--platform", "claude", "--scope", "user"];
    let o = e.giraph(&src, &args, &[("PATH", &path)]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(
        fs::read_to_string(&log).unwrap(),
        "mcp add --scope user giraph -- giraph mcp\n"
    );
    let home = e.root().join("home");
    assert!(home.join(".claude/skills/giraph/SKILL.md").exists() && home.join(".claude/CLAUDE.md").exists());
    // Present in ~/.claude.json: no call.
    fs::write(
        home.join(".claude.json"),
        r#"{"mcpServers": {"giraph": {"command": "giraph", "args": ["mcp"]}}}"#,
    )
    .unwrap();
    e.giraph(&src, &args, &[("PATH", &path)]);
    assert_eq!(fs::read_to_string(&log).unwrap().lines().count(), 1);
    // Uninstall removes it through claude.
    e.giraph(
        &src,
        &["agent", "uninstall", "--platform", "claude", "--scope", "user"],
        &[("PATH", &path)],
    );
    assert!(
        fs::read_to_string(&log)
            .unwrap()
            .ends_with("mcp remove --scope user giraph\n")
    );
    assert!(!home.join(".claude").exists());
    // No `claude` on PATH: the command is printed.
    fs::remove_file(home.join(".claude.json")).unwrap();
    let o = e.giraph(&src, &args, &[("PATH", "/usr/bin:/bin")]);
    assert!(
        text(&o).contains("run: claude mcp add --scope user giraph -- giraph mcp"),
        "{}",
        text(&o)
    );
}

fn nudge(e: &Env, dir: &std::path::Path, session: &str) -> (Option<i32>, String) {
    let mut c = e.cmd(env!("CARGO_BIN_EXE_giraph"), dir);
    c.args(["agent", "nudge"]).stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let input = format!(
        r#"{{"session_id": "{session}", "cwd": {:?}, "tool_name": "Grep"}}"#,
        dir.display().to_string()
    );
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let o = child.wait_with_output().unwrap();
    (o.status.code(), text(&o))
}

#[test]
fn the_nudge_hook_prints_three_reminders_for_a_session() {
    let e = Env::new();
    let src = e.bare_source();
    // No graph: silent.
    assert_eq!(nudge(&e, &src, "s1"), (Some(0), String::new()));
    e.git(&src, &["config", "giraph.graphRepo", "../g"]);
    let n = (0..4).filter(|_| !nudge(&e, &src, "s1").1.is_empty()).count();
    assert_eq!(n, 3);
    let (code, out) = nudge(&e, &src, "s2");
    assert_eq!(code, Some(0));
    let v: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    assert!(
        v["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("callers")
    );
    // Bad input: no output, status 0.
    let mut c = e.cmd(env!("CARGO_BIN_EXE_giraph"), &src);
    let o = c.args(["agent", "nudge"]).output().unwrap();
    assert_eq!((o.status.code(), o.stdout.len()), (Some(0), 0));
}

#[test]
fn nudge_install_adds_and_removes_the_hook_item() {
    let e = Env::new();
    let src = e.bare_source();
    write(
        &src,
        ".claude/settings.local.json",
        "{\n  \"permissions\": {\"allow\": [\"Bash(ls)\"]}\n}\n",
    );
    let o = e.giraph(&src, &["agent", "install", "--platform", "claude", "--nudge"], &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let s: serde_json::Value =
        serde_json::from_slice(&fs::read(src.join(".claude/settings.local.json")).unwrap()).unwrap();
    assert_eq!(s["hooks"]["PreToolUse"][0]["matcher"], "Grep|Glob");
    assert_eq!(s["permissions"]["allow"][0], "Bash(ls)");
    e.giraph(&src, &["agent", "uninstall", "--platform", "claude"], &[]);
    assert_eq!(
        fs::read_to_string(src.join(".claude/settings.local.json")).unwrap(),
        "{\n  \"permissions\": {\"allow\": [\"Bash(ls)\"]}\n}\n"
    );
}

/// A `claude` stub with the given exit status and message on standard error.
#[cfg(unix)]
fn stub_claude(e: &Env, status: i32, msg: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let bin = e.root().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let fake = bin.join("claude");
    fs::write(&fake, format!("#!/bin/sh\necho '{msg}' >&2\nexit {status}\n")).unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    format!("{}:{}", bin.display(), std::env::var("PATH").unwrap())
}

/// A failure after the first write still prints the `wrote` lines (D6, D10).
#[cfg(unix)]
#[test]
fn a_failing_claude_keeps_the_wrote_lines() {
    let e = Env::new();
    let src = e.bare_source();
    let path = stub_claude(&e, 1, "boom");
    let args = ["agent", "install", "--platform", "claude", "--scope", "user"];
    let o = e.giraph(&src, &args, &[("PATH", &path)]);
    assert_eq!(o.status.code(), Some(1));
    let out = text(&o);
    assert!(
        out.contains("wrote ~/.claude/CLAUDE.md") && out.contains("wrote ~/.claude/skills/giraph/SKILL.md"),
        "{out}"
    );
    assert!(String::from_utf8_lossy(&o.stderr).contains("boom"));
}

/// `claude mcp add` that reports an existing entry is no change (D6).
#[cfg(unix)]
#[test]
fn claude_already_exists_is_no_change() {
    let e = Env::new();
    let src = e.bare_source();
    let path = stub_claude(&e, 1, "MCP server giraph already exists in user config");
    let args = ["agent", "install", "--platform", "claude", "--scope", "user"];
    let o = e.giraph(&src, &args, &[("PATH", &path)]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let o = e.giraph(&src, &args, &[("PATH", &path)]);
    assert!(o.status.success());
    assert_eq!(text(&o), "no change\n");
}

/// A project that commits a link must not reach a file outside it.
#[cfg(unix)]
#[test]
fn a_committed_link_is_not_followed() {
    let e = Env::new();
    let src = e.bare_source();
    let victim = e.root().join("victim");
    fs::write(&victim, "mine\n").unwrap();
    std::os::unix::fs::symlink(&victim, src.join("CLAUDE.md.giraph-tmp")).unwrap();
    std::os::unix::fs::symlink(&victim, src.join("AGENTS.md")).unwrap();
    let o = e.giraph(&src, &["agent", "install", "--platform", "agents"], &[]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(fs::read_to_string(&victim).unwrap(), "mine\n");
    let o = e.giraph(&src, &["agent", "install", "--platform", "claude"], &[]);
    assert!(o.status.success());
    assert_eq!(fs::read_to_string(&victim).unwrap(), "mine\n");
}
