## ADDED Requirements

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
The server SHALL list the resources `giraph://status` and `giraph://tools`. With registered projects, the server SHALL also list `giraph://status/<name>` for each project, in registration order. When the tool `graph_report` exists, the server SHALL also list `giraph://report`, and `giraph://report/<name>` for each registered project. `giraph://status` SHALL hold the `graph_status` result of the view of the first project, and `giraph://status/<name>` SHALL hold that result for project `<name>`. A read of an unknown URI SHALL give the JSON-RPC error `-32002`. `giraph://tools` SHALL hold a short Markdown guide that names each tool and when to use it.

#### Scenario: Read status
- **WHEN** a client reads `giraph://status`
- **THEN** the content equals the result of `graph_status` at the same view

## MODIFIED Requirements

### Requirement: MCP server command
The command `giraph mcp [--store <url>]` SHALL run a Model Context Protocol (MCP) server for the source worktree of its working directory. It SHALL use JSON-RPC 2.0. Without `--http`, it SHALL use standard input and output with one message per line. It SHALL write only protocol messages to standard output and SHALL write logs to standard error. It SHALL answer `initialize`, `ping`, `tools/list`, `tools/call`, `resources/list`, and `resources/read`, and SHALL accept the notification `notifications/initialized`. It SHALL answer any other request with the JSON-RPC error `-32601` and SHALL ignore any other notification. It SHALL support at least the protocol versions `2025-06-18` and `2025-03-26`. It SHALL answer `initialize` with the version of the client when it supports that version, else with the newest version that its MCP library supports. On standard input and output, it SHALL read standard input through its own line framer before the MCP library sees a line. It SHALL answer `ping` and `tools/list` while a tool call runs. On standard input and output, it SHALL drop a running tool call when it receives `notifications/cancelled` for it, and SHALL send no response for that call. Over HTTP, it SHALL drop a running tool call when the client closes the request. It SHALL end a tool call that runs longer than the deadline, 60 seconds by default and set by `GIRAPH_MCP_DEADLINE_SECS`, with a tool error `timed out`. It SHALL exit with status 0 when standard input closes.

#### Scenario: Handshake and tool list
- **WHEN** a client sends `initialize` with protocol version `2025-06-18` and then `tools/list`
- **THEN** the server answers with version `2025-06-18`, the `tools` capability, and the `resources` capability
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
