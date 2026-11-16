## 1. Design

- [ ] 1.1 Write `design.md`: the workspace file, the view map, the slot per repository, and the link rule.
- [ ] 1.2 Model the view map and concurrent hook advances in two repositories in TLA+ (`design.tla`, `design.cfg`). Check with TLC.
- [ ] 1.3 Run the design review subagent. Fold its findings into `design.md`.

## 2. Workspace

- [ ] 2.1 Add the workspace file parse with path and dependency checks.
- [ ] 2.2 Add `giraph mcp --workspace <file>`.

## 3. Query

- [ ] 3.1 Resolve one view per repository and one store slot per repository.
- [ ] 3.2 Add the `repo` argument to each query tool and the fan-out for `repo: "*"`.
- [ ] 3.3 Add the cross-repository link rule along declared dependencies.
- [ ] 3.4 Add tests with two fixture repositories.

## 4. Docs

- [ ] 4.1 Write `docs/workspace.md`. Update `docs/mcp-server.md`.

## 5. Verify

- [ ] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 5.2 Run `openspec validate add-multi-repo-graph --strict`.
