## Why

A function, a method, a field, or a type alias names types in its signature. Today these names stay as raw text in the `signature` and `return_type` fields of the def. No edge links a symbol to the types that it takes, returns, or holds. An agent cannot ask "which functions take or return `GraphRepo`" or "which types does this function depend on". The agent benchmark (`giraph-bench`, results `bench/results/giraph-2026-11-02/`) shows that Rust `USAGE` edges almost only target call names: in three files, 283 `USAGE` edges point at lower-case call names and 27 at capitalized names, and most of those 27 are constants. So no edge kind answers a type question.

## What Changes

- A new edge kind `TYPE_REF`. It goes from the node of a def to the name of a type that the signature of the def names. The edge has no role: parameter, return, field, and generic bound give the same kind.
- A new fact field `Def::type_refs`: the type names of the def, in source order, without duplicates.
- A new hook `type_refs` on `LangHooks`. `new_def` calls it with the def node, so every def path gets the names without a change at its call site.
- Hooks for Rust (and RustAI, which reuses the Rust hooks), TypeScript, TSX, and Python. Each hook reads the type positions of the def node, reduces each type to a name, and drops primitive types, type parameters, the keywords of the row, and a short list of standard container, wrapper, and marker types per language.
- The builder adds one `TYPE_REF` edge to `Target::Name` for each name of each def. A `TYPE_REF` edge never targets a node id.
- `impact` follows `TYPE_REF` edges by name under `include_unproven` when `kinds` names `TYPE_REF`, as it follows `INHERITS` and `IMPLEMENTS` by name. `USAGE` by name now joins only when `kinds` names `USAGE` or `CALLS` or is empty, so a type or implementor query holds no call-name hits. The default `impact` call does not change. The `edge_kinds` filter of `file_graph` and the `kinds` argument of `impact` accept `TYPE_REF`, because both enums come from `EdgeKind::ALL`.
- The row versions of `rust`, `rustai`, `typescript`, `tsx`, `python`, and of the TypeScript hosts `html`, `vue`, `svelte`, and `astro` go up by one. `arkts`, which copies the TypeScript hooks, sets the hook to `None` and keeps its version. The engine fingerprint changes, so the next delta of each graph repository rebuilds every partition and adds the `TYPE_REF` edges. Old graph repositories need no backfill.
- The delta header stays at `v` 1. A binary without the change rejects a delta with a `TYPE_REF` record with the error `unknown edge kind`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: a new requirement "Signature type references".
- `code-graph-engine`: the requirement "Full index of a committed tree" lists `TYPE_REF`.
- `graph-query-server`: the requirement "Query tools" adds the `TYPE_REF` name rule of `impact` and limits `USAGE` by name to requests that name `USAGE` or `CALLS` or no kind.

## Impact

- `crates/gg-extract`: `src/facts.rs` (`Def::type_refs`), `src/spec.rs` (the hook and its row in the shared-hooks table), `src/defs.rs` (`new_def` calls the hook), new `src/type_refs.rs` (the shared name accumulator), `src/lang/rust.rs`, `src/lang/rustai.rs`, `src/lang/typescript.rs`, `src/lang/tsx.rs`, `src/lang/python.rs` (the hooks and the version bumps), `src/lang/{html,vue,svelte,astro}.rs` (the version bumps), `src/lang/arkts.rs` (`type_refs: None`), `crates/gg-toy-plugin/src/lib.rs` (the new field in its `Def` literal; an out-of-tree plugin that builds a `Def` must add the field too), new `tests/type_refs.rs`, `PORTING.md`.
- `crates/giraph`: `src/graph/model.rs` (the kind), `src/graph/codec.rs` (the error names the kind), `src/graph/tests.rs` (the kind generator), `src/graph/build.rs` (the edges), `src/query/mod.rs` (the `impact` name rule), `src/serve/tools.rs` (the tool descriptions), `tests/index.rs` (a fixture), `docs/mcp-server.md`, `README.md` if it lists the edge kinds.
- Not in this change: a role on the edge, a resolver that proves a type name to a node, Python bounds of PEP 695 type parameters, `TypeVar` detection, variables and constants with a type annotation, and the other languages (Go, Java, Kotlin, C#, C, C++, Swift, Scala, PHP, Dart, ArkTS, and the others with typed signatures).
