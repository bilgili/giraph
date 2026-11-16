## 1. Arguments

- [x] 1.1 Check the argument keys against the input schema in `Server::call`; add `additionalProperties: false` to each schema (design D1).
- [x] 1.2 Add `query::node_ref` with the three reference forms; remove `id` from the required keys of `callers`, `callees`, and `impact`; add `line` to `get_node` (design D2).
- [x] 1.3 Match `qn` and `name` in `search_nodes` when `field` is absent (design D3).

## 2. Store

- [x] 2.1 Add the table of data rows and `LanguagePlugin::is_data` to `crates/gg-extract/src/plugin.rs`, with the unit test (design D7).
- [x] 2.2 Add `lang` to the node rows of the `memory` and the `sqlite` stores and raise the store schema version (design D7).
- [x] 2.3 Add `exclude_langs` to `NodeQuery`, the rank to its order key, and `count_nodes` to `GraphRead`, in both backends and the overlay (design D6, D7).
- [x] 2.4 Add the language sets to `edges_to_last`, in both backends and the overlay (design D7).
- [x] 2.5 Extend `store/conformance.rs` and `tests/store_conformance.rs` (design D9).

## 3. Shapes

- [x] 3.1 Add the `brief` projection to `query/mod.rs` and the shape to `search_nodes`, `callers`, `callees`, and `impact` (design D4).
- [x] 3.2 Give `deps` as `{count}` in the `names`, `edges`, and `outline` shapes of `file_graph`; add `to_file` and `from_file` to the `edges` shape (design D5).
- [x] 3.3 Add `total` and `include_data` to `search_nodes` (design D6, D7).
- [x] 3.4 Read the date and the subject in `repo::read::walk_order` and add `commits` to the `history` result (design D8).

## 4. Tests and documents

- [x] 4.1 Add the tests of design D9.
- [x] 4.2 Update the tool schemas and descriptions, `docs/mcp-server.md`, `README.md`, and `CHANGELOG.md` (design D9).

## 5. Verify

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 5.2 Run the 20 tasks of the `skinny` benchmark with the new arguments and record the token counts in `notes.md`.
- [x] 5.3 Run `openspec validate query-answer-economy --strict`.

## 6. Review fixes (branch review)

- [x] 6.1 Add the routing probe of `gg-extract` to the digest of the row table and to the engine fingerprint inputs. Add a test for a slot with another routing part.
- [x] 6.2 Name `READS` in the tool descriptions of `impact` and `file_graph`.
- [x] 6.3 Run `openspec validate query-answer-economy --strict`.
