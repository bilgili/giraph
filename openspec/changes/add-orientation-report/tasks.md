## 1. Design

- [x] 1.1 Write `design.md`: the sections, the question templates, the size rule, and the rule for absent sections.
- [x] 1.2 Run the design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`. Done: `design.tla` models the parity of the tool and the command (design "Review outcome").

## 2. Report

- [ ] 2.1 Add `report::inputs` and `report::page` with the head and the Summary section (design D1, D3). Start after task 2.0 of `add-hub-and-cycle-analysis`.
- [ ] 2.2 Add the Hubs and Cycles sections over `graph::analysis`.
- [ ] 2.3 Add the Communities and Bridges sections over `graph::community` (after its task 2.3).
- [ ] 2.4 Add the question templates of design D4 (template 3 reads `graph::analysis::file_edges`), the cell rule with the control-character map, and the size guard of design D5.
- [ ] 2.5 Add `giraph report` (design D6) and the MCP tool `graph_report` in `COMMITTED_ONLY` (design D7, after task 3.1 of `add-community-detection`). Add `page` to the memo entry, and pass the `Arc<Projection>` of the report to `Server::communities`. If `add-graph-exports` has landed, move the rev steps into the shared helper of design D6.
- [ ] 2.6 Add the byte test, the empty-graph test, the size test, the cell test, the memo test, and both parity tests of the design test plan.

## 3. Docs

- [ ] 3.1 Update `README.md`, `docs/cli.md`, and `docs/mcp-server.md`. In `docs/cli.md`, state that `giraph report` accepts only the tag of the rev, and that `giraph q graph_report` uses the ancestor fallback of the view.
- [ ] 3.2 If `add-http-mcp-transport` has landed, add `graph_report` to `crates/giraph/assets/tools.md`. If `add-agent-install` has landed, add the SKILL.md row "map of an unknown repository" to `graph_report`. Else those changes add them.

## 4. Verify

- [ ] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 4.2 Run `openspec validate add-orientation-report --strict`.
