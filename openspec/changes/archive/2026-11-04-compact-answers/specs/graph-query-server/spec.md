## MODIFIED Requirements

### Requirement: View resolution
At the start of each tool call other than `commit_changes`, the server SHALL read the source `HEAD` `h`. When `refs/tags/src/<h>` exists and passes the tag acceptance rule of `graph-repo-sync`, the server SHALL answer from the fold of that tag with `exact` true. Otherwise it SHALL answer from the fold of the accepted tag of the nearest first-parent ancestor of `h` with `exact` false. When no such ancestor exists, the tool SHALL fail with a message that names `giraph init` and `giraph backfill`. The server SHALL NOT use the `HEAD` of the graph worktree to select the fold. The server SHALL answer only from a read transaction whose slot revision is the graph commit of the view. When the slot holds another revision, the server SHALL advance the slot once more and then SHALL fail the tool with `index busy; retry` if the revision still differs. The result of `graph_status` SHALL hold a `view` object with `source_head`, `graph_rev`, `graph_source`, `exact`, `working`, `engine_match`, `store`, and `slot`. The result of every other tool except `commit_changes` SHALL hold a `view` object with `source_head`, `exact`, `working`, and `engine_match`, and with `graph_source` when `exact` is false.

#### Scenario: Reset without a hook
- **WHEN** a user runs `git update-ref HEAD <sha>`, where `<sha>` has a tag, and calls `graph_status` before any giraph command runs
- **THEN** `view.graph_rev` is the tag target of `<sha>` and `view.exact` is true

#### Scenario: Untagged HEAD
- **WHEN** the source `HEAD` has no tag and its parent has a tag
- **THEN** each result has `view.exact` false, `view.source_head` equal to the source `HEAD`, and `view.graph_source` equal to the parent
- **AND** the result of `graph_status` has `view.graph_rev` equal to the tag target of the parent

#### Scenario: Compact view
- **WHEN** the source `HEAD` has a tag, and a client calls `search_nodes` and `graph_status`
- **THEN** the `view` of `search_nodes` has exactly the keys `source_head`, `exact`, `working`, and `engine_match`
- **AND** the `view` of `graph_status` has the eight keys

#### Scenario: Compact view on an alias tag
- **WHEN** the source `HEAD` is a commit that changes no graph content, so its tag names the graph commit of its parent, and a client calls `search_nodes`
- **THEN** the `view` has `exact` true and `source_head` equal to the source `HEAD`, and has no `graph_source`

#### Scenario: Slot moved by another request
- **WHEN** a request advances the slot to `G`, and another request moves the slot to another graph commit before the first request opens its read transaction
- **THEN** the first request does not answer from that other graph commit

#### Scenario: Same size, same inode
- **WHEN** the watcher replaces `WORKING.jsonl` with new bytes of the same size, on a reused inode, within one modification-time tick
- **THEN** the next tool call applies the new working delta

#### Scenario: No graph
- **WHEN** no commit on the first-parent chain of the source `HEAD` has a tag
- **THEN** each tool fails with a message that names `giraph init` and `giraph backfill`

### Requirement: Query tools
The server SHALL provide these tools: `graph_status` (the view, counts, and engine fingerprints); `search_nodes` (match on `qn` or `name` by `substring`, `prefix`, or `exact`, with optional `kinds` and `file_prefix`); `get_node` (by `id`, or by `qn` with optional `file` and `kind`, with edge counts per kind that the server computes without reading edge rows); `callers` (`CALLS` edges to a node, and with `include_unproven` the `USAGE` edges whose `to_name` equals the node name or ends with `.` and the node name); `callees` (`CALLS` and `USAGE` edges from a node); `impact` (the nodes that reach a node through reverse edges of the given kinds, each with its smallest depth; with `include_unproven` also through `USAGE`, `INHERITS`, `IMPLEMENTS`, and `TYPE_REF` edges whose `to_name` matches the node name by the `callers` rule, for each of these kinds that the request names, for `USAGE` also when the request names `CALLS`, and for all four when `kinds` is empty; an absent `kinds` SHALL mean `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS`); and `file_graph` (the nodes of a file partition, their outgoing edges, the incoming edges from other partitions, and the deps of the file). Each edge in a `full` result SHALL carry `strength` `proven` for `CALLS` and `unproven` for `USAGE`. Results SHALL be in a deterministic order that does not depend on the store backend. The server SHALL also provide `commit_changes`, which the requirement "Commit changes tool" describes. The server SHALL compute every other tool of this requirement from the primitive reads of `GraphRead`.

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


### Requirement: File graph arguments
`file_graph` SHALL accept an optional `edge_kinds` list. The server SHALL filter `out_edges` and `in_edges` to those kinds before the 500-item limit of each list. An absent or empty list SHALL mean every kind. `edge_kinds` SHALL NOT change `deps`.

`file_graph` SHALL accept an optional `shape`: `full` (the default), `names`, or `edges`. In the `names` shape each node SHALL carry only `id`, `kind`, `name`, `qn`, and `span`. In the `names` shape `out_edges` and `in_edges` SHALL each be an object with `count` and `truncated` and no `items`. `count` SHALL be the number of edges that the `full` shape lists before the 1 MiB cap, at most 500. `truncated` SHALL be true when the 500-item limit cut the list. In the `names` shape `deps` SHALL be as in the `full` shape. In the `edges` shape `nodes` SHALL be an object with `count` and `truncated` and no `items`, and `out_edges`, `in_edges`, and `deps` SHALL be as in the `full` shape before the 1 MiB cap.

A `shape` other than `full`, `names`, or `edges` SHALL be a tool error. A call with only `path` SHALL return the same result as a call with `shape` `full` and `edge_kinds` `[]`.

#### Scenario: File graph names shape
- **WHEN** `a.py` defines `f` and `C.m`, `C.m` calls `f`, and a client calls `file_graph` with `path` `a.py` and `shape` `names`
- **THEN** each node in `nodes.items` has exactly the keys `id`, `kind`, `name`, `qn`, and `span`
- **AND** `out_edges` and `in_edges` are objects with exactly the keys `count` and `truncated`
- **AND** `out_edges.count` equals the length of `out_edges.items` of the `full` shape, and `deps` holds the same items as the `full` shape

#### Scenario: File graph edges shape
- **WHEN** `a.py` imports `g` from `b.py` and imports the module `os`, and a client calls `file_graph` with `path` `a.py`, `shape` `edges`, and `edge_kinds` `["IMPORTS"]`
- **THEN** `nodes` is an object with exactly the keys `count` and `truncated`, and `count` equals the length of `nodes.items` of the `full` shape
- **AND** `out_edges`, `in_edges`, and `deps` equal those of the same call with `shape` `full`
- **AND** `deps` names `b.py`

#### Scenario: File graph edge kinds
- **WHEN** the nodes of `a.py` have outgoing `CALLS` and `USAGE` edges, and a client calls `file_graph` with `path` `a.py` and `edge_kinds` `["CALLS"]`
- **THEN** every edge in `out_edges.items` and `in_edges.items` has `kind` `CALLS`
- **AND** the same call without `edge_kinds` holds the `USAGE` edges too

#### Scenario: Filter before the limit
- **WHEN** the nodes of a file have 501 outgoing `CALLS` edges and one outgoing `USAGE` edge, and a client calls `file_graph` with `edge_kinds` `["USAGE"]`
- **THEN** `out_edges` holds that one `USAGE` edge and `truncated` is false
- **AND** the same call without `edge_kinds` holds 500 `CALLS` edges and `truncated` is true

#### Scenario: File graph default unchanged
- **WHEN** a client calls `file_graph` with only `path`, and again with `shape` `full` and `edge_kinds` `[]`
- **THEN** both results are equal
- **AND** each node carries `id`, `kind`, `label`, `file`, `qn`, `sig`, `name`, `span`, and `exported`

#### Scenario: Bad arguments
- **WHEN** a client calls `file_graph` with `shape` `other`, or with `shape` `3`, or with `edge_kinds` `["NOPE"]`
- **THEN** each call is a tool error

## ADDED Requirements

### Requirement: Lookup and hit shapes
`search_nodes`, `callers`, and `callees` SHALL each accept an optional `shape`: `full` (the default) or `names`. In the `names` shape of `search_nodes` each node SHALL carry only `id`, `kind`, `name`, `qn`, `file`, and `span`. In the `names` shape of `callers` and `callees` each hit SHALL carry `kind`, the kind of its edge. When the hit has a node, the hit SHALL carry `id`, `name`, and `file` of that node. When the hit has no node, a `callers` hit SHALL carry `from` (the id of the caller), and a `callees` hit SHALL carry `to` (the id of the target) when the edge targets a node. When the edge targets a name, the hit SHALL carry `to_name`. A hit SHALL carry no other key. The items of a `names` shape SHALL be the items of the `full` shape of the same call, in the same order. A `shape` other than `full` or `names` SHALL be a tool error. A call without `shape` SHALL return the same result as a call with `shape` `full`.

#### Scenario: Search names shape
- **WHEN** a client calls `search_nodes` with `query` `f` and `shape` `names`
- **THEN** each item has exactly the keys `id`, `kind`, `name`, `qn`, `file`, and `span`
- **AND** the ids are the ids of the `full` shape, in the same order

#### Scenario: Callers names shape
- **WHEN** `C.m` calls `f`, and a client calls `callers` of `f` with `include_unproven` true and `shape` `names`
- **THEN** each `CALLS` item has exactly the keys `kind`, `id`, `name`, and `file`, and each `USAGE` item has these keys and `to_name`
- **AND** one item has `name` `m`

#### Scenario: Callee by name
- **WHEN** a callee of a node is a `USAGE` edge with a name target and no node, and a client calls `callees` of that node with `shape` `names`
- **THEN** the item of that edge has exactly the keys `kind` and `to_name`

#### Scenario: Hit shapes default unchanged
- **WHEN** a client calls `search_nodes`, `callers`, or `callees` without `shape`, and again with `shape` `full`
- **THEN** both results are equal

#### Scenario: Bad hit shape
- **WHEN** a client calls `search_nodes`, `callers`, or `callees` with `shape` `other`, or with `shape` `3`
- **THEN** each call is a tool error
