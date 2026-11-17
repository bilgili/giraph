## 1. Design

- [ ] 1.1 Write `design.md`: the merge base rule, the two folds, the walk, and the result shape.
- [ ] 1.2 Run the design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`.

## 2. Tool

- [ ] 2.1 Add `repo::read::merge_base`.
- [ ] 2.2 Add the comparison of the merge base and `head` through the fold cache.
- [ ] 2.3 Run the reverse walk for each changed and removed node in the fold of the merge base.
- [ ] 2.4 Add the MCP tool `branch_impact` with `shape` `files` and `names`.
- [ ] 2.5 Add `tests/serve.rs` tests with a fixture branch.

## 3. Docs

- [ ] 3.1 Add the tool row to `README.md` and `docs/mcp-server.md`.

## 4. Verify

- [ ] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 4.2 Run `openspec validate add-branch-impact-tool --strict`.
