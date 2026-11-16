## 1. Shared hooks

- [x] 1.1 Bind the names of an object pattern in `commonjs_require` (design D2).
- [x] 1.2 Give no `Variable` node for a `require` binding (design D3).
- [x] 1.3 Record the CommonJS export facts with the reset rule, for the `javascript` row (design D4).

## 2. Resolver

- [x] 2.1 Set the resolver of the `javascript` row to `TS_RESOLVER` (design D1).
- [x] 2.2 Add `Lang::call_module` to `src/resolve.rs` and implement it in `src/ts_resolve.rs` (design D5).
- [x] 2.3 Extend the candidate list in the order of design D6.
- [x] 2.4 Bump the row versions of `javascript`, `typescript`, and `tsx` and the version of the `typescript` resolver (design D7).

## 3. Tests and documents

- [x] 3.1 Add `crates/gg-extract/tests/js_resolution.rs` and the index fixture (design D7).
- [x] 3.2 Update the parity pins that change, and record each deviation in `PORTING.md` and `CHANGELOG.md`.
- [x] 3.3 Change the `README.md` sentences that say "Python and TypeScript only" to name JavaScript.

## 4. Verify

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 4.2 Run `openspec validate javascript-resolver --strict`.
