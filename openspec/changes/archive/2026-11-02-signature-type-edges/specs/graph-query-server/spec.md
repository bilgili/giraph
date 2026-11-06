## MODIFIED Requirements

### Requirement: Query tools
The server SHALL provide these tools: `graph_status` (the view, counts, and engine fingerprints); `search_nodes` (match on `qn` or `name` by `substring`, `prefix`, or `exact`, with optional `kinds` and `file_prefix`); `get_node` (by `id`, or by `qn` with optional `file` and `kind`, with edge counts per kind that the server computes without reading edge rows); `callers` (`CALLS` edges to a node, and with `include_unproven` the `USAGE` edges whose `to_name` equals the node name or ends with `.` and the node name); `callees` (`CALLS` and `USAGE` edges from a node); `impact` (the nodes that reach a node through reverse edges of the given kinds, each with its smallest depth; with `include_unproven` also through `USAGE`, `INHERITS`, `IMPLEMENTS`, and `TYPE_REF` edges whose `to_name` matches the node name by the `callers` rule, for each of these kinds that the request names, for `USAGE` also when the request names `CALLS`, and for all four when `kinds` is empty; an absent `kinds` SHALL mean `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS`); and `file_graph` (the nodes of a file partition, their outgoing edges, the incoming edges from other partitions, and the deps of the file). Each edge in a result SHALL carry `strength` `proven` for `CALLS` and `unproven` for `USAGE`. Results SHALL be in a deterministic order that does not depend on the store backend. The server SHALL compute every tool from the primitive reads of `GraphRead`.

#### Scenario: Proven and unproven callers
- **WHEN** `a.py` calls `b.f` through an import and `c.py` calls `f` with no import
- **THEN** `callers` of `b.f` returns the caller in `a.py` with `strength` `proven`
- **AND** with `include_unproven` true it also returns the caller in `c.py` with `strength` `unproven`

#### Scenario: Impact depth
- **WHEN** `x` calls `y` and `y` calls `z`, and a client calls `impact` of `z` with `depth` 2
- **THEN** the result holds `y` at depth 1 and `x` at depth 2

#### Scenario: Implementors by name
- **WHEN** `SqliteStore` has an IMPLEMENTS edge with `to_name` `IndexStore`, and a client calls `impact` of the node `IndexStore` with `kinds` `["IMPLEMENTS"]` and `include_unproven` true
- **THEN** the result holds `SqliteStore` at depth 1
- **AND** the same call with `include_unproven` false, or with `kinds` `["CALLS"]`, holds no node

#### Scenario: Same answer on each backend
- **WHEN** a client calls each tool with the same arguments against the `memory` and the `sqlite` backends at the same view
- **THEN** both results are byte-identical apart from `view.store`

#### Scenario: Functions that take a type
- **WHEN** `open`, `run`, and the Field `Holder.repo` have `TYPE_REF` edges with `to_name` `GraphRepo`, and a client calls `impact` of the node `GraphRepo` with `kinds` `["TYPE_REF"]`, `include_unproven` true, and `depth` 1
- **THEN** the result holds `open`, `run`, and `Holder.repo` at depth 1
- **AND** the same call with `include_unproven` false holds no node
- **AND** a function with only a `USAGE` edge with `to_name` `GraphRepo` is not in the result
