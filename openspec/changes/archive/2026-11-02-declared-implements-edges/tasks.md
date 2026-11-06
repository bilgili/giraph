## 1. Facts and hook

- [x] 1.1 Add `implements: Option<fn(&ExtractCtx, Node) -> Vec<String>>` to `LangHooks` in `src/spec.rs` and its row in the shared-hooks table (design D1).
- [x] 1.2 In `src/defs.rs`, call the hook after `extract_base_classes` and push one `Impl { type_qn: def.qn, trait_name }` per name; accept `scoped_type_identifier` in a `type_list` (design D1, D3).

## 2. Builder

- [x] 2.1 In `crates/giraph/src/graph/build.rs`, build the `declared` set from `facts.impls`; type a base as IMPLEMENTS when the set holds it, proven or not; skip an `Impl` in the fact loop when a base of the same def names it (design D2).

## 3. Language hooks

- [x] 3.1 Java and Apex: the `interfaces` field of class, record, and enum declarations (design D3).
- [x] 3.2 PHP: the `class_interface_clause` children through `base_text` (design D3).
- [x] 3.3 TypeScript, TSX, ArkTS: the `implements_clause` children through the `collect_ts_bases` reduction, on `TS_BASE` (design D3).
- [x] 3.4 Kotlin: bare `user_type` and `explicit_delegation` specifiers of a class or object, with the no-primary-constructor exception; `kotlin_bases` and its `ERROR` copy unwrap `explicit_delegation` and keep the dotted path (design D3).
- [x] 3.5 C#: every base of a struct, every base but the first of a class or record (design D3).
- [x] 3.6 Swift: a `bases` function in `swift.rs` over every `inheritance_specifier` with a `user_type`; every entry for struct, enum, actor, and extension; every entry but the first for class (design D3).
- [x] 3.7 Scala: a `bases` function in `scala.rs` that splits the `extends_clause` and descends into `compound_type`; every base after the first for class, object, and enum; none for trait (design D3).
- [x] 3.8 Ruby: `include` and `prepend` calls in a class or module body, cut at the last `::`; cut the `superclass` the same way (design D3).
- [x] 3.9 Bump the versions of `java`, `apex`, `php`, `typescript`, `tsx`, `arkts`, `kotlin`, `csharp`, `swift`, `scala`, and `ruby` by one (design D4).
- [x] 3.10 Change the Scala pin in `tests/parity_b2_hooks.rs` and the Ruby pin in `tests/parity_b3/tables.rs`; record every deviation in `PORTING.md` (design D5).

## 4. Tests and docs

- [x] 4.1 Add `crates/gg-extract/tests/declared_impls.rs`, with the D1 contract assertion (design D5).
- [x] 4.2 Add the Java, C#, and TypeScript fixture test to `crates/giraph/tests/index.rs` (design D5).
- [x] 4.3 Update the `impact` row of `docs/mcp-server.md` (design D5).

## 5. Verify

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 5.2 Run `openspec validate declared-implements-edges --strict`.
- [x] 5.3 Run `giraph index .` on a Java or TypeScript repository and check that `impact` of an interface with `kinds: [IMPLEMENTS]` and `include_unproven: true` lists its implementors.
