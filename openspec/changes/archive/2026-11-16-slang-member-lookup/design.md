## Context

`SlangResolver::lexical` (`crates/gg-extract/src/slang_resolve.rs:119`) walks the QN prefixes of the call scope `encl`, innermost first. A Function or Method prefix continues outward. Any other prefix is a type or namespace scope: a three-way lookup of `<prefix>.<head>` in the own file proves the call on one definition, and else gives no proof. The module top gives `Unbound`, and the core calls `scope`. `scope` (`slang_resolve.rs:144`) proves a name by the own file first, then by "exactly one module with exactly one definition".

Facts that the lookup can read today:
- A type definition holds its base names in `Def::bases` (`facts.rs:18`). The extractor already removes type arguments and keeps the innermost name of a qualified base: `S : IFoo<float>, N::B` gives `["IFoo", "B"]` (`c_family.rs:865`).
- An extension method of type `S` in module `b` has the QN `<top of b>.S.m`. A generic extension `extension<T : I> T` gives `<top of b>.T.m`. An extension gives no definition.
- An interface requirement without a body, a `property`, an `associatedtype` and a `typealias` give no definition.

Measured on `skinny` at `develop` `0007d80`: 950 `CALLS`, 512 cross-file, 11 from a Method. 96 `USAGE` edges from a Method name exactly one free function: 48 in types without bases and 48 in types whose bases are interfaces.

The design review (`review.md`) found 4 blocking and 6 changing issues in the first version of this design, with a TLA+ counterexample for each blocking issue. This version uses the corrected rule of the review. The section "Review disposition" lists each finding.

## Goals / Non-Goals

**Goals:**
- A call in a method, extension or namespace body proves its target when the Slang candidate set has exactly one definition.
- The rule also fixes two rules on `develop` that prove a call too early: "a member of the own type proves" and "the own file wins over the imports".
- No wrong `CALLS` edge.

**Non-Goals:**
- Calls through a receiver (`t.eval()`, `this.k()`).
- Overload selection by argument types, including the Slang rule "nearer scope wins when signatures are equal" (review N7).
- Names of the Slang core module (`dot`, `max`, `lerp`). The resolver does not see them (review N3, unchanged behaviour).

## Decisions

### D1. Slang lookup merges all scopes

Slang looks up an unqualified callable name in every scope and merges the results into one overload set. It then selects by argument types (`slang-lookup.cpp` `_lookUpInScopes`, `slang-check-overload.cpp` `CompareOverloadCandidates`; review B1). The set holds:
- the members of the enclosing type, of its visible extensions, and of all its bases and their extensions;
- the members of each enclosing namespace in each visible module;
- the module-scope definitions of the own file and of each visible module.

A member does not hide a base member or a free function. The resolver has no argument types, so it proves a call only when the merged set has exactly one definition. An overload counts as two candidates. A Field counts as a candidate.

A visible module is the own file or a file of one of its module imports. Plain imports are not transitive. An imported module cannot extend a type of the importing file, because the import would be a cycle, and Slang rejects a recursive import (review B4).

### D2. The facets of a call

The facets are the types whose members join the candidate set:
1. Each type prefix of the call scope gives a facet: the own Class or Interface definition with that QN. For an extension scope, the resolver resolves the extended type name by the module-scope rule of the own file.
2. The bases of each facet are facets: its `Def::bases`, and the bases of each extension in a visible module whose target is the facet.
3. The resolver resolves a base the way `resolve::run` resolves it: from the enclosing scope of the type, in the file that names the base (`lexical`, then the module scope of that file).
4. A visited set of `NodeKey` stops a base cycle. A diamond gives each definition once.

Only the labels `Class` and `Interface` are facets. A base that resolves to a `Type` alias, a Function, a Module or to no definition is an unknown member source.

### D3. New Slang facts

The Slang plugin records two resolver-input facts in `FileFacts`, as `slang_modules` does:
- `slang_members: Vec<(String, String)>`: the type QN and the name of each member that gives no definition: a bodiless function declaration, a `property`, an `associatedtype`, a `typealias`.
- `slang_extensions: Vec<(String, Vec<String>)>`: for each `extension`, the QN that scopes its methods and its base names, reduced as `Def::bases`.

`slang_imports` also sets `slang_scope_open` for a top-level `implementing X;` and for any `using`. Both bring names that the resolver does not follow (review C2).

Discarded: an `Impl` fact for the extension bases. `graph/build.rs:282` turns each `Impl` into an `IMPLEMENTS` edge and changes the graph.

### D4. Extension target check

A Method named `head` in a visible module `m` joins the candidate set only through its target type:
- A Method in the body of a facet, in the file of that facet, is a member of that facet.
- Any other Method named `head` in `m` is an extension method. The resolver resolves the last segment of its parent name by the module-scope rule of `m`. A facet makes it a candidate. Another type makes it no candidate. No type, a generic parameter, or an open lookup makes the member source unknown.

The same check selects the extensions in `slang_extensions` whose bases join the facets.

Discarded: a text match `<top of m>.R.head`. It counts a different type `S` in another module, and it misses generic extensions (review B4).

### D5. The closed-world condition

The resolver proves a call `head` in the file `a` to `X` only when every condition holds:
1. `a` has no `slang_scope_open`. Every module import of `a` resolves to a file. No visible module has `slang_exports_open`.
2. Each type prefix of the call scope resolves to exactly one facet (D2 step 1).
3. Each base on the facet walk resolves to exactly one facet, and the file of each facet has no `slang_scope_open`.
4. No facet has a `slang_members` entry named `head`.
5. Each Method named `head` in a visible module passes the target check of D4 without an unknown result.
6. Every module-scope lookup of steps 2 to 5 is closed by the rule of step 1, applied to its own file.
7. The candidate set has exactly one definition `X`, with the kind Function, Method or Class.

The candidate set is: `<facet QN>.head` in the file of each facet; each Method of D4 whose target is a facet; `<top of m>.<namespace path>.head` for each enclosing namespace and each visible module `m`; `<top of m>.head` for each visible module `m`.

Else the call has no proof. A call at the module top uses step 1, step 6 and the module-scope part of the set. So `scope` no longer lets the own file win.

### D6. Ownership

All lookup work stays in `SlangResolver`. No core change: the Slang `lexical` returns `Bound(..)` with the merged result for every call in a type or namespace scope, and `Unbound` only for a call in a top-level function. The core then calls `scope`.

One function `module_scope(view, facts, name)` owns the module-scope rule for any file. It returns absent, one, many or open. `scope`, the base walk and the target check all call it. `module_file` stays the one owner of the probe order.

The extraction facts of D3 stay in the Slang plugin: `lang/slang.rs` and the Slang branches of `c_family::def_hook`, which already own the type QN.

### D7. Probes and versions

The resolver reads other files only through `ModuleView`, so `graph::build` records every probe on the calling file (`build.rs:419`). New dependencies of a calling file: the file of each facet, every import probe of each file whose module scope resolves a base or an extension target, and each visible module that holds a Method named `head` or an extension with bases.

The Slang `LangSpec` version changes from 4 to 5, because the facts change. The `slang` resolver version changes from 1 to 2. The graph output of extraction does not change. The resolution output changes, `INHERITS` edges included (D8).

### D8. Pre-merge review fixes

The pre-merge review found three new wrong `CALLS` edges and checked each with `slangc`. These rules close them:
- A field of a facet gives no definition but is a name of the type. A callable field (a type with `operator()`) hides the free function of its name. The Slang plugin records each field declarator name of a type or extension body in `slang_members`, `static` fields included. A field named `head` is then an unknown member source.
- A dotted callee whose head resolves to a type gives no proof. A namespace head gives no proof either, because a namespace has no definition. A qualified callee (`N::g`, `S::k`) is one segment and has no definition, so it never gives a proof. The core member step reads only the body of the type and misses extension overloads and bases. Discarded: a core hook `Lang::member`. It changes the core for a case with no proof on `skinny`.
- A generic parameter shadows an outer name. The Slang plugin records `slang_generics: Vec<(String, Vec<String>)>`, the QN of each generic type or function and its parameter names. The Slang `lexical` checks every prefix of the call scope, Function and Method prefixes included. A prefix that declares `head` as a generic parameter gives no proof.
- A qualified base (`N::S`) is an unknown member source. The Slang plugin records `slang_qualified_bases: Vec<String>`, the QN of each type or extension with a qualified base text. `Def::bases` and the `INHERITS` edge do not change.

The base resolution of `resolve::run` uses the Slang lookup, so this change also changes `INHERITS` edges. A base name that the own file defines no longer resolves when the own file has an open scope, when an import does not resolve, or when an imported module also defines it. On `skinny` the base edges do not change. Task 4.2 measures them.

## TLA+ model

`design.tla` and `design.cfg` model the Slang lookup of D1 as ground truth and the resolver of D2 to D5. The universe has the modules a, b, d and e with 20 content bits: base cycles, an unknown base, an interface requirement without a body, an extension that adds a base, a generic extension, extensions in imported and in non-imported modules, open scopes, and free functions in the own and the imported modules.

| Config | Result |
|---|---|
| `design.cfg` (this design) | pass: `NoWrongCalls`, `WorkBound`, `Termination`; 3,145,728 states, 2,359,296 distinct |
| First design (level hiding) | `NoWrongCalls` fails in the initial state |
| No visited set | `WorkBound` fails on the cycle `B : C : B` |
| Witnesses `NoFreeProof`, `NoBaseProof` | fail as expected, so the pass is not vacuous |

## Review disposition

| Finding | Disposition |
|---|---|
| B1 level hiding is wrong | Accepted: D1 merged set; `scope` loses "own file wins" |
| B2 members without a definition | Accepted: D3 `slang_members` |
| B3 bases from an extension | Accepted: D3 `slang_extensions` |
| B4 text match is not membership | Accepted: D4 target check |
| C1 extension scope skips the base walk | Accepted: D2 step 1 |
| C2 `implementing` and `using` | Accepted: D3 flags |
| C3 base texts and resolution | Accepted: Context corrected, D2 steps 3 and 4 |
| C4 ownership | Accepted: D6 |
| C5 spec delta | Accepted: spec rewritten |
| C6 proposal, versions, tasks | Accepted: D7, tasks |
| N1 extension visibility | Accepted: task 3.4 checks it with `slangc` |
| N2 parse errors in type bodies | Accepted as a risk |
| N3 core-module names | Non-goal |
| N4 generic types | Accepted: the non-goal is removed; a base `G` stays unknown |
| N5 probes | Accepted: D7 and the delta test |
| N6 diamond bases | Accepted: D2 step 4 |
| N7 equal signatures | Non-goal |

## Risks / Trade-offs

- [D1 follows the Slang source at one revision] → A later Slang release can change the lookup. Task 3.4 checks the extension rule with the installed `slangc`.
- [Parse errors in a type body can hide a member] → 33 of 105 `skinny` files are incomplete. A scan finds 29 error nodes in type bodies, all attributes such as `[mutating]`, none a dropped method. The design accepts this.
- [Names of the core module] → A user function `max` competes with the core `max`. The resolver proves it, as on `develop`.
- [A lost type definition] → A parse error can drop a type or turn a parameter into a false namespace prefix. Calls in it then fall to the namespace and module scopes. On `skinny`, 79 proofs sit in a false prefix and are correct, because the real scope is a free function. A later change can add a fact for real namespaces.
- [More dependencies] → A change to a base file or to its imports re-resolves more files.
