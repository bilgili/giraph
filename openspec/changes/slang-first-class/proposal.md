## Why

giraph indexes Slang (`.slang`) at upstream parity, and that level is too low for real shader code. In the 105 Slang files of the `skinny` renderer, giraph drops every method in a `struct` body. It also gives no node for an `interface`, and it flattens namespaces. It gives empty signatures, does not index `.slangh` files, and does not resolve `import X;` to a file. So the graph has no cross-shader calls, and `impact` and `callers` show nothing for shader code.

The cause is one gate. The C-family hooks (`lang/c_family.rs`) select their behaviour with a `Lang` predicate. Upstream puts Slang in the C set, but the `tree-sitter-slang` grammar extends the C++ grammar. The C++ tree then goes through C rules.

## What Changes

- Slang takes the C++ rules of the C-family hooks for methods in a class body, namespace scopes and parameter signatures.
- A patched Slang data row claims the extensions `slang` and `slangh`. It adds `interface_specifier` as a class node type with the label `Interface`.
- An `extension S { .. }` block gives no node. Its methods get the qualified name `S.<method>`, as the methods of a Rust `impl S` block do.
- A Slang import hook reads `import a.b;` and `__exported import a.b;` as module imports.
- A new resolver `slang` proves the file of a module import and the target of a call through the imported modules.
- The Slang plugin version changes from 3 to 4. The new resolver adds its name and version to the engine fingerprint.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: a new requirement "Slang declarations and imports". The requirement "Import-aware resolution with edge strength" names the Slang probe order. The requirement "Table-driven LangSpec port" allows a patched row.

## Impact

- `crates/gg-extract`: `src/lang/c_family.rs`, `src/lang/slang.rs`, `src/rows_first_party.rs`, `src/plugin.rs` (`known_extension`), `src/defs.rs` (one label entry), `src/facts.rs` (`slang_modules`), new `src/slang_resolve.rs`, `src/lib.rs` (module line), new `tests/slang.rs`, `tests/linked_rows.rs`.
- `docs/port-status.md`: the `slang` row records the first-party divergence.
- The engine fingerprint changes once. The next delta re-extracts and re-resolves every file. No grammar, crate or submodule changes.
- Slang output no longer equals the upstream output. The change is deliberate, as for `cpp-qualified-calls-and-bases`.
