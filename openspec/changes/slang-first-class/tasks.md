## 1. C-family rules

- [ ] 1.1 Add `Lang::Slang` to `c_params()` in `src/lang/c_family.rs` (design D1).
- [ ] 1.2 Add the predicate `cpp_scopes()` (C++, CUDA, Slang). Use it only at the free-function namespace scope (`c_family.rs:697`). Keep `cpp()` at every other site.
- [ ] 1.3 Add the `Lang::Slang` branch for `extension_specifier` to `def_hook` (design D3).

## 2. Slang row and hooks

- [ ] 2.1 Add `SLANG`, `PATCHED_ROWS` and `data_rows()` to `src/rows_first_party.rs` (design D2).
- [ ] 2.2 Make `Registry::known_extension` and the tests `same_data` and `rows_have_unique_names_and_extensions` read `data_rows()`.
- [ ] 2.3 Map `interface_specifier` to `Interface` in `defs::class_label_for_kind`.
- [ ] 2.4 In `src/lang/slang.rs`, build `SPEC` from `rows_first_party::SLANG`. Add `namespace_kinds` and the import hook. Set the version to 4.
- [ ] 2.5 Add `FileFacts::slang_modules` and the hook `slang_imports` (design D4).

## 3. Resolver

- [ ] 3.1 Add `src/slang_resolve.rs` with the resolver `slang`, version 1 (design D5). Attach it to the Slang row.
- [ ] 3.2 Unit-test `module_file`: sibling, ancestor, nearer wins, `_` to `-`, include text, absent. Check that each probe is recorded, present or absent.
- [ ] 3.3 Unit-test `scope`: own definition, own overload, one imported definition, two modules, imported overload, unresolved import.

## 4. Tests

- [ ] 4.1 Add `tests/slang.rs` with one test per scenario of the requirement "Slang declarations and imports".
- [ ] 4.2 Add a delta test for the scenario "Slang nearer module wins", with a fold check.
- [ ] 4.3 Run the Slang cases of `tests/parity_b10.rs` and `tests/parity_b10_branches.rs`. Update a case only when its output changes, and cite this change in it.

## 5. Docs

- [ ] 5.1 Update the `slang` row of `docs/port-status.md` (design D6).

## 6. Verify

- [ ] 6.1 Run `cargo build`, `cargo clippy --all-targets -- -D warnings` and `cargo test` for the workspace.
- [ ] 6.2 Index the `skinny` Slang files with `giraph index`. Compare the counts of Method, Interface, `IMPORTS` to a Module, and `CALLS` with the baseline in design.md.
- [ ] 6.3 Run `openspec validate slang-first-class --strict`.
