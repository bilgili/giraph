## Why

The agent benchmark of giraph 0.5.0 (`bench/results/giraph-2026-11-01/` on the branch `add-benchmark-harness`) found that `file_graph` is the main token cost of the MCP server. The tool returns every node of a file with all of its fields, plus every outgoing edge, every incoming edge, and every dep. Each list has a limit of 500 items. One node costs about 820 bytes and carries about 4.7 edges. A question "which members does this file have" costs about 10,300 tokens; GitNexus answers the same question with names only in 317 tokens. A question "what does this file depend on" costs up to 7,900 tokens. Over the 340 Rust files of this repository, the median answer is 875 tokens for a file under 100 lines, 3,400 tokens for 100 to 300 lines, 7,500 tokens for 300 to 800 lines, and 16,000 tokens above 800 lines.

The cost is in the response shape, not in the storage. Every tool answers from the index store, not from the delta files, so a split of the delta files by type would not change a single answer. The fix is a smaller answer that the agent asks for.

## What Changes

- `file_graph` gets an optional argument `shape`: `full` (today's answer, the default) or `names`. In the `names` shape each node is `{id, kind, name, qn, span}`, each edge list is its count, and the deps stay. The argument is not named `view`, because every result already has a `view` block that names the graph commit.
- `file_graph` gets an optional argument `edge_kinds`: a list of edge kinds that filters `out_edges` and `in_edges`. An absent or empty list means every kind. The filter applies in both shapes.
- The query function `file_graph` takes the edge kinds and passes them to the primitive reads. The JSON layer owns the `names` projection.
- The 500-item limit of each list and the 1 MiB cap of each result keep working in both shapes.
- A call with only `path` equals a call with `shape: full` and `edge_kinds: []`, so a client that sends neither argument gets the same answer as today.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: a new requirement "File graph arguments" with the `shape` and `edge_kinds` arguments of `file_graph`.

## Impact

- `crates/giraph/src/query/mod.rs`: `file_graph` takes `kinds: &[EdgeKind]`.
- `crates/giraph/src/serve/tools.rs`: the schema of `file_graph`, the argument parsing, and `file_json` with the shape.
- `crates/giraph/tests/query.rs`: the signature change in the backend parity test, and a test of the kind filter.
- `crates/giraph/tests/serve.rs`: a test of the `names` shape and of the unchanged default through the tool call.
- `README.md` and `docs/mcp-server.md`: the `file_graph` rows.
- The benchmark harness on the branch `add-benchmark-harness` is not part of this change. Its `members` and `deps` recipes can pass `shape: names` later.
