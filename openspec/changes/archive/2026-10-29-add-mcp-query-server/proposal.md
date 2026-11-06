## Why

giraph v1 writes a versioned code graph, but no agent can query it. The v1 spec defers the Model Context Protocol (MCP) query server and every local index to milestone 2 (`.omc/specs/deep-interview-giraph.md`, Non-Goals). This change is the first part of milestone 2. It gives agents graph queries over the commit that the source worktree has checked out, plus its uncommitted edits.

The user wants the index storage behind an interface, so that SQLite, Postgres with pgvector, and later databases can hold it. The open change `add-embedding-store` (worktree `add-embedding-store`) adds a vector store on Postgres. This change defines the storage seam so that both changes use one model of derived state.

## What Changes

- Add the command `giraph mcp`. It runs an MCP server on standard input and output for one source worktree.
- Add seven MCP tools: `graph_status`, `search_nodes`, `get_node`, `callers`, `callees`, `impact`, and `file_graph`.
- The server answers from the fold of `refs/tags/src/<source HEAD>` plus the untracked `deltas/WORKING.jsonl`. It applies the v1 reader rule to `WORKING.jsonl`. Each answer carries a `view` block that names the source `HEAD`, the graph commit, and the state of the working delta.
- The server is read-only for the graph repository. It never takes the graph lock, never writes a ref, an object, a note, or `WORKING.jsonl`, and never runs the hook logic.
- Add an index store interface (`IndexStore`). An index store holds the materialized fold of one graph commit for each graph worktree (a slot). A store is a cache that the server can rebuild from the graph repository at any time. It is never committed and never pushed.
- Add two index store backends: `memory` (no persistence) and `sqlite` (a local file in the graph common directory).
- Add the connection interface for every backend: `StoreUrl`, `ConnectOptions`, `store::connect`, and one generic SQL backend on `sqlx` with a dialect per database. The `postgres://` URL parses now. A later change adds the Postgres dialect and the cargo feature `store-postgres`.
- Make the store interface, its queries, and the server loop async on `tokio`. The v1 hooks, watcher, and engine stay synchronous.
- Add one shared delta validator in `graph::fold`. Every store backend and the working overlay use it, so fold strictness has one owner.
- Define the seam for a vector store (`VectorStore`) and the rules that `add-embedding-store` must follow to plug into the server. This change does not implement a vector store.
- Keep the `snapshot` record kind and the `snapshots/` path reserved. This change does not write them (see design D11).

## Capabilities

### New Capabilities

- `graph-query-server`: the `giraph mcp` command, the MCP protocol subset, the view resolution, the working overlay, the seven tools, their limits, and the read-only rule.
- `graph-index-store`: the async `IndexStore` contract, the connection interface, slots and namespaces, the compare-and-set advance, the shared validator, the backend selection, the store location, and the conformance suite.

### Modified Capabilities

None. The server reads the v1 artifacts under the existing v1 rules. The watcher liveness probe uses the existing stop socket with no protocol change (design D4).

## Impact

- New modules in the `giraph` crate: `serve` (MCP server), `view` (view resolution, sync), `read` (the async read trait, the pre-state loader, and the sort adapter), `query` (tool semantics, async, no IO of its own), `query::overlay` (working overlay), and `store` (interface, connection, generic driver, backends).
- New dependencies: `tokio` (current-thread runtime), `rmcp` (MCP SDK, stdio transport), and `sqlx` with the `sqlite` feature behind the default cargo feature `store-sqlite`. Only `giraph mcp` starts a runtime.
- New files: `<graph common dir>/giraph/index/<worktree>.sqlite` (one per slot) when the `sqlite` backend is in use. They are outside every graph tree.
- New store selection by one line of configuration: the command options `--store <url>` and `--vectors <url>`, the environment variables `GIRAPH_INDEX_URL` and `GIRAPH_VECTOR_URL`, and the git config keys `giraph.indexUrl` and `giraph.vectorUrl`. Also `GIRAPH_INDEX_NAMESPACE` and `GIRAPH_MCP_DEADLINE_SECS`.
- The hooks, the watcher, `push`, and `fetch` do not change.
- `add-embedding-store` needs changes before it can merge. The design lists them in "Interaction with add-embedding-store".
- Out of scope: the vector store implementation, semantic search, a Postgres index backend, agent hooks, snapshot records in the graph repository, writes from the server, and network transports other than standard input and output.
