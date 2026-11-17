## 1. Design

- [x] 1.1 Write `design.md`: the merge base rule, the two folds, the walk, and the result shape.
- [x] 1.2 Run the design review subagent. Model the fold cache lock in TLA+ (`design.tla`). Fold its findings into `design.md`.

## 2. Tool

- [x] 2.1 Add `repo::read::merge_base`, with `None` for exit 1 and the shallow-clone text.
- [x] 2.2 Add `Server::apart` and the `Stop` guard. Move `commit_changes` to `Server::apart`.
- [x] 2.3 Add the comparison of the merge base and `head`, and the fold of `base`, through `Server::apart`.
- [x] 2.4 Map the changed and removed nodes to the fold of `base`, and run the reverse walk there, with `READS`.
- [x] 2.5 Add the MCP tool `branch_impact` with `shape` `files` and `names`.
- [x] 2.6 Add `tests/serve.rs` tests with a fixture branch.

## 3. Docs

- [x] 3.1 Add the tool row to `README.md` and `docs/mcp-server.md`.

## 4. Verify

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 4.2 Run `openspec validate add-branch-impact-tool --strict`.
