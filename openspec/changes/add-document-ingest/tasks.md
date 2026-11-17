## 1. Design

- [x] 1.1 Write `design.md`: the document domain, the extractor protocol, the store schema, the queue, and the link rule.
- [x] 1.2 Model the store write, the queue drain, and a concurrent hook append in TLA+ (`design.tla`, `design.cfg`). Check with TLC.
- [x] 1.3 Run the design review subagent. Fold its findings into `design.md` (see "Review outcome").

## 2. Store and extractor

- [ ] 2.0 Move `embed/queue.rs` to `crate::queue` with the `Files` parameter and its `name` field (design D6). Use neutral messages. Move all callers, and keep no re-export. Run the queue tests for both instances.
- [ ] 2.1 Add the document domain filter over a committed tree, with the skip rule for large documents and Git LFS pointers (design D2).
- [ ] 2.2 Add `platform::WorkerTree::spawn_extractor`, `platform::create_private`, and the kill of the extractor group on `SIGTERM`, `SIGINT`, and supervisor death (design D3).
- [ ] 2.3 Add the extractor client: one request per document, the reader thread with a time limit, a size limit on the answer, the version check, and the standard error tail (design D3).
- [ ] 2.4 Add the document store: exclusive temporary files in `tmp/`, the `current` list, and the failure markers (design D1, D4, D7).
- [ ] 2.5 Add `giraph docs [--rev]` and `giraph docs --queue` with the trigger drain (design D7, D12).
- [ ] 2.6 Append the document trigger line in the hooks, in `post-checkout` with flag 1, and in the watcher cycle (design D7).
- [ ] 2.7 Run the document drain loop in the watcher in every build (design D10).

## 3. Query

- [ ] 3.1 Add the link rule from mentioned names to nodes of the current fold, with the mention normalization (design D8).
- [ ] 3.2 Add the MCP tools `doc_search` and `doc_links`. Run the document side before the index read transaction, and bound the caches (design D9).
- [ ] 3.3 Add tests with a fake extractor command that returns fixed JSON, with the livelock and orphan tests of the test plan.

## 4. Docs

- [ ] 4.1 Write `docs/document-ingest.md` with the cost warning, the stable version rule, and the untrusted input warning. Add rows to `README.md`, `docs/cli.md`, and `docs/mcp-server.md`.

## 5. Verify

- [ ] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 5.2 Run `openspec validate add-document-ingest --strict`.
