## 1. Facts

- [x] 1.1 Add the read fact, with the QN of its nearest function or class, to `src/facts.rs` (design D3).
- [x] 1.2 Record the read sites in `src/lang/python.rs`, one fact for one pair of name and scope (design D3).

## 2. Proof and edge

- [x] 2.1 Resolve a `Shadow` fact with the reason `Value` and one identifier target to `def_val` in `py_resolve::lookup` (design D2).
- [x] 2.2 Add `Resolution::reads` and the read rule to `resolve::run`, with the class scope first for a read in a class body (design D4).
- [x] 2.3 Add the edge kind `READS` to `src/graph/model.rs` (`EdgeKind::ALL`), to `query::Strength::of`, and to both index stores (design D1, D5).
- [x] 2.4 Write one `READS` edge for each pair of source and target in `src/graph/build.rs` (design D1).
- [x] 2.5 Bump the plugin version of `python` and the version of the Python resolver (design D6).

## 3. Tests and documents

- [x] 3.1 Add the tests of design D6.
- [x] 3.2 Update the edge table of `README.md` and the tool text of `docs/mcp-server.md` (design D5).

## 4. Verify

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 4.2 Index `skinny` at `fe91152f`. Record the number of `READS` edges and the size of the delta before and after in `notes.md`.
- [x] 4.3 Run `openspec validate proven-variable-reads --strict`.

## 5. Review fixes

- [x] 5.1 Give the read fact `reader_qn` and `scope_qn`, and resolve a header read from the frame around its definition (design D3). Remove the binding test from the extractor.
- [x] 5.2 Let the comprehension search pass a lambda, for reads and calls (design D3, review W1).
- [x] 5.3 Write a read from the definition that holds it, by its line (design D3, review W6).
- [x] 5.4 Exclude `del a, b`, and correct the README and the CHANGELOG.

## 6. Review fixes (branch review)

- [x] 6.1 Give the call fact `scope_qn`, `scope_line`, and `class_first` from the site context (design D3, review M1). Resolve a call and a read with one `value` (design D4).
- [x] 6.2 Push the site context in the `boundary` hook, and read only the top context in the read and call hooks (review M3). Add a test with 20,000 operands and 2,000 nested calls.
- [x] 6.3 Clear `class_first` for a lambda and for a comprehension except its first iterable (review m2).
- [x] 6.4 Use one rule for a parameter or comprehension binding of a head (review m4). Delete the lambda scan and the second comprehension search.
- [x] 6.5 Give no read for a `del` target in a tuple, a list, or parentheses (review m5).
- [x] 6.6 Remove the parameter annotation from the header reads of the spec and of design D3 (review m6).

## 7. Re-check fixes (branch re-check)

- [x] 7.1 Read a lambda default in the context around the lambda (design D3, re-check B2).
- [x] 7.2 Give the read fact `site_line`, and count a class binding only when it starts before the read (design D3, re-check m1).
- [x] 7.3 Read a class binding from the last line of its statement (design D3, re-check N1). Give no proof for a conditional class binding (re-check N2).
