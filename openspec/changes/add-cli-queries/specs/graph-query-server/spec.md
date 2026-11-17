## ADDED Requirements

### Requirement: Query command
`giraph q <tool> [<key>=<value>]... [--json <object>] [--format json|text]` SHALL run one tool of the server in the same process. The arguments SHALL come from `--json` when it is present, and else from the `key=value` pairs. `--json` together with a pair, a repeated key, and a word without `=` SHALL be usage errors. When the input schema of the tool declares the argument as a string or as an enum of strings, the value SHALL be that text as a JSON string. Otherwise, a value that parses as JSON SHALL be that JSON value, and else a JSON string. The command SHALL use the same dispatch, argument check, view rule, working overlay, deadline, and limits as the server. It SHALL NOT write to the graph repository. It SHALL write only where the server writes.

With `--format json`, the command SHALL print the tool result unchanged. `json` SHALL be the default when standard output is not a terminal, and `text` otherwise. With `--format text`, the command SHALL print one line per item for `search_nodes`, `callers`, `callees`, and `impact`, and SHALL print JSON for other tools. The exit status SHALL be 3 for a result whose top-level `items`, `groups`, or `nodes` list is empty while its top-level `names` list is empty or absent and its top-level `truncated` is not true, and for a result whose top-level `found` is false. It SHALL be 0 for another result. It SHALL be 1 for a tool error, a timeout, or a startup error, and 2 for a usage error, an unknown tool, or an unknown argument name. After the deadline of a tool call, the command SHALL exit without a wait for blocking work of that call. A closed standard output SHALL NOT change the exit status. `giraph q --list` SHALL print each tool name and its arguments, also outside a graph repository.

#### Scenario: Same result as the server
- **WHEN** a user runs `giraph q search_nodes query=parse --format json`, and an MCP client calls `search_nodes` with `query` `parse` at the same view
- **THEN** the printed JSON equals the tool result

#### Scenario: No match
- **WHEN** a user runs `giraph q search_nodes query=zzz_none`
- **THEN** the command exits with status 3

#### Scenario: Unknown tool
- **WHEN** a user runs `giraph q nope`
- **THEN** the command exits with status 2 and lists the tools

#### Scenario: Digit id stays a string
- **WHEN** a user runs `giraph q get_node id=12345678901234567890123456789012`
- **THEN** the tool gets `id` as a JSON string

#### Scenario: Deadline bounds the command
- **WHEN** a tool call of `giraph q` runs past the deadline while a blocking fold of the call still runs
- **THEN** the command prints `giraph q: timed out` and exits with status 1 before the fold ends
