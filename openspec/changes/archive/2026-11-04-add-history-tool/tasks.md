## 1. Core

- [x] 1.1 Add `history::diff` and make `history::compare` call it (design D1).
- [x] 1.2 Add `repo::read::walk_order`, `GraphRepo::commit_subjects`, `GraphRepo::delta_blobs`, and `sync::accepted_tags` (design D1, D7).
- [x] 1.3 Add `history::walk`: the base recurrence, the prefilter, the cancel flag, the item rules, moves and renames, the order, and the limit (design D2 to D7).

## 2. Tool layer

- [x] 2.1 Add the `history` schema, the argument parse, and the JSON in `serve::tools` (design D5, D6).
- [x] 2.2 Send `commit_changes` and `history` to their methods in one `match` in `serve::Server::call`; run `history` on the blocking pool with a cancel guard (design D1, D4).

## 3. Tests

- [x] 3.1 Add the repository test in `crates/giraph/tests/serve.rs` and the recurrence unit test in `crates/giraph/src/history.rs` (design D8).

## 4. Docs

- [x] 4.1 Add the `history` row to `README.md` and `docs/mcp-server.md`.

## 5. Verify

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 5.2 Run `openspec validate add-history-tool --strict`.

## 6. Benchmark

- [x] 6.1 In `bench/run.py`, the giraph recipes call `history`: `history` with `name` and `path`; `first` with `name`, `change: ["added"]`, and `order: "oldest"`; `removed` with `name` and `change: ["removed"]`; `renamed` with `path` and `change: ["renamed"]`. Update `bench/README.md`.
- [x] 6.4 Audit the keys of q34 to q36 against the function text at each key commit; leave out the commits that do not change the function, with a `note`, and state the rule in the corpus header.
- [x] 6.2 Rerun the queries with `--skip-setup` into `bench/results/giraph-2026-11-04-history/`, and record the wall time of each `history` call.
- [x] 6.3 Write `findings.md` against `bench/results/giraph-2026-11-04-compact/`. The hits must not drop.

## 7. Archive

- [ ] 7.1 Archive `compact-answers` before this change: both modify "View resolution" and "Query tools".
