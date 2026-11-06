## 1. C family hooks

- [x] 1.1 Add the `callee_first` function in `src/lang/c_family.rs` and wire it in the `HOOKS` of `cpp.rs` and `cuda.rs` (design D1): follow the `name` field of a `qualified_identifier`; an `identifier`, `operator_name`, or `destructor_name` gives its text, a `template_function` gives its `name` field.
- [x] 1.2 Change `usage_site` (design D2): the innermost `name` of a direct-argument `qualified_identifier` chain is a site.
- [x] 1.3 Change the `qualified_identifier` branch of `base_classes` (design D3): the innermost `name`, a `template_type` reduced to its `name` field.
- [x] 1.4 Bump the versions of `cpp`, `cuda`, `hlsl`, and `slang` by one (design D4).
- [x] 1.5 Change the four base pins in `tests/parity_b1.rs`; add the entry under the "Divergences" heading of "Batch B1" in `PORTING.md` (design D5).

## 2. Tests

- [x] 2.1 Add `crates/gg-extract/tests/cpp_paths_and_bases.rs` (design D5).

## 3. Verify

- [x] 3.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 3.2 Run `openspec validate cpp-qualified-calls-and-bases --strict`.
- [x] 3.3 Run `giraph index .` on a C++ repository and check that a namespaced call site appears under `callers` of the bare function name with `include_unproven`.
