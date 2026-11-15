## Why

The Slang resolver does not prove a call in a method body unless the type of the method defines the called name in the same file. A call from a method to a free function, to a member of a base, or to a member that an `extension` in another module adds gives a `USAGE` edge. In the 105 Slang files of `skinny`, 96 such calls name exactly one free function: 74 in an imported module and 22 in the same file. The graph has 11 `CALLS` edges from a Method and 0 cross-file `CALLS` edges from a Method.

The change `slang-first-class` made the rule conservative on purpose (`openspec/changes/archive/2026-11-15-slang-first-class/design.md`, D5). A same-named member can hide a free function, and the resolver had no member lookup.

## What Changes

- The Slang `lexical` step does a member lookup at each type or namespace scope of a call. The lookup reads the members in the own file, the members in each imported module (extensions and reopened namespaces), and the members of each resolved base.
- When the lookup finds no member and every member source is known, the lookup continues to the enclosing scope and then to the module scope. A call in a method can then prove a free function of the own file or of an imported module.
- The `slang` resolver version changes from 1 to 2.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: a new requirement "Slang member lookup". The scenario "Call in a type body" of the requirement "Slang declarations and imports" changes: a call to a free function that no member hides gives a `CALLS` edge.

## Impact

- `crates/gg-extract/src/slang_resolve.rs`, `crates/gg-extract/tests/slang.rs`.
- The engine fingerprint changes once, because the resolver version changes. The next delta re-resolves every file.
- No extraction output changes. No change to Python, TypeScript or other languages.
