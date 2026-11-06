## 1. Query layer

- [x] 1.1 Give `query::file_graph` a `kinds: &[EdgeKind]` parameter and pass it to `edges_from` and `edges_to` (design D1).

## 2. Tool layer

- [x] 2.1 Add `shape` and `edge_kinds` to the `file_graph` schema in `tools::list` (design D5).
- [x] 2.2 Parse `shape` into `Shape`, parse `edge_kinds` with `list_arg`, and call `query::file_graph` with the kinds (design D2, D5).
- [x] 2.3 Give `file_json` the shape and write the `names` projection: nodes as `{id, kind, name, qn, span}`, edge lists as `{count, truncated}`, deps unchanged (design D2, D3, D4).

## 3. Tests

- [x] 3.1 Update the parity helper in `crates/giraph/tests/query.rs` and add the filter-before-limit test (design D7).
- [x] 3.2 Add the default-equality, `names` shape, count-equality, and bad-argument tests in `crates/giraph/tests/serve.rs` (design D6, D7).
- [x] 3.3 Extend the `cap` test in `crates/giraph/src/serve/tools.rs` with a `count` object (design D7).

## 4. Docs

- [x] 4.1 Update the `file_graph` row in `README.md` and in `docs/mcp-server.md`; describe `shape` and `edge_kinds` in `docs/mcp-server.md`.

## 5. Verify

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 5.2 Run `openspec validate file-graph-views --strict`.
- [x] 5.3 Build a graph of this repository in a clone and call `file_graph` with `shape: names` over stdio for `crates/giraph/src/supervise.rs` and `crates/giraph/src/serve/mod.rs`. Record the size of both shapes.

Result of 5.3, on the graph of commit `c1c4853` (giraph 0.5.0), over `giraph mcp` on standard input and output. The token column is the byte count divided by four; the benchmark harness measures tokens with its own counter, so the real counts differ.

| File | Call | Bytes | Tokens (bytes / 4) | Nodes | Out edges | In edges |
|---|---|---|---|---|---|---|
| `crates/giraph/src/supervise.rs` | default | 46,373 | 11,593 | 44 | 323 | 1 |
| `crates/giraph/src/supervise.rs` | `shape: names` | 7,125 | 1,781 | 44 | 323 (count) | 1 (count) |
| `crates/giraph/src/supervise.rs` | `edge_kinds: ["CALLS", "IMPORTS"]` | 12,094 | 3,023 | 44 | 8 | 0 |
| `crates/giraph/src/serve/mod.rs` | default | 31,467 | 7,866 | 27 | 205 | 1 |
| `crates/giraph/src/serve/mod.rs` | `shape: names` | 4,273 | 1,068 | 27 | 205 (count) | 1 (count) |
| `crates/giraph/src/serve/mod.rs` | `edge_kinds: ["CALLS", "IMPORTS"]` | 8,385 | 2,096 | 27 | 13 | 0 |

The `names` shape is 6.5 times smaller for `supervise.rs` and 7.4 times smaller for `serve/mod.rs`. Both files have no deps and no CALLS edges in the graph, because Rust has no resolver; their outgoing edges are DEFINES, IMPORTS, and USAGE.
