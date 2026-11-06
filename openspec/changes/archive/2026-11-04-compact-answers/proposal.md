## Why

After OpenSpec change `impact-shapes`, the agent benchmark (`bench/results/giraph-2026-11-03-shapes/`) uses 63,840 giraph tokens over 49 questions. Four parts of the MCP (Model Context Protocol) answers carry fields that the agent does not read:

- The `deps` recipe calls `file_graph` with `edge_kinds` and gets every node of the file in full. The nodes are 30,384 bytes of the 33,500 bytes of all `file_graph` answers. The `deps` answer is in the edges and the deps.
- Each tool result carries a `view` block of eight fields, about 254 bytes. Over 57 MCP answers that is 14,478 bytes, about 3,600 tokens. The fields `graph_rev`, `store`, and `slot` are diagnostics, and `graph_source` matters to the agent only when `exact` is false.
- `callers` and `callees` give each hit as the full edge plus the full node: 16,148 bytes. The agent reads the kind, the name, and the file.
- `search_nodes` gives each node with nine fields: 8,005 bytes. A lookup needs `id`, `kind`, `name`, `qn`, `file`, and `span`.

A projection from the raw answers of that run saves about 10,000 tokens, which is 16 percent of the giraph tokens.

## What Changes

- `file_graph` gets a third shape `edges`. In the `edges` shape `nodes` is `{count, truncated}`, and `out_edges`, `in_edges`, and `deps` are as in the `full` shape.
- `search_nodes` gets an optional `shape`: `full` (the default) or `names`. In the `names` shape each node is `{id, kind, name, qn, file, span}`.
- `callers` and `callees` get an optional `shape`: `full` (the default) or `names`. In the `names` shape each hit holds `kind` (the edge kind) and the other end of the edge: `{id, name, file}` of its node, or `from` or `to` when it has no node, plus `to_name` when the edge targets a name.
- **BREAKING**: every tool result except `graph_status` and `commit_changes` carries a compact `view` block: `source_head`, `exact`, `working`, and `engine_match`, plus `graph_source` when `exact` is false. `graph_status` keeps the full `view` block of eight fields.
- The benchmark recipes send the new shapes: `deps` sends `shape: "edges"`; `define` and the start-node lookups send `shape: "names"` to `search_nodes`; `callers`, `callees`, and `at_rev` send `shape: "names"`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-index-store`: "Backends and selection" names `graph_status` in the scenarios that read `view.store`.
- `graph-query-server`: "View resolution" (the compact `view` block), "Query tools" (`strength` in the `full` shape), "File graph arguments" (the `edges` shape), and a new requirement "Lookup and hit shapes" for `search_nodes`, `callers`, and `callees`.

## Impact

- `crates/giraph/src/serve/mod.rs`: `view_block` takes a `full` flag; `call_once` sets it for `graph_status` only.
- `crates/giraph/src/serve/tools.rs`: the schemas and descriptions, the `shape` parsing of four tools, and the projections.
- `crates/giraph/tests/serve.rs`, `crates/giraph/src/serve/tools.rs`: tests of each shape and of the compact view. `crates/giraph/tests/embed.rs` needs no change.
- `README.md`, `docs/mcp-server.md`: the tool rows and the `view` block.
- `bench/run.py`, `bench/README.md`: the recipes.
- `bench/results/giraph-2026-11-04-compact/`: a rerun of the queries with `findings.md`.
