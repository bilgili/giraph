## ADDED Requirements

### Requirement: Path tool
The server SHALL list the tool `path` with the required arguments `from` and `to` (node ids) and the optional arguments `kinds`, `directed`, `include_unproven`, and `max_hops`. An absent `kinds` SHALL mean `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS`, and an empty `kinds` SHALL mean every kind. `directed` SHALL default to true. `max_hops` SHALL default to 6 and SHALL NOT exceed 8. An id that names no node of the view SHALL be a tool error.

The tool SHALL run a breadth-first search from `from` over node-targeted edges of `kinds`, forward only when `directed` is true and in both directions otherwise. With `include_unproven`, it SHALL also step over `USAGE` edges whose `to_name` matches a node by the name rule of `callers`. Among the shortest paths, the tool SHALL pick the path with the fewest unproven hops, and then, walking back from `to`, at each node the parent with the fewest unproven hops, then the lowest node id, so the same graph always gives the same path. The result SHALL hold `found`, `length`, `nodes` as a list of `{id, name, kind, file, line}` in path order, `hops` as a list of `{from, to, kind, strength}`, and `weakest`. A hop against the stored edge direction SHALL carry `reverse` true, and an unproven hop SHALL carry `to_name`. `strength` SHALL be `proven` for a `CALLS` or `READS` hop and `unproven` for a `USAGE` step, and a hop of another kind SHALL have no `strength`. `weakest` SHALL be `unproven` when one hop is unproven, `proven` when every hop is proven, and absent otherwise. The search SHALL admit at most 10,000 nodes and SHALL set `truncated` true when it reaches that limit or another read limit. With `truncated` true, a found path SHALL NOT be described as the shortest path. The result SHALL carry a `view` block.

#### Scenario: Call chain
- **WHEN** `main` calls `run`, and `run` calls `write_delta`, and a client calls `path` from `main` to `write_delta`
- **THEN** `found` is true, `length` is 2, and `weakest` is `proven`

#### Scenario: Equal paths
- **WHEN** `a` reaches `d` through `b` and through `c`, and the id of `b` is lower than the id of `c`
- **THEN** the path goes through `b`, on every call

#### Scenario: Proven path first
- **WHEN** `a` reaches `d` in two hops through `b` with a `USAGE` step, and in two hops through `c` with `CALLS` edges only, and the id of `b` is lower than the id of `c`, and a client calls `path` with `include_unproven` true
- **THEN** the path goes through `c`, and `weakest` is `proven`

#### Scenario: No path
- **WHEN** no chain of edges of `kinds` joins `from` and `to` within `max_hops`
- **THEN** `found` is false and `hops` is empty

#### Scenario: Unproven hop
- **WHEN** the only chain uses a `USAGE` edge, and a client calls `path` with `include_unproven` true
- **THEN** `found` is true and `weakest` is `unproven`

#### Scenario: Hop with no strength
- **WHEN** the file node `f` has an `IMPORTS` edge to the module node `m`, and a client calls `path` from `f` to `m`
- **THEN** the `IMPORTS` hop has no `strength`, and `weakest` is absent
