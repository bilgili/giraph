## Context

The rows `rust`, `csharp`, and `kotlin` have no resolver. Each call is a `USAGE` edge by name, each base is an edge by name, and each import is an `IMPORTS` edge to its text.

- Rust: the import hook reads only the `use` declarations at the top level of the file. It records the text of the declaration, with its `use_list` and with a visibility prefix (`pub use h::i`; `pub(crate) use j::k` gives a broken text). Two parity pins hold that text: `tests/parity_b4_special.rs:225-233` and the table row `rust_pub_use`. An `extern_crate_declaration` records nothing. The hook `callee_first` returns nothing for a bare identifier, so the callee of `h2(3)` comes from the generic path; the hook `callee_resolve` runs after the callee is known. The imports of a file are extracted before the walk (`lib.rs:206-208`), so a call hook can read `ctx.facts.imports`.
- C#: the `implements` hook runs for each class during the walk of the definitions. It names every base but the first of a class or record (archived change `declared-implements-edges`, because the syntax does not tell a base class from an interface). An interface that the file declares after the class is not in the facts at that time. The builder (`build.rs:254-273`) turns each `Impl` fact into an `IMPLEMENTS` edge. A base with a qualifier keeps it in the text (`Outer.INested`).
- Kotlin: `kotlin.rs:187` makes each `simple_identifier` under a `navigation_suffix` a usage site, in a call and outside a call. The pin `parity_b2_hooks.rs:258` holds `other(x.y)` → `y`.

## Goals / Non-Goals

**Goals:**
- One import for each name that a Rust `use` brings into scope.
- A Rust call through a top-level alias matches the name of the definition.
- A C# implementor in the file of its interface is an `IMPLEMENTS` edge, in each order of the two declarations.
- One edge for one Kotlin member call.

**Non-Goals:**
- A resolver for Rust, C#, or Kotlin.
- A naming rule for C# interfaces (`I` and an upper-case letter). `IPAddress` is a class.
- An alias of a `use` inside a function or a `mod` block.

## Decisions

### D1. Rust: one import for each leaf of a `use` tree

The Rust import hook walks each `use_declaration` at any depth of the file to its leaves. For each leaf it records one `Import` fact. The module path is the full path of the leaf, joined by `::`, with no visibility prefix and no leading `::`. The local name is the alias when the leaf has one, else the last name.

| Declaration | Imports (path, local name) |
|---|---|
| `use a::b;` | `a::b`, `b` |
| `use a::{b, c::d};` | `a::b`, `b`; `a::c::d`, `d` |
| `use a::b as x;` | `a::b`, `x` |
| `use a::*;` | `a::*`, none |
| `use a::{self, b};` | `a`, `a`; `a::b`, `b` |
| `use l::{self as m};` | `l`, `m` |
| `pub use h::i;` and `pub(crate) use j::k;` | `h::i`, `i`; `j::k`, `k` |
| `use ::std::fmt;` | `std::fmt`, `fmt` |
| `extern crate x;` and `extern crate x as y;` | `x`, `x`; `x`, `y` |

The edge goes from the Module node of the file, as today. The two pins change: `std::io::{self, Write}` becomes two imports, `pub use crate::a::B` loses its prefix, and `mod m { use inner::X; }` records `inner::X`. `PORTING.md` records each as a deviation.

### D2. Rust: a top-level alias records the name of its leaf

The Rust `callee_resolve` hook reads `ctx.facts.imports`. An alias is an import of a top-level `use` whose local name differs from the last name of its path. When the callee of a call is exactly an alias, the hook replaces it with that last name: `h2(3)` gives `helper`.

The hook makes no change when `ctx.facts.defs` holds a definition with the alias name; a function of the file shadows the alias. An alias `as _` gives no entry.

The rewrite applies only when the function of the call is a plain identifier (or a macro name). A path call `x::h2()` or `Self::sa()` has the callee `h2` after the path rule, but it does not go through the alias, so it keeps its callee.

The alias map and the set of definition names are built one time for each file, from the top-level `use` declarations, before the walk of the calls. The hook then makes one lookup for each call. A scan of the imports and the tree for each call is quadratic in the size of the file.

The rule covers a top-level `use` only.
`ponytail: no scopes; an alias of a use inside a function or a mod block gives no rewrite, and a local variable of the alias name is not seen. Add a scope key if a wrong match appears.`

Discarded: the rewrite in `callee_first`. That hook does not see a bare identifier, and the change `callee-name-chains` rewrites it. Also discarded: a map of every `use` of the file; an alias of `mod tests` would then rewrite a call anywhere in the file.

### D3. C#: the first base in the same file

The `csharp` row gets a `defs_done` pass over the definition facts of the file, after the walk. For each class or record, it takes the first base and its last `.` segment. When the file has exactly one class-like definition of that name, and its label is `Interface`, the pass adds `Impl { type_qn, trait_name }` for that base. The builder then writes an `IMPLEMENTS` edge, with no change of its own. In every other case the first base stays an `INHERITS` edge.

The pass runs after every definition of the file is known, so the order of the class and the interface does not matter. A partial class is one definition for each part, and the pass handles each part.

`docs/mcp-server.md` and the `impact` description get one sentence: for C#, the first base of a class is an `INHERITS` edge unless the interface is in the same file, so a query for the implementors of a C# interface names both kinds.

Discarded: the test in the `implements` hook. An interface that the file declares after the class is not in the facts yet. Also discarded: treat a name that starts with `I` and an upper-case letter as an interface; the rule turns a base class such as `IPAddress` into an implementation.

### D4. Kotlin: a member name is a usage site only as an argument

The `simple_identifier` of a `navigation_suffix` is a usage site only when its `navigation_expression` is a direct call argument, also in parentheses (`other((x.y))`), as the rule for an identifier argument already accepts. This is the rule that the `property_identifier` of TypeScript and the `field_identifier` of Go have. The pin `other(x.y)` → `y` stays.

So `this.bump()` gives one edge (the call), and `a.b.c()` gives one edge. The text of that edge comes from the callee rule, which the change `callee-name-chains` owns.

### D5. Versions

The row versions of `rust`, `rustai`, `csharp`, and `kotlin` each go to one above their value at the time of the merge.

### D6. Tests

- `crates/gg-extract/tests/rust_use_leaves.rs`: each row of the table of D1, a `use` inside a function and inside `mod tests`, the alias call of D2, an alias with a function of the same name in the file, and an alias inside `mod tests` with a call of that name at the top level (no rewrite).
- `crates/gg-extract/tests/csharp_first_base.rs`: an interface before its implementor, an interface after its implementor, an interface in another file, a base class in the same file, a base `Outer.INested`, and a class and an interface of one name in two namespaces (no implementation).
- `crates/gg-extract/tests/kotlin_member_names.rs`: `this.m()`, `w.m()`, `a.b.c()`, a bare `m()`, and `other(x.y)`.

## No TLA+ model

No TLA+ model: this change replaces facts of pure per-file functions. It has no state machine, no concurrency, and no ordering between steps. The design review confirmed this.

## Risks / Trade-offs

- [A Rust file with many `use` lists gets more `IMPORTS` edges] → Each edge names one path. The edge count of a file stays below its count of names.
- [The C# rule covers only the same file] → The document tells an agent to name both kinds. A resolver would give the full answer.
- [Two Rust parity pins change] → `PORTING.md` records the deviations.
- [A Kotlin name after a `.` outside a call loses its `USAGE` edge] → It was a value read, which no other row records.
