## Why

giraph cannot index RustAI source files (`.rai`). giraph-grammars now holds two grammars on branch `add-rust-rustai` (commit `082676d`): `rust`, a byte-for-byte copy of the generated C of the crate `tree-sitter-rust 0.24.2`, and `rustai`, a first-party grammar that extends it with `spec { .. }` and `invariant { .. }` blocks. The user wants giraph to use both.

## What Changes

- Pin the submodule `third_party/grammars` to `082676d`.
- Switch `lang-rust` from the crate `tree-sitter-rust` to the vendored directory `rust/`. Delete the optional crate dependency in the same change, so the symbol `tree_sitter_rust` is linked once.
- Add the language `rustai` with the extension `.rai`. Its module `lang/rustai.rs` reuses the Rust hooks. `lang-rustai` turns on `lang-rust`.
- Add the first-party data row `RUSTAI` in a new hand-written file `rows_first_party.rs`. The generated `rows.rs` stays upstream-only.
- Add the `rustai` fixture, and update `docs/port-status.md` and `THIRD_PARTY_NOTICES`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: the requirement "Table-driven LangSpec port" allows a marked first-party row next to the upstream rows.

## Impact

- `crates/gg-extract`: `Cargo.toml`, new `src/rows_first_party.rs`, `src/lang/b4.rs`, `src/lang/rust.rs`, new `src/lang/rustai.rs`, `tests/fixtures/grammar.rs`, `tests/linked_rows.rs`, new `tests/rustai.rs`.
- `docs/port-status.md`, `THIRD_PARTY_NOTICES`, the submodule pin.
- The engine fingerprint changes once: `tree-sitter-rust 0.24.2` becomes `vendored/rust blake3:..`, and `vendored/rustai` and the `rustai` plugin are new. The next delta re-extracts every file. The Rust parse trees do not change, because the bytes are equal.
- The submodule commit `082676d` is on a local branch of giraph-grammars. Before this change merges, giraph-grammars must merge `add-rust-rustai` into its `main` on GitHub with a fast-forward or a merge commit (never a squash or a rebase), so `082676d` stays reachable. CI checks out the submodule from GitHub.
