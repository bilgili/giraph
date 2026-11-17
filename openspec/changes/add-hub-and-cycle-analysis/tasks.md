## 1. Design

- [x] 1.1 Write `design.md`: the score, the file graph, the symbol graph, and the order of the components.
- [x] 1.2 Run the design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md` (section "Review outcome").

## 2. Analysis

- [x] 2.0 Add `graph::analysis::Projection` and the loader `query::analysis::load` by the contract of design D2 and D3. Land this task first: `add-community-detection` and `add-orientation-report` use it.
- [x] 2.1 Add `graph::analysis::hubs` with ties by node id.
- [x] 2.2 Add `graph::analysis::file_edges` (design D2) and `graph::analysis::cycles` with Tarjan's algorithm over nodes in id order. `cycles` reads the file graph from `file_edges`.
- [x] 2.3 Add unit tests: a star graph, `file_edges`, a cycle of three files, a self-import.
- [x] 2.4 If `add-schema-and-package-nodes` has landed, add `DEPENDS_ON` and `REFERENCES` to `LOAD_KINDS` and `HUB_KINDS`, and add the `Package` hub test (design D2). Else that change does it. (Not landed in this base: `EdgeKind` has no `DependsOn` or `References`, so this change leaves the lists unchanged.)

## 3. Tools

- [x] 3.1 Add the MCP tools `hubs` and `cycles`.
- [x] 3.2 Add `tests/serve.rs` tests, with a check that `memory` and `sqlite` give the same bytes.

## 4. Docs

- [x] 4.1 Add the tool rows to `README.md` and `docs/mcp-server.md`.
- [x] 4.2 If `add-http-mcp-transport` has landed, add `hubs` and `cycles` to `crates/giraph/assets/tools.md`. If `add-agent-install` has landed, add the SKILL.md rows "what everything depends on" to `hubs` and "import cycles" to `cycles`. Else those changes add them. (Neither exists in this base: there is no `assets/tools.md` and no SKILL.md, so this change adds no row there.)

## 5. Verify

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 5.2 Run `openspec validate add-hub-and-cycle-analysis --strict`.
- [x] 5.3 Measure the time budget and the peak RSS (resident set size) of design D8 in a release build. Record the result in `design.md`.
