## 1. Design

- [x] 1.1 Write `design.md`: the workspace file, the view map, the slot per repository, and the link rule.
- [x] 1.2 Model the view map and concurrent hook advances in two repositories in TLA+ (`design.tla`, `design.cfg`). Model the `impact` walk (`walk.tla`, `walk.cfg`). Check with TLC.
- [x] 1.3 Run the design review subagent. Fold its findings into `design.md`.

## 2. Workspace

- [x] 2.1 Add the workspace file parse with path and dependency checks.
- [x] 2.2 Add `giraph mcp --workspace <file>`. Make `--workspace` with `--project` a usage error.
- [x] 2.3 Add `toml_edit` with the `parse` feature. Confirm that its four crates are on the accepted list of `about.toml`.

## 3. Query

- [x] 3.1 Split `Server::call_once` into `Server::on_view` with `ViewOpts` and `ViewCtx` (design D5). Land this step first.
- [x] 3.2 Add `serve::store_location` and the location check (design D4).
- [x] 3.3 Resolve one view per repository. Add the canonical-path checks and the default repository (design D3).
- [x] 3.4 Add the workspace schemas, the argument check, and the routing in `serve::multi` (design D6).
- [x] 3.5 Add the fan-out for `repo: "*"`, the size budget for each part, and `Multi::close`.
- [x] 3.6 Add `query::impact_seeded` with the bucketed rule, or use it if `add-branch-impact-tool` added it first (design D7).
- [x] 3.7 Add the cross-repository link rule along declared dependencies.
- [x] 3.8 Add the tests of the design test plan with the Python fixture repositories.

## 4. Docs

- [x] 4.1 Write `docs/workspace.md`. Give the `IMPORTS` limit, the start failure of one repository without `giraph init` with its exact message, and the effect of `giraph uninstall`. Update `docs/mcp-server.md`.

## 5. Verify

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 5.2 Run `openspec validate add-multi-repo-graph --strict`.
