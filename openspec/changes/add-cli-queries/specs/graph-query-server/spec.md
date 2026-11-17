## ADDED Requirements

### Requirement: Query command
`giraph q <tool> [<key>=<value>]... [--json <object>] [--format json|text]` SHALL run one tool of the server in the same process. The arguments SHALL come from `--json` when it is present, and else from the `key=value` pairs. A value that parses as JSON SHALL be that JSON value, and else a JSON string. The command SHALL use the same dispatch, view rule, working overlay, and limits as the server. It SHALL NOT write to the graph repository or the index store.

With `--format json`, the command SHALL print the tool result unchanged. `json` SHALL be the default when standard output is not a terminal, and `text` otherwise. With `--format text`, the command SHALL print one line per item for `search_nodes`, `callers`, `callees`, and `impact`, and SHALL print JSON for other tools. The exit status SHALL be 0 for a result with one or more items or a result with no item list, 3 for a list result with no item, 1 for a tool error, and 2 for a usage error. `giraph q --list` SHALL print each tool name and its arguments.

#### Scenario: Same result as the server
- **WHEN** a user runs `giraph q search_nodes query=parse --format json`, and an MCP client calls `search_nodes` with `query` `parse` at the same view
- **THEN** the printed JSON equals the tool result

#### Scenario: No match
- **WHEN** a user runs `giraph q search_nodes query=zzz_none`
- **THEN** the command exits with status 3

#### Scenario: Unknown tool
- **WHEN** a user runs `giraph q nope`
- **THEN** the command exits with status 2 and lists the tools
