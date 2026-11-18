## Why

`giraph mcp` exits with status 1 and the text `no graph repository: run giraph init` when its working directory has no graph repository. A Model Context Protocol (MCP) client reads that as a broken connection. Claude Code shows `Connection closed` and nothing else, and the text on standard error does not reach the agent.

A user who adds `giraph mcp` to a user-level MCP configuration gets this failure in each repository that has no graph repository. It happened in the session that ran the `skinny` benchmark: the server was not available in the `giraph` repository itself, and the client gave no reason.

## What Changes

- `giraph mcp` starts in a directory that has no graph repository, and in a directory that is not a git worktree. It answers `initialize`, `ping`, and `tools/list`.
- In that state each `tools/call` is a tool error that names the directory and the command `giraph init`.
- For each `tools/call` in that state, the server looks for the graph repository again. When it finds one, it opens it and answers. It then stays open for the rest of the session. A failed open is tried again at the next call.
- The open runs off the request thread, so `ping` and the deadline of a tool call keep working.
- The server writes one line to standard error at the start that says which state it is in, and one line for each successful open.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: a new requirement "Start without a graph repository".

## Impact

- `crates/giraph`: `src/main.rs` (the `mcp` command parses its options first and no longer fails on a missing marker), `src/serve/mod.rs` (the type `Session` and its state), `src/serve/protocol.rs` (the type of its argument), `tests/serve.rs`.
- `docs/mcp-server.md` and `README.md` (the section "The MCP server").
- No change of the graph format, of an index store, or of the engine fingerprint.
