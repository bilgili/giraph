## 1. Go

- [ ] 1.1 Add `go_method_qn` to `src/lang/b4_common.rs` and set `def.qn` from it in `receiver_method` (design D1).
- [ ] 1.2 Add the `func_qn` hook that returns `go_method_qn` to the `go` and the `templ` rows; confirm with a parse that a templ method is a `method_declaration` (design D1).
- [ ] 1.3 Bump the row versions of `go` and `templ` (design D3).

## 2. TypeScript

- [ ] 2.1 Skip each member of an overload set that is not the one kept, in the `def` hook of the shared TypeScript hooks (design D2).
- [ ] 2.2 Set the first line and the union of the type references of the kept definition in the `func_def` hook (design D2).
- [ ] 2.3 Bump the row versions of `typescript`, `tsx`, and `arkts` (design D3).

## 3. Tests and documents

- [ ] 3.1 Add `crates/gg-extract/tests/go_method_names.rs` (design D5).
- [ ] 3.2 Add `crates/gg-extract/tests/ts_overload_sets.rs` and the index fixtures (design D5).
- [ ] 3.3 Add a test of the delta across the version change for a Go file that pins the lineage result of design D4.
- [ ] 3.4 Update the parity pins that change, and record each deviation in `PORTING.md` and `CHANGELOG.md`.

## 4. Verify

- [ ] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 4.2 Run `sany` and `tlc` on `design.tla` with `design.cfg`.
- [ ] 4.3 Run `openspec validate node-key-collisions --strict`.
