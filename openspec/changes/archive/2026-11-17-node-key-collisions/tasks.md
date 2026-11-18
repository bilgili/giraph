## 1. Go

- [x] 1.1 Add `go_method_qn` to `src/lang/b4_common.rs` and set `def.qn` from it in `receiver_method` (design D1).
- [x] 1.2 Add the `func_qn` hook that returns `go_method_qn` to the `go` and the `templ` rows; confirm with a parse that a templ method is a `method_declaration` (design D1).
- [x] 1.3 Bump the row versions of `go` and `templ` (design D3).

## 2. TypeScript

- [x] 2.1 Skip each member of an overload set that is not the one kept, in the `def` hook of the shared TypeScript hooks (design D2).
- [x] 2.2 Set the first line and the union of the type references of the kept definition in the `func_def` hook (design D2).
- [x] 2.3 Bump the row versions of `typescript`, `tsx`, and `arkts` (design D3).

## 3. Tests and documents

- [x] 3.1 Add `crates/gg-extract/tests/go_method_names.rs` (design D5).
- [x] 3.2 Add `crates/gg-extract/tests/ts_overload_sets.rs` and the index fixtures (design D5).
- [x] 3.3 Add a test of the delta across the version change for a Go file that pins the lineage result of design D4.
- [x] 3.4 Update the parity pins that change, and record each deviation in `PORTING.md` and `CHANGELOG.md`.

## 4. Verify

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 4.2 Run `sany` and `tlc` on `design.tla` with `design.cfg`.
- [x] 4.3 Run `openspec validate node-key-collisions --strict`.

## 5. Review fixes

- [x] 5.1 Set the body hash of an overload set from the bytes of the whole set, in `overload_func_def` (design D2). Test the edit of a signature that is not the kept one, in the facts and in `history::diff`.
- [x] 5.2 Read a parenthesised receiver type in `go_receiver_type_name` (design D1). Add the scenario "Parenthesised receiver".
- [x] 5.3 Return the QN after the `func_def` hook from `defs::extract_func_def` (design D1).
- [x] 5.4 Record the fixture regeneration steps in the doc comment of `OLD_BASE` and in `notes.md`.
- [x] 5.5 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, and `openspec validate node-key-collisions --strict` again.
