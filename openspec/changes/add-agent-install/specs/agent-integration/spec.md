## ADDED Requirements

### Requirement: Agent install command
`giraph agent install [--platform <name>] [--scope project|user] [--nudge]` SHALL write the MCP server entry, the skill file, and the instruction block for each selected platform. The platforms SHALL be `claude`, `codex`, `cursor`, and `agents`. Without `--platform`, the command SHALL select each platform whose instruction file or settings file exists in the source repository, and `agents` when none exists. The default scope SHALL be `project`. The command SHALL print each file that it changed.

#### Scenario: Claude Code project
- **WHEN** a user runs `giraph agent install --platform claude` in a repository with no `.mcp.json`
- **THEN** `.mcp.json` holds `mcpServers.giraph` with the command `giraph` and the argument `mcp`
- **AND** `.claude/skills/giraph/SKILL.md` exists
- **AND** `CLAUDE.md` holds one block between `<!-- giraph:begin -->` and `<!-- giraph:end -->`

### Requirement: Safe edits of user files
The command SHALL NOT replace a file. In a JSON file, it SHALL change only the key `mcpServers.giraph` and SHALL keep every other key and its order. In a text file, it SHALL change only the text between its markers, and SHALL append the markers at the end when they are absent. A second run with the same options SHALL change no byte. A JSON file that does not parse SHALL be refused, and no file SHALL change.

#### Scenario: Second run
- **WHEN** a user runs `giraph agent install --platform claude` twice
- **THEN** the second run reports no changed file

#### Scenario: Existing content
- **WHEN** `CLAUDE.md` has user text before and after the giraph block, and a user runs the install again
- **THEN** the user text stays byte-identical

### Requirement: Agent uninstall
`giraph agent uninstall [--platform <name>]` SHALL remove the key `mcpServers.giraph`, the skill directory of giraph, the text between the markers with the markers, and the nudge hook. It SHALL NOT remove a file that still has other content.

#### Scenario: Round trip
- **WHEN** a user runs `giraph agent install` and then `giraph agent uninstall` in a repository with an existing `CLAUDE.md`
- **THEN** `CLAUDE.md` is byte-identical to its state before the install

### Requirement: Nudge hook
With `--nudge`, the command SHALL add a Claude Code `PreToolUse` hook on the tools `Grep` and `Glob`. The hook SHALL print one line that names the giraph tools. The hook SHALL exit with status 0 and SHALL NOT block the tool. It SHALL print at most 3 lines per session.

#### Scenario: Fourth search
- **WHEN** an agent runs `Grep` four times in one session
- **THEN** the hook prints the reminder for the first three runs only, and every run proceeds
