# Design review: slang-member-lookup

Scope: `proposal.md`, `design.md`, `tasks.md`, `specs/code-graph-engine/spec.md`, against the code at `9c77f88` (`develop` `0007d80` plus the proposal).

Method:
- Read `slang_resolve.rs`, `resolve.rs`, `lang/slang.rs`, `lang/c_family.rs`, `facts.rs`, `graph/build.rs`, `graph/affected.rs` and `tests/slang.rs`.
- Read the Slang compiler sources and the Slang design documents: `source/slang/slang-lookup.cpp`, `source/slang/slang-check-overload.cpp`, `source/slang/slang-linkable.cpp`, `docs/generated/design/name-resolution/{lookup,scopes,visibility,overload-resolution}.md` (branch `master`, 2026-11-16).
- Extracted Slang samples with the `gg-extract` crate of this worktree (scratch probe), and measured the 105 Slang files of `skinny`.
- Modelled the ground-truth lookup and two resolvers in TLA+ (`design.tla`, `design.cfg`) and ran TLC.

Severity: BLOCK = fix the design before code. CHANGE = fix the design text, small. NOTE = record or decide.

## Summary

| ID | Sev | Finding |
|---|---|---|
| B1 | BLOCK | Slang does not hide a callable by scope level. All levels form one overload set, and the argument types select the target. D1 gives wrong `CALLS` edges. |
| B2 | BLOCK | Interface requirements and other bodiless members give no fact. D3 calls an interface base "known" and proves a free function that a requirement can take. |
| B3 | BLOCK | `extension S : C {}` adds a base, and no fact records it. D3 cannot see this member source. |
| B4 | BLOCK | The D2 text match `<top of m>.R.head` is not membership. It counts other types, and it misses generic extensions. |
| C1 | CHANGE | A call in an `extension S` body skips the base walk (no Class def at `P`). |
| C2 | CHANGE | `implementing X;` and `using namespace N;` leave `slang_scope_open` false. |
| C3 | CHANGE | Base texts: the design describes them wrongly; a type alias base and a qualified base need a rule. |
| C4 | CHANGE | One module-scope function for any file (task 1.1), with a candidate count. No core change. |
| C5 | CHANGE | Spec delta: two scenarios contradict Slang; one scenario is not valid Slang; scenarios are missing. |
| C6 | CHANGE | Proposal and tasks: the fix needs extraction facts; versions and tests change. |
| N1 | NOTE | Extensions in a module that is imported only through a plain import of an imported module: modelled as not visible. |
| N2 | NOTE | A parse error in a type body can drop a member. `skinny`: 0 cases. |
| N3 | NOTE | Core-module functions (`dot`, `max`) are candidates in every file. Not modelled; earlier behaviour. |
| N4 | NOTE | Generic types: their methods have their own call scope; the non-goal text is wrong. |
| N5 | NOTE | Probes and dependencies: "fold equals full" holds; list of new dependencies; one more delta test. |
| N6 | NOTE | A diamond base gives one member, not an ambiguity. |
| N7 | NOTE | A later refinement can let the nearer level win for equal signatures. |

## Findings

### B1 BLOCK: D1 does not match Slang lookup for callables (Q1)

Evidence (Slang):
- `_lookUpInScopes` (`slang-lookup.cpp` lines 1015-1029) walks the scopes outward. After one scope and its siblings, it stops only when the result is valid, not overloaded, and not overloadable. `_isDeclOverloadable` (lines 765-783) is true for every `CallableDecl`. So a function found as a member does not stop the walk, and free functions of the outer scopes join the result (`lookup.md`, "Short-circuit on a non-overloadable hit").
- `_lookupMembersInSuperTypeFacets` (lines 392-510) iterates every facet of the type: the type, its extensions, its bases. It has no early exit on a match. Body members, extension members and base members join one result.
- Imported modules are sibling scopes of the module scope (`scopes.md`, "Sibling scopes", use 2). The own file and the imported modules are one level.
- `CompareOverloadCandidates` (`slang-check-overload.cpp` line 2284) ranks the candidates: first the conversion cost of the arguments, then `CompareLookupResultItems` (concrete over requirement, non-extension over extension, derived over base), and only at step 7 `getScopeRank` (nearer scope wins). Step 7 is skipped when a candidate is generic.

Consequence: a member `h(int)` and a free `h(float)` are both candidates for `h(1.0)`, and Slang selects the free function. The resolver has no argument types. So a proof is sound only when the union of all levels has exactly one candidate. D1 level 1 ("the name hides the bases and the outer scopes") and level 2 give wrong edges. The existing `scope` rule "the own file wins" has the same defect (accepted as a risk in `slang-first-class`).

TLC counterexamples (rule `D1`): `{bodyS, freeB}` proves `a.S.h`, truth is ambiguous; `{sBaseB, bBaseC, bodyC, freeB}` proves `b.C.h` through the base walk; `{freeA, freeB}` proves `a.h` (own file wins).

Cost on `skinny` (probe): 0 of the 44 proven Method calls have a same-named free function. 1 of the 699 own-file proofs has a same-named function in an imported module.

Change:
- D1: replace the three levels with one candidate set. The set holds the members of every facet of each enclosing type, the members of each enclosing namespace in the visible modules, and the module-scope definitions of the own file and of each visible module.
- D2: a call is proven only when the set has exactly one candidate (an overload counts as more than one) and no member source is unknown (see "Closed-world condition").
- The module scope uses the same rule: drop "the own file wins" (D5 step 1 of `slang-first-class`), or keep it and list it as a known wrong-edge risk. The review recommends the drop: it costs 1 edge on `skinny`.
- Base resolution (types do hide in Slang, because a type is not overloadable) can use the same union rule. It is conservative and needs no core seam (see C4).
- Discarded: keep level hiding and accept the risk. The goal "no wrong `CALLS` edge" of this change then fails for every type with a same-named member and free function.

### B2 BLOCK: members that give no fact (Q1, Q2)

Evidence:
- `interface I { float pdf(); float twice() { return pdf(); } }; struct S : I { float eval() { return pdf(); } };` gives `Interface a.I`, `Method a.I.twice`, `Class a.S` with bases `["I"]`, and no def for the requirement `pdf` (probe).
- The base `I` resolves to `a.I` with the label `Interface`. `kind_for_label` folds `Interface` to `Kind::Class` (`lib.rs:357`), so D3 "every base resolves to a Class definition" holds.
- A requirement is a member: the facet walk finds it through the interface facet (`lookup.md`, "How interface requirements arrive").
- D2 then finds no candidate at `a.S` and at `a.I`, and D3 continues to the module scope. An imported free `pdf` becomes a `CALLS` edge. The same holds for the call in the default method `a.I.twice`.
- TLC counterexample (rule `D1`): `{sBaseB, bIface, reqB, freeB}` proves `b.h`.

Other members with no def (probe): a bodiless member declaration `float decl(float x);`, `property`, `associatedtype`, `typealias`, `__subscript`, `__init`. The last two are not names that a bare call uses. `typedef` gives a `Type` def. `static` members, nested types and members in an `#if` block give defs.

`skinny`: all 14 types with bases have an interface base. 68 `USAGE` calls in their methods name a free function. A text check finds 1 of the 68 that names a requirement.

Change:
- The extractor records, for each Slang type body, the names of the members that give no def: bodiless function declarations, `property`, `associatedtype`, `typealias`. Proposed field: `FileFacts::slang_members: Vec<(String, String)>` (type QN, name), resolver input only, as `slang_modules`.
- A name in `slang_members` of any facet is an unknown member source: no proof.
- Fallback without an extraction change: every Interface facet is an unknown member source. TLC passes (`m_ifaceopen`), but the change then proves none of the 68 calls.

### B3 BLOCK: bases that an extension adds (Q2, Q3)

Evidence:
- `struct S {}; extension S : I { float k() { .. } }` gives `Class a.S` with bases `[]` and `Method a.S.k` (probe). No fact holds the base `I`. An extension with a base and no method gives no fact at all.
- Slang adds the inheritance of an extension to the facets of the type (`lookup.md`, "Facet walk"; `getInheritanceInfo` is keyed on the extension).
- TLC counterexample (`m_noimpl`): `{extBaseSC, bodyC, freeD}` proves `d.h`; the truth holds `b.C.h` and `d.h`.

Change:
- The extractor records each `extension X : B1, B2` as `FileFacts::slang_extensions: Vec<(String, Vec<String>)>` (the QN that scopes its methods, the base names reduced as `Def::bases`).
- The base walk adds the bases of each extension in a visible module whose target resolves to the facet (see B4).
- Discarded: push an `Impl` fact (finding R18 of `slang-first-class`). `graph/build.rs:282-290` then adds `IMPLEMENTS` edges, which changes the graph and the requirement "declared implements edges". A later change can do that.

### B4 BLOCK: a QN text match is not membership (Q1, Q3)

Evidence:
- D2 counts `<top of m>.R.head` in each visible module `m` as a member of `R`. Module `d` can hold `struct S { float h() }`, a different type. Its Method `d.S.h` then counts as a member of `a.S`. TLC counterexample (rule `D1`): `{dOwnS}` proves `d.S.h`; Slang has no candidate.
- An extension in an imported module cannot extend a type of the importing file. The module of the extension must import that file, and Slang rejects a module that imports itself (diagnostic 38200 "recursive module import", `slang-diagnostics.lua`). So for a call in the body of `struct S`, only the own module holds extensions of `S`.
- A generic extension `extension<T : I> T { h }` gives `Method d.T.h` (`slang-first-class` D3, probe). It applies to every type that conforms to `I`. The text match misses it. TLC counterexample (`m_notarget`): `{blanketD, freeB}` proves `b.h`.

Change (target check): for each visible module `m` and each Method def named `head` in `m` whose parent is not a facet QN in the file of that facet:
- resolve the last segment of its parent name by the module-scope rule of `m`;
- a facet: the def is a candidate;
- another type: the def is not a candidate;
- no type, or the rule is not closed: the member source is unknown.

The same check selects the extensions of B3. TLC passes with the check (`design.cfg`).

### C1 CHANGE: a call in an extension body skips the base walk

Evidence: D2 runs level 2 "only when `P` is a Class definition with bases". An `extension S` gives no def (`c_family.rs:599-610`). For a call in `a.S.twice`, where `struct S : B` is in an imported module, the walk does not run and the D3 base condition is empty. TLC counterexample (rule `D1`): `{siteExt, sBaseU, freeB}` proves `b.h`, but the unknown base `U` can hold `h`.

Change: the type of a prefix `P` with path `R` is the own Class def `<top>.R`, else the def that the module-scope rule of the own file gives for `R`. The resolver knows that `P` is an extension scope, not a namespace, from `slang_extensions` (B3). An extension scope whose type does not resolve (for example `extension float3`) is an unknown member source.

### C2 CHANGE: two open scopes that the flags miss

Evidence (probe): `implementing X;` and `using namespace N;` both give `slang_scope_open = false`. `implementing` joins the file to module `X`, whose other files are siblings of its scope (`scopes.md`, use 1). `using` splices the members of `N` into the scope (`scopes.md`, use 4). Both bring names that the resolver does not follow. This gap exists today for calls at the module top; this change makes it reach every method.

Change: `slang_imports` (`lang/slang.rs:52-135`) sets `slang_scope_open` for a top-level `implementing` and for a `using`. `skinny` has neither.

### C3 CHANGE: base texts and base resolution (Q3)

Evidence:
- `Def::bases` holds no type arguments and only the innermost name of a qualified base (`c_family.rs:865-883`). Probe: `struct S : IFoo<float>, N::B, IBar` gives `["IFoo", "B", "IBar"]`. The design context ("`IFoo<T>`") and the D2 step "without the type arguments" are wrong; the extractor already strips them.
- A qualified base `N::B` resolves as `B`. When another `B` is visible, the walk reads the wrong type. The existing `INHERITS` edge has the same defect.
- `run` resolves a base through `value` from the enclosing scope of the def (`resolve.rs:262-271`): first `lexical`, then `scope`. Probe: `namespace N { struct B : C {..}; struct C {..} }` resolves `C` to `a.N.C`. D2 names only "the module-scope rule".
- A `typedef` base gives a `Type` def, which also folds to `Kind::Class`. Its members are those of the aliased type.

Change:
- Fix the design context.
- Resolve the bases of a facet with the same path as `run`, in a resolver context whose file is the file of the facet.
- Walk only the labels `Class` and `Interface`. A `Type` base, a Function, a Module, or no def is an unknown member source.
- Record the qualified-base risk in "Risks". `skinny` has no qualified base.

### C4 CHANGE: ownership and seams (Q4)

- All lookup work stays in `SlangResolver` (`slang_resolve.rs`). The extraction facts of B2, B3 and the flags of C2 stay in the Slang plugin (`lang/slang.rs`, and the Slang branches of `c_family::def_hook` and `emit_class_def`, which already own the type QN).
- No core change. The Slang `lexical` returns `Bound(..)` for every type or namespace prefix, with the union result, and `Unbound` only for a top-level function. `value` (`resolve.rs:216-233`) needs no new step.
- Task 1.1: make one free function `module_scope(view, facts, name)` that returns a candidate count (absent, one, many) or "open" for any file. `scope` calls it with `self.file`. The base walk, base resolution in other files and the target check call it with other files. `module_file` stays the one owner of the probe order. Discarded: a second copy of the rule for other files.
- The union needs counts, not `Lookup`. A small sum type (`open`, `hits`, `hit`) as in `scope` (`slang_resolve.rs:168-179`) is enough.

### C5 CHANGE: spec delta (Q5)

- Requirement "Slang member lookup": replace "A level with exactly one candidate SHALL prove the call" with the union rule of B1 and the closed-world condition below. Replace "every base resolved to a Class definition" with "every base resolved to a `Class` or `Interface` definition".
- Scenario "Member hides a free function": Slang selects by argument types. Change the THEN to a `USAGE` edge, or let no module define a free `helper`.
- Scenario "Call in a type body" (MODIFIED): the first AND ("`CALLS` to `a.S.helper` when `S` defines `helper`") contradicts the union rule. Change it to `USAGE`, and change `tests/slang.rs:293` with it.
- Scenario "Extension in an imported module": not valid Slang (B4). Replace it: `c.slang` defines `struct S {}`; `b.slang` imports `c` and holds `extension S { float k() { .. } }`; `a.slang` imports `b` and `c` and holds `extension S { float twice() { return k(); } }`. THEN a `CALLS` edge to `b.S.k`.
- Add scenarios: "Interface requirement" (B2, `USAGE`), "Extension adds a base" (B3), "Generic extension" (B4, `USAGE`), "Call in an extension of an imported type" (C1), "Implementing and using" (C2, `USAGE`).
- MODIFIED "Slang declarations and imports": add the C2 flags to the requirement text, if C2 is accepted.

### C6 CHANGE: proposal and tasks

- "No extraction output changes" is false after B2, B3 and C2. The graph output stays equal; the facts change. Set the `slang` `LangSpec` version from 4 to 5 (`lang/slang.rs:171`) and the resolver version from 1 to 2.
- Add tasks: the two fact fields; the C2 flags; the union rule; the target check; the type of an extension scope; one test per new scenario; a delta test where the file of a base gets a new nearer module for one of its imports (N5).
- Measure in task 3.2 also the calls that B2 and B4 block.

### N1 NOTE: extensions in a module that `a` does not import

`importModuleIntoScope` follows only `__exported` imports, and `isOwnModuleOrIncludedFileScope` keeps a plain import non-transitive (`visibility.md`; `scopes.md`, use 2). `getCandidateExtensionsForTypeDecl` reads `importedModulesList` in a module context (`slang-linkable.cpp`, comment in `findDeclFromString`). The documents do not state the rule for extensions explicitly. The model assumes that the extension of `e` is not visible in `a` (bit `extEB`). If `slangc` shows otherwise, the visible set must be the closure of the plain imports. Check this with `slangc` on a three-module sample before the merge.

### N2 NOTE: parse errors in a type body

33 of 105 `skinny` files have `parse_incomplete`. All 68 calls of B2 have an incomplete own file or base file. A scan finds 29 ERROR nodes in type bodies, none with a `(` in its first 40 bytes: attributes such as `[mutating]`, not dropped methods. A rule "incomplete file → unknown" removes all 68 proofs. Accept the risk and list it.

### N3 NOTE: core-module names

The core module is always visible, so `dot`, `max` and `lerp` are candidates in every file. A user function of the same name then competes with them. The resolver ignores this today (`slang-first-class`). A list of core names, as the builtin list of the `TYPE_REF` requirement, can close it later.

### N4 NOTE: generic types

The non-goal "Calls in their methods keep the module as their scope" is false. Probe: `struct G<T : IFoo> : IBar { float m() { return h(); } }` gives the call scope `a.G<T : IFoo>.m` and the Class `a.G<T : IFoo>`. The lookup applies to it. A base `G` does not resolve to `a.G<T : IFoo>`, so it stays unknown (conservative). A constraint with a dot (`<T : x.I>`) breaks the prefix walk `rsplit_once('.')`.

### N5 NOTE: probes and dependencies (Q3)

The resolver reads other files only through `ModuleView`. `Probe` records every read on the calling file (`build.rs:419-423`) and drops only the self probe (`build.rs:489-496`). The dep rule re-resolves a file when any recorded path changes (`affected.rs:86-91`). So the fold equals a full index, by the read-set argument that the `slang-first-class` model checked (mutants `winners` and `noreexp`).

New dependencies of the calling file:
- the file of each facet on the walk;
- each import probe (each spelling, each ancestor directory) of each file whose module scope resolves a base or an extension target;
- each visible module that holds a Method named `head` or an extension with bases.

Add the delta test of C6: it covers a probe made for a base file, which is the `noreexp` class.

### N6 NOTE: diamond bases

Slang keeps one facet per origin (`lookup.md`, `FacetList::containsMatchFor`). The visited set by `NodeKey` gives the same result. D2 "A name in two base paths is ambiguous" must say "two distinct definitions".

### N7 NOTE: equal signatures

With equal parameter types, Slang prefers the nearer scope (`getScopeRank`) and the derived type. A later change can prove the nearer candidate when all candidates have the same normalized signature, no candidate is generic, and the nearer one is not an extension member ("Prefer non-extension declarations over extension declarations", `CompareLookupResultItems`). `skinny` gains nothing from it today.

## Closed-world condition

A call `h` in the file `a` is proven to `X` only when all of these hold:
1. The visible modules `V` are `a` and the files of its module imports. `a` has no `slang_scope_open`. Every module import resolves to a file. No module in `V` has `slang_exports_open`.
2. Each type prefix of the call scope resolves to exactly one def with the label `Class` or `Interface`: the own def, or for an extension scope the module-scope lookup of its name in `a`.
3. The facets are the closure of these types over their bases: `Def::bases`, and the bases of each extension in `V` whose target resolves to a facet. Each base resolves, by the lookup of the file that names it, to exactly one `Class` or `Interface` def. The file of each facet has no `slang_scope_open`. A visited set by `NodeKey` stops a cycle.
4. No facet has a `slang_members` entry named `h`.
5. Each Method named `h` in a module of `V` resolves its target type in its module, or it is a member of a facet in the file of that facet.
6. Every module-scope lookup of steps 2 to 5 is closed by the rule of step 1, applied to its file.
7. The candidate set has exactly one definition, `X`, with the kind Function, Method or Class. The set holds: `<facet QN>.h` in the file of each facet; each Method of step 5 whose target is a facet; `<top of m>.N.h` for each enclosing namespace `N` and each `m` in `V`; `<top of m>.h` for each `m` in `V`. An overload counts as two. A Field counts as a candidate.

## TLA+ model

Files: `design.tla`, `design.cfg`.

Model:
- One call `h()` in a method of `struct S` in module `a`. Modules `a`, `b` (types `B`, `C`), `d` (imports `b`), `e` (imported by `d` only). An unknown base `U`.
- 20 bits of content: bases `S : B`, `S : U`, `B : C`, `C : B` (cycle); `B` is an interface with a bodiless requirement `h`; bodies with `h`; `extension B { h }` in `d` and in `e`; a generic extension in `d`; a Method `d.S.h` of another type; `extension S : C {}`; a call site in an extension; free `h` in `a`, `b`, `d`; an `#include` in `a`; an unresolved import.
- Ground truth: the conservative Slang rule of B1. The call has a target for every argument typing only when the union of the candidates over all levels has one element and no source is unknown.
- Resolvers: `Rule = "D1"` (design D1 to D3 as written), `Rule = "Union"` (this review). The base walk is a step relation, so TLC checks termination.
- Properties: `NoWrongCalls` (a proven target equals the truth), `WorkBound` (at most 4 walk steps), `Termination` (`<>(todo = {})`). The witnesses `NoFreeProof` and `NoBaseProof` must fail, which shows that the rule still proves free functions and base members.

Results (TLC 2.19, `-workers auto`):

| Config | Settings | Result | States generated / distinct |
|---|---|---|---|
| `design.cfg` | Union, facts of B2 and B3, target check, visited set | pass: `NoWrongCalls`, `WorkBound`, `Termination` | 3,145,728 / 2,359,296 (20 s) |
| `m_ifaceopen` | Union, no `slang_members`, every Interface facet unknown | pass | 3,145,728 / 2,359,296 |
| `m_d1_full` | D1, all bits | `NoWrongCalls` fails in the initial state | - |
| `d1_H1` | D1, `{bodyS, freeB}` | fails: proves `a.S.h` (B1) | - |
| `d1_H9` | D1, `{sBaseB, bBaseC, bodyC, freeB}` | fails: proves `b.C.h` (B1) | 3 states |
| `d1_H7`, `m_ownwins` | own file wins, `{freeA, freeB}`, `{freeA, freeD}` | fails: proves `a.h` (B1) | - |
| `d1_H2` | D1, `{sBaseB, bIface, reqB, freeB}` | fails: proves `b.h` (B2) | 2 states |
| `m_noimpl` | Union without extension bases, `{extBaseSC, bodyC, freeD}` | fails: proves `d.h` (B3) | - |
| `d1_H3` | D1, `{dOwnS}` | fails: proves `d.S.h` (B4) | - |
| `d1_H4`, `m_notarget` | text match, `{blanketD, freeB}` | fails: proves `b.h` (B4) | - |
| `d1_H6` | D1, `{siteExt, sBaseU, freeB}` | fails: proves `b.h` (C1) | 2 states |
| `m_novisited` | Union, no visited set, cycle `B : C : B` | `WorkBound` fails: the walk repeats `B`, `C` | 6 states |
| `d1_H8`, `d1_H10` | `extension B` in `e`; open scope and unresolved import | pass for both rules | - |
| `w_free`, `w_base` | Union, witnesses | fail as expected: proves `d.h` and `b.C.h` | - |

Model limits: one name, one call site, one level of namespaces (none), no argument types. Ground truth is the conservative rule, not the Slang ranking. The model does not cover the delta rule; N5 and the `slang-first-class` model cover it.

## Q1 answers in short

- (a) A member does not hide a base member, and (b) it does not hide a free function: Slang merges all callables of all levels and selects by argument types (B1).
- Extensions apply from the own module and the imported modules. A plain import of an imported module does not make its extensions visible (N1, assumption with evidence). An imported module never extends a type of the importing file (B4).
- A bodiless requirement of a base interface is a member, and the facts do not show it. D2 and D3 then prove a same-named free function (B2).
