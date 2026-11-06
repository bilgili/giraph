## Why

A call with explicit type arguments on its callee records a callee text that holds the arguments, or records nothing:

- C#: `Enumerable.Empty<string>()` gives `Enumerable.Empty<string>`. The last `.`-segment is `Empty<string>`, so the query layer never matches `Empty`. A bare `Helper<int>(3)` records no call at all.
- Scala: `foo[Int](3)` and `Mem.make[Int]()` record no call at all.

The archived change `rust-qualified-calls-and-impls` fixed the same form for Rust (`parse::<u32>(..)` gives `parse`). This change applies the same rule to C# and Scala. TypeScript, Java, and Kotlin already keep the type arguments out of the callee.

## What Changes

- C#: the callee of an `invocation_expression` whose function is a `generic_name` is its `identifier` child; a `member_access_expression` whose `name` is a `generic_name` gives `expression.identifier`. `Helper<int>(..)` gives `Helper`, `Enumerable.Empty<string>(..)` gives `Enumerable.Empty`.
- Scala: the callee of a `call_expression` whose function is a `generic_function` is the callee of its `function` field. `foo[Int](..)` gives `foo`, `Mem.make[Int](..)` gives `Mem.make`.
- The row versions `csharp` and `scala` go up by one. The engine fingerprint changes and the next delta re-extracts every file of these languages.
- No parity pin changes: no C# or Scala pin holds a callee with type arguments. `PORTING.md` records the deviation under the C# and Scala rows of batch B2.
- A fixture test per language in `crates/gg-extract/tests` pins the callee rows.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: a new requirement "Callees with type arguments".

## Impact

- `crates/gg-extract`: `src/lang/csharp.rs` and `src/lang/scala.rs` (a `callee_first` hook each, the version bumps), `PORTING.md`, new `tests/csharp_type_arguments.rs` and `tests/scala_type_arguments.rs`.
- `crates/giraph`: no change.
- Not in this change: Swift. A probe of the extractor recorded nothing for `Foo<Int>.bar()`, `Array<Int>.init()`, and `generic<Int>(4)`, while the node types of tree-sitter-swift 0.7.1 suggest that `Foo<Int>.bar()` is a `navigation_expression` whose text the hook keeps. The two sources disagree, so a Swift change follows once a parse of these forms settles the head kinds.
