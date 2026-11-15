## Why

A benchmark of giraph 1.0.1 on the Python repository `skinny` ran 20 agent tasks through the Model Context Protocol (MCP) server and through `git grep` and file reads. giraph used fewer tokens in 4 tasks and more in 15. The graph content explains a part of that. The answer format and the tool interface explain the rest:

1. **Node ids are half of an answer.** A 32-character hex id is about 35 tokens. In the `names` shape of `callers`, the ids are 52 percent of the tokens.
2. **Each question needs two calls.** `callers`, `callees`, and `impact` take only `id`, so a `search_nodes` call comes first.
3. **A `names` hit does not say which symbol it is.** Four hits of one answer have the name `__init__`, two of them in one file. No hit has a line.
4. **`deps` ignores the shape.** The outline of `renderer.py` is 15,470 tokens; 77 percent are 500 dependency rows, and one of them names a file of the repository. The imports of `headless.py` cost 3,922 tokens, against 237 for `grep`. A resolved import shows a hex id and no path.
5. **An unknown argument is silent.** A call with `match: "exact"` (the name is `mode`) ran a substring search and returned 4,000 tokens with no error.
6. **`mode: "exact"` with no `field` finds no bare name.** The default field is `qn`. The specification says "match on `qn` or `name`".
7. **The import path of a symbol finds nothing.** The qualified name (QN) is `src.skinny.gfx.resources.Buffer`. `skinny.gfx.resources.Buffer` gives no node in any mode.
8. **Search has no total, and data files fill it.** A cut list has 50 items and no count. 28 percent of the nodes of `skinny` come from JSON, YAML, and Markdown files.
9. **`history` gives a commit id only.** An agent needs a `git log` call for the subject and the date.

## What Changes

- **BREAKING**: a tool call with an argument that the tool does not define is a tool error that names the argument and the valid arguments.
- `callers`, `callees`, and `impact` accept a node reference in place of `id`: `qn` with the optional `file`, `kind`, and `line`, or `file` with `kind` `Module` or `File`. A QN matches exactly, or as a suffix at a `.` boundary.
- **BREAKING**: `search_nodes` with no `field` matches the query against `qn` and against `name`.
- `search_nodes`, `callers`, `callees`, and `impact` get the shape `brief`: hits grouped by file, each hit as the name inside the file and its first line, with no id.
- **BREAKING**: `file_graph` gives `deps` as a count in the shapes `names`, `edges`, and `outline`. In the `edges` shape an edge to or from a node carries the path of the file of that node.
- **BREAKING**: `search_nodes` returns the nodes whose name equals the query first, then the nodes whose name starts with it, then the other matches. A cut result carries `total`. With no `kinds` and no `file_prefix`, the result has no node of a data file unless `include_data` is true.
- The `history` result carries `commits`: the subject and the date of each commit of the page.
- The index store keeps the language row of each node. Its node reads and its name-targeted edge read accept a language filter, and it gets a count read. The store schema version goes up, so the server builds each store again.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: six new requirements ("Strict tool arguments", "Node reference by qualified name", "Search field default", "Brief shape", "Search order, total, and data files", "Commit subjects in history") and three modified requirements ("Lookup and hit shapes", "Impact shape", "File graph arguments").
- `graph-index-store`: "Store contract" (the language of a node row, the language filter, the count read).
- `code-graph-engine`: a new requirement "Data rows".

## Impact

- `crates/giraph`: `src/serve/mod.rs` (the argument check in `Server::call`), `src/serve/tools.rs` (the node reference, the shapes, the schemas, the descriptions), `src/query/mod.rs` (the reference rule, the `brief` projection), `src/read.rs` (`NodeQuery`, the order key, `count_nodes`, the language filter), `src/store/` (both backends, the schema version, `conformance.rs`), `src/query/overlay.rs` (the new reads), `src/repo/read.rs` and `src/history.rs` (the subject and the date), `tests/query.rs`, `tests/serve.rs`, `tests/store_conformance.rs`.
- `crates/gg-extract`: `src/plugin.rs` (the table of data rows).
- `docs/mcp-server.md`, `README.md`, `CHANGELOG.md`.
- No change of the graph format and no change of the engine fingerprint.
- The benchmark recipes do not change here. The change `bench-python-corpus` moves them to the new arguments. The change `unproven-match-scope` uses the language filter of the edge read and lands after this change.
