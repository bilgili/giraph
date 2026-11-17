## 1. Design

- [ ] 1.1 Write `design.md`: the sections, the question templates, the size rule, and the rule for absent sections.
- [ ] 1.2 Run the design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`.

## 2. Report

- [ ] 2.1 Add the page builder with the summary section.
- [ ] 2.2 Add the hub and cycle sections when `add-hub-and-cycle-analysis` is in the build.
- [ ] 2.3 Add the community and bridge sections when `add-community-detection` is in the build.
- [ ] 2.4 Add the question templates.
- [ ] 2.5 Add `giraph report` and the MCP tool `graph_report`.
- [ ] 2.6 Add a byte test and a size test.

## 3. Docs

- [ ] 3.1 Update `README.md`, `docs/cli.md`, and `docs/mcp-server.md`.

## 4. Verify

- [ ] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 4.2 Run `openspec validate add-orientation-report --strict`.
