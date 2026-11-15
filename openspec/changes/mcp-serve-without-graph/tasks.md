## 1. Session

- [ ] 1.1 Add `serve::Session` with `tools()`, `call()`, and `close()` and the `OnceCell` of the server; make `protocol::run` take a `Session` (design D1).
- [ ] 1.2 Parse the flags and the store URL in `src/main.rs` before the session; build a closed session for each error of `marker::open` (design D1).
- [ ] 1.3 Make `serve::open(source, flag)` return an open session (design D1).
- [ ] 1.4 Implement the open of `Session::call`: `get_or_try_init`, the detached task, the blocking pool for the synchronous parts, and the error text (design D2).
- [ ] 1.5 Give the tool list of design D3 while closed, and pass no vector store to a late open.
- [ ] 1.6 Write the log lines of design D4, and add the pause seam of the open under the feature `test-seams`.

## 2. Tests and documents

- [ ] 2.1 Add the six tests of design D5 to `crates/giraph/tests/serve.rs`.
- [ ] 2.2 Update `docs/mcp-server.md` and the section "The MCP server" of `README.md`.

## 3. Verify

- [ ] 3.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 3.2 Run `sany` and `tlc` on `design.tla` with `design.cfg`.
- [ ] 3.3 Run `openspec validate mcp-serve-without-graph --strict`.
