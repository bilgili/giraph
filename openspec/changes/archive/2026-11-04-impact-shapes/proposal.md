## Why

The agent benchmark of giraph 0.8.0 (`bench/results/giraph-2026-11-03/`) found that `impact` is the main token cost of the MCP (Model Context Protocol) server. `impact` uses 95,000 of the 150,700 giraph tokens over 49 questions, which is 63 percent. Each reached node is a full record of nine fields plus its depth, about 294 bytes. One `tests` question (q23, `SecretUrl`, depth 3) reached the limit of 1,000 nodes and returned 291 KB, about 73,000 tokens. The answer key of that question is one test file path.

Most `impact` questions ask "which files does a change reach" or "which symbols use this symbol". Neither question needs the signature, the label, the span, or the qualified name of each node. A projection of the raw answers of that run gives about 6,200 tokens for all twelve `impact` calls when the server groups the nodes by file, and 40,000 tokens with names only. The fix is a smaller answer that the agent asks for. OpenSpec change `file-graph-views` did the same for `file_graph`.

## What Changes

- `impact` gets an optional argument `shape`: `full` (today's answer, the default), `names`, or `files`.
- In the `names` shape each item is `{id, name, kind, file, depth}`.
- In the `files` shape the server groups the reached nodes by file. Each item is `{file, depth, count}`: the smallest depth of a node of that file, and the number of reached nodes in that file. The items are in order of depth, then the byte order of the file.
- The limit of 1,000 nodes applies to the walk, before the grouping. `truncated` keeps its meaning in every shape: the walk stopped before it reached every node, at the walk limit or at the cap of an edge read. The 1 MiB cap of a result can also set it.
- The JSON layer in `serve::tools` owns the projection. The query function `impact` does not change.
- A call without `shape` equals a call with `shape: full`, so a client that sends no new argument gets the same answer as today.
- The tool description tells the agent which shape to use: `files` for the paths of the affected files, `names` for the symbols.
- The benchmark harness uses `shape: files` in the giraph recipes for `impact` and `tests`, and `shape: names` in the recipes for `inherits` and `typeref`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: a new requirement "Impact shape" with the `shape` argument of `impact`.


## Impact

- `crates/giraph/src/serve/tools.rs`: the schema and the description of `impact`, the argument parsing, and `impact_json` with the shape.
- `crates/giraph/tests/serve.rs`: a test of each shape and of the unchanged default through the tool call.
- `crates/giraph/src/serve/tools.rs` unit tests: the grouping, the order, and the `truncated` flag of each shape.
- `crates/giraph/tests/query.rs`: the walk limit through the tool call in each shape.
- `README.md` and `docs/mcp-server.md`: the `impact` rows.
- `bench/run.py`: four giraph recipes.
- `bench/results/giraph-2026-11-03-shapes/`: a rerun of the queries with `findings.md`.
