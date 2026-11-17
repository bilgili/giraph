## 1. Design

- [x] 1.1 Write `design.md`: the word split, the stopword list, the score tiers, the IDF weight, the walk, the budget, and the result shape.
- [x] 1.2 Run the design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`.

## 2. Ranking

- [x] 2.1 Add the word split and the stopword list.
- [x] 2.2 Add the tier scores and the IDF weight, with ties by node id.
- [x] 2.3 Add the walk and the budget.
- [x] 2.4 Add the optional meaning seeds behind the feature `embed`. Extend the `applied` condition of `call_once` to the name `query`.
- [x] 2.5 Add unit tests for each step.

## 3. Tool

- [x] 3.1 Add the MCP tool `query`.
- [x] 3.2 Add `tests/serve.rs` tests.

## 4. Benchmark

- [x] 4.1 Add the `query` recipe for the question type `semantic` in a binary without `embed`. Detect the build by `semantic_search` in the tool list.
- [ ] 4.2 Run the benchmark and write `findings.md` against the last result directory. Record the time of the variant reads and of `counts()`.

## 5. Docs

- [x] 5.1 Add the tool row to `README.md` and `docs/mcp-server.md`.

## 6. Verify

- [x] 6.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 6.2 Run `openspec validate add-ranked-query --strict`.
