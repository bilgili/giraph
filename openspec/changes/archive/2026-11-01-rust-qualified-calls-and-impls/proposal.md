## Why

The agent benchmark on the giraph repository (`bench/results/giraph-2026-10-31/findings.md`) found two gaps in the Rust extraction:

1. A call through a path, such as `supervise::cancel_on_signals()` or `crate::sync::fold_at(&repo, ..)`, records its callee as the full path text. The query layer matches an unproven edge by its last `.`-segment, so a path with `::` never matches the function name. The MCP tools `callers` and `impact` miss every such call site (callers 2 of 4, impact 0 of 2 in the benchmark; `git grep -w` finds them all). A call with a turbofish, such as `parse::<u32>(s)`, records nothing at all.
2. An `impl Trait for Type` block records no edge from the type to the trait. The graph of the giraph repository has 0 IMPLEMENTS edges, so "which types implement `IndexStore`" has no answer (0 of 3), while GitNexus answers 3 of 3.

## What Changes

- The Rust callee of a `call_expression` whose function is a `scoped_identifier`, with or without a turbofish, is the last path segment: `a::b::f(..)`, `crate::m::f(..)`, `Self::f(..)`, `Type::method(..)`, and `Type::method::<T>(..)` give the callee `f` or `method`, the same as a bare `f(..)`. A bare turbofish call `parse::<u32>(..)` gives `parse`; `s.parse::<u32>()` gives `s.parse`. A path passed as a value (`map(Self::f)`) records the same last segment as its USAGE name.
- An `impl Trait for Type` block records a new fact, `Impl { type_qn, trait_name }`. The graph builder turns it into one IMPLEMENTS edge from the Class node of `Type` in the same file to the trait name (the last path segment, without generic arguments). An inherent `impl Type` block and a negative `impl !Trait for Type` block record no fact.
- `impact` with `include_unproven` also follows INHERITS and IMPLEMENTS edges to the node's name, for the kinds the request names. Without this the new edges are in the delta but no MCP tool reaches them.
- The `rust` row version goes from 2 to 3 and the `rustai` row version from 1 to 2, so the engine fingerprint changes and the next delta re-extracts every file.
- The parity pin `Self::make` in `tests/parity_b4_special.rs` becomes `make`; `PORTING.md` records the deviation under "Batch B4".
- A fixture test in `crates/gg-extract/tests` pins the expected rows. An index test in `crates/giraph/tests` pins the IMPLEMENTS and USAGE edges of a Rust fixture repository. A query test pins the `impact` rule.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: a new requirement "Rust path calls and trait implementations".
- `graph-query-server`: the requirement "Query tools" makes `impact` with `include_unproven` follow INHERITS and IMPLEMENTS edges by name.

## Impact

- `crates/gg-extract`: `src/facts.rs` (new `Impl`, `FileFacts::impls`), `src/lib.rs` (the export), `src/lang/rust.rs` (the `callee_first` hook, the `usage_site` change, the impl fact, the version bump), `src/lang/rustai.rs` (the version bump), `tests/parity_b4_special.rs` (the pin), `PORTING.md`, a new `tests/rust_paths_and_impls.rs`.
- `crates/giraph`: `src/graph/build.rs` (the IMPLEMENTS edge from an `Impl` fact), `src/query/mod.rs` (`unproven_to` by kinds), `tests/index.rs` (a Rust fixture), `tests/query.rs` (the `impact` rule).
- The engine fingerprint changes once. Existing graphs re-extract every file at the next delta; the delta logic already handles this.
- Not in this change: a Rust resolver. The trait name and the callee stay unproven name targets, so `callers` and `impact` need `include_unproven` to reach them, as they do for every Rust call today.
