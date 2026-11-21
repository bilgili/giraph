use std::fs;
use std::path::Path;
use std::process::Command;

use super::*;

fn repo() -> tempfile::TempDir {
    let t = tempfile::TempDir::new().unwrap();
    let ok = Command::new("git")
        .args(["init", "-q"])
        .arg(t.path())
        .status()
        .unwrap()
        .success();
    assert!(ok);
    t
}

fn args(a: &str) -> Vec<String> {
    a.split_whitespace().map(str::to_owned).collect()
}

fn go(dir: &Path, home: &Path, a: &str) -> Result<Vec<String>, String> {
    let o = parse(&args(a))?;
    run(dir, Some(home), &o)
}

fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(d: &Path, root: &Path, v: &mut Vec<(String, Vec<u8>)>) {
        for e in fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            if p.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            if p.is_dir() {
                walk(&p, root, v);
            } else {
                v.push((
                    p.strip_prefix(root).unwrap().display().to_string(),
                    fs::read(&p).unwrap(),
                ));
            }
        }
    }
    let mut v = Vec::new();
    walk(dir, dir, &mut v);
    v.sort();
    v
}

#[test]
#[cfg_attr(wine, ignore = "Wine has no Git for Windows")]
fn claude_project_writes_the_three_parts_and_a_second_run_changes_nothing() {
    let r = repo();
    let home = tempfile::TempDir::new().unwrap();
    let out = go(r.path(), home.path(), "install --platform claude").unwrap();
    assert_eq!(
        out,
        [
            "wrote .mcp.json",
            "wrote .claude/skills/giraph/SKILL.md",
            "wrote CLAUDE.md"
        ]
    );
    let mcp: Value = serde_json::from_slice(&fs::read(r.path().join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(
        mcp["mcpServers"]["giraph"],
        serde_json::json!({"command": "giraph", "args": ["mcp"]})
    );
    let md = fs::read_to_string(r.path().join("CLAUDE.md")).unwrap();
    assert_eq!(md.matches("<!-- giraph:begin -->").count(), 1);
    assert!(is_owned(
        &fs::read_to_string(r.path().join(".claude/skills/giraph/SKILL.md")).unwrap()
    ));
    let before = tree(r.path());
    assert_eq!(
        go(r.path(), home.path(), "install --platform claude").unwrap(),
        ["no change"]
    );
    assert_eq!(tree(r.path()), before);
    // A differing entry stays, with a note.
    fs::write(
        r.path().join(".mcp.json"),
        r#"{"mcpServers":{"giraph":{"command":"/x/giraph","args":["mcp","--store","s"]}}}"#,
    )
    .unwrap();
    let out = go(r.path(), home.path(), "install --platform claude").unwrap();
    assert_eq!(out, ["kept existing mcpServers.giraph in .mcp.json", "no change"]);
    assert!(
        fs::read_to_string(r.path().join(".mcp.json"))
            .unwrap()
            .contains("--store")
    );
}

#[test]
#[cfg_attr(wine, ignore = "Wine has no Git for Windows")]
fn uninstall_restores_user_files_byte_for_byte() {
    let r = repo();
    let home = tempfile::TempDir::new().unwrap();
    fs::write(r.path().join("CLAUDE.md"), "# Mine\n\nrules\n").unwrap();
    fs::write(
        r.path().join(".mcp.json"),
        "{\n  \"mcpServers\": {\n    \"x\": {\"command\": \"x\"}\n  }\n}\n",
    )
    .unwrap();
    let before = tree(r.path());
    go(r.path(), home.path(), "install --platform claude --nudge").unwrap();
    assert!(r.path().join(".claude/settings.local.json").exists());
    let out = go(r.path(), home.path(), "uninstall --platform claude").unwrap();
    assert!(
        out.iter().any(|l| l == "deleted .claude/settings.local.json"),
        "{out:?}"
    );
    assert_eq!(tree(r.path()), before);
    assert!(!r.path().join(".claude").exists(), "empty directories are removed");
}

#[test]
#[cfg_attr(wine, ignore = "Wine has no Git for Windows")]
fn a_user_line_after_the_block_survives_uninstall() {
    let r = repo();
    let home = tempfile::TempDir::new().unwrap();
    fs::write(r.path().join("AGENTS.md"), "# Notes").unwrap();
    go(r.path(), home.path(), "install --platform agents").unwrap();
    let mut md = fs::read_to_string(r.path().join("AGENTS.md")).unwrap();
    md.push_str("More");
    fs::write(r.path().join("AGENTS.md"), md).unwrap();
    go(r.path(), home.path(), "uninstall --platform agents").unwrap();
    assert_eq!(fs::read_to_string(r.path().join("AGENTS.md")).unwrap(), "# Notes\nMore");
}

#[test]
#[cfg_attr(wine, ignore = "Wine has no Git for Windows")]
fn a_refusal_changes_no_file() {
    let r = repo();
    let home = tempfile::TempDir::new().unwrap();
    fs::write(r.path().join(".mcp.json"), "{ not json").unwrap();
    let err = go(r.path(), home.path(), "install --platform claude").unwrap_err();
    assert!(err.contains(".mcp.json"), "{err}");
    assert_eq!(tree(r.path()).len(), 1);
    fs::remove_file(r.path().join(".mcp.json")).unwrap();
    fs::create_dir_all(r.path().join(".claude/skills/giraph")).unwrap();
    fs::write(r.path().join(".claude/skills/giraph/SKILL.md"), "mine\n").unwrap();
    let err = go(r.path(), home.path(), "install --platform claude").unwrap_err();
    assert!(err.contains("SKILL.md"), "{err}");
    assert_eq!(tree(r.path()).len(), 1);
    fs::write(r.path().join("CLAUDE.md"), "<!-- giraph:begin -->\n").unwrap();
    assert!(
        go(r.path(), home.path(), "uninstall --platform claude")
            .unwrap_err()
            .contains("CLAUDE.md")
    );
}

#[test]
#[cfg_attr(wine, ignore = "Wine has no Git for Windows")]
fn codex_and_agents_share_the_project_targets() {
    let r = repo();
    let home = tempfile::TempDir::new().unwrap();
    let out = go(r.path(), home.path(), "install --platform codex --platform agents").unwrap();
    assert_eq!(out.iter().filter(|l| l.starts_with("wrote")).count(), 2, "{out:?}");
    assert!(out.iter().any(|l| l.contains("no MCP entry") && l.contains("codex")));
    let out = go(r.path(), home.path(), "uninstall --platform codex").unwrap();
    assert!(out.contains(&"also used by agents".to_owned()), "{out:?}");
    assert!(tree(r.path()).is_empty());
}

#[test]
#[cfg_attr(wine, ignore = "Wine has no Git for Windows")]
fn codex_user_block_goes_before_the_first_table() {
    let r = repo();
    let home = tempfile::TempDir::new().unwrap();
    fs::create_dir(home.path().join(".codex")).unwrap();
    let cfg = home.path().join(".codex/config.toml");
    fs::write(&cfg, "model = \"x\"\n[tui]\na = 1\n").unwrap();
    go(r.path(), home.path(), "install --platform codex --scope user").unwrap();
    let t = fs::read_to_string(&cfg).unwrap();
    assert!(t.find("# giraph:end").unwrap() < t.find("[tui]").unwrap(), "{t}");
    assert!(t.contains("mcp_servers.giraph.command"));
    go(r.path(), home.path(), "uninstall --platform codex --scope user").unwrap();
    assert_eq!(fs::read_to_string(&cfg).unwrap(), "model = \"x\"\n[tui]\na = 1\n");
    fs::write(&cfg, "[mcp_servers.giraph]\ncommand = \"x\"\n").unwrap();
    assert!(go(r.path(), home.path(), "install --platform codex --scope user").is_err());
}

#[test]
#[cfg_attr(wine, ignore = "Wine has no Git for Windows")]
fn cursor_writes_its_rule_file_and_selection_follows_the_files() {
    let r = repo();
    let home = tempfile::TempDir::new().unwrap();
    fs::create_dir(r.path().join(".cursor")).unwrap();
    let out = go(r.path(), home.path(), "install").unwrap();
    assert_eq!(out, ["wrote .cursor/mcp.json", "wrote .cursor/rules/giraph.mdc"]);
    let rule = fs::read_to_string(r.path().join(".cursor/rules/giraph.mdc")).unwrap();
    assert!(rule.contains("alwaysApply: false") && is_owned(&rule));
    // No platform file in a repository: `agents`.
    let r2 = repo();
    assert_eq!(
        go(r2.path(), home.path(), "install").unwrap().last().unwrap(),
        "wrote AGENTS.md"
    );
}

#[test]
#[cfg_attr(wine, ignore = "Wine has no Git for Windows")]
fn user_scope_has_its_own_block_and_paths() {
    let r = repo();
    let home = tempfile::TempDir::new().unwrap();
    assert!(
        go(r.path(), home.path(), "install --scope user").is_err(),
        "no platform under home"
    );
    fs::create_dir(home.path().join(".codex")).unwrap();
    go(r.path(), home.path(), "install --scope user").unwrap();
    let u = fs::read_to_string(home.path().join(".codex/AGENTS.md")).unwrap();
    assert!(u.contains("When a repository has a giraph graph"));
    assert!(!block_body(Scope::Project).contains("When a repository"));
    assert!(tree(r.path()).is_empty(), "project untouched");
}

#[test]
#[cfg_attr(wine, ignore = "Wine has no Git for Windows")]
fn usage_errors() {
    for a in [
        "install --scope user --platform agents",
        "install --nudge --platform codex",
        "install --platform vim",
        "install --scope home",
        "uninstall --nudge",
        "remove",
        "",
    ] {
        let e = parse(&args(a)).unwrap_err();
        assert!(e.starts_with("usage: "), "{a}: {e}");
    }
    let r = repo();
    let home = tempfile::TempDir::new().unwrap();
    fs::write(r.path().join("AGENTS.md"), "x").unwrap();
    assert!(
        go(r.path(), home.path(), "install --nudge")
            .unwrap_err()
            .starts_with("usage: ")
    );
}

#[test]
#[cfg_attr(wine, ignore = "Wine has no Git for Windows")]
fn outside_a_worktree_project_scope_stops() {
    let t = tempfile::TempDir::new().unwrap();
    let e = go(t.path(), t.path(), "install").unwrap_err();
    assert!(e.contains("needs a git worktree"), "{e}");
}

#[test]
fn the_skill_text_names_every_tool_and_only_real_tools_in_the_block() {
    #[allow(unused_mut)]
    let mut names: Vec<&str> = crate::serve::tools::list().iter().map(|t| t.0).collect();
    #[cfg(feature = "embed")]
    names.push(crate::serve::semantic::NAME);
    for n in &names {
        assert!(TOOLS.contains(&format!("`{n}`")), "tools.md misses {n}");
    }
    for scope in [Scope::Project, Scope::User] {
        let body = block_body(scope);
        let named: Vec<&str> = body.split('`').skip(1).step_by(2).collect();
        assert!(named.len() >= 3);
        for n in named.iter().filter(|n| **n != "giraph") {
            assert!(names.contains(n), "block names {n}, which is no tool");
        }
    }
    assert!(skill().starts_with("---\nname: giraph\n"));
}

#[test]
fn mcp_servers_outside_the_markers_is_found_at_top_level_only() {
    use block::Style::Hash;
    assert!(defines_mcp_servers("[mcp_servers.giraph]\n", Hash).unwrap());
    assert!(defines_mcp_servers("[mcp_servers]\n", Hash).unwrap());
    assert!(defines_mcp_servers("mcp_servers = {}\n", Hash).unwrap());
    assert!(defines_mcp_servers("x = 1\nmcp_servers.giraph.command = \"a\"\n", Hash).unwrap());
    assert!(!defines_mcp_servers("[mcp_servers.other]\n", Hash).unwrap());
    // Under another table, the key is not top level.
    assert!(!defines_mcp_servers("[tui]\nmcp_servers.giraph.command = \"a\"\n", Hash).unwrap());
    let inside = block::upsert("", Hash, "mcp_servers.giraph.command = \"giraph\"").unwrap();
    assert!(!defines_mcp_servers(&inside, Hash).unwrap());
}

#[test]
#[cfg_attr(wine, ignore = "Wine has no Git for Windows")]
fn codex_user_config_with_a_bare_array_item_stays_valid_toml() {
    let r = repo();
    let home = tempfile::TempDir::new().unwrap();
    fs::create_dir(home.path().join(".codex")).unwrap();
    let cfg = home.path().join(".codex/config.toml");
    let t = "x = [\n  [1, 2]\n]\n[\"a#b\"]\nk = 1\n";
    fs::write(&cfg, t).unwrap();
    go(r.path(), home.path(), "install --platform codex --scope user").unwrap();
    let new = fs::read_to_string(&cfg).unwrap();
    let doc = <toml_edit::DocumentMut as std::str::FromStr>::from_str(&new).unwrap();
    assert_eq!(doc["mcp_servers"]["giraph"]["command"].as_str(), Some("giraph"));
    go(r.path(), home.path(), "uninstall --platform codex --scope user").unwrap();
    assert_eq!(fs::read_to_string(&cfg).unwrap(), t);
}

#[cfg(unix)]
#[test]
fn project_scope_does_not_follow_links_out_of_the_worktree() {
    use std::os::unix::fs::symlink;
    let home = tempfile::TempDir::new().unwrap();
    let outside = tempfile::TempDir::new().unwrap();
    let victim = outside.path().join("victim");
    fs::write(&victim, "mine\n").unwrap();
    // A file link.
    let r = repo();
    symlink(&victim, r.path().join("CLAUDE.md")).unwrap();
    let err = go(r.path(), home.path(), "install --platform claude").unwrap_err();
    assert!(err.contains("CLAUDE.md") && err.contains("link"), "{err}");
    assert_eq!(fs::read_to_string(&victim).unwrap(), "mine\n");
    assert!(!r.path().join(".mcp.json").exists(), "a refusal changes no file");
    // A directory link: `.claude` points outside.
    let r = repo();
    let dir = outside.path().join("dotclaude");
    fs::create_dir(&dir).unwrap();
    symlink(&dir, r.path().join(".claude")).unwrap();
    let err = go(r.path(), home.path(), "install --platform claude").unwrap_err();
    assert!(err.contains("outside the worktree"), "{err}");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    // Uninstall refuses too: it must not delete the file behind a link.
    let r = repo();
    fs::create_dir_all(dir.join("skills/giraph")).unwrap();
    fs::write(dir.join("skills/giraph/SKILL.md"), "---\nname: giraph\n---\n").unwrap();
    symlink(&dir, r.path().join(".claude")).unwrap();
    assert!(go(r.path(), home.path(), "uninstall --platform claude").is_err());
    assert!(dir.join("skills/giraph/SKILL.md").exists());
}

#[cfg(unix)]
#[test]
fn user_scope_follows_a_link_to_a_dotfile() {
    let r = repo();
    let home = tempfile::TempDir::new().unwrap();
    let store = tempfile::TempDir::new().unwrap();
    fs::create_dir(home.path().join(".claude")).unwrap();
    fs::write(store.path().join("CLAUDE.md"), "# Mine\n").unwrap();
    std::os::unix::fs::symlink(store.path().join("CLAUDE.md"), home.path().join(".claude/CLAUDE.md")).unwrap();
    go(r.path(), home.path(), "install --platform claude --scope user").unwrap();
    assert!(home.path().join(".claude/CLAUDE.md").is_symlink());
    assert!(
        fs::read_to_string(store.path().join("CLAUDE.md"))
            .unwrap()
            .contains("giraph:begin")
    );
}
