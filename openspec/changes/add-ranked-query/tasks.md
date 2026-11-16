## 1. Design

- [ ] 1.1 Write `design.md`: the word split, the stopword list, the score tiers, the IDF weight, the walk, the budget, and the result shape.
- [ ] 1.2 Run the design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`.

## 2. Ranking

- [ ] 2.1 Add the word split and the stopword list.
- [ ] 2.2 Add the tier scores and the IDF weight, with ties by node id.
- [ ] 2.3 Add the walk and the budget.
- [ ] 2.4 Add the optional meaning seeds behind the feature `embed`.
- [ ] 2.5 Add unit tests for each step.

## 3. Tool

- [ ] 3.1 Add the MCP tool `query`.
- [ ] 3.2 Add `tests/serve.rs` tests.

## 4. Benchmark

- [ ] 4.1 Add the `query` recipe for the question type `semantic` in a binary without `embed`.
- [ ] 4.2 Run the benchmark and write `findings.md` against the last result directory.

## 5. Docs

- [ ] 5.1 Add the tool row to `README.md` and `docs/mcp-server.md`.

## 6. Verify

- [ ] 6.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 6.2 Run `openspec validate add-ranked-query --strict`.
