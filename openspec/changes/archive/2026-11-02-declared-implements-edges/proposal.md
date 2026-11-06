## Why

The graph builder types a base edge by the label of its resolved target: a proven `Interface` gives IMPLEMENTS, anything else gives INHERITS, and an unproven base gives INHERITS to its name. Only TypeScript and Python have resolvers. So every `implements` clause of Java, PHP, Kotlin, and C#, every protocol conformance of Swift, every `with` trait of Scala, and every unresolved `implements` of TypeScript (`implements Iterable<number>`) lands as INHERITS. A TypeScript `implements` of a type alias lands as INHERITS even when the resolver proves it. A Ruby `include M` records nothing. A question such as "which classes implement `Store`" has no answer through `impact` with `kinds: [IMPLEMENTS]`, while the source says it in plain syntax.

Three bugs in base collection block the same question: a Scala `extends Base with Store` is one base string `extends Base with Store`, a Swift `class A: Base, P, Q` keeps only `Base`, and a Kotlin `: Store by impl` keeps the text `Store by impl`.

The archived change `rust-qualified-calls-and-impls` added the `Impl` fact and the builder rule that turns it into an IMPLEMENTS edge. This change extends the fact to every language whose syntax declares an implementation.

## What Changes

- A new hook `implements` on `LangHooks`: for a class-like def node, the names the syntax declares as implemented. The generic def path pushes one `Impl { type_qn: def.qn, trait_name }` per name, right after it collects the bases.
- The builder types a base as IMPLEMENTS when an `Impl` of the same def names it, proven or not; otherwise the label rule for a proven base and INHERITS for an unproven one apply as today. An `Impl` that no base of its def names (Rust `impl`, Ruby `include`) gives an IMPLEMENTS edge by name, as today.
- Per language, the declared names are: Java and Apex, the `interfaces` field of a class, record, or enum; PHP, the `class_interface_clause`; TypeScript, TSX, and ArkTS, the `implements_clause`; Kotlin, a delegation specifier of a class or object that is not a constructor call; C#, every base of a struct and every base but the first of a class or record; Swift, every inheritance entry of a struct, enum, actor, or extension, and every entry but the first of a class; Scala, every base but the first of a class or object; Ruby, the arguments of `include` and `prepend` calls in a class or module body.
- Base collection fixes that the join needs: Scala splits the `extends_clause` into one base per type; Swift collects every inheritance entry and strips type arguments; Kotlin unwraps `explicit_delegation` and keeps the dotted path of a qualified base; Ruby cuts a base at the last `::`; a `type_list` accepts a `scoped_type_identifier`.
- The row versions of `java`, `apex`, `php`, `typescript`, `tsx`, `arkts`, `kotlin`, `csharp`, `swift`, `scala`, and `ruby` go up by one.
- Two pins change: the Scala bases `["extends Base with Mixin"]` in `tests/parity_b2_hooks.rs` become `["Base", "Mixin"]`, and the Ruby base `ActiveRecord::Base` in `tests/parity_b3/tables.rs` becomes `Base`. `PORTING.md` records every deviation.
- `docs/mcp-server.md` says that `impact` with `kinds: [INHERITS]` no longer lists declared implementors.
- Fixture tests pin the `Impl` rows per language and the builder rule.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: a new requirement "Declared implementations".

## Impact

- `crates/gg-extract`: `src/spec.rs` (the hook, its row in the shared-hooks table), `src/defs.rs` (the push, the `type_list` fix), `src/lang/{java,apex,php,typescript,tsx,arkts,kotlin,csharp,swift,scala,ruby}.rs` and `src/lang/b2_common.rs` (the hooks, the base fixes, the version bumps), `tests/parity_b2_hooks.rs` and `tests/parity_b3/tables.rs` (one pin each), `PORTING.md`, new `tests/declared_impls.rs`.
- `crates/giraph`: `src/graph/build.rs` (the kind rule), `tests/index.rs` (a fixture), `docs/mcp-server.md` (the `impact` note). `src/query` is unchanged: `impact` already follows IMPLEMENTS by name.
- Not in this change: Go (interfaces are implicit), Python (no implements syntax), C++ (one list for every base), Dart (`implements`, `with`), Groovy, a PHP trait `use` in a class body, Ruby `extend` (a singleton relation), and a resolver for any of the languages.
