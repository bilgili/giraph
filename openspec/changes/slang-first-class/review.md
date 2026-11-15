# Design review: slang-first-class

Scope: `proposal.md`, `design.md`, `tasks.md`, `specs/code-graph-engine/spec.md`, judged against the code at `2d63560`.

Method:
- Read the code paths that the design names.
- Parsed real Slang samples with `tree-sitter-slang 0.3.1` (scratch dumper).
- Indexed the samples with the current `giraph index` binary.
- Counted the constructs in the 105 `skinny` shaders.
- Modelled D5 and the delta rule in TLA+ (`design.tla`, `design.cfg`) and ran TLC.

Severity: BLOCK = fix the design before code. CHANGE = fix the design text, small. NOTE = record or decide.

## Summary

| ID | Sev | Finding |
|---|---|---|
| R1 | BLOCK | Extension methods get no call scope. Def QN `a.S.twice`, call scope QN `a.twice`. |
| R2 | BLOCK | D2 row override breaks the `same_data` test and the "Table-driven LangSpec port" requirement. |
| R3 | BLOCK | D4 has no seam for `__exported`, and the resolver cannot tell `#include` from `import`. |
| R4 | CHANGE | String import parses as `import_declaration`. D4 as written drops it (regression). |
| R5 | CHANGE | `callee_first` (innermost name) plus a resolver gives false `CALLS` (`S::k()` proves any visible `k`). |
| R6 | CHANGE | D1 site list: `:697` is mislabelled, `:706` is missing, `:1016` is unreachable for Slang. |
| R7 | CHANGE | Generic extension parses with name `T`. The D3 rule "other node → Functions" never fires. |
| R8 | CHANGE | D5 "exactly one" leaks: overloads in an imported module, own-vs-imported overloads, unresolved imports. |
| R9 | CHANGE | D5 re-export walk: no visited set (TLC counterexample), base directory and edge set unstated. |
| R10 | CHANGE | String paths need `..` normalization. One function must own the probe order. |
| R11 | CHANGE | The spec requirement overclaims "same as C++ for the same text" (false for enums). |
| R12 | NOTE | D5 claim "`attr` proves `N.g`" is false. Namespace calls stay `USAGE`. |
| R13 | NOTE | `c_params()` also changes every Slang Function node id and splits merged overloads. |
| R14 | NOTE | `usage_site` adds one `USAGE` per bare identifier argument. Not needed for the goals. |
| R15 | NOTE | Generic struct QNs keep `<TC : ICamera>`. |
| R16 | NOTE | slangc fidelity: the ancestor probe is a heuristic; spelling order and case need a check. |
| R17 | NOTE | Constructs with no def; YAGNI check against `skinny`. |
| R18 | NOTE | Optional: `extension S : I` can push an `Impl` fact (Rust precedent). |
| R19 | NOTE | Tests: no current Slang parity case breaks; add the missing cases. |
| R20 | NOTE | "No TLA+ model" in `design.md` is obsolete. |

## Findings

### R1 BLOCK: extension methods have no call scope

Evidence:
- The unified walk pushes a class scope only for `class_node_types` or `namespace_kinds` (`src/unified.rs:256-274`).
- `extension_specifier` is in neither list after D2.
- `func_scope` then gives `scoped(None, "twice")` = `a.twice` (`src/lang/c_family.rs:1603`).
- The D3 def is Method `a.S.twice`. `build.rs:299-305` finds no node with QN `a.twice`, so every call in the method belongs to the Module.
- The C-family design note requires "a call scope QN equals the def QN" (`c_family.rs:18-20`).

Change (one owner, two lines of data):
- In `c_family::def_hook`, add a `Lang::Slang` branch for `extension_specifier` before the namespace check (`c_family.rs:587`). It computes `compute_class_qn`, calls `extract_class_methods` (Method, parent, signature, return type: `c_family.rs:1106-1153`), then `push_class_body_children`. It returns `Handled`. The branch reuses private helpers, so no new `pub(crate)` surface.
- Put `extension_specifier` in the Slang `namespace_kinds`. The unified walk then pushes the class scope `a.S` through `class_scope` (`c_family.rs:1608`). The def walk never reaches the generic namespace path for it, because the branch above runs first. The doc of `namespace_kinds` (`spec.rs:163-166`) fits: "extend the enclosing scope without being a class".
- Discarded: a `boundary` hook (more code, same result). Discarded: `extension_specifier` in `class_node_types` (row data, and the class path emits a second Class `S`).
- Add a test: a call inside `extension S { float twice() { return f(); } }` has `enclosing_func_qn` `a.S.twice`.

### R2 BLOCK: the D2 row override breaks a row invariant

Evidence:
- `tests/linked_rows.rs:110-145`: `same_data` asserts that `extensions` and `class_node_types` of a linked row equal the upstream row. The doc says "a language module adds the grammar and hooks, never other row data".
- D2 overrides both fields in `lang/slang.rs`. The test fails. `tasks.md` does not list the test.
- `rows_have_unique_names_and_extensions` (`linked_rows.rs:147-162`) reads only `ALL_ROWS` and `FIRST_PARTY_ROWS`. An override in `lang/slang.rs` hides `slangh` from that check. The runtime registry check (`plugin.rs:130-145`) still refuses a duplicate. No row claims `slangh` today.
- `known_extension` (`plugin.rs:238-244`) reads the same lists.

Change:
- Put the patched row in the hand-written file: `rows_first_party.rs` gets `pub const SLANG = LangSpec { extensions: &["slang", "slangh"], class_node_types: &[<upstream list>, "interface_specifier"], ..crate::rows::SLANG }` and a list `PATCHED_ROWS`.
- `lang/slang.rs` builds from that const.
- `same_data`, the uniqueness test and `known_extension` read the patched row in place of the upstream row of the same name.
- Add a MODIFIED delta for "Table-driven LangSpec port": an upstream row with a first-party divergence lives in `PATCHED_ROWS`.
- Add `tests/linked_rows.rs` and `plugin.rs` to `tasks.md`.

### R3 BLOCK: no seam for `__exported`; `#include` mixes with `import`

Evidence:
- `Import` (`facts.rs:40-47`) has no free field and no `Default`. Constructors: `imports.rs:25`, `lang/python.rs:155`, `lang/typescript.rs:318`, `lang/csharp.rs:72`.
- Readers: `build.rs:291-293` (only `module_path`), `resolve.rs:243-250` (`import_file` for every import), `py_resolve.rs:292`, `ts_resolve.rs:362`.
- D4 runs `c_imports` first, so `#include "x.h"` and `import a.b;` both become `Import`. `run` calls `import_file` on each. The text alone cannot tell them apart: `#include "common.h"` and `import common.h;` give the same `module_path`.
- Today the generic path gives `module_path` `import cam_utils` for `__exported import cam_utils;` (measured), because `generic_import_from_text` cuts only the first word (`imports.rs:100-116`).
- Precedent: TS and Python keep binding facts beside `imports` (`FileFacts::es_namespace`, `py_namespace`, `facts.rs:207-210`). `FileFacts` derives `Default` (`facts.rs:196`), so a new field touches no other language.

Change:
- Add `FileFacts::slang_imports: Vec<SlangImport { text, path: bool, exported: bool }>`, one per `import_statement` and string `import_declaration`, in source order.
- The hook pushes the `Import` (for the `IMPORTS` edge) and the `SlangImport` (for the resolver).
- `import_file` finds the first `SlangImport` with `text == i.module_path`. No match is an `#include`. Decide one rule and write it in D4: either no probe (non-goal), or a path import `d/<text>` for a quoted include (same code as a string import, and it gives `IMPORTS` edges into `.slangh`). `<...>` includes get no probe.
- `scope` iterates `slang_imports`, not `imports`.
- Discarded: a `reexport: bool` on `Import` (precedent `type_checking_only`). It needs four constructor edits and still cannot tell `#include` from `import`.
- Discarded: reuse of `member` or `is_default` with a Slang meaning.

### R4 CHANGE: the string import is an `import_declaration`

Evidence (parse of `import "p/x.slang";`): `translation_unit > import_declaration { header: string_literal > string_content "p/x.slang" }`. The Slang rule is `import_statement: optional("__exported") "import" dotSep1(identifier) ";"` (grammar.js:114). It has no string form. Today the generic path keeps the import (`to_name "../x.slang"`, measured).

Change: D4 reads `import_statement` and `import_declaration` (field `header`) at the top level. Fix the sentence "The hook reads only that level" to name both kinds.

### R5 CHANGE: innermost-name callees make false proofs

Evidence:
- `c_family::callee_first` returns the innermost name of a `qualified_identifier` (`c_family.rs:1725-1739`). C++ has no resolver, so the cut is harmless there.
- Today Slang keeps `N::g` and `S::k` as callee text (measured).
- With D1 plus D5, `S::k()` gives callee `k`. `value` then proves any visible top-level `k` (`resolve.rs:205-222`), which is the wrong target. `skinny` has static calls such as `MLTIntegrator::Render(` and `CloudMedium::Density`.

Change: give Slang a callee that joins the path with `.` (`S::k` → `S.k`). The core member step then proves `a.S.k` (`resolve.rs:194-202`). An unbound head (`N.g`) stays `USAGE`. Lazier safe option: no `callee_first` for Slang.

### R6 CHANGE: the D1 site list

The `cpp()` sites (`c_family.rs`) and the Slang result:

| Line | Use | After D1 | Slang result |
|---|---|---|---|
| 304, 347, 622 | `template_declaration` | `cpp()` | correct; Slang has no `template_declaration` |
| 544 | trailing return for `auto` | `cpp()` | correct |
| 685 | GoogleTest names | `cpp()` | correct |
| 697 | free function in a namespace scope (not the enum scope) | `cpp_scopes()` | needed for `a.N.g` together with `namespace_kinds` |
| 706 | out-of-line def `S::m` | not listed | mismatch with 1597 |
| 1016 | enum member in the enclosing scope | `cpp_scopes()` | unreachable: `c_enum()` is false, so `flat` is false and `class_qn` is set (`:1069-1073`) |
| 1597 | out-of-line call scope `S::m` | `cpp_scopes()` | mismatch with 706 |

Other predicates: `c_params()` 456, 1099 (see R13); `preprocessor()` 569 (Slang stays out, upstream); `c_enum()` 766, 950, 1069 (Slang stays out; Slang enums are scoped, so `F.X` is correct); `c_vars()` 1358, 1386 (Slang stays out; the row has no variable types).

Change: D1 changes `:697` only, and labels it "free function in a namespace". Keep `:706` and `:1597` on `cpp()`: Slang has no out-of-line members, and the two sites must agree. Drop `:1016` (no effect). If the design keeps `:1597`, it must also change `:706`.

### R7 CHANGE: the generic extension parses with name `T`

Evidence:
- `extension<T : IFoo> T { }` gives `extension_specifier { ERROR "<", name: type_identifier "T", base_class_clause, ERROR "> T", body }`.
- `__generic<T : IFoo> extension T { }` gives a top-level `template_type "__generic<..>"`, then `extension_specifier { name: type_identifier "T" }`.
- So the extended type is always a `type_identifier`, and the D3 rule "any other node → module-level Functions" never fires.

Change: pick one rule and write it in D3 and the spec.
- Lazy rule (Rust precedent, `lang/rust.rs:161-210`, which qualifies blanket `impl<T>` methods by `T`): always scope by the name text, so the result is Method `a.T.four`. No node collides.
- Precise rule: the name is a type parameter when the node has an `ERROR` child that starts with `<`, or the previous sibling is a `template_type` named `__generic`. Then give module-level Functions.
- Either way, the call scope (R1) uses the same rule.

### R8 CHANGE: holes in "exactly one" (D5 scope, D6)

Evidence: `def_val` returns `None` both for "absent" and for "two keys" (`resolve.rs:110-133`).
- (a) Module `b` defines overloads `f(float)` and `f(float3)`, and module `c` defines one `f`. Step 2 sees `None` from `b` and proves `c.f`. That is a false `CALLS`.
- (b) Slang overload resolution can pick an imported overload over a local one. Step 1 ("own definition wins") then proves the local `f`.
- (c) An unresolved import (29 in `skinny`) can hold the real target. Precedent: Python star imports skip an unresolved module (`py_resolve.rs:249-252`).

Change:
- Per module, use a three-valued lookup: absent, one key, many. "Many" makes the result `Bound(None)`.
- Prefer exactly one key over own ∪ visible modules. Else document "own definition wins" as a known deviation.
- Write the unresolved-import policy in D5 (skip, as Python does, or no proof).
- Add a spec scenario for (a).

### R9 CHANGE: the re-export walk

Evidence:
- D5 says "adds its own imports, to depth `MAX_DEPTH`". It names no visited set, no base directory, and no edge set.
- TLC (config `dfs`): a two-module cycle (`s/m.slang` re-exports `x`, `s/x.slang` re-exports `m`) visits 17 modules for one lookup, against 7 files (`WorkBound` fails in an initial state). With fan-out k the walk visits up to k^16 paths.

Change, in D5:
- Follow only the `__exported` imports of an imported module, transitively. Do not follow its plain imports.
- Resolve a re-exported import from the directory of the re-exporting file, not of the importer.
- Use a breadth-first closure with a visited set. It visits each module once. It is independent of the import order. Keep `MAX_DEPTH` only as a hard cap.

### R10 CHANGE: path normalization and one owner for the probe order

- `import "../x.slang"` gives `s/cam/../x.slang`, which never matches a tree path. Reuse `ts_resolve::normalize` (`ts_resolve.rs:138`), moved to `resolve.rs`. A path above the tree top gives no probe.
- The `IMPORTS` edge (`run`, `resolve.rs:243-250`) and the scope lookup must call one function for the probe order. Two functions can disagree.
- Skip the second probe when `r2 == r` (no `_` in the name).

### R11 CHANGE: the spec requirement overclaims

"SHALL give Slang definitions the qualified names, labels and signatures that the C++ rules give for the same text" is false:
- `enum F { X };` gives `a.X` in C++ (`c_enum`, flat) and `a.F.X` in Slang.
- Templates, GoogleTest and out-of-line members also differ.

Change: name the rules: methods in a class body, the namespace scope of free functions, and parameter signatures.

### R12 NOTE: namespace calls stay unproven

A namespace gives no def. `value` finds no binding for the head `N` (`resolve.rs:205-222`). `lexical` needs a Function, Method or Module def (`resolve.rs:175-192`). So `N::g()` and `N.g()` stay `USAGE`. `attr` has no Slang caller, because no Slang name binds a module. Remove the claim from D5, or give the Slang `scope` a namespace value. `skinny` has no namespace, so remove the claim.

### R13 NOTE: side effects of `c_params()`

Besides methods and signatures:
- The signature is part of the node key (`build.rs:213`). Every Slang Function node id changes once. Embeddings and lineage see one churn.
- Overloads merge today (measured: one node `a.helper` with span [3,4]). After the change they split into one node per signature. Calls to an overload then stay `USAGE` (D6). This is correct; record it in the proposal "Impact".
- Calls inside struct methods move from the Module to the Method. The call scope is already `a.S.eval` today (`c_family.rs:1592-1603`); only the def was missing.

### R14 NOTE: `usage_site` volume

`usage_site` records each bare identifier argument (`c_family.rs:1746-1758`, `usages.rs:99-111`). In shader code that is most arguments (`dot(n, l)`). No goal needs it. Drop it, or measure the `USAGE` count in task 6.2.

### R15 NOTE: generic struct names

`struct BDPTIntegrator<TC : ICamera> : IIntegrator` gives `name: template_type`, so the QN text is `...BDPTIntegrator<TC : ICamera>`. `skinny` has 2 such structs. For Slang only, reduce a `template_type` name to its `name` child at the three name sites (`c_family.rs:632`, `:772`, `:1609`). C++ keeps its output.

### R16 NOTE: slangc fidelity

- slangc searches the importer directory, then the `-I` paths. It does not search ancestor directories. The ancestor probe is a heuristic that emulates `-I <ancestor>`. Fix the risk text "as with `slangc` and `-I .`".
- Check the slangc loop order (`findOrImportModule`). It can try `r` in all directories before `r2`. D5 tries `r`, `r2` per directory.
- slangc on macOS and Windows finds `Common.slang` for `import common;`. The git tree does not.

### R17 NOTE: constructs with no def; YAGNI

- No def: `__init`, `property` (47 in `skinny`), `__subscript`, `associatedtype`. `module X;` gives a Class def through the upstream `module_declaration` entry. `__include` and `implementing` parse as garbage. Attributes in a struct body (`[mutating]`, 10 in `skinny`) and `public` parse as `ERROR`, and the next method survives. List these in Non-Goals.
- `skinny`: 438 imports, 0 `__exported`, 0 string imports, 0 `#include`, 0 `.slangh`, 0 namespaces, 1 `extension`, 5 `interface`, 119 `struct`. `__exported`, string imports, `.slangh` and the namespace scope have no corpus coverage. Keep them only at the cost R3 to R10 give. Else cut `__exported` following, which removes R9.

### R18 NOTE: optional `Impl` for `extension S : I`

`extension S : IFoo` parses with a `base_class_clause`. The `Impl` fact (`lang/rust.rs:176-186`, `build.rs:282-290`) gives `IMPLEMENTS` from Class `a.S` when `S` is in the same file. The Non-goal reason "no node, so no base list" does not hold against this precedent.

### R19 NOTE: tests

- No current Slang assertion changes: `parity_b10.rs:392` (min defs), `:425` (`Function:2,Module:1`, no methods in the fixture), `:549-583` (lower bounds), `:866` (calls exist), `parity_b10_branches.rs:50` (no methods), `fixtures/grammar.rs:263`. Task 4.3 is probably empty.
- Add: call attribution in an extension (R1), `S::k()` callee (R5), overloads (R8a), a re-export cycle (R9), a `../` string import (R10), the `#include` rule (R3), and HLSL/GLSL output equal before and after.
- Task 4.2: also check fold = full when the re-exported module changes and when a nearer module is added.

### R20 NOTE: replace "No TLA+ model"

The resolver is pure, but the delta rule is a protocol over recorded deps. Replace the section with a reference to `design.tla` and the results below.

## Q2: HLSL and GLSL output

No change expected:
- `c_params()` already holds GLSL. `cpp_scopes()` excludes HLSL and GLSL.
- No HLSL or GLSL row lists `interface_specifier`, so the new arm of `class_label_for_kind` (`defs.rs:291-300`) is inert for them.
- The new Slang hooks, resolver and `FileFacts` field are Slang-only.
- The engine fingerprint is global (`plugin.rs:292-313`), so the next delta re-extracts every file of every language once, with equal output.

## TLA+ model

Files: `design.tla`, `design.cfg`.

Model:
- Directories R (top), S, C. Seven files: the importer `C/p` (`import m;`, calls `n`), `C/m`, `S/m`, `S/m` under the `_`-to-`-` spelling, `R/m`, `S/x`, `R/x`.
- 12 commit bits: presence of six files, four `__exported import` lines (including the cycle `S/m` → `x` → `S/m`), and two definitions of `n`.
- A commit flips up to `MaxEdits` bits.
- Resolution follows D5: nearest directory first, spelling 1 then 2, re-exports from the re-exporter directory, an own definition wins, else exactly one visible module.
- The fold keeps each partition until the dep rule of `affected.rs` selects it. The self-probe is dropped, as in `build.rs:489-496`.
- `Init` covers all 4096 contents with a correct fold. A correct fold is a function of the content, so the search depth is 1. Each (content, commit) pair is checked, which makes `FoldEqualsFull` an inductive check.

Results (TLC 2.19, `-workers auto`):

| Config | Settings | Result | States generated / distinct |
|---|---|---|---|
| `design.cfg` | visited set, all probes recorded, 2 edits | pass: `FoldEqualsFull`, `WorkBound`, `ClosureIsFixpoint`, `DfsMatchesClosure`, `NearerWins` | 323,584 / 4,096 (32 s) |
| scratch `edits3` | same, 3 edits per commit | pass, same invariants | 1,224,704 / 4,096 (2 min 42 s) |
| scratch `dfs` | D5 text: depth-first, `MaxDepth` 16, no visited set | `FoldEqualsFull` and `DfsMatchesClosure` pass; `WorkBound` fails | 323,584 / 4,096 |
| scratch `winners` | mutant: only found files are deps | `FoldEqualsFull` fails | counterexample in 2 states |
| scratch `noreexp` | mutant: re-export probes not on the importer | `FoldEqualsFull` fails | counterexample in 2 states |

Counterexamples:
- `dfs`, `WorkBound`: present `{C/p, S/m, S/x}`, `S/m` holds `__exported import x;`, `S/x` holds `__exported import m;`. One lookup visits 17 modules. The result is still correct and deterministic. See R9.
- `winners`: state 1 has only `C/p` (`import m` unresolved). The commit adds `S/m`. `C/p` recorded no absent probe, so the delta keeps the stale unresolved import, and the full index resolves `S/m`. This is the spec scenario "Probe of an absent path".
- `noreexp`: state 1 has `C/p` and `S/m` with `__exported import x;`. The commit adds `S/x`. `C/p` did not record the probe `S/x`, so it keeps the stale result.

Conclusion: the D5 design, with every `ModuleView::facts` probe recorded on the importer (the `Probe` per file in `build.rs:414-434` does this), keeps "Fold equals full index" through nearer-module adds and deletes, spelling variants and re-export cycles. The one-step dep rule is sufficient, because the importer records the transitive reads. The two mutants show that both properties are load-bearing: absent probes, and probes made while following a re-export. The resolver must therefore read other files only through the view, with no per-process cache.

Model limits: one name, one importer with a plain import, three directories. The model does not cover overloads (R8), the size cap, renames, the per-call facts cache, or the watcher overlay.
