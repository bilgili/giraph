## Why

A probe of nine languages with giraph 1.0.1 found three defects that each belong to one language row:

1. **Rust `use` declarations.** `use util::{helper, Widget, LIMIT};` records one import with the text `util::{helper, Widget, LIMIT}`. A `use` inside a function or a `mod` block records no import, and `extern crate` records none. A call through an alias (`use crate::other::helper as h2;` and `h2(3)`) records the callee `h2`, so `callers` of `helper` with `include_unproven` does not find the call.
2. **C# first base.** `class Widget : IShape` records an `INHERITS` edge, because the first base of a class counts as its base class (archived change `declared-implements-edges`). `impact` with `kinds: ["IMPLEMENTS"]` returns no implementor, and `docs/mcp-server.md` says that a C# interface entry is an `IMPLEMENTS` edge.
3. **Kotlin member names.** Each name after a `.` gives a `USAGE` edge of its own. `this.bump()` records `bump` and `this.bump`; `a.b.c()` records `a.b.c`, `b`, and `c`. Each member call counts two or more times in `callers` and `callees`.

## What Changes

- Rust: each leaf of a `use` tree records one import, at any depth of the file. The import text is the full path of the leaf with `::`, with no visibility prefix. An `extern crate` declaration records one import.
- Rust: a call whose callee is an alias of a `use` leaf at the top level of the file records the last name of that leaf, unless the file defines that alias name itself.
- C#: the first base of a class or record is an implementation when the same file defines exactly one type of that name and it is an interface.
- C#: `docs/mcp-server.md` and the description of the `impact` tool say that the first base of a C# class is an `INHERITS` edge in every other case.
- Kotlin: a member name gives a `USAGE` edge only when its member access is a direct call argument. A member call then records one edge.
- The row versions of `rust`, `rustai`, `csharp`, and `kotlin` go up.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: three new requirements: "Rust use declarations", "C# first base in the same file", and "Kotlin member names".

## Impact

- `crates/gg-extract`: `src/lang/rust.rs` and `src/lang/rustai.rs`, `src/lang/csharp.rs`, `src/lang/kotlin.rs`, `tests/parity_b4_special.rs` and the row table (two Rust pins), `PORTING.md`, new fixture tests.
- `crates/giraph`: `src/serve/tools.rs` (one sentence of the `impact` description). `docs/mcp-server.md`.
- The engine fingerprint changes once.
- Not in this change: the Rust path rule (`Type::method` records `method`). The archived change `rust-qualified-calls-and-impls` owns that rule and its trade-off. Also not in this change: the callee text of a Kotlin member call (`f().g`, `w?.bump`). The change `callee-name-chains` owns it.
