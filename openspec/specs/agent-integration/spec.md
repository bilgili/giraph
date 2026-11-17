# agent-integration Specification

## Purpose
TBD - created by archiving change add-agent-install. Update Purpose after archive.
## Requirements
### Requirement: Agent install command
`giraph agent install [--platform <name>]... [--scope project|user] [--nudge]` SHALL write the MCP server entry, the skill file, and the instruction block for each selected platform, where the platform has that part in the scope. The platforms SHALL be `claude`, `codex`, `cursor`, and `agents`. In project scope, `codex` and `agents` SHALL get no MCP server entry, and the command SHALL print a line that says so. `agents` SHALL have no user scope: `--scope user --platform agents` SHALL be a usage error with status 2. Without `--platform`, the command SHALL select each platform whose instruction file or settings file exists in the source repository, and `agents` when none exists. The default scope SHALL be `project`. The command SHALL print each file that it changed. The command SHALL NOT need a graph repository.

#### Scenario: Claude Code project
- **WHEN** a user runs `giraph agent install --platform claude` in a repository with no `.mcp.json`
- **THEN** `.mcp.json` holds `mcpServers.giraph` with the command `giraph` and the argument `mcp`
- **AND** `.claude/skills/giraph/SKILL.md` exists
- **AND** `CLAUDE.md` holds one block between `<!-- giraph:begin -->` and `<!-- giraph:end -->`

### Requirement: Safe edits of user files
The command SHALL NOT change a byte outside its own parts of a file that giraph does not own. In a JSON file, it SHALL change only the key `mcpServers.giraph` or its own item of `hooks.PreToolUse`, and SHALL keep the bytes of every other member. For `claude` in user scope, the command SHALL let `claude mcp add` write `~/.claude.json`, or SHALL print that command when `claude` is not on `PATH`. An existing `mcpServers.giraph` SHALL stay unchanged. The skill file SHALL be a file that giraph owns: its frontmatter SHALL hold `name: giraph`, and the command SHALL refuse a file at that path without that line. In `config.toml` of Codex, the command SHALL use the markers `# giraph:begin` and `# giraph:end`, SHALL write dotted keys, and SHALL put the block before the first table header. In a text file, it SHALL change only the text between its markers, and SHALL append the markers at the end when they are absent and no other rule applies. A second run with the same options SHALL change no byte. A JSON file that does not parse, or a text file with unpaired markers, SHALL be refused, and no file SHALL change.

#### Scenario: Second run
- **WHEN** a user runs `giraph agent install --platform claude` twice
- **THEN** the second run reports no changed file

#### Scenario: Existing content
- **WHEN** `CLAUDE.md` has user text before and after the giraph block, and a user runs the install again
- **THEN** the user text stays byte-identical

### Requirement: Agent uninstall
`giraph agent uninstall [--platform <name>]... [--scope project|user]` SHALL remove the key `mcpServers.giraph`, the skill directory of giraph, the text between the markers with the markers, and the nudge hook. It SHALL NOT remove a file that still has other content. It SHALL delete a container or a file that the removal leaves empty, also one that was empty before the install. A user line after the block SHALL stay a separate line after the removal.

#### Scenario: Round trip
- **WHEN** a user runs `giraph agent install` and then `giraph agent uninstall` in a repository with an existing `CLAUDE.md`
- **THEN** `CLAUDE.md` is byte-identical to its state before the install

#### Scenario: User line after the block
- **WHEN** `CLAUDE.md` is `# Notes` with no final line break, a user runs `giraph agent install`, appends the line `More`, and runs `giraph agent uninstall`
- **THEN** `CLAUDE.md` is `# Notes`, a line break, and `More`

### Requirement: Nudge hook
With `--nudge`, the command SHALL add a Claude Code `PreToolUse` hook on the tools `Grep` and `Glob`, in `.claude/settings.local.json` for project scope and in `~/.claude/settings.json` for user scope. `--nudge` without the platform `claude` SHALL be a usage error with status 2. The hook SHALL print one line of Claude Code hook output whose `additionalContext` names the giraph tools. It SHALL print nothing when the worktree has no `giraph.graphRepo` key. The hook SHALL exit with status 0 and SHALL NOT block the tool. It SHALL print at most 3 lines per session.

#### Scenario: Fourth search
- **WHEN** an agent runs `Grep` four times in one session
- **THEN** the hook prints the reminder for the first three runs only, and every run proceeds

