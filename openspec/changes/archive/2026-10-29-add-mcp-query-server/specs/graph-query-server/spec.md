## ADDED Requirements

### Requirement: MCP server command
The command `giraph mcp [--store <url>]` SHALL run a Model Context Protocol (MCP) server for the source worktree of its working directory. It SHALL use JSON-RPC 2.0 on standard input and output with one message per line. It SHALL write only protocol messages to standard output and SHALL write logs to standard error. It SHALL answer `initialize`, `ping`, `tools/list`, and `tools/call`, and SHALL accept the notification `notifications/initialized`. It SHALL answer any other request with the JSON-RPC error `-32601` and SHALL ignore any other notification. It SHALL support at least the protocol versions `2025-06-18` and `2025-03-26`. It SHALL answer `initialize` with the version of the client when it supports that version, else with the newest version that its MCP library supports. It SHALL read standard input through its own line framer before the MCP library sees a line. It SHALL answer `ping` and `tools/list` while a tool call runs. It SHALL drop a running tool call when it receives `notifications/cancelled` for it, and SHALL send no response for that call. It SHALL end a tool call that runs longer than the deadline, 60 seconds by default and set by `GIRAPH_MCP_DEADLINE_SECS`, with a tool error `timed out`. It SHALL exit with status 0 when standard input closes.

#### Scenario: Handshake and tool list
- **WHEN** a client sends `initialize` with protocol version `2025-06-18` and then `tools/list`
- **THEN** the server answers with version `2025-06-18` and the `tools` capability
- **AND** the tool list names `graph_status`, `search_nodes`, `get_node`, `callers`, `callees`, `impact`, and `file_graph`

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
The server SHALL NOT take the graph lock. It SHALL NOT create, move, or delete a ref, an object, a note, the graph `HEAD`, a graph worktree, or `WORKING.jsonl`. It SHALL NOT run the hook policy of `sync`. It SHALL write only to its index store.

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
At the start of each tool call, the server SHALL read the source `HEAD` `h`. When `refs/tags/src/<h>` exists and passes the tag acceptance rule of `graph-repo-sync`, the server SHALL answer from the fold of that tag with `exact` true. Otherwise it SHALL answer from the fold of the accepted tag of the nearest first-parent ancestor of `h` with `exact` false. When no such ancestor exists, the tool SHALL fail with a message that names `giraph init` and `giraph backfill`. The server SHALL NOT use the `HEAD` of the graph worktree to select the fold. The server SHALL answer only from a read transaction whose slot revision is the graph commit of the view. When the slot holds another revision, the server SHALL advance the slot once more and then SHALL fail the tool with `index busy; retry` if the revision still differs. Each tool result SHALL hold a `view` object with `source_head`, `graph_rev`, `graph_source`, `exact`, `working`, `engine_match`, `store`, and `slot`.

#### Scenario: Reset without a hook
- **WHEN** a user runs `git update-ref HEAD <sha>`, where `<sha>` has a tag, and calls `graph_status` before any giraph command runs
- **THEN** `view.graph_rev` is the tag target of `<sha>` and `view.exact` is true

#### Scenario: Untagged HEAD
- **WHEN** the source `HEAD` has no tag and its parent has a tag
- **THEN** each result has `view.exact` false and `view.graph_rev` equal to the tag target of the parent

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
The server SHALL apply `deltas/WORKING.jsonl` of the graph worktree of its source worktree on top of the fold only when all of these hold: `view.exact` is true; the file header has kind `working`, `base_source_sha` equal to `h`, and `parent_graph_rev` equal to the graph commit of the view; a connection to `watch.sock`, made relative to a descriptor of the state directory and not through the absolute socket path, succeeds and its peer runs as the same user; and the records pass the shared delta validator against the fold. Otherwise it SHALL answer from the fold alone. `view.working` SHALL be `applied`, `absent`, `no_watcher`, `probe_error`, `stale_base`, or `invalid`. The server SHALL read the file on each tool call and SHALL decode it again only when the blake3 hash of its bytes changes. The server SHALL NOT use the device, inode, size, or modification time of the file as a cache key. The server SHALL NOT write the working delta to its index store.

#### Scenario: Live edit
- **WHEN** the watcher runs and a user adds a function `g` to a tracked Python file and saves it
- **THEN** after `WORKING.jsonl` holds the change, `search_nodes` with query `g` returns the node and `view.working` is `applied`

#### Scenario: Killed watcher
- **WHEN** the watcher was killed with `SIGKILL` after it wrote `WORKING.jsonl`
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

### Requirement: Query tools
The server SHALL provide these tools: `graph_status` (the view, counts, and engine fingerprints); `search_nodes` (match on `qn` or `name` by `substring`, `prefix`, or `exact`, with optional `kinds` and `file_prefix`); `get_node` (by `id`, or by `qn` with optional `file` and `kind`, with edge counts per kind that the server computes without reading edge rows); `callers` (`CALLS` edges to a node, and with `include_unproven` the `USAGE` edges whose `to_name` equals the node name or ends with `.` and the node name); `callees` (`CALLS` and `USAGE` edges from a node); `impact` (the nodes that reach a node through reverse edges of the given kinds, each with its smallest depth); and `file_graph` (the nodes of a file partition, their outgoing edges, the incoming edges from other partitions, and the deps of the file). Each edge in a result SHALL carry `strength` `proven` for `CALLS` and `unproven` for `USAGE`. Results SHALL be in a deterministic order that does not depend on the store backend. The server SHALL compute every tool from the primitive reads of `GraphRead`.

#### Scenario: Proven and unproven callers
- **WHEN** `a.py` calls `b.f` through an import and `c.py` calls `f` with no import
- **THEN** `callers` of `b.f` returns the caller in `a.py` with `strength` `proven`
- **AND** with `include_unproven` true it also returns the caller in `c.py` with `strength` `unproven`

#### Scenario: Impact depth
- **WHEN** `x` calls `y` and `y` calls `z`, and a client calls `impact` of `z` with `depth` 2
- **THEN** the result holds `y` at depth 1 and `x` at depth 2

#### Scenario: Same answer on each backend
- **WHEN** a client calls each tool with the same arguments against the `memory` and the `sqlite` backends at the same view
- **THEN** both results are byte-identical apart from `view.store`

### Requirement: Result limits
`limit` SHALL default to 50 and SHALL NOT exceed 500. `depth` SHALL default to 3 and SHALL NOT exceed 8. `impact` SHALL visit at most 1,000 nodes. A result that a limit cuts SHALL have `truncated` true. A serialized result SHALL NOT exceed 1 MiB; the server SHALL cut it at the last whole item and set `truncated` true. A request line over 1 MiB SHALL get a JSON-RPC error. A tool error SHALL be a result with `isError` true, not a JSON-RPC error.

#### Scenario: Large result
- **WHEN** a client calls `search_nodes` with `limit` 10 and 40 nodes match
- **THEN** the result holds 10 nodes and `truncated` is true

#### Scenario: Unknown node
- **WHEN** a client calls `callers` with an id that no node of the view has
- **THEN** the result has `isError` true and names the id
