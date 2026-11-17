## ADDED Requirements

### Requirement: Path tool
The server SHALL list the tool `path` with the required arguments `from` and `to` (node ids) and the optional arguments `kinds`, `directed`, `include_unproven`, and `max_hops`. An absent `kinds` SHALL mean `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS`. `directed` SHALL default to true. `max_hops` SHALL default to 6 and SHALL NOT exceed 8.

The tool SHALL run a breadth-first search from `from` over edges of `kinds`, forward only when `directed` is true and in both directions otherwise. It SHALL visit the neighbours of a node in node id order. With `include_unproven`, it SHALL also step over `USAGE` edges whose `to_name` matches a node by the name rule of `callers`. The result SHALL hold `found`, `length`, `hops` as a list of `{from, to, kind, strength}`, and `weakest`, which SHALL be `unproven` when one hop is unproven and `proven` otherwise. The search SHALL visit at most 10,000 nodes and SHALL set `truncated` true when it reaches that limit. The result SHALL carry a `view` block.

#### Scenario: Call chain
- **WHEN** `main` calls `run`, and `run` calls `write_delta`, and a client calls `path` from `main` to `write_delta`
- **THEN** `found` is true, `length` is 2, and `weakest` is `proven`

#### Scenario: Equal paths
- **WHEN** `a` reaches `d` through `b` and through `c`, and the id of `b` is lower than the id of `c`
- **THEN** the path goes through `b`, on every call

#### Scenario: No path
- **WHEN** no chain of edges of `kinds` joins `from` and `to` within `max_hops`
- **THEN** `found` is false and `hops` is empty

#### Scenario: Unproven hop
- **WHEN** the only chain uses a `USAGE` edge, and a client calls `path` with `include_unproven` true
- **THEN** `found` is true and `weakest` is `unproven`
