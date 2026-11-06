## 1. PHP hook

- [x] 1.1 Change the `callee` hook in `src/lang/php.rs` (design D1): a `qualified_name` or `relative_name` function gives the text of its last `name` child.
- [x] 1.2 Bump `php::SPEC.version` by one (design D2).
- [x] 1.3 Record the deviation under the PHP row of batch B3 in `PORTING.md` (design D3).

## 2. Tests

- [x] 2.1 Add `crates/gg-extract/tests/php_namespaced_calls.rs` (design D3).

## 3. Verify

- [x] 3.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 3.2 Run `openspec validate php-namespaced-calls --strict`.
