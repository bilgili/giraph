## Context

The Slang plugin (`lang/slang.rs`) is a port of the upstream row `CBM_LANG_SLANG`. It links the crate `tree-sitter-slang 0.3.1` and reuses four C-family hooks: `def_hook`, `defs_done`, `func_qn` and `class_qn`. The grammar extends `tree-sitter-cpp`. It adds `interface_specifier`, `extension_specifier`, `import_statement`, `property_declaration` and `associatedtype_declaration`. Generic parameters parse as `template_function` with `interface_requirements`, not as `template_declaration`.

The C-family hooks select behaviour through predicates of the enum `Lang` (`c_family.rs:47`). Slang is outside `cpp()` (C++ and CUDA) and outside `c_params()` (C, C++, CUDA, GLSL). Measured on one source text, indexed once as `.cpp` and once as `.slang`:

| Construct | C++ result | Slang result |
|---|---|---|
| `struct S { float eval(float x) {..} }` | Method `S.eval` | no node |
| `interface IBxdf {..}` | node | no node |
| `extension S { float twice() {..} }` | not C++ | Function `twice` |
| `namespace N { float g() {..} }` | Function `N.g` | Function `g` |
| Signature of `float h(T t)` | `(T t)` | empty |

`resolve_method_name` (`c_family.rs:1093`) reads the name of a `function_definition` in a class body only when `c_params()` is true. This one gate drops every Slang method.

Measured on `skinny`: 438 `import` statements in 105 files. 57 name a file in the directory of the importer. 409 name a file in the directory of the importer or in a parent directory of it. 29 need a compiler search path (`slangc -I`).

## Goals / Non-Goals

**Goals:**
- Slang definitions get the same qualified names, labels and signatures as the same C++ text.
- `interface` gives a node, and `extension` methods belong to the extended type.
- `.slangh` files are indexed.
- `import` resolves to a file, and a call to a top-level definition of an imported module gives a `CALLS` edge.

**Non-Goals:**
- A configured list of search paths (the `-I` of `slangc`). The ancestor probe covers 93 % of the `skinny` imports. A later change can add a manifest through `Resolver::manifests`.
- Resolution of `#include` for Slang, C or C++.
- A base edge from `extension S : I`. The extension gives no node, so it has no base list.
- A semantic pass through the `slangc` binary. It breaks hermetic and deterministic indexing.
- Type inference for a member call such as `t.eval()` with a generic receiver.

## Decisions

### D1. Slang takes the C++ declaration rules

`c_params()` adds `Lang::Slang`. This gives Slang methods (`resolve_method_name`) and signatures (`find_function_params`).

A new predicate `cpp_scopes()` is true for `Cpp`, `Cuda` and `Slang`. It replaces `cpp()` at the three scope sites:
- the enum member scope (`c_family.rs:697` and `:1016`, `c_enum_scope_is_class`);
- the out-of-line method scope `S::m` (`c_family.rs:1597`).

The sites for `template_declaration`, GoogleTest names and the trailing return type keep `cpp()`. The Slang grammar gives no `template_declaration`, and GoogleTest and trailing return types are not Slang. `preprocessor()` keeps Slang out, as upstream does. The preprocessed second pass (`post_extract`) stays C, C++ and CUDA only.

The Slang hooks add the C++ entries `usage_site`, `callee_first` and `namespace_kinds: &["namespace_definition"]`. They do not add `vars`, because `c_vars()` excludes Slang upstream and module variables are not in scope here.

Discarded: put `Slang` into `cpp()`. That turns on GoogleTest name rewriting and the template paths for Slang. A separate predicate names exactly the shared behaviour. Discarded: a separate Slang hook module. It copies the C++ declarator logic into a second owner.

### D2. The Slang row in `lang/slang.rs`

`rows.rs` stays generated and upstream-only. `lang/slang.rs` overrides fields of `rows::SLANG` with struct update syntax:
- `extensions: &["slang", "slangh"]`;
- `class_node_types`: the upstream list plus `interface_specifier`.

`defs::class_label_for_kind` maps `interface_specifier` to `Interface`. No other row lists `interface_specifier`, so the entry changes only Slang. `kind_for_label` already folds `Interface` to `Kind::Class`.

### D3. `extension` scopes its methods

The Slang `def` hook handles `extension_specifier` before the C-family `def_hook`. The node gives no definition. The hook walks its `field_declaration_list` with the class scope set to the text of the extended type, so each `function_definition` becomes a Method `<module>.S.twice` with parent `S`. This is the pattern of the Rust `impl_item` branch (`lang/rust.rs:147`).

- The extended type is a `type_identifier`: scope is its text.
- The extended type is any other node, such as a generic parameter `T` in `extension<T : I> T`: the methods are module-level Functions.
- An extension and its struct in one file share the scope `S`. No node key collides, because the extension adds no node for `S`.
- An extension in another file gives `<other module>.S.twice`. The methods do not join the struct of the defining file. The `Node key uniqueness` requirement is not affected.

Discarded: a Class node for each extension. Two nodes for `S` in one file collide on the key, and the rule "lowest start line wins" then hides the extension.

### D4. Slang imports

A new hook `slang_imports` runs `c_family::c_imports` (for `#include`) and then reads each `import_statement`:
- `import a.b;` and `__exported import a.b;` give an import with the module text `a.b`. The `__exported` form sets a flag on the import, so the resolver can follow it.
- `import "p/x.slang";` gives an import with the path text `p/x.slang`.

The `import_statement` is a direct child of `translation_unit`. The hook reads only that level.

### D5. The resolver `slang`

`src/slang_resolve.rs` implements `resolve::Lang` and `Resolver`, as `py_resolve.rs` does. Name `slang`, version 1, no manifests.

`import_file`, for module text `m` in the file in directory `d`:
1. Build the relative path `r = m` with each `.` changed to `/`, plus `.slang`. Build `r2` from `r` with each `_` changed to `-`. `slangc` tries both names.
2. For `d`, then each parent directory of `d` up to the tree top: probe `d/r`, then `d/r2`. The first path with facts wins.
3. A string import probes `d/<text>` only.

Each probe goes through `ModuleView::facts`, so the view records it as a dependency, present or absent.

`scope(file, name)`:
1. A top-level definition `name` of the file itself gives `Bound`.
2. Else each import of the file, in source order, gives the top-level definition `name` of the imported module. An `__exported` import of that module adds its own imports, to depth `MAX_DEPTH`.
3. One candidate gives `Bound(Some(..))`. Two or more distinct candidates give `Bound(None)`, by the D6 rule "exactly one target". No candidate gives `Unbound`.

`attr(m, name)`: the top-level definition `name` of module `m`. This proves `N.g` after the D1 namespace scope, and the member step of the core proves `S.m`.

The shared driver `resolve::run` gives call, import and base resolution. A base `IBxdf` that resolves to an `Interface` definition gets its edge type from the existing label rule. Calls that the resolver cannot prove keep the `USAGE` edge.

Discarded: probe every directory of the tree for a unique basename. `ModuleView` has no listing. A listing makes every Slang file depend on every other Slang file, and then one change re-resolves all of them.

### D6. Versions and status

The Slang `LangSpec` version changes from 3 to 4. The resolver is new. Both enter the engine fingerprint, so the next delta re-extracts every file once. `docs/port-status.md` sets the `slang` status to `done: 3 ported; first-party C++ rules, extension, imports (slang-first-class)`. Where a ported upstream case of `tests/parity_b10.rs` asserts the old Slang output, the test changes to the new output and cites this change.

## No TLA+ model

No TLA+ model: the change adds a pure resolver function and extraction rules. It has no shared state, no concurrency and no ordering protocol. The existing fold and dependency tests cover the delta behaviour of the new probes.

## Risks / Trade-offs

- [The ancestor probe can find a wrong file of the same name] → `slangc` searches the directory of the importer first, as the probe does. A name that two ancestor levels hold resolves to the nearer one, as with `slangc` and `-I .`.
- [29 `skinny` imports stay unresolved] → They keep their module-name edge. A search-path manifest can follow.
- [`c_params()` now includes Slang at shared sites] → The full `gg-extract` suite and the HLSL and GLSL parity cases stay green. Only Slang output changes.
- [The fingerprint change re-extracts existing graphs] → Expected once. The delta logic handles a fingerprint change.
