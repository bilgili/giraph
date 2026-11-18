## ADDED Requirements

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

## MODIFIED Requirements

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

### Requirement: MCP resources
The server SHALL list the resources `giraph://status` and `giraph://tools`. With registered projects, the server SHALL also list `giraph://status/<name>` for each project, in registration order. When the tool `graph_report` exists, the server SHALL also list `giraph://report`, and `giraph://report/<name>` for each registered project. `giraph://status` SHALL hold the `graph_status` result of the view of the first project, and `giraph://status/<name>` SHALL hold that result for project `<name>`. With a workspace, the server SHALL also list `giraph://report/<repo>` for each repository of the workspace, in name order. `giraph://report/<repo>` SHALL hold the `text` of the `graph_report` result with `repo` `<repo>`, and `giraph://report` SHALL hold that text for the default repository. A read of an unknown URI SHALL give the JSON-RPC error `-32002`. `giraph://tools` SHALL hold a short Markdown guide that names each tool and when to use it.

#### Scenario: Read status
- **WHEN** a client reads `giraph://status`
- **THEN** the content equals the result of `graph_status` at the same view

#### Scenario: Report of one repository of a workspace
- **WHEN** the server runs with a workspace of `app` and `core`, and a client reads `giraph://report/core`
- **THEN** the content equals the `text` of `graph_report` with `repo` `core`
