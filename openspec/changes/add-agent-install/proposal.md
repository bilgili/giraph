## Why

A user who wants an agent to use giraph must edit `.mcp.json` by hand. Even then, the agent does not know when a graph query is better than `grep`. It reaches for `grep` and file reads first. graphify solves both: `graphify install` registers a skill for about 25 assistants, writes a block into `AGENTS.md` or `CLAUDE.md`, and adds a hook that reminds the agent of the graph before a search tool runs.

## Order

Order 8 of 17. This change writes files that the user owns. Each write must be idempotent, reversible, and safe beside the content of the user. There is no state machine beyond "block present" and "block absent", so the design review can record "no TLA+ model".

## What Changes

- A new command `giraph agent install [--platform <name>] [--scope project|user] [--nudge]` and its reverse `giraph agent uninstall`.
- Platforms: `claude` (Claude Code), `codex`, `cursor`, and `agents` (the shared `AGENTS.md` and `.agents/skills/` convention). Without `--platform`, giraph picks the platforms whose files already exist, and else `agents`.
- For each platform, the command writes:
  - the MCP (Model Context Protocol) server entry (`.mcp.json` for `claude`, the matching file for the others);
  - a skill file `giraph/SKILL.md` that maps each question type to a tool: "who calls X" to `callers`, "what breaks if I change X" to `impact`, "what changed in commit Z" to `commit_changes`;
  - a block in the instruction file (`CLAUDE.md` or `AGENTS.md`) between the markers `<!-- giraph:begin -->` and `<!-- giraph:end -->`.
- `--nudge` adds a Claude Code `PreToolUse` hook on `Grep` and `Glob`. The hook prints one reminder and never blocks the tool. It prints at most 3 reminders per session.
- The default scope is `project`. `--scope user` writes to the home directory of the user and needs the flag.
- The command never replaces a file. It edits only the JSON (JavaScript Object Notation) key `mcpServers.giraph` and the text between its markers. A second run changes no byte.

## Capabilities

### New Capabilities

- `agent-integration`: the command, the platforms, the files, the marker rule, and the nudge hook.

### Modified Capabilities

None.

## Impact

- `crates/giraph/src/agent/` (new): one module per platform, the marker editor, and the JSON key editor.
- `crates/giraph/assets/SKILL.md` (new): the skill text.
- `crates/giraph/src/main.rs`: the command.
- `README.md`, `docs/cli.md`.

## Non-goals

- A blocking hook (graphify `--strict`).
- Platforms beyond the four above. Each later platform is one module.
