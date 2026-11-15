## 1. Shared rule

- [ ] 1.1 Parse one fixture for the `c` row and for the `tsx` and `cuda` rows and confirm the kinds of design D2. Correct the table in `design.md` if a grammar differs.
- [ ] 1.2 Add `Call::receiver_is_expression` to `src/facts.rs` (design D4).
- [ ] 1.3 Add `ChainSpec` and `chain_callee` to `src/calls.rs`, in the core call path before the row hooks (design D1).
- [ ] 1.4 Give the Rust rows a `ChainSpec` and remove `name_chain` from `src/lang/rust.rs`. Keep `tests/rust_method_chains.rs` and `tests/rust_paths_and_impls.rs` green with no change.
- [ ] 1.5 Return no target in `resolve::run` for a call with `receiver_is_expression` (design D4).

## 2. Rows

- [ ] 2.1 Add the `ChainSpec` of `python`, and accept the bare name in `string_dispatch` (design D2, D4).
- [ ] 2.2 Add the `ChainSpec` of the shared hooks of `typescript`, `tsx`, `arkts`, and `javascript` (design D2).
- [ ] 2.3 Add the `ChainSpec` of `java` (design D2).
- [ ] 2.4 Add the `ChainSpec` of `c`, `cpp`, and `cuda`, with `.` for a pointer access (design D2, D3).
- [ ] 2.5 Add the `ChainSpec` of `kotlin` (design D2).
- [ ] 2.6 Drop the `Usage` fact of a bare parameter name in `src/usages.rs` (design D5).
- [ ] 2.7 Bump the ten row versions and the two resolver versions (design D6).

## 3. Tests and documents

- [ ] 3.1 Add `crates/gg-extract/tests/member_call_chains.rs` and the proof tests (design D7).
- [ ] 3.2 Update the parity pins that change, and record each deviation in `PORTING.md`.
- [ ] 3.3 Add a query test: `callers` of a C++ method with `include_unproven` finds a call through `->`.

## 4. Verify

- [ ] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 4.2 Index `skinny` at `fe91152f` and count the Python `USAGE` edges with a `(` in `to_name`. The count must be 0.
- [ ] 4.3 Run `openspec validate callee-name-chains --strict`.
