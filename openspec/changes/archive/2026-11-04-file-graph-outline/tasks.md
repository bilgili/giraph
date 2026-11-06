## 1. Graph model

- [x] 1.1 Add `Node::is_file_module` and `Node::short_qn` with unit tests (design D2, D8).
- [x] 1.2 Use them in `history`, `graph::changes`, and `graph::lineage`; remove `history::short_qn` (design D2).
- [x] 1.3 Add `FileGraph.module_qn`, set before the 500-item limit (design D3).

## 2. Tool layer

- [x] 2.1 Add `Outline` to the `file_graph` shape, with the schema, the descriptions, and the error message (design D1, D7).
- [x] 2.2 Write the projection (design D1, D4), with its unit test (design D8).

## 3. Tests

- [x] 3.1 Add the outline and folder tests in `crates/giraph/tests/serve.rs`, and update the two error-message assertions (design D8).
- [x] 3.2 Add the `pkg/__init__.py` test of `change_json` in `serve::tools`, the namespace test in `graph::changes`, and the package rename test in `graph::lineage` (design D8).
- [x] 3.3 Add the test of a file over 500 nodes: the names stay short when the limit cuts the list (design D3).

## 4. Docs and benchmark

- [x] 4.1 Update the `file_graph` rows in `README.md` and `docs/mcp-server.md`.
- [x] 4.2 Send `shape: "outline"` in the `members` recipe of `bench/run.py`, and update `bench/README.md`.
- [x] 4.3 Rerun the queries into `bench/results/giraph-2026-11-04-outline/` and write `findings.md`.
