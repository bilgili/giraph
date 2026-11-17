## 1. Design

- [x] 1.1 Write `design.md`: the input graph, the algorithm, the seed, the label rule, the cohesion score, the bridge score, and the cache key.
- [x] 1.2 Run the design review subagent. Record "no TLA+ model" for the pure algorithm with a reason, or model the cache write. Fold the findings into `design.md`. Done: `design.tla` models the memo and the gate (design "Review outcome").

## 2. Algorithm

- [x] 2.1 Add `graph::community::detect` over `graph::analysis::Projection` (task 2.0 of `add-hub-and-cycle-analysis`), with id order, integer gains, and no random choice (design D2, D3).
- [x] 2.2 Add the label rule with the suffix for equal labels, and the cohesion score (design D4).
- [x] 2.3 Add the bridge rule.
- [x] 2.4 Add a test that runs `detect` twice and in two processes and compares bytes.

## 3. Query

- [x] 3.1 Add the memo of `Communities` per graph commit in `Server`, the compute gate, and the committed-only route with `view.working` `ignored` (design D6, D7). Take the gate before `read_at`, and move the owned guard into `spawn_blocking`. Key the memo by the `graph_rev` that `read_at` pinned. Do not add a store table until a measurement of D9 fails the budget.
- [ ] 3.1a When `add-multi-repo-graph` lands, move the committed-only route of `call_once` into `on_view` by design D6. The contract is in `add-multi-repo-graph` D5: `committed_only`, the gate step before `read_at` and again on the retry, `&Base`, and the guard argument of the op. Until then, the route is in `call_once` (design "Implementation notes").
- [x] 3.2 Add the MCP tools `communities`, `get_community`, and `bridges`.
- [x] 3.3 Add `tests/serve.rs` tests on a fixture with two clear clusters.

## 4. Docs

- [x] 4.1 Add the tool rows to `README.md` and `docs/mcp-server.md`. Add the `working` value `ignored` to "The view block" of `docs/mcp-server.md`.
- [x] 4.2 If `add-http-mcp-transport` has landed, add the three tools to `crates/giraph/assets/tools.md`. If `add-agent-install` has landed, add the SKILL.md row "parts of the code" to `communities`. Else those changes add them.

## 5. Verify

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 5.2 Run `openspec validate add-community-detection --strict`.
- [x] 5.3 Measure the budget and the load line of design D9 in a release build, and the cold `giraph q communities` time. Record the result in `design.md`.
- [ ] 5.4 Measure the load line of design D9 (the store read of the loader) on `bench-python-corpus`, with `sqlite:` and with Postgres. Measure `d9_measure` with the pass cap of D3 again on an idle machine. Record the results in `design.md`. Do this before the decision on the upgrade path of D7 closes.
