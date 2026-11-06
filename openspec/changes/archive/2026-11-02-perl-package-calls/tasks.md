## 1. Perl hooks

- [x] 1.1 Add the `callee_first` hook in `src/lang/perl.rs` (design D1): the `function` text of a function call and the `method` text of a method call, cut at the last `::`, when `is_identifier_callee` accepts the text.
- [x] 1.2 Change the `node_calls` hook (design D2): cut the `\&name` usage text at the last `::`.
- [x] 1.3 Bump `perl::SPEC.version` by one (design D3).
- [x] 1.4 Record the deviation under the Perl row of batch B3 in `PORTING.md` (design D4).

## 2. Tests

- [x] 2.1 Add `crates/gg-extract/tests/perl_package_calls.rs` (design D4).

## 3. Verify

- [x] 3.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 3.2 Run `openspec validate perl-package-calls --strict`.
