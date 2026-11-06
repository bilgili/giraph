## Why

A C++ call through a path records its callee as the full path text: `ns::f(x)` gives `ns::f`, `ns::Base::m()` gives `ns::Base::m`, `std::make_unique<Mem>()` gives `std::make_unique<Mem>`, and `Box<int>::make()` gives `Box<int>::make`. The query layer matches an unproven edge by its last `.`-segment (D13 of `add-mcp-query-server`), so a `::` path never matches the function name. The MCP tools `callers` and `impact` miss every namespaced call site. A path passed as a value (`apply(ns::f)`) records no usage. A qualified base (`struct D : public ns::Base`) keeps its path, so `impact` of `Base` with `include_unproven` misses `D`.

The archived change `rust-qualified-calls-and-impls` fixed the same gap for Rust. This change applies the same rule to the rows whose grammar produces a `qualified_identifier`: `cpp` and `cuda` for calls, usages, and bases; `hlsl` and `slang` for bases. The grammars of `c`, `objc`, `glsl`, `ispc`, and `dlang` have no `qualified_identifier`, so their output does not change.

## What Changes

- The callee of a `call_expression` whose function is a `qualified_identifier` is the innermost `name` of the path, without template arguments: `ns::f(..)`, `ns::Base::m(..)`, `::f(..)`, `Box<int>::make(..)`, and `std::make_unique<Mem>(..)` give `f`, `m`, `f`, `make`, and `make_unique`. A bare `g<int>(..)` keeps its callee `g`. A member call `obj.m(..)` and `p->m(..)` keep their spelling.
- A `qualified_identifier` that is a direct call argument records a USAGE of its innermost `name`: `apply(ns::f)` records `f`.
- A base of a class, struct, or union that is a `qualified_identifier` records its innermost `name`, without template arguments: `ns::Base` gives `Base`, `std::vector<int>` gives `vector`.
- The row versions of `cpp`, `cuda`, `hlsl`, and `slang` go up by one. The engine fingerprint changes and the next delta re-extracts every file of these languages.
- Four base pins in `tests/parity_b1.rs` lose their namespace prefix; `PORTING.md` records the deviation under the "Divergences" heading of "Batch B1".
- A fixture test in `crates/gg-extract/tests` pins the callee, usage, and base rows.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: a new requirement "C++ path calls and bases".

## Impact

- `crates/gg-extract`: `src/lang/c_family.rs` (the `callee_first` function, the `usage_site` change, the base rule), `src/lang/cpp.rs` and `src/lang/cuda.rs` (the `callee_first` wiring in their `HOOKS`, the version bumps), `src/lang/hlsl.rs` and `src/lang/slang.rs` (the version bumps), `tests/parity_b1.rs` (four pins), `PORTING.md`, a new `tests/cpp_paths_and_bases.rs`.
- `crates/giraph`: no code change. The builder already emits USAGE and INHERITS by name.
- Not in this change: a C++ resolver, a macro called through a path, and a pointer-to-member `&ns::f` as a value.
