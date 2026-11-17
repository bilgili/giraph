## Context

An agent that has the giraph MCP (Model Context Protocol) server must learn two things: how to start the server, and when a graph query is better than `grep`. Today a user edits `.mcp.json` by hand, and nothing tells the agent when to use the tools.

Facts from the source that this design uses:

- `install.rs` owns the four git hook files. Its rule is "check every file first, then write; never replace a file". This design uses the same rule for agent files: giraph changes no byte outside its own parts of a file that giraph does not own.
- A running Claude Code owns `~/.claude.json`, `.claude/settings.local.json`, and `~/.claude/settings.json`. It writes them for its own state and for permission approvals, from a copy in memory.
- `serve::tools::list()` is the one owner of the tool names and descriptions. `Server::tools` adds `semantic_search` (`semantic::schema()`) under the feature `embed`.
- `add-http-mcp-transport` D7 adds the asset `crates/giraph/assets/tools.md`: one line for each tool that names the question it answers. The MCP resource `giraph://tools` serves it.
- `serde_json` in this workspace has no `preserve_order` feature. A `serde_json::Map` sorts its keys. The MCP answers and `add-graph-exports` depend on that order.
- `state::dir(top)` gives the private state directory `<git dir>/giraph/` of a worktree.
- `main.rs` maps an error text that starts with `usage: ` to status 2 (`add-graph-exports` D6 adds this rule).

## Goals / Non-Goals

**Goals:**

- One command writes the MCP entry, the skill, and the instruction block for each selected platform.
- Every edit is idempotent, reversible, and keeps the bytes of the user outside the giraph part.
- One owner for each kind of edit: the marker editor, the JSON editor, and the owned-file writer.

**Non-Goals:**

- A blocking hook (graphify `--strict`).
- Platforms other than `claude`, `codex`, `cursor`, and `agents`.
- An edit of `.gitignore` or `.git/info/exclude`.
- Removal of agent files by `giraph uninstall`. That command owns git internals only (`add-uninstall-command` D9).

## Decisions

### D1. Module layout and data flow

```
main.rs::agent ─args─▶ agent::run(cwd, home, Options) ─▶ lines for standard output
  1. select    agent::select(Options, root)            → platforms
  2. targets   agent::targets(platform, scope, root)   → Vec<Target { path, Edit }>
  3. plan      for each path: read once, apply each Edit in memory → new bytes or delete
  4. write     only when every plan succeeds: write changed files, delete emptied files
main.rs::agent nudge ─stdin─▶ agent::nudge::main(cwd) ─▶ one JSON line, exit 0
```

| Module | Owns | Does not own |
|---|---|---|
| `agent/mod.rs` | `Platform`, `Scope`, `Target`, `Edit`, the platform table (D2), selection (D3), plan and write (D6), the text of the skill and the block (D7). | Byte-level edits. |
| `agent/block.rs` | The marker editor (D4): pure functions on text. | Paths, files. |
| `agent/json.rs` | The JSON editor (D5): pure functions on text. | Paths, files. |
| `agent/nudge.rs` | The body of the nudge hook and its counter file (D8). | The hook entry in the settings file. |
| `assets/tools.md` | The text "which tool answers which question". Shared with `giraph://tools`. | The skill frontmatter. |

`Edit` has four variants: `Block { style, body }`, `JsonMember { path, value }`, `JsonItem { path, item, is_ours }`, and `Owned { content }`. Install applies an edit. Uninstall applies its inverse. Each variant has one pure function for each direction, so a test can check the round trip without a file system.

Discarded: one module per platform (the proposal). The four platforms differ only in paths and in which edits apply. A table holds that, and a fifth platform is one table row.

### D2. The platform table

The project root is the top of the source worktree (`git rev-parse --show-toplevel`). The user root is the home directory (`std::env::home_dir()`). `agent::run` takes both roots as arguments, so tests do not change `HOME`.

| Platform | Scope | MCP entry | Skill (owned file) | Instruction block |
|---|---|---|---|---|
| `claude` | project | `.mcp.json`: `mcpServers.giraph` | `.claude/skills/giraph/SKILL.md` | `CLAUDE.md` |
| `claude` | user | `~/.claude.json`: `mcpServers.giraph`, written by `claude mcp add` (D6) | `~/.claude/skills/giraph/SKILL.md` | `~/.claude/CLAUDE.md` |
| `codex` | project | None (note) | `.agents/skills/giraph/SKILL.md` | `AGENTS.md` |
| `codex` | user | `~/.codex/config.toml`: block with `#` markers | `~/.codex/skills/giraph/SKILL.md` | `~/.codex/AGENTS.md` |
| `cursor` | project | `.cursor/mcp.json`: `mcpServers.giraph` | `.cursor/rules/giraph.mdc` | None: the rule file is the guide |
| `cursor` | user | `~/.cursor/mcp.json`: `mcpServers.giraph` | None (note) | None (note) |
| `agents` | project | None | `.agents/skills/giraph/SKILL.md` | `AGENTS.md` |
| `agents` | user | Usage error, status 2 | | |

The MCP entry value is `{"command": "giraph", "args": ["mcp"]}`. The command is the bare name, not an absolute path, because a project file goes into the repository and other clones use it. The server uses its working directory as the source worktree. A client must start it in the project directory. A project entry gets this from the client. A user-scope entry of `cursor` or `codex` depends on the working directory that the client gives a global server (unknown U3). The docs name this working-directory rule next to the `PATH` rule.

A "note" is one output line that names what the platform does not get and why. For `codex` in project scope, the note says that the MCP entry is user scope only: `giraph agent install --platform codex --scope user`.

`codex` and `agents` share `AGENTS.md` and `.agents/skills/giraph/SKILL.md` in project scope. The plan merges targets by path (D6), and both platforms give the same bytes, so a run with both writes each file once. An uninstall with `--platform codex` or `--platform agents` also removes the shared targets. The command then prints `also used by agents` (or `also used by codex`) after the line of each shared target. The docs name the shared targets.

The block of `config.toml` uses dotted keys, and it goes before the first table header (D4):

```
# giraph:begin
mcp_servers.giraph.command = "giraph"
mcp_servers.giraph.args = ["mcp"]
# giraph:end
```

TOML (Tom's Obvious Minimal Language) scopes a key to the last table header above it. A block at the end of the file with a `[mcp_servers.giraph]` header would capture each top-level key that the user later appends after `# giraph:end`. Dotted keys before the first header have no such scope. A later `[mcp_servers.<other>]` header stays valid, because TOML allows a sub-table header below a table of dotted keys. The block refuses a file that has, outside the markers, a line that starts with `[mcp_servers]`, `[mcp_servers.giraph`, `mcp_servers =`, or `mcp_servers.giraph`, because TOML forbids a second definition of these tables.

Discarded: a TOML editor (`toml_edit`, which is in `Cargo.lock` but not a direct dependency) for `config.toml`. The marker editor (D4) already owns the edit. Discarded: a `[mcp_servers.giraph]` header at the end of the file (the first version of this design), for the scope reason above.

### D3. Platform selection

`--platform <name>` is repeatable. Without it, the command selects each platform whose files exist under the root of the scope:

| Platform | Project scope: any of | User scope: any of |
|---|---|---|
| `claude` | `CLAUDE.md`, `.claude/`, `.mcp.json` | `~/.claude/`, `~/.claude.json` |
| `codex` | `.codex/` | `~/.codex/` |
| `cursor` | `.cursor/` | `~/.cursor/` |
| `agents` | `AGENTS.md`, `.agents/` | Never |

When the check selects no platform, the command selects `agents` in project scope. In user scope, it stops with status 1 and lists the platforms.

`--nudge` needs `claude` in the selection. Else the command stops with status 2. Discarded: a silent skip of `--nudge`. The user asked for a hook and would get none.

### D4. The marker rule (`agent/block.rs`)

Two marker styles:

| Style | Begin line | End line | Files |
|---|---|---|---|
| Markdown | `<!-- giraph:begin -->` | `<!-- giraph:end -->` | `CLAUDE.md`, `AGENTS.md` |
| Hash | `# giraph:begin` | `# giraph:end` | `config.toml` |

A marker is a whole line, compared after the removal of a trailing `\r`. The editor counts the begin lines and the end lines:

- No begin line and no end line: the block is absent.
- One begin line, then one end line: the block is present.
- Any other count or order: the editor refuses the file. No file changes (D6).

`upsert(text, style, body)`:

1. Present: replace the lines between the two markers with `body`. The marker lines do not change.
2. Absent, Hash style, and `text` has a table header line (a line that starts with `[` after leading white space): insert the block at the start of the first header line.
3. Absent and `text` is empty: the result is the block.
4. Absent and `text` is not empty: the result is `text` + one line break + the block.

The block is `begin` + line break + `body` + line break + `end` + line break. The line break is `\r\n` when the first line of `text` ends with `\r\n`, else `\n`.

`remove(text, style)`: delete the bytes from the start of the begin line to the end of the end line, with its line break. When nothing follows the end line (the block ends the text) and the begin line does not start at offset 0, also delete the one line break before it. Else delete only the block lines. An empty result means "delete the file".

This pair is an exact inverse for each original text. Examples: `a` gives `a\n<block>`, which gives `a` again. `a\n` gives `a\n\n<block>`, which gives `a\n` again. Thus the round trip of the spec is byte-identical. A Hash block before a header (step 2) adds only block lines, and its removal deletes only block lines. A file that was empty before the install is deleted by the uninstall. The docs name this case.

A user line after the block stays a separate line. Example: `# Notes` (no final line break), install, then the user appends `More`: the text is `# Notes\n<block>More`, and the uninstall gives `# Notes\nMore`. The first version of this design deleted the line break before the block in every case, and gave `# NotesMore` (the TLA+ check of D12).

### D5. The JSON rule (`agent/json.rs`)

The editor first parses the whole file with `serde_json::from_slice::<Value>`. A file that does not parse, or whose top value is not an object, stops the run with status 1. No file changes. A path key that occurs twice in one object also stops the run, because the editor cannot tell which one the client reads.

After the parse, a small scanner finds the byte span of each member and each array item on the edit path. The scanner works only on text that `serde_json` accepted, so it skips strings and nesting and does not check the grammar. It compares a key after it decodes the key with `serde_json`.

Edits:

| Function | Result |
|---|---|
| `set_member(text, path, value)` | The member is present: no change. Absent: insert it after the last member of the object. Create the missing objects on the path as one inline member, for example `"mcpServers": {"giraph": {...}}`. |
| `remove_member(text, path)` | Delete the member, its comma, and the white space between it and its neighbour. Then delete each object on the path that is now empty, from the inside out. |
| `push_item(text, path, item, is_ours)` | An item for which `is_ours` is true exists: no change. Else append the item to the array, and create the missing array and objects. |
| `remove_item(text, path, is_ours)` | Delete each item for which `is_ours` is true. Then delete each container on the path that is now empty. |

The removal deletes each container on the edit path that it leaves empty, also a container that was empty before the install. Examples: `{"mcpServers": {}}` and `{"hooks": {"PreToolUse": []}}` lose that container, and `{}` loses the file. Thus the inverse is not exact for an empty container that existed before the install. The spec states this rule. Discarded: a record of the containers that giraph created. It adds state for a case with no content to lose.

The layout of inserted text: in a multi-line object, the new member goes on its own line with the indent of the last member. In a one-line object, it follows `, `. A file that does not exist gets a fixed two-space layout and a final line break. When the top object is empty after a removal, the result means "delete the file".

An existing `mcpServers.giraph` stays unchanged, also when its value differs. The command prints `kept existing mcpServers.giraph in <path>`. Reason: a user can add `--store` or an `env` key to the entry, and a second install must not remove it. The spec rule "a second run changes no byte" also holds.

Discarded: the `serde_json` feature `preserve_order`. Cargo unifies features across the binary, so every `serde_json::Map` would keep insertion order. That changes the key order of the MCP answers and of the exports, and breaks byte determinism. Discarded: a parse and a fresh `to_string_pretty` of the file. It reformats the file of the user. Discarded: a JSONC (JSON with comments) crate. It is a new dependency, and the spec refuses a file that does not parse.

### D6. Plan, then write

`agent::run` reads every target file once and computes all new bytes in memory first. Targets with the same path share one buffer, and their edits apply in table order. A refusal in any file stops the run before the first write, with status 1.

The write step, for each file whose bytes changed:

1. Resolve a symbolic link to its target with `std::fs::canonicalize`, so a link that a dotfile manager owns stays a link.
2. Create the missing parent directories.
3. Read the file again. When its bytes differ from the bytes of step 3 of D1, stop with status 1: `<path> changed during the install; run the command again`.
4. Write `<file>.giraph-tmp` in the same directory, with the permission bits of the old file, then rename it over the file. Steps 1 and 4 are `platform::write_atomic`. `add-graph-exports` D6 uses the same helper. The first change that lands of the two adds it.
5. For a file that a client owns (`.claude/settings.local.json`, `~/.claude/settings.json`), read the file once more. Print `wrote` only when the giraph part is present. Else stop with status 1: `<path> was rewritten by a running client; close it and run the command again`.

Steps 3 and 5 protect only the window of giraph. A running client can still write its copy from memory later and drop the giraph part. Thus the docs tell users to close the client before `agent install --nudge`, and a second run adds a dropped part again.

`~/.claude.json` is the state file of Claude Code, and the client writes it often. giraph lets the owner write it. For `claude` in user scope, the MCP entry step reads `~/.claude.json` (read only) with the JSON editor of D5:

- `mcpServers.giraph` is present: no change, as in D5.
- Absent, and `claude` is on `PATH`: run `claude mcp add --scope user giraph -- giraph mcp`. A status other than 0 stops the run with status 1.
- Absent, and `claude` is not on `PATH`: print `run: claude mcp add --scope user giraph -- giraph mcp`.

The uninstall step runs `claude mcp remove --scope user giraph` when the member is present, or prints that command. This step runs after every file write of the plan, because it is an external write that the plan cannot undo.

A delete removes the file, then each empty directory on its path below the root, for example `.claude/skills/giraph/`, `.claude/skills/`, and `.claude/`. It never removes the root.

A failure after the first write leaves the earlier files written. The output names each file that changed, so a second run completes the rest. Each edit is idempotent, so the second run is safe.

The command prints one line for each changed file, with the path relative to the root: `wrote .mcp.json`, `wrote ~/.claude/CLAUDE.md`, `deleted .claude/skills/giraph/SKILL.md`. A run with no change prints `no change`.

### D7. The skill text and the block text

The owned file `SKILL.md` is a constant frontmatter, the text of `assets/tools.md`, and one line about the command line:

```
---
name: giraph
description: Use the giraph code graph before grep or file reads to find who calls a symbol, what a change breaks, and what a commit changed.
---
<assets/tools.md>
```

`giraph.mdc` of `cursor` uses the frontmatter keys `name: giraph`, `description`, and `alwaysApply: false`, and the same body.

An owned file belongs to giraph when its frontmatter has the line `name: giraph`. Install overwrites only such a file, and uninstall deletes only such a file. A file at that path without the line stops the run with status 1.

The instruction block body is three lines. In project scope, it says that the repository has a giraph graph, it names the tools `callers`, `impact`, and `commit_changes` for their questions, and it names the skill. In user scope, the block is in every repository, also one without a graph. Its first line is thus: `When a repository has a giraph graph (graph_status works), use callers, impact, and commit_changes ...`. The block is the same for every platform in one scope.

Tests: each name of `tools::list()` occurs in `tools.md`, and each tool name in the block occurs in `tools::list()`. Under `cfg(feature = "embed")`, the test uses the union of `tools::list()` and `semantic::schema()`. This keeps the text in step with the server. Each later change that adds a tool adds its line to `tools.md`. The first of this change and `add-http-mcp-transport` that lands creates `assets/tools.md` and its test.

### D8. The nudge hook

`--nudge` adds one item to the array `hooks.PreToolUse` of the Claude Code settings file:

```json
{"matcher": "Grep|Glob", "hooks": [{"type": "command", "command": "giraph agent nudge"}]}
```

| Scope | Settings file |
|---|---|
| project | `.claude/settings.local.json` |
| user | `~/.claude/settings.json` |

The item is ours when one entry of its `hooks` array has `command` equal to `giraph agent nudge`. The project scope uses the local settings file, because a committed hook runs for each member of a team, also one without giraph.

`giraph agent nudge` is an internal command. Like `giraph hook`, it always exits with status 0, and it never prints a `permissionDecision`. Thus it never blocks a tool. Its steps:

1. Read at most 64 KiB of standard input and parse the hook input. Take `session_id` (a string of at most 256 bytes) and `cwd`. A missing value ends the command with no output.
2. Run `git config --get giraph.graphRepo` in `cwd`. No key ends the command with no output. A reminder about a graph that does not exist helps nobody.
3. Open `<git dir>/giraph/nudge` with `state::open` and take an exclusive file lock. The file has one line for each session: `<blake3 of session_id, 16 hex> <count>`. It keeps the 16 newest sessions.
4. When the count of the session is less than 3, add 1, write the file, and print one line:

```json
{"hookSpecificOutput":{"hookEventName":"PreToolUse","additionalContext":"giraph: this repository has a code graph. Use the giraph MCP tools callers, impact, and commit_changes before Grep or Glob for who calls X, what breaks if X changes, and what commit Z changed."}}
```

5. Any error ends the command with no output and status 0.

The lock makes the count exact when the agent runs two searches in parallel. The budget is two git processes for each search call (`git config` and `git rev-parse --show-toplevel`).

Discarded: a counter in the temporary directory. Other users can write there, so it needs the same checks that `state::dir` already makes.

### D9. Uninstall

`giraph agent uninstall [--platform <name>] [--scope project|user]` applies the inverse of each edit (D4, D5, D7, D8). Without `--platform`, it selects each platform of the table, and an inverse edit of an absent part is no change. Thus the command removes only what it finds. It never removes a file that keeps other content. It deletes a container or a file that the removal leaves empty (D5). It prints the same lines as install (D6), and `also used by ...` for a shared target (D2).

`giraph uninstall` (`add-uninstall-command`) does not call this command. The README section "Remove giraph" names `giraph agent uninstall` as its first step.

### D10. The command line and errors

```
giraph agent install   [--platform <name>]... [--scope project|user] [--nudge]
giraph agent uninstall [--platform <name>]... [--scope project|user]
giraph agent nudge     (internal)
```

| Case | Result |
|---|---|
| Unknown subcommand, platform, scope, or option | Status 2. The text starts with `usage: ` and lists the valid values. |
| `--scope user` with `--platform agents` | Status 2. |
| `--nudge` without `claude` in the selection | Status 2. |
| Project scope outside a git worktree | Status 1: `agent install needs a git worktree; use --scope user`. |
| User scope with no home directory | Status 1. |
| JSON that does not parse, a duplicate path key, bad markers, a foreign owned file, an `mcp_servers` definition outside the markers (D2) | Status 1. The text names the file. No file changes. |
| File changed during the run, a client rewrote a file after the rename, write error | Status 1. The earlier lines name the files that changed. |
| `claude mcp add` or `claude mcp remove` fails | Status 1. The earlier lines name the files that changed. |

The command needs no graph repository, as `giraph install` needs none.

### D11. Determinism and fingerprint

Every byte that the command writes is a constant of the giraph version, or a byte of the user file. No output holds a time, a host name, or an absolute path. The change does not touch extraction, so the engine fingerprint does not change. The command never opens the graph repository, so the MCP server stays read-only.

### D12. TLA+ check of the marker editor

`design.tla` models the marker editor of D4 as a constant-level check. A text is a sequence of tokens (a user byte, a line break, the block). TLC checks every user text up to 4 tokens and every user edit after the block up to 3 tokens. The invariants: `RoundTrip`, `Idempotent`, `EditKept`, and `NoLineJoin`. `design.cfg` is the `remove()` of this document. `design_as_written.cfg` is the first version, which `NoLineJoin` refutes. The results are in the section "Review outcome".

The files have no other state machine. The race with a running client is a matter of ownership, and D6 handles it (the owner writes `~/.claude.json`; a read after the rename for the other client files).

### D13. Test plan

- Unit (`block`): for the texts `""`, `"a"`, `"a\n"`, `"a\n\n"`, and a CRLF text, `remove(upsert(t))` equals `t`; `upsert` twice equals `upsert` once; a changed body replaces only the inner lines; two begin lines, a lone end line, and an end before a begin are refusals.
- Unit (`block`, user edit after the block): `a` with the edit `b` gives `a\nb` after `remove`; `a` with the edit `b\n` gives `a\nb\n`.
- Unit (`block`, Hash style): `x = 1\n[a]\n` gives the block before `[a]`, and `remove` gives the text again; a top-level key appended after the block stays a top-level key; a `[mcp_servers]` header outside the markers is a refusal.
- Unit (`json`): a missing file, `{}`, a one-line object, a multi-line object, and an object with `mcpServers` and other servers each give a valid JSON result that keeps every other member byte-identical; `remove_member(set_member(t))` equals `t` for `{"a": 1}` and for a multi-line object; `remove_member(set_member("{}"))` means "delete the file"; a present member is kept; text that does not parse and a duplicate `mcpServers` key are refusals; `push_item` and `remove_item` of the nudge item round trip a settings file with other hooks.
- Unit (`agent`): the table gives the paths of D2; `codex` and `agents` together give one write of `AGENTS.md`; an uninstall of `codex` prints `also used by agents`; detection follows D3; a foreign `SKILL.md` is a refusal and changes no file; the user-scope block differs from the project block.
- Integration (`claude` user scope, temporary home): with a fake `claude` on `PATH`, the install runs `claude mcp add --scope user giraph -- giraph mcp`; without `claude`, it prints the command; a present member gives no call.
- Unit (`nudge`): four calls with one session print three lines; a second session gets its own three; no `giraph.graphRepo` gives no output; bad input gives no output and status 0.
- Unit: each tool name occurs in `assets/tools.md` (also `semantic_search` under `embed`), and each tool name in the block is a tool.
- Integration (`tests/agent.rs`, temporary repository and temporary home): the spec scenario "Claude Code project"; a second run prints `no change`; install then uninstall restores a `CLAUDE.md` with user text before and after; a `.mcp.json` that does not parse stops the run and leaves every file unchanged.
- Manual: in Claude Code, run four `Grep` calls with `--nudge` installed, and check that the agent sees three reminders (unknown U2).

## Risks / Trade-offs

- [A running client writes its settings file from memory after giraph wrote it] → giraph lets `claude mcp add` write `~/.claude.json`. The read after the rename catches a write in the window of giraph. Docs tell users to close the client before `--nudge`. A second run adds a dropped part.
- [A user removes a marker by hand] → The editor refuses the file and names it. The user fixes the markers.
- [The bare command `giraph` is not on `PATH` for the client] → The client reports a start error. Docs name the `PATH` rule. A user can edit the kept entry (D5) to an absolute path.
- [`.claude/settings.local.json` is not in `.gitignore`] → Docs say to ignore it. giraph does not edit ignore files.

## Migration Plan

A new command. No migration. Rollback: `giraph agent uninstall`, then remove the command.

## Open Questions

None. The unknowns below are facts of the client tools, not design choices.

## Unknowns

- U1: the project skill path and the project MCP file of Codex. This design uses `.agents/skills/` and no project MCP file. Slice 2 checks the installed Codex version. A different path changes one table row.
- U2: Claude Code gives the `additionalContext` of a `PreToolUse` hook to the model. If a version does not, the hook prints a line that nobody reads, and it still never blocks. The manual check of D13 decides.
- U3: the working directory that Cursor and Codex give a user-scope (global) MCP server. If a client starts it outside the project, `giraph mcp` serves "no graph repository". Slice 2 checks each client by hand. A client that does not use the project directory gets a note in place of the user-scope entry.

## Review outcome

The Opus design review (task 1.2) ran on 2026-11-17.

TLA+ result: `design.tla` checks the marker editor of D4 over every token text up to 4 tokens and every user edit up to 3 tokens. SANY parses it with no error. `design.cfg` (the `remove()` of this document) finds no error: `RoundTrip`, `Idempotent`, `EditKept`, and `NoLineJoin` hold for all 465 text and edit pairs (930 states generated, 465 distinct). `design_as_written.cfg` (the first `remove()`) violates `NoLineJoin` in an initial state: the text `a` with the edit `a` gives `aa`. A re-run on 2026-11-17 gives the same results.

| Finding | Severity | Outcome |
|---|---|---|
| `remove()` deletes the line break before the block in every case and joins user lines | major | Fixed. D4 deletes that line break only when the block ends the text. D12 records the model. D13 adds the edit cases. |
| A running Claude Code owns `~/.claude.json` and the settings files and can drop the giraph part after giraph reports `wrote` | major | Fixed. D6 lets `claude mcp add --scope user` write `~/.claude.json`, or prints the command. D6 step 5 reads a client-owned file after the rename. The docs tell users to close the client before `--nudge`. |
| A `[mcp_servers.giraph]` block at the end of `config.toml` captures later top-level keys | minor | Fixed. D2 and D4: dotted keys, before the first table header. The refusal covers each `mcp_servers` definition outside the markers. |
| The JSON inverse is not exact for an empty container that existed before the install | minor | Fixed. D5 and the spec state the rule. D13 adds the `{}` case. A record of created containers is discarded. |
| `codex` and `agents` share targets, so one uninstall removes the files of both | minor | Fixed. D2 and D9 document the shared targets and print `also used by ...`. |
| The user-scope block says "this repository has a giraph graph" in every repository | minor | Fixed. D7 gives user scope its own first line. |
| The spec rule "SHALL NOT replace a file" conflicts with the rename and the owned files | minor | Fixed. The spec rule is "SHALL NOT change a byte outside its own parts of a file that giraph does not own". The proposal follows. |
| User-scope entries of `cursor` and `codex` depend on the working directory of the client | minor | Fixed. D2 states the working-directory rule, and U3 records the manual check. |
| The `tools.md` test misses `semantic_search`; the proposal Impact is stale | minor | Fixed. D7 and D13 test the union under `embed`. The proposal Impact follows D1 and D7. |

Cross-change findings:

| Finding | Outcome |
|---|---|
| Atomic file writes | D6 step 4 is `platform::write_atomic`, shared with `add-graph-exports` D6. |
| The `tools.md` test fails for each change that adds a tool | D7 states the rule. The task lines of the other changes are outside this change directory. |
| `add-uninstall-command` must know the `nudge` file | That change lists `<git dir>/giraph/nudge` in its state cleanup. |

## Implementation notes

Deviations and results from the implementation:

- The skill text is the frontmatter, `assets/tools.md`, and one fixed sentence `TAIL` (in `agent/mod.rs`) about `giraph init` and `giraph agent uninstall`. `tools.md` lists only the tools that the server has in this version, one line each. Each later change adds its own line to `tools.md`. The test checks that `tools.md` names each tool of the server.
- The note `kept existing mcpServers.giraph in <path>` prints only when the existing value differs from the value of giraph. A second run on an unchanged entry prints `no change` alone.
- A Hash block goes at offset 0 of the file (D4 step 2), so it always has top-level scope. The editor guesses no table header.
- U1 (Codex paths): the Codex binary 0.153.4 holds the strings `.agents/skills`, `.codex/config.toml`, and the default `~/.codex/skills`. The table of D2 stays. The project file `.codex/config.toml` exists in this Codex version, but this design writes no project MCP entry for `codex`, as D2 says.
- U3 (working directory of a user-scope server in Cursor and Codex): not checked. The task 2.8 needs both clients on a desktop and stays open.
- `platform::write_atomic` and the rule that an error text that starts with `usage: ` exits with status 2 did not exist in the base. This change adds both. `add-graph-exports` D6 uses the same helpers, and the first change that lands keeps them.
- The helper `assets/tools.md` did not exist in the base. This change creates it.

## Pre-merge review

| Finding | Outcome |
|---|---|
| `write_atomic` follows a link at the temporary path | Fixed. The helper opens `<file>.giraph-tmp.<pid>.<n>` with `create_new` (O_CREAT\|O_EXCL), gives it the mode of the old file at open, and removes it on each error path. |
| Project scope follows links out of the worktree | Fixed. `confine` runs once per target in the plan step. It refuses a link target and a parent that leaves the worktree. User scope still follows links. Integration test `a_committed_link_is_not_followed`. |
| An error after the first write drops the `wrote` lines | Fixed. `run_into` and `cli` fill a caller `out` vector, and `main` prints it before the error. Test `a_failing_claude_keeps_the_wrote_lines`. |
| Hash insertion point guess breaks TOML | Fixed. A Hash block goes at offset 0. `is_header` is gone. Unit tests parse the result with `toml_edit`. |
| `NEWER` names tools that the server lacks | Fixed. Reduced to one sentence, now named `TAIL`. |
| `kept existing` note on every user-scope run; `CLAUDE_CONFIG_DIR` | Fixed. One helper `kept_note` serves both paths and prints only for a different value. `claude mcp add` that reports "already exists" counts as no change. |
| `cwd` fallback in the nudge hook | Dismissed. Claude Code starts the hook in the project directory, so the process cwd is the right fallback. Recorded here as the D8 deviation. |
| TOML semantics in `block.rs` | Fixed. `block.rs` has no format knowledge now. `defines_mcp_servers` lives beside the Codex row in `agent/mod.rs` and tracks top-level scope. A bare array item that ends a multi-line array can still hide a later top-level definition (no refusal). |
| Tests that cannot catch their bug | Partly fixed. Added link, Hash TOML validity, and partial-failure tests. Dismissed: tests for D6 steps 3 and 5 (changed during the run). They need a hook inside `run_into` for one two-line compare and one re-read. |
| Exit status 2 for `giraph search` with no text | Fixed. CHANGELOG line exists. Added a test in `tests/agent.rs` when the feature `embed` is on. |
