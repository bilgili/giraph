## 1. Rust hook

- [x] 1.1 Change the `callee_first` hook in `src/lang/rust.rs` (design D1): a `field_expression` whose `value` is not a name chain gives its `field` text; a name chain gives its parts joined by `.` without white space; a path through a type is no name chain.
- [x] 1.2 Bump `rust::SPEC.version` to 4 and `rustai::SPEC.version` to 3 (design D2).
- [x] 1.3 Add the deviation to the "Batch B4" deviations in `PORTING.md`.

## 2. Tests

- [x] 2.1 Add `crates/gg-extract/tests/rust_method_chains.rs` (design D3).

## 3. Verify

- [x] 3.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 3.2 Run `openspec validate rust-method-chain-callees --strict`.
- [x] 3.3 Run `giraph index .` on the giraph repository. Count the Rust USAGE edges with `(`, `[`, or white space in `to_name`. The count is 0.
