## 1. Design

- [ ] 1.1 Write `design.md`: the kinds, the codec bytes, the heading path rule, the marker list, the target rule of `ANNOTATES`, and `get_text`.
- [ ] 1.2 Run the Opus design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`.

## 2. Model

- [ ] 2.1 Add `Section`, `Note`, and `ANNOTATES` to the model, the codec, both store backends, and the conformance suite.

## 3. Extraction

- [ ] 3.1 Emit `Section` nodes from the Markdown and RST rows. Remove the AC-17 pending pair `markdown Class`.
- [ ] 3.2 Add the comment scan with the marker list.
- [ ] 3.3 Add the target rule of `ANNOTATES`.
- [ ] 3.4 Add fixtures per language family and a "fold equals full index" test.

## 4. Tool

- [ ] 4.1 Add the MCP tool `get_text` with `max_chars`.
- [ ] 4.2 Add `tests/serve.rs` tests.

## 5. Docs

- [ ] 5.1 Update `README.md`, `docs/port-status.md`, and `docs/mcp-server.md`.

## 6. Verify

- [ ] 6.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 6.2 Run `openspec validate add-rationale-and-section-nodes --strict`.
