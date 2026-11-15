## 1. C-family rules

- [ ] 1.1 Add `Lang::Slang` to `c_params()` in `src/lang/c_family.rs` (design D1).
- [ ] 1.2 Add the predicate `cpp_scopes()` (C++, CUDA, Slang). Use it at the enum scope sites and the out-of-line method site. Keep `cpp()` at the template, GoogleTest and trailing-return sites.

## 2. Slang row and hooks

- [ ] 2.1 In `src/lang/slang.rs`, override `extensions` and `class_node_types` of `rows::SLANG` (design D2).
- [ ] 2.2 Map `interface_specifier` to `Interface` in `defs::class_label_for_kind`.
- [ ] 2.3 Add the hooks `usage_site`, `callee_first` and `namespace_kinds` to the Slang hooks.
- [ ] 2.4 Add the `extension_specifier` def hook (design D3).
- [ ] 2.5 Add the import hook `slang_imports` (design D4).
- [ ] 2.6 Set the Slang `LangSpec` version to 4.

## 3. Resolver

- [ ] 3.1 Add `src/slang_resolve.rs` with the resolver `slang`, version 1 (design D5). Attach it to the Slang row.
- [ ] 3.2 Unit-test `import_file`: sibling, ancestor, nearer wins, `_` to `-`, string path, absent. Check that each probe is recorded.

## 4. Tests

- [ ] 4.1 Add `tests/slang.rs` with one test per scenario of the requirement "Slang declarations and imports".
- [ ] 4.2 Add an end-to-end test through `giraph index` for the ancestor import and the delta when the nearer module is deleted (scenario "Slang nearer module wins").
- [ ] 4.3 Update the Slang cases of `tests/parity_b10.rs` and `tests/parity_b10_branches.rs` whose output changes. Cite this change in each.

## 5. Docs

- [ ] 5.1 Update the `slang` row of `docs/port-status.md` (design D6).

## 6. Verify

- [ ] 6.1 Run `cargo build`, `cargo clippy --all-targets -- -D warnings` and `cargo test` for the workspace.
- [ ] 6.2 Index a copy of the `skinny` shaders with `giraph index`. Record the counts of Method, Interface, `IMPORTS` to a Module, and `CALLS` edges before and after.
- [ ] 6.3 Run `openspec validate slang-first-class --strict`.
