## 0. Gate

- [x] 0.1 Confirm with the user that the change is still needed beside Hindsight and claude-mem.

## 1. Design

- [x] 1.1 Write `design.md`: the file format, the atomic append, the stale rule, and the exception to the read-only rule of the server.
- [x] 1.2 Run the design review subagent. Model two concurrent appends in TLA+ (`design.tla`). Fold its findings into `design.md`.

## 2. Tools

- [ ] 2.1 Add the append with one write call per record, a leading and a trailing newline, and a `Finding` struct in the D3 key order.
- [ ] 2.2 Add the MCP tools `record_finding` and `findings`. Append in `Server::call` after the retry. List `record_finding` only with `Writes::Local`.
- [ ] 2.3 Add the `findings` field to `get_node`.
- [ ] 2.4 Add tests: two servers append at the same time, a torn record, one line after a corrupt retry, `Writes::No`, a stale node, a deleted file.

## 3. Docs

- [ ] 3.1 Update `docs/mcp-server.md`.

## 4. Verify

- [ ] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 4.2 Run `openspec validate add-work-memory --strict`.
