## 1. View block

- [x] 1.1 Give `view_block` a `full` flag, and pass `name == "graph_status"` from `call_once` (design D4).

## 2. Tool layer

- [x] 2.1 Add `Edges` to the `file_graph` shape, with the schema and the description (design D1).
- [x] 2.2 Add `shape` to `search_nodes` with the `names` projection (design D2).
- [x] 2.3 Add `shape` to `callers` and `callees` with the `names` projection, and a unit test of the hits without a node (design D3, D7).
- [x] 2.4 Update the descriptions: what each shape returns, and that `CALLS` is proven and `USAGE` unproven (design D3, D5).

## 3. Tests

- [x] 3.1 Add the shape, default, and bad-argument tests in `crates/giraph/tests/serve.rs` (design D7).
- [x] 3.2 Add the compact-view tests: exact, untagged `HEAD`, and an alias tag. The existing reads of `view.store` and `view.slot` already go through `graph_status` (design D7).
- [x] 3.3 Check `crates/giraph/tests/embed.rs`: its read of `view.source_head` stays valid (design D7).

## 4. Docs

- [x] 4.1 Update the tool rows and the `view` block in `README.md` and `docs/mcp-server.md`; name the breaking change of the `view` block.

## 5. Verify

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 5.2 Run `openspec validate compact-answers --strict`.

## 6. Benchmark

- [x] 6.1 In `bench/run.py`, send `shape: "edges"` for `deps`, `shape: "names"` to `search_nodes` in `define` and in the start-node lookup, and `shape: "names"` for `callers`, `callees`, and `at_rev`; update `bench/README.md`.
- [x] 6.2 Rerun the queries with `--skip-setup` on the setup of `bench/results/giraph-2026-11-03/` into `bench/results/giraph-2026-11-04-compact/`.
- [x] 6.3 Write `findings.md`: hits and tokens per question against the recipes of `main` at `4886634` (0.9.0) (the rows of `bench/results/giraph-2026-11-03-shapes/`, and of `bench/results/giraph-2026-11-03-commit-changes/` for q31 to q33). The hits must not drop.
