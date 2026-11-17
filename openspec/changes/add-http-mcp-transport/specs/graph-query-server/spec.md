## ADDED Requirements

### Requirement: HTTP transport
`giraph mcp --http <addr>` SHALL serve the MCP tools over Streamable HTTP at the path `/mcp`. The default address SHALL be `127.0.0.1:8765`. The tools and their results SHALL be the same as on standard input and output. Without `--http`, the server SHALL use standard input and output.

#### Scenario: Same answer on both transports
- **WHEN** a client calls `search_nodes` with the same arguments over standard input and over HTTP at the same view
- **THEN** both results are byte-identical

### Requirement: HTTP token rule
The HTTP server SHALL read a bearer token from the file named by `--token-file`, else from `GIRAPH_MCP_TOKEN`. It SHALL NOT read a token from git config or from `.giraph.toml`. When a token is set, a request without `Authorization: Bearer <token>` SHALL get status 401 and no tool result. The server SHALL compare tokens in constant time. The server SHALL refuse to start on an address that is not a loopback address when no token is set. Logs SHALL NOT show the token.

#### Scenario: Missing token
- **WHEN** the server has a token and a request has no `Authorization` header
- **THEN** the response has status 401

#### Scenario: Open bind without a token
- **WHEN** a user runs `giraph mcp --http 0.0.0.0:8765` with no token
- **THEN** the command exits with status 1 and names the token rule

### Requirement: Project registry
`--project <name>=<path>` SHALL register a source worktree under a name. With one or more projects, each tool SHALL take an optional `project` argument. An absent `project` SHALL mean the first registered project. A `project` that is not registered SHALL be a tool error. The server SHALL hold the views of at most 8 projects and SHALL evict the least recently used one. The server SHALL NOT read a path that a client sends.

#### Scenario: Unknown project
- **WHEN** a client calls `graph_status` with `project` `other`, and no project has that name
- **THEN** the result has `isError` true

### Requirement: MCP resources
The server SHALL list the resources `giraph://status` and `giraph://tools`. `giraph://status` SHALL hold the `graph_status` result of the view. `giraph://tools` SHALL hold a short Markdown guide that names each tool and when to use it.

#### Scenario: Read status
- **WHEN** a client reads `giraph://status`
- **THEN** the content equals the result of `graph_status` at the same view
