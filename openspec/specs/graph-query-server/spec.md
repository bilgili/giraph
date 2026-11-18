# graph-query-server Specification

## Purpose
TBD - created by archiving change add-mcp-query-server. Update Purpose after archive.
## Requirements
### Requirement: MCP server command
The command `giraph mcp [--store <url>] [--workspace <file>]` SHALL run a Model Context Protocol (MCP) server for the source worktree of its working directory. With `--workspace <file>`, it SHALL serve the repositories of that workspace by the requirement "Workspace file" of `multi-repo-graph`, and SHALL apply `--store`, `--vectors`, and `--model` to each repository. `--workspace` with `--project` SHALL be a usage error with exit status 2. With `--workspace`, the resource `giraph://status` SHALL give the result of `graph_status` with `repo: "*"`. It SHALL use JSON-RPC 2.0. Without `--http`, it SHALL use standard input and output with one message per line. It SHALL write only protocol messages to standard output and SHALL write logs to standard error. It SHALL answer `initialize`, `ping`, `tools/list`, `tools/call`, `resources/list`, and `resources/read`, and SHALL accept the notification `notifications/initialized`. It SHALL answer any other request with the JSON-RPC error `-32601` and SHALL ignore any other notification. It SHALL support at least the protocol versions `2025-06-18` and `2025-03-26`. It SHALL answer `initialize` with the version of the client when it supports that version, else with the newest version that its MCP library supports. On standard input and output, it SHALL read standard input through its own line framer before the MCP library sees a line. It SHALL answer `ping` and `tools/list` while a tool call runs. On standard input and output, it SHALL drop a running tool call when it receives `notifications/cancelled` for it, and SHALL send no response for that call. Over HTTP, it SHALL drop a running tool call when the client closes the request. It SHALL end a tool call that runs longer than the deadline, 60 seconds by default and set by `GIRAPH_MCP_DEADLINE_SECS`, with a tool error `timed out`. It SHALL exit with status 0 when standard input closes.

#### Scenario: Handshake and tool list
- **WHEN** a client sends `initialize` with protocol version `2025-06-18` and then `tools/list`
- **THEN** the server answers with version `2025-06-18`, the `tools` capability, and the `resources` capability
- **AND** the tool list names `graph_status`, `search_nodes`, `get_node`, `callers`, `callees`, `impact`, and `file_graph`

#### Scenario: Workspace start
- **WHEN** the server starts with `--workspace` and a file that lists `app` and `core`, and a client sends `tools/list`
- **THEN** standard error has the line `giraph mcp: serving workspace <file>: app, core` with the default repository
- **AND** each tool schema has the argument `repo` with the names `app` and `core`

#### Scenario: Workspace with projects
- **WHEN** the server starts with `--workspace` and `--project`
- **THEN** it exits with status 2

#### Scenario: Malformed line
- **WHEN** a client sends a line that is not valid JSON
- **THEN** the server answers with the JSON-RPC error `-32700` and answers the next valid request

#### Scenario: Ping during a long call
- **WHEN** a tool call folds a long chain and the client sends `ping`
- **THEN** the server answers the `ping` before the tool call ends

#### Scenario: Cancelled call
- **WHEN** the client cancels a tool call while the server advances the slot
- **THEN** the server sends no response for that call and the slot keeps its old revision

#### Scenario: Standard input closes
- **WHEN** the client closes standard input
- **THEN** the server exits with status 0

### Requirement: Read-only access to the graph repository
The server SHALL NOT take the graph lock. It SHALL NOT create, move, or delete a ref, an object, a note, the graph `HEAD`, a graph worktree, or `WORKING.jsonl`. It SHALL NOT run the hook policy of `sync`. It SHALL write only to its index store and, for the tool `record_finding` on standard input and output or in `giraph q`, to the file `findings.jsonl` of the state directory of its source worktree.

#### Scenario: Hook during a long fold
- **WHEN** the server folds a long chain and a user runs `git commit` at the same time
- **THEN** the `post-commit` hook gets the graph lock without a wait for the server

#### Scenario: Slot moved by another request
- **WHEN** a request advances the slot to `G`, and another request moves the slot to another graph commit before the first request opens its read transaction
- **THEN** the first request does not answer from that other graph commit

#### Scenario: Same size, same inode
- **WHEN** the watcher replaces `WORKING.jsonl` with new bytes of the same size, on a reused inode, within one modification-time tick
- **THEN** the next tool call applies the new working delta

#### Scenario: No graph writes
- **WHEN** a client calls every tool once
- **THEN** the refs, the objects, the notes, and the graph worktree files of the graph repository are unchanged

### Requirement: View resolution
At the start of each tool call other than `commit_changes` and `history`, the server SHALL read the source `HEAD` `h`. When `refs/tags/src/<h>` exists and passes the tag acceptance rule of `graph-repo-sync`, the server SHALL answer from the fold of that tag with `exact` true. Otherwise it SHALL answer from the fold of the accepted tag of the nearest first-parent ancestor of `h` with `exact` false. When no such ancestor exists, the tool SHALL fail with a message that names `giraph init` and `giraph backfill`. The server SHALL NOT use the `HEAD` of the graph worktree to select the fold. The server SHALL answer only from a read transaction whose slot revision is the graph commit of the view. When the slot holds another revision, the server SHALL advance the slot once more and then SHALL fail the tool with `index busy; retry` if the revision still differs. The result of `graph_status` SHALL hold a `view` object with `source_head`, `graph_rev`, `graph_source`, `exact`, `working`, `engine_match`, `store`, and `slot`. The result of every other tool except `commit_changes` and `history` SHALL hold a `view` object with `source_head`, `exact`, `working`, and `engine_match`, and with `graph_source` when `exact` is false. With a workspace, the server SHALL apply this rule to each repository that a call reads, against the source `HEAD` of that repository, and `view` SHALL be a map from repository name to the `view` object of that repository, with the keys of this requirement, for each repository that answered.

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

#### Scenario: View map
- **WHEN** the server runs with a workspace of `app` and `core`, and a client calls `graph_status` with `repo: "*"`
- **THEN** `view.app` and `view.core` each have the eight keys of `graph_status`

#### Scenario: Slot moved by another request
- **WHEN** a request advances the slot to `G`, and another request moves the slot to another graph commit before the first request opens its read transaction
- **THEN** the first request does not answer from that other graph commit

#### Scenario: Same size, same inode
- **WHEN** the watcher replaces `WORKING.jsonl` with new bytes of the same size, on a reused inode, within one modification-time tick
- **THEN** the next tool call applies the new working delta

#### Scenario: No graph
- **WHEN** no commit on the first-parent chain of the source `HEAD` has a tag
- **THEN** each tool fails with a message that names `giraph init` and `giraph backfill`

### Requirement: Working overlay
The server SHALL apply `deltas/WORKING.jsonl` of the graph worktree of its source worktree on top of the fold only when all of these hold: `view.exact` is true; the file header has kind `working`, `base_source_sha` equal to `h`, and `parent_graph_rev` equal to the graph commit of the view; a connection to the stop channel of the watcher succeeds and its peer runs as the same user; and the records pass the shared delta validator against the fold. On Unix, the server SHALL make the connection to `watch.sock` relative to a descriptor of the state directory and not through the absolute socket path. On Windows, the server SHALL open the named pipe of the stop channel, and SHALL treat a busy pipe that gets no free instance within 100 milliseconds as no watcher. Otherwise it SHALL answer from the fold alone. A tool that answers from the committed graph only SHALL NOT read the file, and SHALL set `view.working` to `ignored`. Otherwise `view.working` SHALL be `applied`, `absent`, `no_watcher`, `probe_error`, `stale_base`, or `invalid`. The server SHALL read the file on each call of another tool and SHALL decode it again only when the blake3 hash of its bytes changes. The server SHALL NOT use the device, inode, size, or modification time of the file as a cache key. The server SHALL NOT write the working delta to its index store.

#### Scenario: Live edit
- **WHEN** the watcher runs and a user adds a function `g` to a tracked Python file and saves it
- **THEN** after `WORKING.jsonl` holds the change, `search_nodes` with query `g` returns the node and `view.working` is `applied`

#### Scenario: Killed watcher
- **WHEN** the watcher was killed with `SIGKILL` (or `TerminateProcess` on Windows) after it wrote `WORKING.jsonl`
- **THEN** results do not contain the working changes and `view.working` is `no_watcher`

#### Scenario: Base of another commit
- **WHEN** `WORKING.jsonl` names a `base_source_sha` other than the source `HEAD`
- **THEN** results do not contain the working changes and `view.working` is `stale_base`

#### Scenario: Long state directory path
- **WHEN** the absolute path of `watch.sock` is longer than 104 bytes and a live watcher runs
- **THEN** the server applies the working delta

#### Scenario: Probe does not block a watcher start
- **WHEN** the server checks the watcher many times while a user runs `giraph watch -d`
- **THEN** `giraph watch -d` starts the watcher

#### Scenario: Committed-only tool
- **WHEN** the watcher applies a working delta that adds a call, and a client calls `communities`
- **THEN** the result does not contain the working change and `view.working` is `ignored`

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

### Requirement: Result limits
`limit` SHALL default to 50 and SHALL NOT exceed 500. `depth` SHALL default to 3 and SHALL NOT exceed 8. `impact` SHALL visit at most 1,000 nodes, and with a workspace at most 1,000 nodes in each repository of the walk. A result that a limit cuts SHALL have `truncated` true. A serialized result SHALL NOT exceed 1 MiB; the server SHALL cut it at the last whole item and set `truncated` true. With a workspace, a result with `repos` SHALL NOT exceed 1 MiB in total; the server SHALL cut each part at its last whole item to an equal share of 1 MiB less the bytes of the view map and the wrapper, and SHALL set `truncated` true in each cut part. A request line over 1 MiB SHALL get a JSON-RPC error. A tool error SHALL be a result with `isError` true, not a JSON-RPC error.

#### Scenario: Large result
- **WHEN** a client calls `search_nodes` with `limit` 10 and 40 nodes match
- **THEN** the result holds 10 nodes and `truncated` is true

#### Scenario: Large fan-out
- **WHEN** a client calls `search_nodes` with `repo: "*"` and shape `brief`, and the parts hold more than 1 MiB in total
- **THEN** the serialized result is at most 1 MiB, and each cut part has `truncated` true

#### Scenario: Unknown node
- **WHEN** a client calls `callers` with an id that no node of the view has
- **THEN** the result has `isError` true and names the id

### Requirement: Semantic search tool
`giraph mcp` SHALL accept `--vectors <url>` and `--model <name>`. When the binary has the cargo feature `embed` and a vector URL resolves from `--vectors <url>`, `GIRAPH_VECTOR_URL`, or `giraph.vectorUrl`, the server SHALL list the tool `semantic_search` with the arguments `text` and `k`. The tool SHALL embed `text` with the configured model and SHALL call `query::semantic_search` on the read transaction of the view, with the working overlay when the view applies it. The result SHALL carry the `view` block, the nodes with their distance, `exhausted`, `coverage`, and `unembedded_working_nodes` when `working` is `applied`. When no vector URL resolves, the server SHALL NOT list the tool. When the vector store cannot open or fails, the tool SHALL return a tool error and the other tools SHALL keep working.

#### Scenario: Tool listed with a vector store
- **WHEN** `giraph.vectorUrl` is `sqlite:` and a client sends `tools/list`
- **THEN** the tool list names `semantic_search` beside the seven structure tools

#### Scenario: Tool absent without a vector store
- **WHEN** no vector URL resolves and a client sends `tools/list`
- **THEN** the tool list does not name `semantic_search`

#### Scenario: Working nodes without vectors
- **WHEN** the watcher reports a working delta that adds two functions and a client calls `semantic_search`
- **THEN** the result has `working` `applied` and `unembedded_working_nodes` 2

#### Scenario: Vector store down
- **WHEN** the Postgres vector store is unreachable and a client calls `semantic_search` and then `callers`
- **THEN** `semantic_search` returns a tool error and `callers` returns its result

### Requirement: File graph arguments
`file_graph` SHALL accept an optional `edge_kinds` list. The server SHALL filter `out_edges` and `in_edges` to those kinds before the 500-item limit of each list. An absent or empty list SHALL mean every kind. `edge_kinds` SHALL NOT change `deps`.

`file_graph` SHALL accept an optional `shape`: `full` (the default), `names`, `edges`, or `outline`. In the `names` shape each node SHALL carry only `id`, `kind`, `name`, `qn`, and `span`. In the `names` shape `out_edges` and `in_edges` SHALL each be an object with `count` and `truncated` and no `items`. `count` SHALL be the number of edges that the `full` shape lists before the 1 MiB cap, at most 500. `truncated` SHALL be true when the 500-item limit cut the list. In the `names`, `edges`, and `outline` shapes `deps` SHALL be an object with exactly the key `count`, the number of dependency rows of the partition. In the `edges` shape `nodes` SHALL be an object with `count` and `truncated` and no `items`. In the `edges` shape `out_edges` and `in_edges` SHALL hold the items of the `full` shape before the 1 MiB cap, in the same order; an item of `out_edges` whose target is a node SHALL also carry `to_file`, the file of that node, and an item of `in_edges` SHALL also carry `from_file`, the file of its source node.

In the `outline` shape `nodes` SHALL be an object with exactly the keys `outline` and `truncated`. `truncated` SHALL be true when the 500-item limit cut the node list. `outline` SHALL map the kind of each listed node to an object. The `File` node, the `Folder` node, and the file module of the partition SHALL NOT be listed; any other `Module` node, such as a namespace, SHALL be listed under `Module`. The object of a kind SHALL map the name inside the file of each node, by the `qn` rule of `commit_changes`, to the first line of its span. When two or more listed nodes have the same kind and the same name inside the file, the value SHALL be the list of their first lines in ascending order, and a list SHALL have two or more entries. The server SHALL find the file module before the 500-item limit. In the `outline` shape `out_edges` and `in_edges` SHALL be as in the `names` shape.

A `shape` other than `full`, `names`, `edges`, or `outline` SHALL be a tool error. A call with only `path` SHALL return the same result as a call with `shape` `full` and `edge_kinds` `[]`.

#### Scenario: File graph names shape
- **WHEN** `a.py` defines `f` and `C.m`, `C.m` calls `f`, and a client calls `file_graph` with `path` `a.py` and `shape` `names`
- **THEN** each node in `nodes.items` has exactly the keys `id`, `kind`, `name`, `qn`, and `span`
- **AND** `out_edges` and `in_edges` are objects with exactly the keys `count` and `truncated`
- **AND** `out_edges.count` equals the length of `out_edges.items` of the `full` shape, and `deps.count` equals the length of `deps.items` of the `full` shape

#### Scenario: File graph edges shape
- **WHEN** `a.py` imports `g` from `b.py` and imports the module `os`, and a client calls `file_graph` with `path` `a.py`, `shape` `edges`, and `edge_kinds` `["IMPORTS"]`
- **THEN** `nodes` is an object with exactly the keys `count` and `truncated`, and `count` equals the length of `nodes.items` of the `full` shape
- **AND** `out_edges` holds the edges of the same call with `shape` `full`, in the same order
- **AND** the edge to the module of `b.py` has `to_file` `b.py`, and the edge to `os` has `to_name` `os` and no `to_file`
- **AND** `deps` is an object with exactly the key `count`

#### Scenario: File graph outline shape
- **WHEN** `a.py` defines the function `f` at line 1 and the class `C` at line 3 with the method `m` at line 4, and a client calls `file_graph` with `path` `a.py` and `shape` `outline`
- **THEN** `nodes` is an object with exactly the keys `outline` and `truncated`
- **AND** `nodes.outline` equals `{"Class": {"C": 3}, "Function": {"f": 1}, "Method": {"C.m": 4}}`
- **AND** `out_edges` and `in_edges` are objects with exactly the keys `count` and `truncated`, and `deps` is an object with exactly the key `count`

#### Scenario: File graph outline with a repeated name
- **WHEN** a file defines two nodes of one kind with the same name inside the file and different signatures, at lines 3 and 9, and a client calls `file_graph` with `shape` `outline`
- **THEN** the value of that name under that kind is `[3, 9]`

#### Scenario: File graph outline of a folder
- **WHEN** a client calls `file_graph` with `path` `src/` and `shape` `outline`
- **THEN** `nodes.outline` is `{}`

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

### Requirement: Impact shape
`impact` SHALL accept an optional `shape`: `full` (the default), `names`, `files`, or `brief`. In the `full` shape each item SHALL be `depth` and the full `node`. In the `names` shape each item SHALL carry only `id`, `name`, `kind`, `file`, and `depth`, in the order of the `full` shape. In the `files` shape the server SHALL group the reached nodes by their partition: the `file` of the node, and `<dir>/` for a Folder node. Each item SHALL carry only `file`, `depth`, and `count`. `depth` SHALL be the smallest depth of a reached node in that partition. `count` SHALL be the number of reached nodes in that partition. The items SHALL be in order of `depth`, then the byte order of `file`. The requirement "Brief shape" describes the `brief` shape.

The limit of 1,000 nodes SHALL apply to the walk, before the grouping. Before the 1 MiB cap, `truncated` SHALL be the same in every shape of one call; the 1 MiB cap MAY also set it. A `shape` other than `full`, `names`, `files`, or `brief` SHALL be a tool error. A call without `shape` SHALL return the same result as a call with `shape` `full`.

#### Scenario: Impact names shape
- **WHEN** `x` calls `y` and `y` calls `z`, and a client calls `impact` of `z` with `shape` `names`
- **THEN** each item has exactly the keys `id`, `name`, `kind`, `file`, and `depth`
- **AND** the ids are the ids of the `full` shape, in the same order

#### Scenario: Impact files shape
- **WHEN** the reached nodes of an `impact` call lie in `a.py` at depth 1 and 2 and in `b.py` at depth 2, and a client calls `impact` with `shape` `files`
- **THEN** the items are `{file: a.py, depth: 1, count: 2}` and `{file: b.py, depth: 2, count: 1}`, in that order
- **AND** the sum of `count` equals the number of items of the `names` shape

#### Scenario: Files at one depth
- **WHEN** the reached nodes at depth 1 lie in `b.py` and `a.py`, and a client calls `impact` with `shape` `files`
- **THEN** the item of `a.py` comes before the item of `b.py`, whatever the order of the node ids

#### Scenario: Truncated in every shape
- **WHEN** 1,100 functions in `c.py` call one function, and a client calls `impact` of that function in each shape
- **THEN** `truncated` is true in the `full`, `names`, `files`, and `brief` shapes
- **AND** the `files` shape has the one item `{file: c.py, depth: 1, count: 1000}`

#### Scenario: Impact brief shape
- **WHEN** `y` at line 4 of `a.py` calls `z`, `x` at line 9 of `a.py` calls `y`, and a client calls `impact` of `z` with `shape` `brief`
- **THEN** the result has the one group `{"file":"a.py","hits":[["y",4,1],["x",9,2]]}`

#### Scenario: Impact default unchanged
- **WHEN** a client calls `impact` without `shape`, and again with `shape` `full`
- **THEN** both results are equal

#### Scenario: Bad impact shape
- **WHEN** a client calls `impact` with `shape` `other`, or with `shape` `3`
- **THEN** each call is a tool error

### Requirement: Commit changes tool
The server SHALL list the tool `commit_changes` with the required argument `rev` and the optional arguments `path` and `limit`. The source repository SHALL resolve `rev` to a commit `sha`. The base `b` SHALL be the nearest first-parent ancestor of `sha` whose tag passes the tag acceptance rule now, the base rule of the hook. The tool SHALL compare the fold of the accepted tag of `b` with the fold of the accepted tag of `sha`, through the fold cache of the server. When `sha` has no git parent, the first fold SHALL be the empty graph. The tool SHALL NOT read the index store or the working delta, and its result SHALL NOT carry a `view` block.

The result SHALL carry `commit` (the full sha), `parents` (the git parents of `sha`), `base` (`b`, or null when `sha` has no git parent), and `files`. `files` SHALL be a page of file entries, sorted by file path, with at most `limit` entries. When `path` is present, only files whose path starts with `path` SHALL count. Each entry SHALL carry `file` and, when not empty, `added`, `changed`, and `removed` lists of `{name, kind, qn?, sig?}`, a `moved` count, and `status` (`added` or `removed`, when the commit added or removed the file).

Nodes of kind `File`, `Module`, and `Folder` SHALL NOT appear in a list. A node with the same id in both folds SHALL count in `moved` when only its span differs, and SHALL be `changed` when any other field differs. A removed node and an added node with the same kind, file, and qualified name SHALL count as one `changed` node when each is the only node with that key in its graph. A file entry SHALL exist only when the `File` node of the file or a node of a list kind differs between the two folds. `qn` SHALL be the name inside the file: the qualified name without the definition scope of the file and its `.`. The file module SHALL be the `Module` node whose `name` is the path of the file. The definition scope SHALL be as in `code-graph-engine`, "Definition scope", for the path of the file and the qualified name of its file module. A qualified name that does not start with the definition scope and its `.` SHALL stay whole. `qn` SHALL be present only when it differs from `name`. `sig` SHALL be present only when two entries of one list have the same `name` and `qn`.

When the two tags point to the same graph commit, `files` SHALL be empty. When the two folds have different engine fingerprints, the result SHALL carry `engine_changed` true. For a merge commit, the result SHALL be the change against the first parent. An unknown `rev`, a `sha` with no accepted tag, and a `sha` with a git parent but no accepted tag on its first-parent chain SHALL be tool errors that name `giraph backfill` where a tag is missing.

#### Scenario: Body change and span move
- **WHEN** a commit changes the body of `f` in `a.py` and adds two lines above `g`, whose body stays the same, and a client calls `commit_changes` with that commit
- **THEN** the entry of `a.py` lists `f` in `changed`
- **AND** `g` is in no list, and `moved` of the entry is at least 1

#### Scenario: Removal names the node
- **WHEN** a commit deletes the function `h` from `a.py`
- **THEN** the entry of `a.py` lists `{name: "h", kind: "Function"}` in `removed`

#### Scenario: Merge commit
- **WHEN** a branch adds the function `k` in `b.py`, and `main` merges the branch with a merge commit
- **THEN** `commit_changes` of the merge commit lists `k` in `added` of `b.py`
- **AND** `parents` holds two shas, and `base` is the first of them

#### Scenario: Commit with no graph change
- **WHEN** a commit changes only a file that the engine does not index, and a client calls `commit_changes` with that commit
- **THEN** `files.items` is empty and `base` is the parent commit

#### Scenario: Snapshot root after a backfill
- **WHEN** `giraph init` wrote a root delta at commit `c`, and a later backfill tagged the parent of `c`
- **THEN** `commit_changes` of `c` compares against the fold of the parent, not against the empty graph

#### Scenario: No graph commit
- **WHEN** a client calls `commit_changes` with a commit that has no tag, or with a `rev` that the source repository does not know
- **THEN** the result has `isError` true

#### Scenario: Name inside a package module
- **WHEN** a commit adds the function `f` to `pkg/__init__.py`, whose file module qn is `pkg.__init__` and whose `f` has the qn `pkg.f`, and a client calls `commit_changes` for that commit
- **THEN** the added entry of `f` has `name` `f` and no `qn`

#### Scenario: Member of a type named index
- **WHEN** a commit adds the class `index` with the method `m` to `src/index.ts`, whose file module qn is `src.index`, and a client calls `commit_changes` for that commit
- **THEN** the added entry of `m` has `name` `m` and `qn` `index.m`
- **AND** the added entry of the class has `name` `index` and no `qn`

#### Scenario: Go folder named index
- **WHEN** a commit adds the function `F` to `pkg/index/index.go`, whose file module qn is `pkg.index` and whose `F` has the qn `pkg.index.F`, and a client calls `commit_changes` for that commit
- **THEN** the added entry of `F` has `name` `F` and no `qn`

### Requirement: Lookup and hit shapes
`search_nodes`, `callers`, and `callees` SHALL each accept an optional `shape`: `full` (the default), `names`, or `brief`. In the `names` shape of `search_nodes` each node SHALL carry only `id`, `kind`, `name`, `qn`, `file`, and `span`. In the `names` shape of `callers` and `callees` each hit SHALL carry `kind`, the kind of its edge. When the hit has a node, the hit SHALL carry `id`, `name`, and `file` of that node. When the hit has no node, a `callers` hit SHALL carry `from` (the id of the caller), and a `callees` hit SHALL carry `to` (the id of the target) when the edge targets a node. When the edge targets a name, the hit SHALL carry `to_name`. A hit SHALL carry no other key. The items of a `names` shape SHALL be the items of the `full` shape of the same call, in the same order. The requirement "Brief shape" describes the `brief` shape. A `shape` other than `full`, `names`, or `brief` SHALL be a tool error. A call without `shape` SHALL return the same result as a call with `shape` `full`.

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

### Requirement: History tool
The server SHALL list the tool `history` with the optional arguments `name`, `path`, `change`, `order`, `rev`, and `limit`. A call without `name` and without `path` SHALL be a tool error. The source repository SHALL resolve `rev`, default `HEAD`, to a commit. The tool SHALL read the tags once and SHALL walk every commit that this commit reaches, parents before children. For each walked commit `s` that has an accepted tag, is not a merge commit, and has a base whose tag names another graph commit, the tool SHALL compare the fold of the base of `s` by the base rule of `commit_changes` with the fold of `s`, by the comparison rule of `commit_changes`, with `path` as its path prefix. A root commit SHALL compare against the empty graph. A non-merge commit with no accepted tag, or with a git parent and no tagged first-parent ancestor, SHALL count in `untagged` and give no items. When the base of `s` is not its first parent, each item of `s` SHALL carry `base`. The tool SHALL use a fold cache of its own for the walk, and SHALL stop the walk when its call ends by deadline or cancel. The tool SHALL NOT read the index store or the working delta, and its result SHALL NOT carry a `view` block.

With `name`, each node with that `name` in the `added`, `changed`, or `removed` list of a file entry SHALL give one item with `commit`, `change`, `file`, `kind`, and `qn` by the `qn` rule of `commit_changes`. A node that only moved its span SHALL NOT give an item. Inside one commit, a `removed` item and an `added` item with the same `kind` and `qn` in two files, each the only one with that key among the removed and the added items of that commit, SHALL be one item with `change` `moved`, `file` (the new file), and `from` (the old file). Without `name`, each file entry SHALL give one item with `commit`, `change`, and `file`, where `change` is `added` or `removed` from the file status, else `changed`. An added file whose `File` node is the source of a `RENAMED_FROM` edge of this commit to a `File` node of the base fold that is not in the fold of the commit SHALL be one item with `change` `renamed`, `file` (the new path), and `from` (the old path), when the new or the old path starts with `path`. The old file SHALL then give no `removed` item. `sig` SHALL be present when two items of one commit have the same `file`, `name`, and `qn`. Each item of a commit whose two folds have different engine fingerprints SHALL carry `engine_changed` true. `commit` SHALL be the full sha.

`change`, a list of `added`, `changed`, `removed`, `moved`, and `renamed`, SHALL keep only the items with one of those values; absent or empty SHALL keep all. `order` SHALL be `newest` (the default) or `oldest`. The result SHALL carry `changes`, a page of at most `limit` items (default 50, at most 500) in that order, and `untagged`. `truncated` SHALL be true when the walk found more items.

#### Scenario: Symbol history
- **WHEN** commit 1 adds `f` and `g` in `a.py`, commit 2 changes the body of `f` and adds two lines above `g`, commit 3 runs `git mv a.py b.py`, commit 4 removes `f`, and a client calls `history` with `name` `f` and `order` `oldest`
- **THEN** the items are exactly `added` in commit 1 in `a.py`, `changed` in commit 2 in `a.py`, `moved` in commit 3 to `b.py` from `a.py`, and `removed` in commit 4 in `b.py`, in that order
- **AND** the same call without `order` gives the same items, newest first
- **AND** a call with `name` `g` holds no item of commit 2

#### Scenario: Removed only
- **WHEN** a client calls `history` with `name` `f` and `change` `["removed"]`
- **THEN** the result holds exactly one item, the removal in commit 4

#### Scenario: Renamed file
- **WHEN** a client calls `history` with `path` `b.py` and `change` `["renamed"]`
- **THEN** the result holds exactly one item, of commit 3, with `file` `b.py` and `from` `a.py`
- **AND** the same call with `path` `a.py` holds the same item

#### Scenario: Side branch and merge
- **WHEN** a side branch adds `h` in `c.py` and a merge commit merges it, and a client calls `history` with `name` `h`
- **THEN** the result holds one `added` item, of the side-branch commit, and no item of the merge commit

#### Scenario: Untagged commit
- **WHEN** a commit with no tag changes the body of `g`, the next commit has a tag and changes `g` again, and a client calls `history` with `name` `g`
- **THEN** `untagged` is 1, and the item of the next commit carries `base`, the commit before the untagged one

#### Scenario: Same answer as commit_changes
- **WHEN** a client calls `history` with `path` `""`, after `giraph init` on a commit that is not the root and after `giraph backfill --all` made a tag below an alias tag
- **THEN** for each commit that `commit_changes` answers, the files and their status equal those of `commit_changes`, with a `renamed` item as the addition of `file` and the removal of `from`

#### Scenario: History limit
- **WHEN** a client calls `history` with `name` `f` and `limit` 1
- **THEN** the result holds one item and `changes.truncated` is true

#### Scenario: Bad history arguments
- **WHEN** a client calls `history` without `name` and `path`, or with `change` `["nope"]`
- **THEN** each call is a tool error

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

### Requirement: Schema and package kinds in queries
`search_nodes` and `get_node` SHALL accept `Table`, `View`, and `Package` in `kinds` and `kind`. `impact` SHALL accept `REFERENCES` and `DEPENDS_ON` in `kinds`, and `file_graph` SHALL accept them in `edge_kinds`. An absent `kinds` of `impact` SHALL keep its current meaning and SHALL NOT include the new edge kinds. With `include_unproven`, `impact` SHALL also follow `REFERENCES` and `DEPENDS_ON` edges by name, for each of these kinds that the request names, and for both when `kinds` is empty. A `REFERENCES` edge SHALL match when its `to_name` matches the node name by the `callers` rule. A `DEPENDS_ON` edge SHALL match only when its source `Package` node and the target `Package` node have the same ecosystem label and their package keys are equal. The `DEPENDS_ON` match SHALL NOT use a `.` suffix rule.

#### Scenario: A dependency of another ecosystem does not match
- **WHEN** `pyproject.toml` depends on `core` by name, and a client calls `impact` of the Cargo `Package` node `core` with `kinds` `["DEPENDS_ON"]` and `include_unproven` true
- **THEN** the result does not hold the Python package

#### Scenario: Packages that depend on a package
- **WHEN** `app` and `cli` depend on `core`, and a client calls `impact` of the node `core` with `kinds` `["DEPENDS_ON"]`
- **THEN** the result holds `app` and `cli` at depth 1

#### Scenario: Tables that reference a table of another file
- **WHEN** the table `orders` of `002_orders.sql` has a `REFERENCES` edge with `to_name` `customers`, and a client calls `impact` of the `Table` node `customers` with `kinds` `["REFERENCES"]` and `include_unproven` true
- **THEN** the result holds `orders` at depth 1
- **AND** the same call with `include_unproven` false holds no node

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

### Requirement: Ranked query tool
The server SHALL list the tool `query` with the required argument `question` and the optional arguments `budget`, `depth`, and `mode`. `budget` SHALL default to 2,000 and SHALL NOT exceed 8,000. `depth` SHALL default to 2 and SHALL NOT exceed the depth limit. `mode` SHALL be `bfs` (default) or `dfs`.

The tool SHALL split `question` into lower-case words on non-alphanumeric characters and on camel-case boundaries, SHALL drop stopwords and words of one character, and SHALL keep at most 8 words. A question with no word left SHALL be a tool error. The tool SHALL score each node of kind `Function`, `Method`, `Class`, or `Variable` by the best tier that each word reaches: exact name, then name prefix, then a word of a qualified-name segment, then substring of the qualified name, compared in lower case. Each word SHALL carry an integer IDF weight from the number of candidate nodes of the word and the node count of the view. A word with more than the candidate limit of candidate nodes SHALL get the lowest weight. A node in a test path SHALL get half the score, and at least 1, when no word of the question is `test` or `tests`. The scores SHALL be integers. The seeds SHALL be at most 5 nodes with the highest scores above 0, with ties by node id. When the build has the feature `embed`, a vector store is set, and the semantic model is loaded, up to 3 top `semantic_search` hits SHALL also be seeds. A call SHALL check its arguments before the semantic step, and SHALL NOT wait for the model to load.

The tool SHALL walk node-targeted `CALLS`, `READS`, `INHERITS`, and `IMPLEMENTS` edges in both directions from the seeds up to `depth`. A walked node SHALL get half the highest score of its nodes of the level before, at least 1, and then the test-path halving. Each walked node SHALL have one parent: the node of the level before with the highest score, then the lowest node id. It SHALL add the seeds by score, then the walked nodes in the order of `mode` (`bfs`: by depth, then score; `dfs`: pre-order of the parent forest from each seed), with ties by node id, until the next node does not fit the budget. The serialized `nodes` and `edges` arrays together SHALL be at most 4 bytes per budget token, plus their brackets. The result SHALL hold `seeds` as `[index into nodes, score]`, or as `{id, name, score}` for a seed that the budget cut, `nodes` as `{id, name, kind, file, span}`, `edges` between those nodes as `[from index, to index, kind]` with indexes into `nodes`, `truncated`, and a `view` block. The same question at the same view SHALL give byte-identical results.

#### Scenario: Question with no exact name
- **WHEN** the fold has the method `Watcher.stop`, and a client calls `query` with `question` "how does the watcher stop"
- **THEN** `seeds` holds `Watcher.stop`

#### Scenario: Budget
- **WHEN** a client calls `query` with `budget` 500 on a large fold
- **THEN** the serialized `nodes` and `edges` are at most 2,004 bytes, and `truncated` is true

#### Scenario: Test paths
- **WHEN** both `src/watch.rs` and `tests/watch.rs` define a function `stop`, and the question has no word "test"
- **THEN** the node of `src/watch.rs` has a higher score than the node of `tests/watch.rs`

#### Scenario: No search words
- **WHEN** a client calls `query` with `question` "how is it"
- **THEN** the result has `isError` true

### Requirement: Branch impact tool
The server SHALL list the tool `branch_impact` with the optional arguments `base` (default `main`), `head` (default `HEAD`), `depth` (default 3), `shape` (`files` by default, or `names`), and `limit`. The source repository SHALL resolve `base` and `head` to commits and SHALL compute their merge base `m`. When the commits have more than one merge base, `m` SHALL be the byte-smallest sha of them. The tool SHALL compare the fold of the accepted tag of `m` with the fold of the accepted tag of `head` by the rules of the commit changes tool, through a fold cache that the slot advance of the server does not use. After its deadline or a cancel, the tool SHALL stop its work before its next fold, or before the walk.

The start set SHALL hold the nodes of the fold of `m` that the comparison lists as `changed` or `removed`. For a `changed` node whose id is not in the fold of `m`, the start SHALL be the node of `m` with the same kind, file, and qualified name. The tool SHALL map each start to the fold of the accepted tag of `base` by id, else by the same kind, file, and qualified name. The tool SHALL walk reverse edges from the whole start set in the fold of `base` by the default kinds of `impact` and `READS`, up to `depth`. `affected` SHALL hold each reached node with its smallest depth over all starts, without the start nodes. With `shape` `files`, `affected` SHALL group the nodes by file as `{file, depth, count}`. With `shape` `names`, it SHALL give `{id, name, kind, file, depth}`. `changes` and `affected` SHALL each be a page of at most `limit` items.

The result SHALL carry `base`, `head`, and `merge_base` as full shas, `changes` (file entries as in `commit_changes`), and `affected`. It SHALL carry `engine_changed` true when the folds of `m` and `head` have different engine fingerprints. It SHALL carry `base_moved` true when `base` and `m` have different accepted tags. It SHALL NOT carry a `view` block and SHALL NOT read the index store or the working delta. A missing accepted tag for `m`, `base`, or `head` SHALL be a tool error that names `giraph backfill`. Two commits with no common ancestor SHALL be a tool error.

#### Scenario: Changed function with callers
- **WHEN** a branch changes the body of `parse` in `a.py`, and `b.py` and `c.py` call `parse` on `main`
- **THEN** `changes` lists `parse` in `changed` of `a.py`
- **AND** `affected` with `shape` `files` holds `b.py` and `c.py` at depth 1

#### Scenario: Added function only
- **WHEN** a branch only adds the function `new_fn`
- **THEN** `changes` lists `new_fn` in `added`, and `affected` is empty

#### Scenario: Untagged head
- **WHEN** `head` has no accepted tag
- **THEN** the result has `isError` true and names `giraph backfill`

#### Scenario: Signature change
- **WHEN** a branch changes the parameters of `parse`, so that its node id changes, and `b.py` calls `parse` on `main`
- **THEN** `affected` holds `b.py` at depth 1

#### Scenario: Caller added on the base
- **WHEN** a branch changes the body of `parse`, and after the merge base `main` adds `d.py`, which calls `parse`
- **THEN** `affected` holds `d.py` at depth 1, and `base_moved` is true

### Requirement: Local findings
The server SHALL list the tool `findings`. It SHALL list and accept the tool `record_finding` only on standard input and output and in `giraph q`, and SHALL NOT list or accept it on another transport. `record_finding` SHALL take `question`, `node_ids` (1 to 20 distinct node ids of the view), `outcome` (`useful`, `dead_end`, or `corrected`), and an optional `note`. An id that names no node of the view SHALL be a tool error. The tool SHALL append one JSON line with these fields, the version `v` 1, the time `at`, and the source commit of the view to `findings.jsonl` in the state directory of the source worktree (`<git dir>/giraph/`), with one write call per line. Each write SHALL start and end with a newline. A line SHALL be at most 4,096 bytes, both newlines included. The server SHALL append a finding at most once per tool call, after any retry of the call. After a timeout or an error, the finding MAY still be in the file. The tool SHALL refuse the append when the file is 8 MiB or larger. The server SHALL NOT write to the graph repository or the index store for a finding. `giraph push` SHALL NOT send the file.

`findings` SHALL take an optional `node` and `limit`. It SHALL return the findings that name `node`, or all findings, newest first, as a page of at most `limit` items. A finding with a node id that the view does not have SHALL carry `stale: true`. A line that does not parse SHALL be skipped. A missing file or state directory SHALL give an empty list. `get_node` SHALL add to each item a `findings` field with the count per outcome when the node has one or more findings.

#### Scenario: Record and read
- **WHEN** a client calls `record_finding` with `node_ids` `[X]` and `outcome` `dead_end`, and then calls `findings` with `node` `X`
- **THEN** the result holds that finding with `outcome` `dead_end`

#### Scenario: Stale finding
- **WHEN** a later commit removes the node `X`, and a client calls `findings`
- **THEN** the finding of `X` carries `stale: true`

#### Scenario: Deleted file
- **WHEN** a user deletes `findings.jsonl`, and a client calls `findings`
- **THEN** the result is an empty list and not an error

#### Scenario: Two servers append
- **WHEN** two servers on one source worktree each call `record_finding` 200 times at the same time
- **THEN** `findings` gives 400 findings, and each non-empty line of the file parses

#### Scenario: Unknown node
- **WHEN** a client calls `record_finding` with an id that names no node of the view
- **THEN** the result has `isError` true, and the file has no new line

#### Scenario: Torn write
- **WHEN** a short write leaves part of a record with no newline at the end of the file, and a server then appends a finding
- **THEN** `findings` gives the new finding

#### Scenario: Retry after a corrupt store
- **WHEN** the first try of a `record_finding` call fails with a corrupt store, and the retry succeeds
- **THEN** the file has one new line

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

### Requirement: HTTP transport
`giraph mcp --http <addr>` SHALL serve the MCP tools over Streamable HTTP at the path `/mcp`. `<addr>` SHALL be an IP address and a port, and `--http` without a value SHALL be a usage error with status 2. The tools and their results SHALL be the same as on standard input and output. Without `--http`, the server SHALL use standard input and output. The server SHALL close a connection that sends no complete request head within 10 seconds. An HTTP session SHALL NOT list or run a tool that writes.

#### Scenario: Same answer on both transports
- **WHEN** a client calls `search_nodes` with the same arguments over standard input and over HTTP at the same view
- **THEN** both results are byte-identical

#### Scenario: Idle connections
- **WHEN** a peer opens 64 TCP connections and sends nothing, and then a client with the token calls `graph_status`
- **THEN** the call gets a result after the idle connections time out

### Requirement: HTTP token rule
The HTTP server SHALL read a bearer token from the file named by `--token-file`, else from `GIRAPH_MCP_TOKEN`. It SHALL NOT read a token from git config or from `.giraph.toml`. It SHALL refuse to start with `--http` when no token is set, on every address. A request without `Authorization: Bearer <token>` SHALL get status 401 and no tool result. The server SHALL compare tokens in constant time. Logs SHALL NOT show the token, and no git child process SHALL inherit `GIRAPH_MCP_TOKEN`. `--allowed-host <name>` SHALL add `<name>` to the host names that the `Host` check allows.

#### Scenario: Missing token
- **WHEN** a request has no `Authorization` header
- **THEN** the response has status 401

#### Scenario: Start without a token
- **WHEN** a user runs `giraph mcp --http 127.0.0.1:8765` with no token
- **THEN** the command exits with status 1 and names the token rule

### Requirement: Project registry
`--project <name>=<path>` SHALL register a source worktree under a name. Two names for one canonical path SHALL be a usage error with status 2. With one project, each tool SHALL take an optional `project` argument, and an absent `project` SHALL mean that project. With two or more projects, `project` SHALL be a required argument of each tool, and an absent `project` SHALL be a tool error. A `project` that is not registered SHALL be a tool error. The server SHALL hold the views of at most 8 projects and SHALL evict the least recently used one. The server SHALL hold at most one live session for each registered project, also while a call holds an evicted session. The server SHALL NOT read a path that a client sends.

#### Scenario: Unknown project
- **WHEN** a client calls `graph_status` with `project` `other`, and no project has that name
- **THEN** the result has `isError` true

#### Scenario: Absent project with two projects
- **WHEN** the server has the projects `a` and `b`, and a client calls `graph_status` without `project`
- **THEN** the result has `isError` true

### Requirement: MCP resources
The server SHALL list the resources `giraph://status` and `giraph://tools`. With registered projects, the server SHALL also list `giraph://status/<name>` for each project, in registration order. When the tool `graph_report` exists, the server SHALL also list `giraph://report`, and `giraph://report/<name>` for each registered project. `giraph://status` SHALL hold the `graph_status` result of the view of the first project, and `giraph://status/<name>` SHALL hold that result for project `<name>`. With a workspace, the server SHALL also list `giraph://report/<repo>` for each repository of the workspace, in name order. `giraph://report/<repo>` SHALL hold the `text` of the `graph_report` result with `repo` `<repo>`, and `giraph://report` SHALL hold that text for the default repository. A read of an unknown URI SHALL give the JSON-RPC error `-32002`. `giraph://tools` SHALL hold a short Markdown guide that names each tool and when to use it.

#### Scenario: Read status
- **WHEN** a client reads `giraph://status`
- **THEN** the content equals the result of `graph_status` at the same view

#### Scenario: Report of one repository of a workspace
- **WHEN** the server runs with a workspace of `app` and `core`, and a client reads `giraph://report/core`
- **THEN** the content equals the `text` of `graph_report` with `repo` `core`

### Requirement: Community tools
The server SHALL list the tools `communities`, `get_community`, and `bridges`. `communities` SHALL take `limit`, and SHALL return each community with `id`, `label`, `size`, and `cohesion`, sorted by size, largest first, then by `id`, plus `total`, the count of communities. `get_community` SHALL take `id` and `limit`, and SHALL return the community with its members as `{id, name, kind, file}` and its internal edges as `{kind, from, to}`, each list under `limit`. An `id` that names no community SHALL give the tool error `unknown community <id>`. `bridges` SHALL take `limit`, and SHALL return the bridges by the bridge rule, each with its edge, both end nodes as `{id, name, file}`, both community ids, `pair_edges`, and `score`. Each result SHALL obey the result limits. Each result SHALL carry a `view` block with `working` set to `ignored`, because communities come from the committed graph only.

#### Scenario: List communities
- **WHEN** a fixture has two groups of functions that call only inside their group, and a client calls `communities`
- **THEN** the result holds two communities, each with cohesion above 0

#### Scenario: Bridge edge
- **WHEN** one function of the first group calls one function of the second group, and a client calls `bridges`
- **THEN** the result holds that edge with the ids of both communities

#### Scenario: Unknown community
- **WHEN** a client calls `get_community` with an id that is not the id of a community
- **THEN** the result has `isError` true and names the id

### Requirement: Node text tool
The server SHALL list the tool `get_text` with the required argument `id` and the optional argument `max_chars` (default 8,000, at least 1, at most 64,000). The tool SHALL read the working tree file when the applied working delta adds the `File` node of the node file, else the blob of the node file at the source commit of the graph commit of the view. A rejected working delta SHALL count as no working delta. The tool SHALL read a working tree file through the same clean rule as the watcher. When the hash of the bytes differs from the body hash of the `File` node of the node file in the view, the tool SHALL return the error `file of node <id> changed since the last watcher cycle; retry` and SHALL NOT return the bytes. It SHALL return the lines of the node span as `text`, with `id`, `file`, and `span`. A text over `max_chars` characters SHALL be cut after the last whole line that fits, or inside the first line when no whole line fits, and SHALL set `truncated` true. The tool SHALL return an error for a node without a span, for a file path that is not a relative path inside the tree or that holds an ASCII control character, and for a file over 1 MiB. The tool SHALL read only regular files and SHALL NOT write. The result SHALL carry a `view` block.

#### Scenario: Section text
- **WHEN** a client calls `get_text` with the id of the section `With uv` inside `Install`
- **THEN** `text` holds the lines from the heading `### With uv` to the line before the next heading of the same or a higher level

#### Scenario: Long function
- **WHEN** a client calls `get_text` with `max_chars` 100 on a function of 40 lines
- **THEN** `text` has at most 100 characters and `truncated` is true

#### Scenario: Edit after the last watcher cycle
- **WHEN** a user edits a file of the working delta, and a client calls `get_text` on a node of that file before the next watcher cycle
- **THEN** the tool returns the error `file of node <id> changed since the last watcher cycle; retry`
- **AND** the result holds no text of the file

#### Scenario: Unsafe path
- **WHEN** the node of the given id has the file `../secret.txt`
- **THEN** the tool returns an error and reads no file

### Requirement: Document tools
The server SHALL always list the tools `doc_search` and `doc_links`. Both tools SHALL read the documents of the committed tree of `source_head` of the view and the file `current` of the document store. For each document blob, the tools SHALL use the entry of the first fingerprint in `current` that has one. The server SHALL NOT run the extractor and SHALL NOT write to the document store. `doc_search` SHALL NOT open the index read transaction. `doc_search` SHALL take `query` and `limit` and SHALL return the concepts whose `name` or `summary` contains `query`, without ASCII case: first the concepts whose `name` contains it, then by first path, `span`, and concept key. `doc_links` SHALL take either `node` (a node id) or `concept` (a concept key `<fingerprint>:<blob>:<index>`). With `node`, it SHALL return the concepts that mention the node, in the same order. With `node` of a kind that is not a link target, it SHALL return an empty list and a `reason` field. With `concept`, it SHALL return each mention of the concept with the nodes that match it, at most `limit` nodes for each mention. Each concept item SHALL hold `concept`, `paths` in byte order, `name`, `summary`, `span`, and `mentions`. Each link SHALL carry `strength` `unproven`. Each result SHALL hold `coverage` with the counts `documents`, `extracted`, `stale` (entries not under the newest fingerprint), and `failed` (documents with a failure marker under the newest fingerprint and no entry). When the document store has no entry for the view, each tool SHALL return an empty list and a `reason` field. The caches of the tools SHALL hold only the fingerprints of `current` and the blobs of one tree.

#### Scenario: Concepts of a node
- **WHEN** the document `docs/design.md` has a concept that mentions `FoldCache`, and a client calls `doc_links` with the id of the class `FoldCache`
- **THEN** the result holds that concept with its document path and span

#### Scenario: Node of a file
- **WHEN** a client calls `doc_links` with the id of a `File` node
- **THEN** the result holds no concept and has a `reason` field

#### Scenario: Empty store
- **WHEN** no extractor ran for the view, and a client calls `doc_search`
- **THEN** the result holds no concept and has a `reason` field

#### Scenario: Uncommitted document edit
- **WHEN** a user edits `docs/design.md` and does not commit it, and a client calls `doc_search`
- **THEN** the result holds the concepts of the committed blob of `docs/design.md`

#### Scenario: Extractor upgrade
- **WHEN** the extractor reports a new version and no document has an entry under the new fingerprint yet
- **THEN** `doc_search` returns the concepts of the old entries, and `coverage.stale` counts them

### Requirement: Report tool
The server SHALL list the tool `graph_report` with no argument. It SHALL return the page of `giraph report` for the committed graph of the view as `text`, with a `view` block whose `working` is `ignored`.

#### Scenario: Same page as the command
- **WHEN** `view.exact` is true, a client calls `graph_report`, and a user runs `giraph report` at the same source commit
- **THEN** `text` equals the output of the command

#### Scenario: Working edits do not change the page
- **WHEN** the watcher applies a working delta, and a client calls `graph_report`
- **THEN** `text` equals the page without the working delta, and `view.working` is `ignored`

#### Scenario: Untagged source HEAD
- **WHEN** the source `HEAD` has no accepted tag, and a client calls `graph_report`
- **THEN** `view.exact` is false, and the head line of `text` names the graph commit of the nearest tagged ancestor

### Requirement: Repository argument
When the server runs with a workspace, each tool SHALL take an optional `repo` argument with the name of a repository of the workspace. An absent `repo` SHALL mean the default repository: the repository of the workspace whose canonical git common directory is the canonical git common directory of the working directory of the server. When the workspace has no default repository, a tool call without `repo` SHALL fail with a tool error that names the valid names. `repo: "*"` SHALL be valid for `graph_status` and `search_nodes` only. `callers` and `impact` SHALL take an optional boolean `dependents`, and `dependents: true` SHALL need `include_unproven: true`. Without a workspace, `repo` and `dependents` SHALL be unknown arguments, and the tool list SHALL be byte-identical to the tool list of a server without workspace support. `semantic_search` SHALL be in the tool list when one repository or more has a vector store, and SHALL fail with a tool error that names the repository for a repository without one. A tool call with one repository SHALL give the single-repository result of that repository with the view map in place of `view`. A result of `repo: "*"` or of `dependents: true` SHALL hold `repos`, a map from repository name to the part of that repository. Each part SHALL be the result of the tool for that repository without `view`, with `limit` applied to each part. A part of a repository other than the home repository that fails SHALL be `{"error": <text>}`. The keys of `repos` and of `view` SHALL be in byte order of the name.

#### Scenario: Search in all repositories
- **WHEN** `app` and `core` both define `parse`, and a client calls `search_nodes` with `query` `parse` and `repo: "*"`
- **THEN** `repos.app` holds the node of `app` and `repos.core` holds the node of `core`
- **AND** `view` has the keys `app` and `core`

#### Scenario: Part equals a single-repository answer
- **WHEN** a client calls `search_nodes` with `repo: "*"` on a workspace, and calls `search_nodes` with the same arguments without `repo` on a server without a workspace in `core`, and no size cut touches either result
- **THEN** `repos.core` equals the second result without `view`

#### Scenario: Call routed to one repository
- **WHEN** a client calls `search_nodes` with `repo: "core"` on a workspace
- **THEN** the result has `isError` false, holds the nodes of `core`, and `view` has only the key `core`

#### Scenario: No workspace
- **WHEN** the server runs without `--workspace`, and a client calls `search_nodes` with `repo: "*"`
- **THEN** the result has `isError` true and the text names the unknown argument `repo`

#### Scenario: No default repository
- **WHEN** the server starts in a directory that is in no repository of the workspace, and a client calls `search_nodes` without `repo`
- **THEN** the result has `isError` true and the text names the repositories of the workspace

#### Scenario: Linked worktree as default
- **WHEN** the server starts in a linked worktree of `app` at another commit than the main worktree of `app`
- **THEN** the view of `app` names the `HEAD` of the linked worktree

#### Scenario: Dependents without unproven
- **WHEN** a client calls `callers` with `dependents: true` and without `include_unproven`
- **THEN** the result has `isError` true

### Requirement: Start without a graph repository
The command `giraph mcp` SHALL start when it cannot find a graph repository for its working directory, also when the working directory is not a git worktree. It SHALL still end at the start for a bad option or a bad store URL. In that state it SHALL answer `initialize`, `ping`, and `tools/list`, and SHALL answer each `tools/call` with a result that has `isError` true and a text that names the directory and the command `giraph init`. In that state this error SHALL replace the check of the tool name and of the arguments. When the server finds the graph repository and the open fails, the text SHALL name the repository and the cause and SHALL NOT tell the client to run `giraph init`. A failure to write a log line SHALL NOT fail the open. For each `tools/call` in that state, the server SHALL look for the graph repository again. When it finds one, it SHALL open it, SHALL run the tool, and SHALL stay open until it stops. The server SHALL make at most one successful open. A failed open SHALL leave the state as it is, and the next `tools/call` SHALL try again. The server SHALL answer `ping` while an open runs. The server SHALL write one line to standard error at the start that names its state, and one line for each successful open.

#### Scenario: Directory with no graph repository
- **WHEN** a client starts `giraph mcp` in a git worktree with no graph repository, and sends `initialize`, `tools/list`, and a `graph_status` call
- **THEN** the server answers `initialize` and `tools/list`
- **AND** the `graph_status` result has `isError` true, and its text holds the directory and `giraph init`
- **AND** the process still runs

#### Scenario: Init during the session
- **WHEN** the server runs in a git worktree with no graph repository, a user runs `giraph init` there, and the client then calls `graph_status`
- **THEN** the result holds the view and the counts of the new graph repository

#### Scenario: Two calls at the same time
- **WHEN** the graph repository exists and two `tools/call` requests arrive before the server opens it
- **THEN** both tools run, and standard error has exactly one line for a successful open

#### Scenario: Failed open
- **WHEN** the first open fails and the cause goes away
- **THEN** the first `tools/call` has `isError` true, and the next `tools/call` runs the tool

#### Scenario: Not a git worktree
- **WHEN** a client starts `giraph mcp` in a directory that is not a git worktree and calls a tool
- **THEN** the result has `isError` true, and its text holds the directory and `giraph init`

#### Scenario: Bad store URL
- **WHEN** a client starts `giraph mcp --store bogus:` in a directory with no graph repository
- **THEN** the process ends at the start with an error that names the URL

### Requirement: Strict tool arguments
A tool call with an argument name that the input schema of the tool does not define SHALL be a tool error. The rule SHALL hold for every tool of the tool list. The error text SHALL name the argument and SHALL list the argument names of the tool. The tool SHALL NOT run. A known argument with the value `null` SHALL count as absent. Each input schema SHALL carry `additionalProperties` false.

#### Scenario: Wrong argument name
- **WHEN** a client calls `search_nodes` with `query` `Buffer` and `match` `exact`
- **THEN** the result has `isError` true and names `match`
- **AND** the error text lists `mode`

#### Scenario: History tool
- **WHEN** a client calls `history` with `name` `f` and `sort` `oldest`
- **THEN** the result has `isError` true and names `sort`

#### Scenario: Null value
- **WHEN** a client calls `search_nodes` with `query` `f` and `file_prefix` `null`
- **THEN** the result equals the result of the call without `file_prefix`

### Requirement: Node reference by qualified name
`callers`, `callees`, and `impact` SHALL accept one of three node references: `id`; `qn` with the optional arguments `file`, `kind`, and `line`; or `file` with `kind` `Module` or `File` and no `qn`. Any other mix of these arguments SHALL be a tool error. `kind` SHALL be a node kind, and `line` SHALL be the first line of the node.

With `qn`, the candidates SHALL be the nodes whose qualified name equals the text, or, when `file` is given, whose name inside that file equals the text, and that pass `file`, `kind`, and `line`. `file` SHALL match the file of a node and the partition `<dir>/` of a Folder node. When there is no such node, the candidates SHALL be the nodes whose qualified name ends with `.` and the text and that pass the same arguments; the store SHALL select them by a suffix match, so a count of other nodes that only contain the text does not limit the result. With no `file` and no `kind`, a node of a data row SHALL NOT be a candidate. One candidate SHALL be the target. No candidate, or more than one candidate, SHALL be a tool error; the error for more than one candidate SHALL list at most 10 of them with their qualified name, kind, file, and line. A reference with `file` and `kind` `Module` SHALL name the file module of that path, and with `kind` `File` the File node of that path. `get_node` with `qn` SHALL use the same candidate rule, SHALL accept `line`, and SHALL return every candidate.

#### Scenario: Callers by name
- **WHEN** one node of the view has the qualified name `src.skinny.bringup.plan_bringup`, and a client calls `callers` with `qn` `plan_bringup`
- **THEN** the result is the result of `callers` with the id of that node

#### Scenario: Import path
- **WHEN** a client calls `get_node` with `qn` `skinny.gfx.resources.Buffer`, and one node has the qualified name `src.skinny.gfx.resources.Buffer`
- **THEN** the result holds that node

#### Scenario: Two matches
- **WHEN** `backend_select.py` and `gfx/__init__.py` each define `select_backend`, a JSON file has a key `select_backend`, and a client calls `callers` with `qn` `select_backend`
- **THEN** the result has `isError` true and lists the two functions with their files, and not the key
- **AND** the same call with `file` `src/skinny/backend_select.py` returns the callers of that node

#### Scenario: Root file with a shared name
- **WHEN** `index.ts` and `pkg/__init__.py` each define a function with the qualified name `f`, and a client calls `callees` with `qn` `f` and `file` `pkg/__init__.py`
- **THEN** the result is the result of `callees` with the id of the function of `pkg/__init__.py`

#### Scenario: Two nodes of one name in one file
- **WHEN** a Python class has a property getter `x` at line 8 and its setter `x` at line 12, and a client calls `callers` with `qn` `Widget.x`, the file, and `line` 12
- **THEN** the result is the result of `callers` with the id of the setter

#### Scenario: Module reference
- **WHEN** a client calls `impact` with `file` `src/skinny/backend_select.py`, `kind` `Module`, `kinds` `["IMPORTS"]`, and `depth` 1
- **THEN** the result is the result of `impact` with the id of the file module of that path

#### Scenario: Edge kind in place of a node kind
- **WHEN** a client calls `callers` with `qn` `f` and `kind` `CALLS`
- **THEN** the result has `isError` true and names `kinds`

### Requirement: Search field default
`search_nodes` with no `field` SHALL match the query against the qualified name and against the name of a node. With `mode` `exact`, a node SHALL match when either equals the query. With `mode` `prefix`, a node SHALL match when either starts with the query. With `field`, only that field SHALL match.

#### Scenario: Exact bare name
- **WHEN** a client calls `search_nodes` with `query` `Buffer` and `mode` `exact`, and a class has the name `Buffer` and the qualified name `src.skinny.gfx.resources.Buffer`
- **THEN** the result holds that class
- **AND** the result does not hold the class `BufferUsage`

### Requirement: Brief shape
In the `brief` shape of `search_nodes`, `callers`, `callees`, and `impact`, the result SHALL have `groups` in place of `items`, and SHALL keep every other top-level field of the tool. Each group SHALL be `{file, hits}`. The file of a Folder node SHALL be `<dir>/`. The groups SHALL be in the byte order of `file`. The hits of a group SHALL be in the order of line, then name, then node id. A hit SHALL be a list: the name of the node inside its file by the `qn` rule of `commit_changes`, the first line of the node, and then, for `search_nodes` the kind, for a `USAGE` hit of `callers` or `callees` the text `?`, and for `impact` the depth. A hit that is the file module SHALL have the name `<module>`, and a hit that is the File node SHALL have the name `<file>`. The `callees` result SHALL also have `names`: the sorted, distinct names of its name-targeted edges. A `brief` result SHALL hold no node id. `limit` SHALL count hits. The `impact` limit of 1,000 nodes SHALL apply before the grouping. For each hit, a node reference with `qn` set to the name of the hit, `file` set to the file of its group, and `line` set to its line SHALL name that node, unless two nodes of the group have the same name and the same line. The 1 MiB cap SHALL apply to a `brief` result: the server SHALL cut it at the last whole hit and set `truncated` true.

#### Scenario: Brief callers
- **WHEN** `HeadlessRenderer.__init__` at line 156 of `src/skinny/headless.py` has a `CALLS` edge to a node, and `render_linear` at line 90 of `src/skinny/pbrt/parity.py` has a `USAGE` edge with the name of that node
- **THEN** `callers` with `include_unproven` true and `shape` `brief` returns the group `{"file":"src/skinny/headless.py","hits":[["HeadlessRenderer.__init__",156]]}` and the group `{"file":"src/skinny/pbrt/parity.py","hits":[["render_linear",90,"?"]]}`

#### Scenario: Follow-up call
- **WHEN** a client takes the hit `["HeadlessRenderer.__init__",156]` of the group with the file `src/skinny/headless.py` and calls `callees` with `qn` `HeadlessRenderer.__init__` and that `file`
- **THEN** the result is the result of `callees` with the id of that node

#### Scenario: Caller at module level
- **WHEN** the module-level code of `tools/run.py` calls a function, and a client calls `callers` of that function with `shape` `brief`
- **THEN** the group of `tools/run.py` has the hit `["<module>",1]`

#### Scenario: Every hit names its node
- **WHEN** a client takes each hit of a `brief` answer and calls `get_node` with `qn` set to the name of the hit, `file` set to the file of its group, and `line` set to its line
- **THEN** each call returns exactly the node of the hit, also for a Folder hit, for a function `run` next to a method `A.run` in the same file, and for a property getter and setter of one name

#### Scenario: Brief answer over the size cap
- **WHEN** a `brief` answer of `search_nodes` would hold more than 1 MiB
- **THEN** the result holds at most 1 MiB, ends at a whole hit, and has `truncated` true

#### Scenario: Suffix with many similar names
- **WHEN** one node has the qualified name `a.f`, 10,001 nodes have qualified names that start with `big.f_`, and a client calls `callers` with `qn` `f`
- **THEN** the result is the result of `callers` with the id of `a.f`

### Requirement: Search order, total, and data files
`search_nodes` SHALL return the matches of the request in this order: the nodes whose name equals the query, then the nodes whose name starts with the query, then the other matches. Inside each part the order SHALL be the byte order of the qualified name, then the node id. `kinds`, `file_prefix`, `field`, and `mode` SHALL select the matches before the order applies. A result that `limit` cuts SHALL carry `total`: the number of matches, which the server SHALL stop counting at 10,000. When the request has no `kinds` and no `file_prefix`, and `include_data` is not `true`, a node of a file of a data row SHALL NOT be a match, except a File node or a Folder node. `limit`, `truncated`, and `total` SHALL apply to the matches after that rule.

#### Scenario: Exact name first
- **WHEN** 60 nodes have a qualified name that contains `restir`, one of them has the name `restir`, and a client calls `search_nodes` with `query` `restir`
- **THEN** the node with the name `restir` is the first item
- **AND** the result has `truncated` true and `total` 60

#### Scenario: Kinds before the order
- **WHEN** a function and a class both have the name `Plan`, and a client calls `search_nodes` with `query` `Plan` and `kinds` `["Class"]`
- **THEN** the result holds the class and not the function

#### Scenario: Data file left out
- **WHEN** `tests/assets/snapshot.json` has a key `helper` and `util.py` defines the function `helper`, and a client calls `search_nodes` with `query` `helper` and `mode` `exact`
- **THEN** the result holds the function and not the key
- **AND** the same call with `include_data` true holds both

#### Scenario: Data nodes do not empty a page
- **WHEN** 60 keys of JSON files and 5 Python functions match a query, and a client calls `search_nodes` with `limit` 50
- **THEN** the result holds the 5 functions, `truncated` is false, and the result has no `total`

### Requirement: Commit subjects in history
The `history` result SHALL carry `commits`: an object that maps the full sha of each commit of the page to `subject` and `date`. `subject` SHALL be the subject of the commit as git gives it with `%s` (the first paragraph of the message on one line), cut at 72 characters. After the 1 MiB cap cuts the items, `commits` SHALL hold only the commits of the items that stay. `date` SHALL be the committer date as `YYYY-MM-DD`.

#### Scenario: History page
- **WHEN** a client calls `history` with `name` `select_backend`, and the page has items of four commits
- **THEN** `commits` has four entries, and each has a `subject` and a `date`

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

### Requirement: Reads in impact and file graph
`impact` SHALL accept `READS` in `kinds`, and `file_graph` SHALL accept `READS` in `edge_kinds`. An absent `kinds` of `impact` SHALL NOT include `READS`. An empty `kinds` SHALL include it. An edge item of the `full` shape with the kind `READS` SHALL carry `strength` `proven`.

#### Scenario: Readers of a constant
- **WHEN** `a` and `b` have `READS` edges to the Variable node `LIMIT`, and a client calls `impact` of `LIMIT` with `kinds` `["READS"]` and `depth` 1
- **THEN** the result holds `a` and `b` at depth 1

#### Scenario: Default kinds
- **WHEN** a client calls `impact` of `LIMIT` with no `kinds`
- **THEN** no node is in the result only because of a `READS` edge

