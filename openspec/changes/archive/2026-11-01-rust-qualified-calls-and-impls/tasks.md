## 1. Facts

- [x] 1.1 Add `Impl { type_qn, trait_name }` and `FileFacts::impls` in `crates/gg-extract/src/facts.rs`; export `Impl` from `lib.rs`.

## 2. Rust hooks

- [x] 2.1 Add the `callee_first` hook in `src/lang/rust.rs` (design D1): the `name` field of a `scoped_identifier` function, through a `generic_function`; an `identifier` or `field_expression` under a `generic_function` gives its text.
- [x] 2.2 Change `usage_site` (design D2): the `name` child of an argument `scoped_identifier` is the site.
- [x] 2.3 Push an `Impl` fact from `extract_rust_impl` when the `impl_item` has a `trait` field and no `!` child (design D3).
- [x] 2.4 Bump `rust::SPEC.version` to 3 and `rustai::SPEC.version` to 2 (design D5).
- [x] 2.5 Change the pins `Self::make` to `make` and `a::b::c` to `c` in `tests/parity_b4_special.rs`; add the "Deliberate deviations" entry under "Batch B4" in `PORTING.md` (design D6).

## 3. Builder and query

- [x] 3.1 In `crates/giraph/src/graph/build.rs`, emit IMPLEMENTS per `Impl` from the Class key of `type_qn` in the partition to the trait name (design D3).
- [x] 3.2 In `crates/giraph/src/query/mod.rs`, give `unproven_to` a kinds parameter; `callers` passes USAGE, `impact` passes USAGE plus the INHERITS and IMPLEMENTS of the request (design D4).

## 4. Tests

- [x] 4.1 Add `crates/gg-extract/tests/rust_paths_and_impls.rs` (design D6).
- [x] 4.2 Add the Rust fixture test to `crates/giraph/tests/index.rs` (design D6).
- [x] 4.3 Add the `impact` test to `crates/giraph/tests/query.rs` (design D6).

## 5. Verify

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 5.2 Run `openspec validate rust-qualified-calls-and-impls --strict`.
- [x] 5.3 Run `giraph index .` on the giraph repository and check: USAGE edges to `cancel_on_signals` from `crates/giraph/src/hook.rs` and `crates/giraph/src/watch/daemon.rs`; IMPLEMENTS edges to `IndexStore` from `SqliteStore`, `MemStore`, and `AnyStore`.
