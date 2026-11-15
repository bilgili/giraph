## 1. Facts

- [ ] 1.1 Add the read fact, with the QN of its nearest function or class, to `src/facts.rs` (design D3).
- [ ] 1.2 Record the read sites in `src/lang/python.rs`, one fact for one pair of name and scope (design D3).

## 2. Proof and edge

- [ ] 2.1 Resolve a `Shadow` fact with the reason `Value` and one identifier target to `def_val` in `py_resolve::lookup` (design D2).
- [ ] 2.2 Add `Resolution::reads` and the read rule to `resolve::run`, with the class scope first for a read in a class body (design D4).
- [ ] 2.3 Add the edge kind `READS` to `src/graph/model.rs` (`EdgeKind::ALL`), to `query::Strength::of`, and to both index stores (design D1, D5).
- [ ] 2.4 Write one `READS` edge for each pair of source and target in `src/graph/build.rs` (design D1).
- [ ] 2.5 Bump the plugin version of `python` and the version of the Python resolver (design D6).

## 3. Tests and documents

- [ ] 3.1 Add the tests of design D6.
- [ ] 3.2 Update the edge table of `README.md` and the tool text of `docs/mcp-server.md` (design D5).

## 4. Verify

- [ ] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 4.2 Index `skinny` at `fe91152f`. Record the number of `READS` edges and the size of the delta before and after in `notes.md`.
- [ ] 4.3 Run `openspec validate proven-variable-reads --strict`.
