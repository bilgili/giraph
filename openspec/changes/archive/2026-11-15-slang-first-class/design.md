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

Measured on `skinny`, 105 Slang files:
- Baseline graph: 593 Function, 119 Class, 0 Method, 0 Interface, 0 `CALLS`, 411 `IMPORTS` edges that target a name only.
- 438 `import` statements. 57 name a file in the directory of the importer. 409 name a file in the directory of the importer or in a parent directory.
- 0 `__exported` imports, 0 string imports, 0 `#include`, 0 `.slangh` files, 0 namespaces, 1 `extension`.

The design review (`review.md`) found 3 blocking and 8 changing issues. This version folds them in. The section "Review disposition" lists each finding.

## Goals / Non-Goals

**Goals:**
- Slang methods, interfaces and namespace functions get definitions, with parameter signatures.
- `extension` methods belong to the extended type.
- `.slangh` files are indexed.
- `import a.b;` resolves to a file. A call to a top-level definition of an imported module gives a `CALLS` edge when exactly one definition proves it.

**Non-Goals:**
- A configured list of search paths (the `-I` of `slangc`). A later change can add a manifest through `Resolver::manifests`.
- Following `__exported import` re-exports. `skinny` has none. Without it, the resolver needs no re-export walk and no visited set.
- Resolution of `import "path";` and of `#include`. Both keep their current name-targeted `IMPORTS` edge.
- Qualified callees (`N::g()`, `S::k()`). They keep their current callee text and give a `USAGE` edge.
- A base edge from `extension S : I`, and definitions for `__init`, `property`, `__subscript` and `associatedtype`.
- A semantic pass through the `slangc` binary. It breaks hermetic and deterministic indexing.

## Decisions

### D1. Slang takes the C++ declaration rules

`c_params()` adds `Lang::Slang`. This gives Slang methods (`resolve_method_name`, `c_family.rs:1093`) and signatures (`find_function_params`, `c_family.rs:456`).

A new predicate `cpp_scopes()` is true for `Cpp`, `Cuda` and `Slang`. It replaces `cpp()` at one site: the namespace scope of a free function (`c_family.rs:697`). Every other `cpp()` site keeps `cpp()`:
- the template sites (`:304`, `:347`, `:622`): the Slang grammar gives no `template_declaration`;
- the GoogleTest names (`:685`) and the trailing return type (`:544`): not Slang;
- the out-of-line definition (`:706`) and the out-of-line call scope (`:1597`): the two sites must agree, and `S::m` definitions are not in scope;
- the enum member scope (`:1016`): Slang does not reach it.

`preprocessor()`, `c_enum()` and `c_vars()` keep Slang out, as upstream does.

The Slang hooks add `namespace_kinds: &["namespace_definition", "extension_specifier"]`. The unified walk then opens the call scope of a namespace and of an extension body (`unified.rs:256`), so a call in `S.twice` has the scope `a.S.twice`, the QN of its definition (`c_family.rs:18`). The Slang hooks do not add `callee_first`, `usage_site` or `vars`.

Consequence: the signature is part of the node key (`graph/build.rs:213`). Every Slang Function node id changes once. Overloads that one node merges today become separate nodes.

Discarded: put `Slang` into `cpp()`. That turns on GoogleTest names and the template paths. Discarded: a separate Slang hook module. It copies the C++ declarator logic into a second owner.

### D2. A patched row in `rows_first_party.rs`

`rows.rs` stays generated and upstream-only. A language module may add only the grammar, the hooks and the version (test `same_data`, `tests/linked_rows.rs:112`). So the Slang data changes live in a data row:
- `rows_first_party::SLANG = LangSpec { extensions: &["slang", "slangh"], class_node_types: <upstream list> + "interface_specifier", ..rows::SLANG }`;
- `rows_first_party::PATCHED_ROWS = &[&SLANG]`: rows that replace the upstream row of the same name.
- `rows_first_party::data_rows()` is the one owner of the full data table: `ALL_ROWS`, with each patched row in place of its upstream row, followed by `FIRST_PARTY_ROWS`.

`lang/slang.rs` builds its `SPEC` from `rows_first_party::SLANG`. The tests `same_data` and `rows_have_unique_names_and_extensions`, and `Registry::known_extension` (`plugin.rs:238`), read `data_rows()`. The requirement "Table-driven LangSpec port" changes to allow a patched row.

`defs::class_label_for_kind` maps `interface_specifier` to `Interface`. No other row lists `interface_specifier`, so the entry changes only Slang.

### D3. `extension` scopes its methods

`c_family::def_hook` gets a `Lang::Slang` branch for `extension_specifier`, before its class branch. The node gives no definition. The branch takes the class QN of the extended type from `compute_class_qn` and passes it to `extract_class_methods` and `push_class_body_children`. Each `function_definition` in the body becomes a Method `<module>.S.twice` with parent `<module>.S`.

- `extension S` and `struct S` in one file share the QN `a.S`. No node key collides, because the extension adds no node.
- An extension in another file gives `<other module>.S.twice`.
- A generic extension (`extension<T : I> T`, `__generic<T : I> extension T`) parses with the name `T`. Its methods become `<module>.T.m`, as the methods of a Rust blanket `impl<T> X for T` do (`lang/rust.rs:161`).

Discarded: a Class node for each extension. Two nodes for `S` in one file collide on the key, and the rule "lowest start line wins" then hides the extension.

### D4. Slang module imports

A new hook `slang_imports` replaces the generic import path for Slang:
- It runs `c_family::c_imports` for `#include`, unchanged.
- It reads each `import_statement` that is a direct child of `translation_unit`. It pushes an import with the module text: the dotted identifiers without the keywords `__exported` and `import`. This fixes the current text `import cam_utils` for `__exported import cam_utils;`.
- It also reads each conditional import: an import in a preprocessor conditional block (`#if`, `#ifdef`, `#elif`, `#else`) at the top level. `tree-sitter-slang 0.3.1` parses it as a `declaration` whose first token is `import` or `__exported`, or as a nested `import_statement`. The hook takes the node text without the keywords and the `;`. If the rest is a dotted identifier, the hook pushes a module import, as for a direct child. Else the hook sets `slang_scope_open`.
- A conditional import joins the module imports of every branch. The D5 rule "exactly one module with exactly one definition" then applies over the union of all branches. The rule stays sound: a name that one branch module defines and no other visible module defines has that one target in every configuration that compiles the call.
- It records the index of each module import in `FileFacts::imports` in `FileFacts::slang_modules: Vec<usize>`. The gate is a property of the import fact, not of its text, so `#include "b"` and `import b;` stay apart. `FileFacts` derives `Default`, so no other language changes. This follows the precedent of `es_namespace` and `py_namespace`.
- `import "p/x.slang";` parses as `import_declaration`. It keeps its current generic import.
- It sets `FileFacts::slang_scope_open` when the file has an `#include`, an `__include`, a string import, or an import that is not a top-level or conditional module import. These bring names into the file that the resolver does not follow.
- It sets `FileFacts::slang_exports_open` when the file has an `__exported import`, an `#include` or an `__include`. These export names of other files through this file.

### D5. The resolver `slang`

`src/slang_resolve.rs` implements `resolve::Lang` and `Resolver`, as `py_resolve.rs` does. Name `slang`, version 1, no manifests. The resolver reads other files only through `ModuleView`, so `graph::build` records every probe on the importing file.

One function, `module_file(view, dir, text)`, owns the probe order. `import_file` and `scope` both call it:
1. If `text` is not in `slang_modules`, return no file. `#include` and string imports never probe.
2. Build `r` from `text`, with each `.` changed to `/`, plus `.slang`. Build `r2` from `r` with each `_` changed to `-`.
3. For `dir`, then each parent directory up to the tree top: probe `dir/r`, then `dir/r2` when `r2 != r`. The first path with facts wins.

The shared core gets one new seam: `resolve::Lang::lexical(file, encl, head) -> Lookup`. Its default is the current core `lexical` step, so Python and TypeScript do not change. The core `value` calls `cx.lexical` first and falls back to `cx.scope` only on `Unbound`.

The Slang `lexical` walks the QN prefixes of the call scope `encl`, innermost first, down to the module top:
1. A prefix that is a Function or Method definition: continue outward.
2. Any other prefix is a type or namespace scope, such as `a.S` of a method, `a.S` of an extension method (no definition), or `a.N`. A three-way lookup of `<prefix>.<head>` in the file: one gives `Bound(Some)`, more than one gives `Bound(None)`. No member gives `Bound(None)`: the member can come from a base, from an extension in another file, or from an imported module that reopens the namespace.
3. At the module top: `Unbound`, so the core calls `scope`.

So a call inside a type or namespace body proves only through the definitions of its own file. A free function at the top level resolves through `scope`.

`scope(file, name)` uses a three-way lookup per module: absent, one definition, more than one.
1. The file itself: one gives `Bound(Some)`. More than one gives `Bound(None)`.
2. Else, if `slang_scope_open` is set, `Bound(None)`.
3. Else each module import of the file. An import with no file gives `Bound(None)`: the name can come from that unresolved module. An imported module with `slang_exports_open` also gives `Bound(None)`.
4. Else collect the imported modules that define `name`. Exactly one module with exactly one definition gives `Bound(Some)`. Any other count with a definition gives `Bound(None)`. No definition gives `Unbound`.

`attr` is not reached, because `scope` never returns a module value. It returns `None`. The core member step (`Val::Def`) proves `S.m` for a dotted callee.

The shared driver `resolve::run` gives call, import and base resolution. A base `IBxdf` that resolves to an `Interface` definition gets its edge type from the existing label rule. A call that the resolver cannot prove keeps the `USAGE` edge.

Discarded: probe every directory of the tree for a unique basename. `ModuleView` has no listing. A listing makes every Slang file depend on every other Slang file, and then one change re-resolves all of them.

### D6. Versions and status

The Slang `LangSpec` version changes from 3 to 4. The resolver is new. Both enter the engine fingerprint, so the next delta re-extracts every file once. `docs/port-status.md` sets the `slang` status to `done: 3 ported; patched row and first-party rules (slang-first-class)`.

## TLA+ model

`design.tla` and `design.cfg` model the probe order and incremental re-resolution: 3 directories, 7 files, the `_` to `-` variant, and a re-export cycle. A commit flips file presence, export lines and definitions. The fold is updated by the dependency rule of `graph/affected.rs`. TLC checks that the folded resolution equals a full resolution after every commit, and that the nearer module wins.

| Config | Result |
|---|---|
| `design.cfg`, 2 edits per commit | pass, 323,584 states generated, 4,096 distinct |
| 3 edits per commit | pass, 1,224,704 states generated |
| Depth-first walk without a visited set | `FoldEqualsFull` passes, `WorkBound` fails on a cycle |
| Mutant: record only found files | `FoldEqualsFull` fails in 2 states |
| Mutant: do not record re-export probes on the importer | `FoldEqualsFull` fails in 2 states |

The two mutants show both rules: record every absent probe, and record every probe on the importing file. `graph/build.rs:414` does both when the resolver reads only through `ModuleView`. This design does not follow re-exports, so the cycle and `WorkBound` cases do not apply to the code.

## Review disposition

| Finding | Disposition |
|---|---|
| R1 extension call scope | Accepted: D1 `namespace_kinds`, D3 `def_hook` branch |
| R2 row data in the language module | Accepted: D2 patched row |
| R3 `__exported` flag, include vs import | Accepted in part: `slang_modules`; re-exports dropped (non-goal) |
| R4 string imports | Accepted: non-goal, current edge kept |
| R5 `callee_first` gives wrong targets | Accepted: hook not added |
| R6 wrong `cpp()` sites | Accepted: D1 changes only `:697` |
| R7 generic extension name `T` | Accepted: Rust blanket precedent |
| R8 overload and unresolved-import proofs | Accepted: D5 three-way lookup |
| R9 re-export walk | Not applicable: re-exports dropped |
| R10 `../` normalization | Not applicable: string imports dropped |
| R11 requirement overclaims | Accepted: spec names each rule |
| R12 namespace `attr` | Accepted: D5 text corrected |
| R13 node ids change | Accepted: D1 consequence |
| R14 `usage_site` | Accepted: hook not added |
| R15 generic struct QNs keep parameters | Noted: out of scope |
| R16 ancestor probe is a heuristic | Accepted: risk text corrected |
| R17 no corpus for several features | Accepted: features dropped |
| R18 `extension S : I` as `Impl` | Noted: later change |
| R19 parity task likely empty | Accepted: task 4.3 checks |
| R20 TLA+ section out of date | Accepted: section replaced |

## Risks / Trade-offs

- [The ancestor probe is a heuristic] → `slangc` searches the directory of the importer and its `-I` paths, not parent directories. A name that two levels hold resolves to the nearer one. A project with a different search path gets a wrong `CALLS` edge only when the wrong file defines the called name exactly once.
- [`slangc` file-name rules] → The order in which `slangc` tries the `_` and `-` spellings, and case-insensitive file systems, are not modelled. The resolver matches bytes exactly, as git paths are.
- [The own file wins over imports] → Slang overload resolution can select an imported `f(int)` over an own `f(float)`. The resolver then gives a wrong `CALLS` edge. The resolver has no argument types, so the design accepts this.
- [Calls in a type body to imported free functions stay `USAGE`] → The `lexical` rule is conservative. The pre-merge review measures the loss on `skinny`.
- [About 7 % of `skinny` imports stay unresolved] → They keep their name-targeted edge. Names in their files stay unproven, by D5 step 2.
- [`c_params()` now includes Slang at shared sites] → The change adds only Slang. GLSL is already in `c_params()`, and HLSL stays out. No HLSL or GLSL row lists `interface_specifier`. The full `gg-extract` suite stays green.
- [The fingerprint change re-extracts existing graphs] → Expected once. The delta logic handles a fingerprint change.
