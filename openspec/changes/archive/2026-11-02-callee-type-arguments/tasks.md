## 1. Hooks

- [x] 1.1 Add the `callee_first` hook in `src/lang/csharp.rs` (design D1): a `generic_name` gives its `identifier` child; a `member_access_expression` with a `generic_name` name gives `expression.identifier`.
- [x] 1.2 Add the `callee_first` hook in `src/lang/scala.rs` (design D2): a `generic_function` gives the text of its `function` field.
- [x] 1.3 Bump `csharp::SPEC.version` and `scala::SPEC.version` by one (design D3).
- [x] 1.4 Record the deviation under the C# and Scala rows of batch B2 in `PORTING.md` (design D4).

## 2. Tests

- [x] 2.1 Add `crates/gg-extract/tests/csharp_type_arguments.rs` (design D4).
- [x] 2.2 Add `crates/gg-extract/tests/scala_type_arguments.rs` (design D4).

## 3. Verify

- [x] 3.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 3.2 Run `openspec validate callee-type-arguments --strict`.
