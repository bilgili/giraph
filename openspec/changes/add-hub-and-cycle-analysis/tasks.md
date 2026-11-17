## 1. Design

- [ ] 1.1 Write `design.md`: the score, the file graph, the symbol graph, and the order of the components.
- [ ] 1.2 Run the design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`.

## 2. Analysis

- [ ] 2.1 Add `graph::analysis::hubs` with ties by node id.
- [ ] 2.2 Add `graph::analysis::cycles` with Tarjan's algorithm over nodes in id order.
- [ ] 2.3 Add unit tests: a star graph, a cycle of three files, a self-import.

## 3. Tools

- [ ] 3.1 Add the MCP tools `hubs` and `cycles`.
- [ ] 3.2 Add `tests/serve.rs` tests, with a check that `memory` and `sqlite` give the same bytes.

## 4. Docs

- [ ] 4.1 Add the tool rows to `README.md` and `docs/mcp-server.md`.

## 5. Verify

- [ ] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 5.2 Run `openspec validate add-hub-and-cycle-analysis --strict`.
