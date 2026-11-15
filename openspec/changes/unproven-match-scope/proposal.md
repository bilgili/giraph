## Why

`callers` and `impact` with `include_unproven` match an edge by name: the text after the last `.` of its `to_name` equals the name of the node. The match reads no other fact. Two results of giraph 1.0.1 show the cost:

1. **A match crosses languages.** In a probe repository with nine languages, `callers` of the C++ method `Widget::bump` lists call sites in Java, JavaScript, Kotlin, Python, Rust, and TypeScript. The implementors of the Go interface `Shape` are four `Widget` classes of other languages. The Python repository `skinny` also holds Slang and JavaScript files.
2. **A shared name is silent.** `skinny` defines `select_backend` in `backend_select.py` and in `gfx/__init__.py`. The same 8 `USAGE` edges are in the answer for each node. For the second node all 8 are wrong, and the answer does not say that the name has two definitions.

## What Changes

- Each language row belongs to a language family. `gg-extract` owns the table.
- An unproven edge matches a node only when the file of its source node and the file of the target node are in the same family. The index store applies the rule in its read, so `limit` and `truncated` stay exact.
- `callers` and `impact` get the argument `cross_language` (default `false`). With `true`, the family rule does not apply.
- `impact` reads the unproven edges of one depth in one batch, with one edge budget for the call.
- An answer with unproven matches carries `same_name`: the number of other nodes of the view that have the name and a kind of the same class in the same family. The field is absent when the number is 0.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: "Query tools" (the family rule of `callers` and `impact`, the argument `cross_language`), and a new requirement "Shared names in an unproven answer".
- `code-graph-engine`: a new requirement "Language families".

## Impact

- `crates/gg-extract`: `src/plugin.rs` (the family table and `LanguagePlugin::family`).
- `crates/giraph`: `src/query/mod.rs` (`unproven_to`, the batch of `impact`, `same_name`), `src/serve/tools.rs` (the argument, the schema, the descriptions), `tests/query.rs`.
- `docs/mcp-server.md`.
- No change of the graph format and no change of the engine fingerprint.
- This change lands after `query-answer-economy`. That change gives the node rows of the index store their language and gives `edges_to_last` its language sets.
