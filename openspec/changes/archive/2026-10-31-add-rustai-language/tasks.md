## 1. Grammars

- [x] 1.1 Pin `third_party/grammars` to giraph-grammars `082676d`.
- [x] 1.2 Before the merge of this change: giraph-grammars merges `add-rust-rustai` into `main` with a fast-forward (never a squash or a rebase). Push giraph-grammars `main` before giraph `main`, and check with `git ls-remote` that `082676d` is reachable.

## 2. rust

- [x] 2.1 Set `lang-rust = []` and delete the optional dependency `tree-sitter-rust` in `crates/gg-extract/Cargo.toml`. Update `Cargo.lock`.
- [x] 2.2 Set `grammar: Some(|| vendored!(tree_sitter_rust))` in `src/lang/rust.rs` and update its doc header.

## 3. rustai

- [x] 3.1 Add `src/rows_first_party.rs` with `RUSTAI` and `FIRST_PARTY_ROWS` (design D3). Make the two `ALL_ROWS` tests of `tests/linked_rows.rs` also iterate `FIRST_PARTY_ROWS`.
- [x] 3.2 Add `src/lang/rustai.rs` (design D2) and its line in `src/lang/b4.rs`.
- [x] 3.3 Add `lang-rustai = ["lang-rust"]` and list it in `batch-b4`.
- [x] 3.4 Add the `rustai` fixture to `tests/fixtures/grammar.rs`: a top-level `spec`, an `invariant` struct, and an `impl` with a `spec` method.
- [x] 3.5 Add `tests/rustai.rs` (not in the `parity_b4` inventory):
  - `gg_extract::extract("a.rai", ..)` selects the `rustai` row;
  - a `.rai` file with `spec` and `invariant` blocks gives the same definitions as the same Rust text without the blocks, compared on label, qualified name, parent, signature and decorators (not on lines);
  - the call in an `examples` clause belongs to the module scope;
  - a body file `rai.gen/<sha>.rs` with one block selects the `rust` row.

## 4. Docs

- [x] 4.1 Update `docs/port-status.md` (design D4).
- [x] 4.2 Update `THIRD_PARTY_NOTICES` (design D4).

## 5. Verify

- [x] 5.1 Run `cargo build`, `cargo clippy --all-targets -- -D warnings` and `cargo test` for the workspace. Run `cargo check -p gg-extract --no-default-features --features lang-rustai`.
- [x] 5.2 Check that `GG_GRAMMAR_VERSIONS` holds `vendored/rust` and `vendored/rustai` and no `tree-sitter-rust`.
- [x] 5.3 Run `openspec validate add-rustai-language --strict`.
