## 1. C-family rules

- [x] 1.1 Add `Lang::Slang` to `c_params()` in `src/lang/c_family.rs` (design D1).
- [x] 1.2 Add the predicate `cpp_scopes()` (C++, CUDA, Slang). Use it only at the free-function namespace scope (`c_family.rs:697`). Keep `cpp()` at every other site.
- [x] 1.3 Add the `Lang::Slang` branch for `extension_specifier` to `def_hook` (design D3).

## 2. Slang row and hooks

- [x] 2.1 Add `SLANG`, `PATCHED_ROWS` and `data_rows()` to `src/rows_first_party.rs` (design D2).
- [x] 2.2 Make `Registry::known_extension` and the tests `same_data` and `rows_have_unique_names_and_extensions` read `data_rows()`.
- [x] 2.3 Map `interface_specifier` to `Interface` in `defs::class_label_for_kind`.
- [x] 2.4 In `src/lang/slang.rs`, build `SPEC` from `rows_first_party::SLANG`. Add `namespace_kinds` and the import hook. Set the version to 4.
- [x] 2.5 Add `FileFacts::slang_modules` and the hook `slang_imports` (design D4).

## 3. Resolver

- [x] 3.1 Add `src/slang_resolve.rs` with the resolver `slang`, version 1 (design D5). Attach it to the Slang row.
- [x] 3.2 Unit-test `module_file`: sibling, ancestor, nearer wins, `_` to `-`, include text, absent. Check that each probe is recorded, present or absent.
- [x] 3.3 Unit-test `scope`: own definition, own overload, one imported definition, two modules, imported overload, unresolved import.

## 4. Tests

- [x] 4.1 Add `tests/slang.rs` with one test per scenario of the requirement "Slang declarations and imports".
- [x] 4.2 Add a delta test for the scenario "Slang nearer module wins", with a fold check.
- [x] 4.3 Run the Slang cases of `tests/parity_b10.rs` and `tests/parity_b10_branches.rs`. Update a case only when its output changes, and cite this change in it.

## 5. Docs

- [x] 5.1 Update the `slang` row of `docs/port-status.md` (design D6).

## 6. Verify

- [x] 6.1 Run `cargo build`, `cargo clippy --all-targets -- -D warnings` and `cargo test` for the workspace.
- [x] 6.2 Index the `skinny` Slang files with `giraph index`. Compare the counts of Method, Interface, `IMPORTS` to a Module, and `CALLS` with the baseline in design.md.
- [x] 6.3 Run `openspec validate slang-first-class --strict`.

## 7. Pre-merge review fixes

- [x] 7.1 Add the seam `resolve::Lang::lexical` with the current core step as its default. Implement the Slang `lexical` (design D5, finding B1).
- [x] 7.2 Add `slang_scope_open` and `slang_exports_open` to `FileFacts`, set them in `slang_imports`, and read them in `scope` (design D4, D5, finding C1).
- [x] 7.3 Store import indices in `slang_modules`. Gate `import_file` on the index (finding C2).
- [x] 7.4 Make `attr` return `None` (finding N1).
- [x] 7.5 Add a test that each patched row names one upstream row and differs only in its declared fields (finding N2).
- [x] 7.6 Correct the design notes of `c_family.rs` and `resolve.rs` (finding N5).
- [x] 7.7 Add negative tests for the scenarios "Call in a type body" and "Open scope or open exports", and for `#include "b"` with `import b;`.
- [x] 7.8 Run task 6.1 again. Run task 6.2 again, and record the change in `CALLS` edges from Methods.

## 8. Conditional imports

- [x] 8.1 Read conditional imports as module imports in `slang_imports` (design D4). Keep the open-scope fallback for text that is not a dotted identifier.
- [x] 8.2 Add tests for the scenario "Conditional import": one branch defines `f`, and both branches define `f`. Add a test for the open-scope fallback.
- [x] 8.3 Run task 6.1 again. Run task 6.2 again, and record the change in `CALLS` and cross-file `CALLS` edges.
