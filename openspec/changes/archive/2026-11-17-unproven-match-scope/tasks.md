## 1. Families

- [x] 1.1 Add the family table and `LanguagePlugin::family` to `crates/gg-extract/src/plugin.rs` (design D1).
- [x] 1.2 Add the unit test that each name of the table is a row of the registry with the feature `all-languages` (design D1).

## 2. Query

- [x] 2.1 Pass the language set of the family from `query::unproven_to` to `edges_to_last` (design D2).
- [x] 2.2 Add `cross_language` to `callers` and `impact`, with the schema entry (design D3).
- [x] 2.3 Read the unproven edges of `impact` in one batch for each depth, with the edge budget (design D4).
- [x] 2.4 Add `same_name` to the results of `callers` and `impact`, in each shape (design D5).

## 3. Tests and documents

- [x] 3.1 Add the query tests of design D6, against the `memory` and the `sqlite` backends.
- [x] 3.2 Update `docs/mcp-server.md` and the tool descriptions (design D6).

## 4. Verify

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 4.2 Run `openspec validate unproven-match-scope --strict`.

## 5. Review fixes (branch review)

- [x] 5.1 Make `same_name` exclude every row outside the family in the store, before the limit of 1,001 (design D5); add the test `same_name_after_the_cut`.
- [x] 5.2 Use one function, `langs_admit`, for the language-set check of `last_name_hit` and of `impact`.
- [x] 5.3 Add the test `dotted_name_post_check` with expected answers on every backend.
- [x] 5.4 Document in `IMPACT_NAME_EDGES` what the budget counts and where the last-level cut falls.
- [x] 5.5 Add `line` to `get_node` in the delta of "Query tools"; name `tests/unproven_scope.rs` in design D6.
- [x] 5.6 Run `openspec validate unproven-match-scope --strict`.
