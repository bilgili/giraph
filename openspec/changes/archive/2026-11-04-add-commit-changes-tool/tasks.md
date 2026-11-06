## 1. Graph layer

- [x] 1.1 Add `graph::changes` with `between(pre, post)` and the D3 rule (design D1, D3).
- [x] 1.2 Add the D8 unit tests of `graph::changes`.

## 2. Resolution

- [x] 2.1 Add `repo::read::parents(dir, commit)` and move the base rule of `ensure_tag` into `sync::tagged_base` (design D1).
- [x] 2.2 Add `history::commit_changes(repo, cache, rev, path, limit)` with the D2 steps and the D7 cache use; recover the cache lock from poisoning.

## 3. Tool layer

- [x] 3.1 Add the `commit_changes` schema to `tools::list` and the JSON shape of D5 (design D5, D6).
- [x] 3.2 Run the tool in `Server::call_once` on the blocking pool, before the store and overlay steps (design D1).
- [x] 3.3 Add the `tests/serve.rs` tests of design D8.

## 4. Docs

- [x] 4.1 Add the `commit_changes` row to `README.md` and `docs/mcp-server.md`.

## 5. Benchmark

- [x] 5.1 Change the giraph `commit` recipe in `bench/run.py` to one `commit_changes` call; update `bench/README.md`.
- [x] 5.2 Build a release binary with `--features embed`, run the benchmark into `bench/results/giraph-2026-11-03-commit-changes/`, and write `findings.md` against `bench/results/giraph-2026-11-03/`.

## 6. Verify

- [x] 6.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 6.2 Run `openspec validate add-commit-changes-tool --strict`.
