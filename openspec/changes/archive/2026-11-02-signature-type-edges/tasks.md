## 1. Facts and hook

- [x] 1.1 Add `type_refs: Vec<String>` to `Def` in `src/facts.rs`, and the field to the `Def` literal of `crates/gg-toy-plugin` (design D2).
- [x] 1.2 Add `type_refs: Option<fn(&ExtractCtx, Node) -> Vec<String>>` to `LangHooks` in `src/spec.rs` and its row in the shared-hooks table (design D2).
- [x] 1.3 In `src/defs.rs`, set `def.type_refs` in `new_def` from the hook (design D2).
- [x] 1.4 Add `src/type_refs.rs`: the name accumulator that drops type parameters, keywords, and builtin names, and keeps each name once (design D4).

## 2. Language hooks

- [x] 2.1 Rust: functions, fields, tuple structs, enums, type aliases; the path, `Self`, and associated-type rules (design D3, D4).
- [x] 2.2 TypeScript and TSX: functions, interfaces, class properties, type aliases; on `TS_HOOKS` and `TSX_HOOKS` only (design D3, D4).
- [x] 2.3 Python: functions and class attributes; strings, attributes, and `Literal` (design D3, D4).
- [x] 2.4 Bump `rust`, `rustai`, `typescript`, `tsx`, `python`, `html`, `vue`, `svelte`, and `astro` by one; set `type_refs: None` on `arkts` (design D3, D8).
- [x] 2.5 Record the new fact in `PORTING.md` (design D2).

## 3. Engine, query, tools

- [x] 3.1 Add `EdgeKind::TypeRef` (`TYPE_REF`) in `src/graph/model.rs`; name the kind in the codec error; draw kinds from `EdgeKind::ALL.len()` in `src/graph/tests.rs` (design D1, D8, D9).
- [x] 3.2 Emit the `TYPE_REF` edges in `src/graph/build.rs` (design D5).
- [x] 3.3 In `impact`, match names for the requested kinds among `USAGE`, `INHERITS`, `IMPLEMENTS`, `TYPE_REF`, plus `USAGE` for `CALLS`, all four for an empty `kinds` (design D7).
- [x] 3.4 Update the `impact` and `file_graph` descriptions in `src/serve/tools.rs`, `docs/mcp-server.md`, and any edge-kind list in `README.md` (design D7).

## 4. Tests

- [x] 4.1 Add `crates/gg-extract/tests/type_refs.rs` (design D9).
- [x] 4.2 Add the ArkTS and Vue host checks to `tests/type_refs.rs` (design D3, D9).
- [x] 4.3 Add the Rust fixture to `crates/giraph/tests/index.rs` and the `impact` test (design D9).

## 5. Verify

- [x] 5.0 Re-run TLC on `design.tla` with `design.cfg` (design, TLA+ model).

- [x] 5.1 Measure the root delta and a full backfill of this repository before and after; record them in `measurements.md`.
- [x] 5.2 Run `impact` of `GraphRepo` with `kinds: ["TYPE_REF"]` on this repository and record the result.
- [x] 5.3 `cargo test` and `cargo clippy` are clean.
- [x] 5.4 `openspec validate signature-type-edges --strict` passes.
