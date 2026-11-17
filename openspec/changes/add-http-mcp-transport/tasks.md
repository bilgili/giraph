## 1. Design

- [ ] 1.1 Write `design.md`: the transport, the token rule, the bind rule, the project registry, the view cache, and the resources.
- [ ] 1.2 Write a threat model for the open port. Name each trust boundary.
- [ ] 1.3 Model the session lifecycle and the view cache eviction in TLA+ (`design.tla`, `design.cfg`), or record the reason for no model. Check with TLC.
- [ ] 1.4 Run the Opus design review subagent. Fold its findings into `design.md`.

## 2. Transport

- [ ] 2.1 Add `giraph mcp --http <addr>` with the path `/mcp`.
- [ ] 2.2 Add the token check and the bind rule.
- [ ] 2.3 Add tests: no token, wrong token, non-loopback bind without a token.

## 3. Projects and resources

- [ ] 3.1 Add `--project` and the `project` argument.
- [ ] 3.2 Add the view cache with the limit of 8.
- [ ] 3.3 Add `resources/list` and `resources/read` for `giraph://status` and `giraph://tools`.

## 4. Docs

- [ ] 4.1 Update `docs/mcp-server.md` and `docs/cli.md`.

## 5. Verify

- [ ] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 5.2 Run `openspec validate add-http-mcp-transport --strict`.
