## Why

The Slang resolver does not prove a call in a method body unless the type of the method defines the called name in the same file. In the 105 Slang files of `skinny`, 96 calls from a Method name exactly one free function and stay `USAGE`. The graph has 11 `CALLS` edges from a Method and 0 cross-file.

The design review of this change found that Slang merges all scopes into one overload set and selects by argument types (`review.md` B1). So two rules on `develop` prove a call too early: "a member of the own type proves" and "the own file wins over the imports".

## What Changes

- The Slang resolver builds the Slang candidate set of a call: the members of the enclosing types, their visible extensions and their bases, the enclosing namespaces and the module scopes of the visible modules. It proves the call only when the set has exactly one definition and every member source is known.
- The Slang plugin records two new resolver-input facts: members that give no definition (`slang_members`) and extension bases (`slang_extensions`). It sets `slang_scope_open` for `implementing` and `using`.
- The Slang `LangSpec` version changes from 4 to 5. The `slang` resolver version changes from 1 to 2.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: a new requirement "Slang member lookup". The requirement "Slang declarations and imports" adds the two open-scope cases, and its scenario "Call in a type body" changes.

## Impact

- `crates/gg-extract/src/slang_resolve.rs`, `src/lang/slang.rs`, the Slang branches of `src/lang/c_family.rs`, `src/facts.rs`, `tests/slang.rs`, and one delta test in `crates/giraph/src/graph/incremental_tests.rs`.
- The engine fingerprint changes once. The next delta re-extracts and re-resolves every file.
- The graph output of extraction does not change. Python, TypeScript and other languages do not change.
