## 1. Design

- [x] 1.1 Write `design.md`: the transport, the token rule, the bind rule, the project registry, the view cache, and the resources.
- [x] 1.2 Write a threat model for the open port. Name each trust boundary.
- [x] 1.3 Model the session lifecycle and the view cache eviction in TLA+ (`design.tla`, `design.cfg`), or record the reason for no model. Check with TLC.
- [x] 1.4 Run the Opus design review subagent. Fold its findings into `design.md`.

## 2. Transport

- [ ] 2.1 Add `giraph mcp --http <addr>` with the path `/mcp`.
- [ ] 2.2 Add the token check, the token rule for every start, `--allowed-host`, and the removal of `GIRAPH_MCP_TOKEN` from the environment.
- [ ] 2.3 Add the header read timeout, the idle limit, `Connection: close`, and the stateless mode (design D2).
- [ ] 2.4 Add tests: no token, wrong token, start without a token, 64 idle connections, the deadline and the cancel over HTTP, no token in a git child.

## 3. Projects and resources

- [ ] 3.1 Add `--project` and the `project` argument, required with two or more projects.
- [ ] 3.2 Add the view cache with the limit of 8 and the revive of a live evicted entry (design D5).
- [ ] 3.3 Add `resources/list` and `resources/read` for `giraph://status` and `giraph://tools`, and `giraph://report` when `graph_report` exists.
- [ ] 3.4 Run `marker::open` of `Session::start` on the blocking pool. Add the test: a ping during a project open.

## 4. Docs

- [ ] 4.1 Update `docs/mcp-server.md` and `docs/cli.md`. Show one reverse proxy configuration with `--allowed-host`. Name the memory ceiling.

## 5. Verify

- [ ] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 5.2 Run `openspec validate add-http-mcp-transport --strict`.
