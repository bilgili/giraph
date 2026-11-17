## 1. Design

- [ ] 1.1 Write `design.md`: the input graph, the algorithm, the seed, the label rule, the cohesion score, the bridge score, and the cache key.
- [ ] 1.2 Run the design review subagent. Record "no TLA+ model" for the pure algorithm with a reason, or model the cache write. Fold the findings into `design.md`.

## 2. Algorithm

- [ ] 2.1 Add `graph::community::detect` with a fixed seed and id order.
- [ ] 2.2 Add the label rule and the cohesion score.
- [ ] 2.3 Add the bridge rule.
- [ ] 2.4 Add a test that runs `detect` twice and in two processes and compares bytes.

## 3. Query

- [ ] 3.1 Add the derived table in the index store.
- [ ] 3.2 Add the MCP tools `communities`, `get_community`, and `bridges`.
- [ ] 3.3 Add `tests/serve.rs` tests on a fixture with two clear clusters.

## 4. Docs

- [ ] 4.1 Add the tool rows to `README.md` and `docs/mcp-server.md`.

## 5. Verify

- [ ] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 5.2 Run `openspec validate add-community-detection --strict`.
