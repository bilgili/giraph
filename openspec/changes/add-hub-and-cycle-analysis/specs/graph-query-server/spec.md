## ADDED Requirements

### Requirement: Hub and cycle tools
The server SHALL list the tools `hubs` and `cycles`. `hubs` SHALL take `limit` (default 10), `kinds` (default `Class`, `Function`, and `Method`), `direction` (`in`, `out`, or `both`, default `in`), and `path`, and SHALL return `{id, name, kind, file, score}` per node by the hub score. `cycles` SHALL take `level` (`file` or `symbol`, default `file`) and `limit`, and SHALL return each cycle as a list of `{id, name, file}`. Both tools SHALL answer from the view with the working overlay, and SHALL carry a `view` block. Both SHALL obey the result limits.

#### Scenario: Hubs in a folder
- **WHEN** a client calls `hubs` with `path` `src/store/` and `limit` 3
- **THEN** each returned node has a file under `src/store/`, and the result holds at most 3 nodes

#### Scenario: No cycle
- **WHEN** the import graph of the view has no cycle, and a client calls `cycles`
- **THEN** the result is an empty list
