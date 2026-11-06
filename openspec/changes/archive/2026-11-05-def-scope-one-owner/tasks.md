## 1. Engine

- [x] 1.1 Add `drops_from_defs` and `def_scope_lang` to `helpers`; `fqn_compute` uses `drops_from_defs` (design D1).
- [x] 1.2 Add `LanguagePlugin::module_is_dir` with its contract, and `TablePlugin::module_is_dir` (design D2).
- [x] 1.3 Add the public `def_scope` and export it from `lib.rs` (design D1).
- [x] 1.4 Make `resolve::top_scope` call `def_scope` (design D3).
- [x] 1.5 Add `slash_keys` to `Registry` (design D4).
- [x] 1.6 Bump the Python and TypeScript resolver versions to 2 (design D3).

## 2. Graph model

- [x] 2.1 Make `Node::short_qn` strip the definition scope of `def_scope`; remove the `ponytail:` ceiling note (design D5).

## 3. Tests

- [x] 3.1 Add the `def_scope_lang` unit tests and the property test (design D1, D7).
- [x] 3.2 Add the `module_is_dir` and slash-key tests in `plugin` (design D7).
- [x] 3.3 Flip the ceiling case in `short_qn_and_file_module` to `index.m`, and add the Go case (design D7).
- [x] 3.4 Add the `index.ts` rename test in `graph::lineage` (design D6).
- [x] 3.5 Give each node of `changes_json_shape` the path of its entry (design D5).
- [x] 3.6 Add the `top_qn` test in `resolve` and the `index.ts` entry in `changes_json_shape` (design D7).
- [x] 3.7 Run `cargo test` and `cargo clippy --all-targets -- -D warnings`.
