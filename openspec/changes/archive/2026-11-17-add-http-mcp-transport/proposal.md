## Why

`giraph mcp` speaks MCP (Model Context Protocol) on standard input and output. Each client starts its own server process, in the source worktree. This rules out three cases:

- A team server that many agents use, for example on a build host with a fresh graph of `main`.
- A client that cannot start a local process, such as a web-based agent.
- One server process for many projects.

graphify has a Streamable HTTP (Hypertext Transfer Protocol) transport with an API (application programming interface) key, a `project_path` argument on each tool, and MCP resources. It also caches up to eight project graphs.

## Order

Order 6 of 17. This change is security-sensitive: it opens a network port to the graph. It also adds a project registry and session lifecycle. It needs a `design.md`, a threat model, and an Opus design review. The session lifecycle needs a TLA+ (Temporal Logic of Actions) model or a recorded reason.

## What Changes

- `giraph mcp --http <addr>` serves the same tools over Streamable HTTP at the path `/mcp`. `<addr>` is an IP address and a port, and it has no default.
- Authentication. The server reads a bearer token from the file named by `--token-file`, or from `GIRAPH_MCP_TOKEN`. The server never reads a token from git config or `.giraph.toml`. A start without a token is refused, on every address.
- Projects. `--project <name>=<path>` (repeatable) registers source worktrees. Each tool takes a `project` argument, which is required with two or more projects. A path that is not registered is refused. The server holds the views of at most 8 projects and evicts the least recently used one. The view rule per project does not change.
- MCP resources: `giraph://status` (the `graph_status` result), `giraph://tools` (a short guide to the tools), and `giraph://report` when `add-orientation-report` adds the tool `graph_report`.
- The standard input transport stays the default and does not change.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: the HTTP transport, the token rule, the project registry, and the resources.

## Impact

- `crates/giraph/src/serve/http.rs` (new): the transport and the token check.
- `crates/giraph/src/serve/registry.rs` (new): the project registry and the view cache.
- `crates/giraph/src/serve/mod.rs`: `Session::start` opens the marker on the blocking pool.
- `crates/giraph/src/serve/protocol.rs`: `resources/list` and `resources/read`.
- `Cargo.toml`: the `rmcp` HTTP server feature, `hyper`, and `hyper-util` (design D2).
- `docs/mcp-server.md`, `docs/cli.md`.

## Open questions

- TLS (Transport Layer Security) in giraph, or only behind a reverse proxy? This proposal says behind a proxy.
- A read-only token scope per project?

## Non-goals

- Write tools over HTTP. An HTTP session lists no tool that writes.
