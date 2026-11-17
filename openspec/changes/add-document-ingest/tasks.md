## 1. Design

- [ ] 1.1 Write `design.md`: the document domain, the extractor protocol, the store schema, the queue, and the link rule.
- [ ] 1.2 Model the store write, the queue drain, and a concurrent hook append in TLA+ (`design.tla`, `design.cfg`). Check with TLC.
- [ ] 1.3 Run the design review subagent. Fold its findings into `design.md`.

## 2. Store and extractor

- [ ] 2.1 Add the document domain filter over a committed tree.
- [ ] 2.2 Add the extractor client: one request per document, a time limit, and a size limit on the answer.
- [ ] 2.3 Add the document store with the content-addressed key and the extractor fingerprint.
- [ ] 2.4 Add `giraph docs [--rev]` and `giraph docs --queue`.
- [ ] 2.5 Append the document queue line in the hooks.

## 3. Query

- [ ] 3.1 Add the link rule from mentioned names to nodes of the current fold.
- [ ] 3.2 Add the MCP tools `doc_search` and `doc_links`.
- [ ] 3.3 Add tests with a fake extractor command that returns fixed JSON.

## 4. Docs

- [ ] 4.1 Write `docs/document-ingest.md`. Add rows to `README.md`, `docs/cli.md`, and `docs/mcp-server.md`.

## 5. Verify

- [ ] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 5.2 Run `openspec validate add-document-ingest --strict`.
