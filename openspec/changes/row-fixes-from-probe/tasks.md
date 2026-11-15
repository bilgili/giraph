## 1. Rust

- [ ] 1.1 Record one `Import` fact for each leaf of a `use` tree at any depth, and for each `extern crate` declaration, with no visibility prefix (design D1).
- [ ] 1.2 Replace a callee that is a top-level alias in the `callee_resolve` hook, unless the file defines that name (design D2).
- [ ] 1.3 Update the two Rust pins and record the deviations in `PORTING.md` (design D1).

## 2. C#

- [ ] 2.1 Add the `defs_done` pass that adds an `Impl` fact for a first base that is the one interface of that name in the file (design D3).
- [ ] 2.2 Add the C# sentence to `docs/mcp-server.md` and to the `impact` description in `src/serve/tools.rs` (design D3).

## 3. Kotlin

- [ ] 3.1 Make the member name of a `navigation_suffix` a usage site only when its `navigation_expression` is a direct call argument (design D4).

## 4. Versions and tests

- [ ] 4.1 Bump the row versions of `rust`, `rustai`, `csharp`, and `kotlin` (design D5).
- [ ] 4.2 Add the three fixture tests (design D6).

## 5. Verify

- [ ] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 5.2 Run `openspec validate row-fixes-from-probe --strict`.
