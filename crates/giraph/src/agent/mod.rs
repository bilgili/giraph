//! `giraph agent install` and `giraph agent uninstall` (add-agent-install).
//!
//! Data flow (D1): select the platforms, build the targets of each platform
//! (a path and an [`Edit`]), read every target file once, apply all edits in
//! memory, and write only when every plan succeeded. A refusal in any file
//! leaves every file as it was. The byte-level edits live in [`block`] and
//! [`json`]; this module owns the platform table, the plan, and the write.

pub mod block;
pub mod json;
pub mod nudge;

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use block::Style;

const USAGE: &str = "usage: giraph agent install [--platform claude|codex|cursor|agents]... [--scope project|user] [--nudge] | agent uninstall [--platform claude|codex|cursor|agents]... [--scope project|user]";

const MCP_PATH: &[&str] = &["mcpServers", "giraph"];
const MCP_VALUE: &str = r#"{"command": "giraph", "args": ["mcp"]}"#;
const NUDGE_PATH: &[&str] = &["hooks", "PreToolUse"];
const NUDGE_COMMAND: &str = "giraph agent nudge";
const NUDGE_ITEM: &str = r#"{"matcher": "Grep|Glob", "hooks": [{"type": "command", "command": "giraph agent nudge"}]}"#;
const CLAUDE_ADD: &str = "claude mcp add --scope user giraph -- giraph mcp";
const CLAUDE_REMOVE: &str = "claude mcp remove --scope user giraph";

/// The text "which tool answers which question" (D7), shared with `giraph://tools`.
pub const TOOLS: &str = include_str!("../../assets/tools.md");

/// The skill name, and the frontmatter of the skill that `giraph mcp` serves
/// (add-mcp-served-skill D1).
pub(crate) const NAME: &str = "giraph";

pub(crate) const DESCRIPTION: &str = "Use the giraph code graph before grep or file reads to find who calls a symbol, what a change breaks, and what a commit changed.";

const TAIL: &str = "
The graph needs `giraph init` once in the repository. Run `giraph agent uninstall` to remove this skill.
";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Claude,
    Codex,
    Cursor,
    Agents,
}

impl Platform {
    pub const ALL: [Platform; 4] = [Platform::Claude, Platform::Codex, Platform::Cursor, Platform::Agents];

    pub fn name(self) -> &'static str {
        match self {
            Platform::Claude => "claude",
            Platform::Codex => "codex",
            Platform::Cursor => "cursor",
            Platform::Agents => "agents",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Project,
    User,
}

#[derive(Debug)]
pub struct Options {
    pub uninstall: bool,
    pub platforms: Vec<Platform>,
    pub scope: Scope,
    pub nudge: bool,
}

/// One edit of one file (D1). Install applies it; uninstall applies its inverse.
enum Edit {
    Block {
        style: Style,
        body: String,
    },
    Member {
        path: &'static [&'static str],
        value: &'static str,
    },
    Item {
        path: &'static [&'static str],
        item: &'static str,
    },
    Owned(String),
}

struct Target {
    path: PathBuf,
    shown: String,
    edit: Edit,
}

#[derive(Default)]
struct Spec {
    targets: Vec<Target>,
    /// Lines for a part that the platform does not get in this scope.
    notes: Vec<String>,
    /// `claude` in user scope: `claude mcp add` writes `~/.claude.json` (D6).
    claude_mcp: bool,
}

fn ours(v: &Value) -> bool {
    v["hooks"]
        .as_array()
        .is_some_and(|a| a.iter().any(|h| h["command"] == NUDGE_COMMAND))
}

/// True when `text`, outside the giraph markers, defines `mcp_servers` or
/// `mcp_servers.giraph` at the top level (D2): TOML forbids a second
/// definition. A key under another `[table]` is not top level.
// ponytail: line-based; a bare `[x]` item that ends a multi-line array reads as a table header, which can hide a top-level definition that follows (no refusal). Use `toml_edit` if that matters.
fn defines_mcp_servers(text: &str, style: Style) -> Result<bool, String> {
    let rest = block::remove(text, style)?;
    let mut top = true;
    for l in rest.lines() {
        let t = l.trim_start();
        if t.starts_with('[') && !t.contains('=') && !t.ends_with(',') {
            if ["[mcp_servers]", "[mcp_servers.giraph"]
                .iter()
                .any(|p| t.starts_with(p))
            {
                return Ok(true);
            }
            top = false;
        } else if top && ["mcp_servers =", "mcp_servers.giraph"].iter().any(|p| t.starts_with(p)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The note for an existing member whose value is not ours (D5): a user may
/// add `--store` or an `env` key, and a second install must keep it.
fn kept_note(text: &str, path: &[&str], value: &str, shown: &str) -> Option<String> {
    let now: Value = serde_json::from_str(text).ok()?;
    let at = path.iter().try_fold(&now, |v, k| v.get(k))?;
    (Some(at) != serde_json::from_str::<Value>(value).ok().as_ref())
        .then(|| format!("kept existing {} in {shown}", path.join(".")))
}

/// The frontmatter of an owned file has the line `name: giraph` (D7).
fn is_owned(text: &str) -> bool {
    let mut lines = text.lines();
    lines.next().is_some_and(|l| l.trim_end() == "---")
        && lines
            .take_while(|l| l.trim_end() != "---")
            .any(|l| l.trim_end().strip_prefix("name: ") == Some(NAME))
}

/// The bytes of `SKILL.md`: the file of the install and the skill of
/// `giraph mcp` (add-mcp-served-skill D1).
pub(crate) fn skill() -> String {
    format!("---\nname: {NAME}\ndescription: {DESCRIPTION}\n---\n{TOOLS}{TAIL}")
}

fn mdc() -> String {
    format!("---\nname: {NAME}\ndescription: {DESCRIPTION}\nalwaysApply: false\n---\n{TOOLS}{TAIL}")
}

/// The three-line body of the instruction block (D7).
fn block_body(scope: Scope) -> String {
    let first = match scope {
        Scope::Project => "This repository has a giraph code graph. Before Grep, Glob, or file reads, ask the graph.",
        Scope::User => {
            "When a repository has a giraph graph (`graph_status` works), ask the graph before Grep, Glob, or file reads."
        }
    };
    format!(
        "{first}\nUse `callers` for who calls X, `impact` for what breaks if X changes, and `commit_changes` for what a commit changed.\nThe skill `giraph` lists every tool."
    )
}

const TOML_BODY: &str = "mcp_servers.giraph.command = \"giraph\"\nmcp_servers.giraph.args = [\"mcp\"]";

/// The targets of one platform in one scope (D2). `root` is the root of the scope.
fn targets(p: Platform, scope: Scope, root: &Path, nudge: bool) -> Result<Spec, String> {
    let mut s = Spec::default();
    let prefix = if scope == Scope::User { "~/" } else { "" };
    let mut add = |rel: &str, edit: Edit| {
        s.targets.push(Target {
            path: root.join(rel),
            shown: format!("{prefix}{rel}"),
            edit,
        });
    };
    let block = |style| Edit::Block {
        style,
        body: block_body(scope),
    };
    let mcp = Edit::Member {
        path: MCP_PATH,
        value: MCP_VALUE,
    };
    let md = Style::Markdown;
    let mut notes = Vec::new();
    let mut claude_mcp = false;
    match (p, scope) {
        (Platform::Claude, Scope::Project) => {
            add(".mcp.json", mcp);
            add(".claude/skills/giraph/SKILL.md", Edit::Owned(skill()));
            add("CLAUDE.md", block(md));
            if nudge {
                add(
                    ".claude/settings.local.json",
                    Edit::Item {
                        path: NUDGE_PATH,
                        item: NUDGE_ITEM,
                    },
                );
            }
        }
        (Platform::Claude, Scope::User) => {
            claude_mcp = true;
            add(".claude/skills/giraph/SKILL.md", Edit::Owned(skill()));
            add(".claude/CLAUDE.md", block(md));
            if nudge {
                add(
                    ".claude/settings.json",
                    Edit::Item {
                        path: NUDGE_PATH,
                        item: NUDGE_ITEM,
                    },
                );
            }
        }
        (Platform::Codex, Scope::Project) => {
            add(".agents/skills/giraph/SKILL.md", Edit::Owned(skill()));
            add("AGENTS.md", block(md));
            notes.push(
                "codex has no MCP entry in project scope; run: giraph agent install --platform codex --scope user"
                    .into(),
            );
        }
        (Platform::Codex, Scope::User) => {
            add(
                ".codex/config.toml",
                Edit::Block {
                    style: Style::Hash,
                    body: TOML_BODY.into(),
                },
            );
            add(".codex/skills/giraph/SKILL.md", Edit::Owned(skill()));
            add(".codex/AGENTS.md", block(md));
        }
        (Platform::Cursor, Scope::Project) => {
            add(".cursor/mcp.json", mcp);
            add(".cursor/rules/giraph.mdc", Edit::Owned(mdc()));
        }
        (Platform::Cursor, Scope::User) => {
            add(".cursor/mcp.json", mcp);
            notes.push("cursor has no user skill and no user instruction file".into());
        }
        (Platform::Agents, Scope::Project) => {
            add(".agents/skills/giraph/SKILL.md", Edit::Owned(skill()));
            add("AGENTS.md", block(md));
            notes.push("agents has no MCP entry in project scope".into());
        }
        (Platform::Agents, Scope::User) => return Err("usage: the platform agents has no user scope".into()),
    }
    s.notes = notes;
    s.claude_mcp = claude_mcp;
    Ok(s)
}

/// Platforms whose files exist under `root` (D3).
fn detect(root: &Path, scope: Scope) -> Vec<Platform> {
    let any = |names: &[&str]| names.iter().any(|n| root.join(n).exists());
    Platform::ALL
        .into_iter()
        .filter(|p| match (p, scope) {
            (Platform::Claude, Scope::Project) => any(&["CLAUDE.md", ".claude", ".mcp.json"]),
            (Platform::Claude, Scope::User) => any(&[".claude", ".claude.json"]),
            (Platform::Codex, Scope::Project) => any(&[".codex"]),
            (Platform::Codex, Scope::User) => any(&[".codex"]),
            (Platform::Cursor, _) => any(&[".cursor"]),
            (Platform::Agents, Scope::Project) => any(&["AGENTS.md", ".agents"]),
            (Platform::Agents, Scope::User) => false,
        })
        .collect()
}

/// Parses the arguments after `agent`.
pub fn parse(args: &[String]) -> Result<Options, String> {
    let uninstall = match args.first().map(String::as_str) {
        Some("install") => false,
        Some("uninstall") => true,
        _ => return Err(USAGE.into()),
    };
    let (mut platforms, mut scope, mut nudge) = (Vec::new(), Scope::Project, false);
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--platform" => {
                let v = it.next().ok_or(USAGE)?;
                let p = Platform::ALL.into_iter().find(|p| p.name() == v).ok_or(USAGE)?;
                if !platforms.contains(&p) {
                    platforms.push(p);
                }
            }
            "--scope" => {
                scope = match it.next().map(String::as_str) {
                    Some("project") => Scope::Project,
                    Some("user") => Scope::User,
                    _ => return Err(USAGE.into()),
                }
            }
            "--nudge" if !uninstall => nudge = true,
            _ => return Err(USAGE.into()),
        }
    }
    platforms.sort_by_key(|p| Platform::ALL.iter().position(|q| q == p));
    if scope == Scope::User && platforms.contains(&Platform::Agents) {
        return Err("usage: the platform agents has no user scope".into());
    }
    if nudge && !platforms.is_empty() && !platforms.contains(&Platform::Claude) {
        return Err("usage: --nudge needs the platform claude".into());
    }
    Ok(Options {
        uninstall,
        platforms,
        scope,
        nudge,
    })
}

/// One file of the plan.
struct Planned<'a> {
    path: PathBuf,
    shown: String,
    edits: Vec<&'a Edit>,
    orig: Option<String>,
    new: Option<String>,
    shared: Vec<&'static str>,
}

fn read(path: &Path, shown: &str) -> Result<Option<String>, String> {
    match std::fs::read(path) {
        Ok(b) => String::from_utf8(b)
            .map(Some)
            .map_err(|_| format!("{shown}: not UTF-8 text")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{shown}: {e}")),
    }
}

/// Applies one edit in memory (D4, D5, D7). `None` is "no file".
fn apply(
    edit: &Edit,
    cur: &Option<String>,
    install: bool,
    shown: &str,
    out: &mut Vec<String>,
) -> Result<Option<String>, String> {
    let text = cur.as_deref().unwrap_or("");
    let at = |e: String| format!("{shown}: {e}");
    let from = |o: json::Out| match o {
        json::Out::Delete => None,
        json::Out::Text(t) => Some(t),
    };
    // After a removal: a file that is now empty goes away; an untouched one stays.
    let after = |new: String| {
        if new == text {
            cur.clone()
        } else if new.is_empty() {
            None
        } else {
            Some(new)
        }
    };
    Ok(match (edit, install) {
        (Edit::Block { style, body }, true) => {
            if *style == Style::Hash && defines_mcp_servers(text, *style).map_err(at)? {
                return Err(at(
                    "defines mcp_servers outside the giraph markers; remove it or add the entry by hand".into(),
                ));
            }
            Some(block::upsert(text, *style, body).map_err(at)?)
        }
        (Edit::Block { style, .. }, false) => after(block::remove(text, *style).map_err(at)?),
        (Edit::Member { path, value }, true) => match json::set_member(text, path, value).map_err(at)? {
            Some(t) => Some(t),
            None => {
                out.extend(kept_note(text, path, value, shown));
                cur.clone()
            }
        },
        (Edit::Member { path, .. }, false) => match json::remove_member(text, path).map_err(at)? {
            json::Out::Text(t) => after(t),
            o => from(o),
        },
        (Edit::Item { path, item }, true) => match json::push_item(text, path, item, &ours).map_err(at)? {
            Some(t) => Some(t),
            None => cur.clone(),
        },
        (Edit::Item { path, .. }, false) => match json::remove_item(text, path, &ours).map_err(at)? {
            json::Out::Text(t) => after(t),
            o => from(o),
        },
        (Edit::Owned(content), true) => {
            if cur.as_deref().is_some_and(|t| !is_owned(t)) {
                return Err(at(
                    "a file that giraph does not own (no `name: giraph` in its frontmatter); not overwritten".into(),
                ));
            }
            Some(content.clone())
        }
        (Edit::Owned(_), false) => cur.as_deref().filter(|t| !is_owned(t)).map(str::to_owned),
    })
}

/// The external `claude mcp` step of user scope (D6).
enum External {
    Add,
    Remove,
}

/// Runs `claude mcp add` or `remove`. Returns whether it changed anything.
/// `claude mcp add` that says "already exists" is no change: a
/// `CLAUDE_CONFIG_DIR` override puts the entry in a file that giraph does
/// not read (D6).
fn run_external(x: &External, out: &mut Vec<String>) -> Result<bool, String> {
    let cmd = match x {
        External::Add => CLAUDE_ADD,
        External::Remove => CLAUDE_REMOVE,
    };
    let args: Vec<&str> = cmd.split(' ').skip(1).collect();
    match Command::new("claude")
        .args(&args)
        .stdin(std::process::Stdio::null())
        .output()
    {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => out.push(format!("run: {cmd}")),
        Err(e) => return Err(format!("{cmd}: {e}")),
        Ok(o) if o.status.success() => out.push(format!("ran: {cmd}")),
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr);
            let said = format!("{err}{}", String::from_utf8_lossy(&o.stdout));
            if matches!(x, External::Add) && said.contains("already exists") {
                return Ok(false);
            }
            return Err(format!("{cmd} failed: {}", err.trim()));
        }
    }
    Ok(true)
}

/// Removes the empty directories above `path`, up to but not including `root`.
fn prune(path: &Path, root: &Path) {
    let mut d = path.parent();
    while let Some(dir) = d.filter(|d| *d != root && d.starts_with(root)) {
        if std::fs::remove_dir(dir).is_err() {
            break;
        }
        d = dir.parent();
    }
}

/// The command (D6, D9). Returns the lines for standard output.
pub fn run(cwd: &Path, home: Option<&Path>, o: &Options) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    run_into(cwd, home, o, &mut out).map(|()| out)
}

/// In project scope the worktree comes from a clone, which is untrusted: a
/// target that is a link, or whose parent leaves the worktree through a
/// link, is refused (D6 step 0). User scope follows links on purpose.
fn confine(path: &Path, root: &Path, shown: &str) -> Result<(), String> {
    let bad = |why: &str| Err(format!("{shown}: {why}; giraph does not follow links in project scope"));
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return bad("is a symbolic link");
    }
    let root = std::fs::canonicalize(root).map_err(|e| format!("{shown}: {e}"))?;
    let mut dir = path.parent();
    while let Some(d) = dir {
        match std::fs::canonicalize(d) {
            Ok(c) if c.starts_with(&root) => return Ok(()),
            Ok(_) => return bad("is outside the worktree"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => dir = d.parent(),
            Err(e) => return Err(format!("{shown}: {e}")),
        }
    }
    bad("is outside the worktree")
}

/// Like [`run`], with the lines in `out`, so a failure after the first write
/// still has the lines that name the changed files (D6, D10).
pub fn run_into(cwd: &Path, home: Option<&Path>, o: &Options, out: &mut Vec<String>) -> Result<(), String> {
    let root = match o.scope {
        Scope::Project => crate::repo::toplevel(cwd)
            .map_err(|e| e.to_string())?
            .ok_or("agent install needs a git worktree; use --scope user")?,
        Scope::User => home.ok_or("no home directory")?.to_path_buf(),
    };
    let selected: Vec<Platform> = if !o.platforms.is_empty() {
        o.platforms.clone()
    } else if o.uninstall {
        Platform::ALL
            .into_iter()
            .filter(|p| !(o.scope == Scope::User && *p == Platform::Agents))
            .collect()
    } else {
        let d = detect(&root, o.scope);
        match (d.is_empty(), o.scope) {
            (false, _) => d,
            (true, Scope::Project) => vec![Platform::Agents],
            (true, Scope::User) => {
                return Err(format!(
                    "no platform found in {}; use --platform claude|codex|cursor",
                    root.display()
                ));
            }
        }
    };
    if o.nudge && !selected.contains(&Platform::Claude) {
        return Err("usage: --nudge needs the platform claude".into());
    }
    let install = !o.uninstall;
    let specs: Vec<(Platform, Spec)> = selected
        .iter()
        .map(|p| targets(*p, o.scope, &root, o.nudge || o.uninstall).map(|s| (*p, s)))
        .collect::<Result<_, _>>()?;
    // Other platforms that own a path of the selection (D2, D9).
    let others: Vec<(Platform, Spec)> = Platform::ALL
        .into_iter()
        .filter(|p| !selected.contains(p))
        .filter_map(|p| targets(p, o.scope, &root, false).ok().map(|s| (p, s)))
        .collect();

    // Lines of the plan step. They reach `out` only when the plan succeeds.
    let mut plan_out = Vec::new();
    let mut plan: Vec<Planned> = Vec::new();
    for (_, spec) in &specs {
        if install {
            plan_out.extend(spec.notes.iter().cloned());
        }
        for t in &spec.targets {
            match plan.iter_mut().find(|p| p.path == t.path) {
                Some(p) => p.edits.push(&t.edit),
                None => plan.push(Planned {
                    path: t.path.clone(),
                    shown: t.shown.clone(),
                    edits: vec![&t.edit],
                    orig: None,
                    new: None,
                    shared: others
                        .iter()
                        .filter(|(_, s)| s.targets.iter().any(|x| x.path == t.path))
                        .map(|(p, _)| p.name())
                        .collect(),
                }),
            }
        }
    }
    for p in &mut plan {
        if o.scope == Scope::Project {
            confine(&p.path, &root, &p.shown)?;
        }
        p.orig = read(&p.path, &p.shown)?;
        let mut cur = p.orig.clone();
        for e in &p.edits {
            cur = apply(e, &cur, install, &p.shown, &mut plan_out)?;
        }
        p.new = cur;
    }
    let mut external = None;
    if specs.iter().any(|(_, s)| s.claude_mcp) {
        let shown = "~/.claude.json";
        let text = read(&root.join(".claude.json"), shown)?.unwrap_or_default();
        let present = json::has_member(&text, MCP_PATH).map_err(|e| format!("{shown}: {e}"))?;
        match (install, present) {
            (true, false) => external = Some(External::Add),
            (true, true) => plan_out.extend(kept_note(&text, MCP_PATH, MCP_VALUE, shown)),
            (false, true) => external = Some(External::Remove),
            (false, false) => {}
        }
    }

    out.append(&mut plan_out);
    let mut changed = 0;
    for p in plan.iter().filter(|p| p.new != p.orig) {
        // D6 step 3: a file that changed since the read is not ours to replace.
        if read(&p.path, &p.shown)? != p.orig {
            return Err(format!("{} changed during the install; run the command again", p.shown));
        }
        match &p.new {
            // D6 steps 2 and 4: the missing parents, then the one atomic write
            // (`platform::write_atomic` resolves a link and keeps the mode).
            Some(t) => p
                .path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| crate::platform::write_atomic(&p.path, |w| w.write_all(t.as_bytes())))
                .map_err(|e| format!("{}: {e}", p.shown))?,
            None => {
                std::fs::remove_file(&p.path).map_err(|e| format!("{}: {e}", p.shown))?;
                prune(&p.path, &root);
            }
        }
        // D6 step 5: a running client may rewrite its own file from memory.
        if install && let Some(Edit::Item { path, item }) = p.edits.iter().find(|e| matches!(e, Edit::Item { .. })) {
            let now = read(&p.path, &p.shown)?.unwrap_or_default();
            if json::push_item(&now, path, item, &ours)
                .map_err(|e| format!("{}: {e}", p.shown))?
                .is_some()
            {
                return Err(format!(
                    "{} was rewritten by a running client; close it and run the command again",
                    p.shown
                ));
            }
        }
        out.push(format!(
            "{} {}",
            if p.new.is_some() { "wrote" } else { "deleted" },
            p.shown
        ));
        if !p.shared.is_empty() && !install {
            out.push(format!("also used by {}", p.shared.join(", ")));
        }
        changed += 1;
    }
    if let Some(x) = &external {
        changed += usize::from(run_external(x, out)?);
    }
    if changed == 0 {
        out.push("no change".into());
    }
    Ok(())
}

/// `giraph agent <install|uninstall> ...`. The lines go to `out` also on an error.
pub fn cli(cwd: &Path, args: &[String], out: &mut Vec<String>) -> Result<(), String> {
    let o = parse(args)?;
    run_into(cwd, std::env::home_dir().as_deref(), &o, out)
}

#[cfg(test)]
mod tests;
