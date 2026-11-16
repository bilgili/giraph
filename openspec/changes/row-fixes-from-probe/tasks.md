## 1. Rust

- [x] 1.1 Record one `Import` fact for each leaf of a `use` tree at any depth, and for each `extern crate` declaration, with no visibility prefix (design D1).
- [x] 1.2 Replace a callee that is a top-level alias in the `callee_resolve` hook, unless the file defines that name (design D2).
- [x] 1.3 Update the two Rust pins and record the deviations in `PORTING.md` (design D1).

## 2. C#

- [x] 2.1 Add the `defs_done` pass that adds an `Impl` fact for a first base that is the one interface of that name in the file (design D3).
- [x] 2.2 Add the C# sentence to `docs/mcp-server.md` and to the `impact` description in `src/serve/tools.rs` (design D3).

## 3. Kotlin

- [x] 3.1 Make the member name of a `navigation_suffix` a usage site only when its `navigation_expression` is a direct call argument (design D4).

## 4. Versions and tests

- [x] 4.1 Bump the row versions of `rust`, `rustai`, `csharp`, and `kotlin` (design D5).
- [x] 4.2 Add the three fixture tests (design D6).

## 5. Verify

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 5.2 Run `openspec validate row-fixes-from-probe --strict`.

## 6. Review fixes

- [x] 6.1 Build the Rust alias map one time for each file in the import hook; `callee_resolve` makes one lookup for each call. A test pins linear cost on a large file.
- [x] 6.2 Rewrite an alias only when the function of the call is a plain identifier or a macro name; a path call keeps its callee.
- [x] 6.3 Pin the known limit: a local variable or a parameter with the alias name is rewritten.
- [x] 6.4 Accept a Kotlin member access in parentheses as a direct call argument.

## 7. Review fixes (branch review)

- [x] 7.1 Change the C# first-base requirement into a MODIFIED "Declared implementations", so the archive does not hold two rules.
- [x] 7.2 Pin the row versions c 4, cpp 5, cuda 5, and java 4 in the fingerprint test.
- [x] 7.3 Run `openspec validate row-fixes-from-probe --strict`.
