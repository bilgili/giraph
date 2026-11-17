## 1. Design

- [ ] 1.1 Write `design.md`: the kinds, the codec bytes, the heading path rule, the marker list, the target rule of `ANNOTATES`, and `get_text`.
- [x] 1.2 Run the Opus design review subagent with the TLA+ model `design.tla` and `design.cfg`. Fold its findings into `design.md` (section "Review outcome").

## 2. Model

- [ ] 2.1 Add `Section`, `Note`, and `ANNOTATES` to the model, the codec, both store backends, and the conformance suite.

## 3. Extraction

- [ ] 3.1 Emit `Section` nodes from the Markdown and RST rows. Remove the AC-17 pending pair `markdown Class`.
- [ ] 3.2 Add the comment scan with the marker list.
- [ ] 3.3 Add the target rule of `ANNOTATES`.
- [ ] 3.4 Add fixtures per language family and a "fold equals full index" test.

## 4. Tool

- [ ] 4.1 Add the MCP tool `get_text` with `max_chars`, the path check, and the File node hash check (design D6).
- [ ] 4.2 Move the span-to-lines rule of `embed_text` into `graph::model::span_lines`, and use it in `text_of`.
- [ ] 4.3 Add `tests/serve.rs` tests, with the edit race and the rejected `WORKING.jsonl` cases.

## 5. Docs

- [ ] 5.1 Update `README.md`, `docs/port-status.md`, and `docs/mcp-server.md`.

## 6. Verify

- [ ] 6.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 6.2 Run `openspec validate add-rationale-and-section-nodes --strict`.
