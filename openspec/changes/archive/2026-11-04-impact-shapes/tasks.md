## 1. Tool layer

- [x] 1.1 Add `shape` to the `impact` schema in `tools::list` and extend the description (design D5).
- [x] 1.2 Parse `shape` into `ImpactShape` and give `impact_json` the shape (design D1).
- [x] 1.3 Write the `names` projection (design D2) and the `files` grouping (design D3).

## 2. Tests

- [x] 2.1 Add the unit test of the grouping, the order, and `truncated` in each shape in `crates/giraph/src/serve/tools.rs` (design D7).
- [x] 2.2 Add the default-equality, `names`, `files`, and bad-argument tests in `crates/giraph/tests/serve.rs` (design D6, D7).
- [x] 2.3 Add the walk-limit test through `serve::tools::call` in each shape in `crates/giraph/tests/query.rs` (design D7).

## 3. Docs

- [x] 3.1 Update the `impact` row in `README.md`, in `docs/mcp-server.md`, and the recipe table in `bench/README.md`.

## 4. Verify

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 4.2 Run `openspec validate impact-shapes --strict`.

## 5. Benchmark recipes

- [x] 5.1 In `bench/run.py`, pass `shape="files"` in the giraph recipes for `impact` and `tests`, and `shape="names"` in the recipes for `inherits` and `typeref`.

## 6. Benchmark run

- [x] 6.1 Rerun the queries with `--skip-setup` on the setup of `bench/results/giraph-2026-11-03/`, with the binary of this change, into `bench/results/giraph-2026-11-03-shapes/`.
- [x] 6.2 Write `findings.md`: hits and tokens per question against `bench/results/giraph-2026-11-03/`. The hits must not drop.
