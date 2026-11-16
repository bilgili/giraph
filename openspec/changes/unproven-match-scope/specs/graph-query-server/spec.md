## MODIFIED Requirements

### Requirement: Query tools
The server SHALL provide these tools: `graph_status` (the view, counts, and engine fingerprints); `search_nodes` (match on `qn` or `name` by `substring`, `prefix`, or `exact`, with optional `kinds` and `file_prefix`); `get_node` (by `id`, or by `qn` with optional `file`, `kind`, and `line`, with edge counts per kind that the server computes without reading edge rows); `callers` (`CALLS` edges to a node, and with `include_unproven` the `USAGE` edges whose `to_name` equals the node name or ends with `.` and the node name, and whose source node has a file in the language family of the file of the node); `callees` (`CALLS` and `USAGE` edges from a node); `impact` (the nodes that reach a node through reverse edges of the given kinds, each with its smallest depth; with `include_unproven` also through `USAGE`, `INHERITS`, `IMPLEMENTS`, and `TYPE_REF` edges whose `to_name` matches the node name by the `callers` rule, for each of these kinds that the request names, for `USAGE` also when the request names `CALLS`, and for all four when `kinds` is empty; an absent `kinds` SHALL mean `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS`); and `file_graph` (the nodes of a file partition, their outgoing edges, the incoming edges from other partitions, and the deps of the file). `callers` and `impact` SHALL accept the optional argument `cross_language` (default `false`); when it is `true`, the language family part of the `callers` rule SHALL NOT apply. The server SHALL apply `limit` after the `callers` rule. `impact` SHALL apply the rule at each depth, with each node of that depth as the target, and SHALL set `truncated` true when it stops before it has read every matching edge. Each edge in a `full` result SHALL carry `strength` `proven` for `CALLS` and `unproven` for `USAGE`. Results SHALL be in a deterministic order that does not depend on the store backend. The server SHALL also provide `commit_changes` and `history`, which the requirements "Commit changes tool" and "History tool" describe. The server SHALL compute every other tool of this requirement from the primitive reads of `GraphRead`.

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
- **THEN** both results are byte-identical apart from `view.store` of `graph_status`

#### Scenario: Functions that take a type
- **WHEN** `open`, `run`, and the Field `Holder.repo` have `TYPE_REF` edges with `to_name` `GraphRepo`, and a client calls `impact` of the node `GraphRepo` with `kinds` `["TYPE_REF"]`, `include_unproven` true, and `depth` 1
- **THEN** the result holds `open`, `run`, and `Holder.repo` at depth 1
- **AND** the same call with `include_unproven` false holds no node
- **AND** a function with only a `USAGE` edge with `to_name` `GraphRepo` is not in the result

#### Scenario: Same method name in two languages
- **WHEN** `a.cpp` defines the method `bump` and `B.java` defines the method `bump`, a function of `c.cpp` calls `w.bump()`, and a method of `D.java` calls `w.bump()`
- **THEN** `callers` of the C++ node with `include_unproven` true holds the caller in `c.cpp` and not the caller in `D.java`
- **AND** the same call with `cross_language` true holds both callers

#### Scenario: Limit after the family rule
- **WHEN** 60 Java call sites and 5 C++ call sites call a name, and a client calls `callers` of the C++ node with `include_unproven` true and `limit` 50
- **THEN** the result holds the 5 C++ callers and `truncated` is false

#### Scenario: Implementors of another language
- **WHEN** a Go file defines the interface `Shape`, a TypeScript class has an `IMPLEMENTS` edge with `to_name` `Shape`, and a client calls `impact` of the Go node with `kinds` `["IMPLEMENTS"]` and `include_unproven` true
- **THEN** the result holds no node

## ADDED Requirements

### Requirement: Shared names in an unproven answer
With `include_unproven`, the result of `callers` and of `impact` SHALL carry `same_name` in each shape: the number of other nodes of the view with the name of the target node, a kind of the same class, and a file in the language family of the file of the target node. The kind classes SHALL be `Function` with `Method`, `Class`, and `Variable`. The server SHALL stop the count at 100. The result SHALL NOT carry the field when the number is 0, or when the target is a File, Folder, or Module node.

#### Scenario: Two functions of one name
- **WHEN** `backend_select.py` and `gfx/__init__.py` each define a function `select_backend`, and a client calls `callers` of one of them with `include_unproven` true
- **THEN** the result has `same_name` 1

#### Scenario: Unique name
- **WHEN** one node of the view has the name `plan_bringup`
- **THEN** the result of `callers` with `include_unproven` true has no field `same_name`

#### Scenario: Same name in another family
- **WHEN** `util.py` and `util.go` each define a function `helper`, and a client calls `callers` of the Python node with `include_unproven` true
- **THEN** the result has no field `same_name`
