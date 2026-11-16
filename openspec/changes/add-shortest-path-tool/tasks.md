## 1. Design

- [ ] 1.1 Write `design.md`: the search, the tie rule, the unproven step, and the visit limit.
- [ ] 1.2 Run the design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`.

## 2. Tool

- [ ] 2.1 Add `query::path` with neighbours in node id order.
- [ ] 2.2 Add the unproven step by the name rule of `callers`.
- [ ] 2.3 Add the MCP tool `path`.
- [ ] 2.4 Add tests: two equal paths, no path, an unproven hop, the visit limit.

## 3. Docs

- [ ] 3.1 Add the tool row to `README.md` and `docs/mcp-server.md`.

## 4. Verify

- [ ] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 4.2 Run `openspec validate add-shortest-path-tool --strict`.
