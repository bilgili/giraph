## ADDED Requirements

### Requirement: Hub and cycle tools
The server SHALL list the tools `hubs` and `cycles`. `hubs` SHALL take `limit` (default 10), `kinds` (default `Class`, `Function`, and `Method`), `direction` (`in`, `out`, or `both`, default `in`), and `path` (a byte prefix of the file), and SHALL return `{id, name, kind, file, score}` per node by the hub score. `cycles` SHALL take `level` (`file` or `symbol`, default `file`) and `limit` (default 50, a count of cycles), and SHALL return each cycle as `{size, members}`, where `members` is a list of `{id, name, file}` with at most 500 entries and `size` is the full count of the cycle. A cycle whose `members` list is cut SHALL have `truncated` true. Both tools SHALL answer from the view with the working overlay, and SHALL carry a `view` block. Both SHALL obey the result limits. Both SHALL compute their answer from the primitive reads of `GraphRead`.

#### Scenario: Hubs in a folder
- **WHEN** a client calls `hubs` with `path` `src/store/` and `limit` 3
- **THEN** each returned node has a file under `src/store/`, and the result holds at most 3 nodes

#### Scenario: No cycle
- **WHEN** the import graph of the view has no cycle, and a client calls `cycles`
- **THEN** the result is an empty list

#### Scenario: Cycle from an uncommitted edit
- **WHEN** the committed `a.py` imports `b`, the committed `b.py` imports `c`, and the server applies a working delta in which `c.py` imports `a`
- **THEN** `cycles` returns one cycle with `a.py`, `b.py`, and `c.py`, and `view.working` is `applied`
