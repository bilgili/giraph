## Context

`SlangResolver::lexical` (`crates/gg-extract/src/slang_resolve.rs:119`) walks the QN prefixes of the call scope `encl`, innermost first:
- a Function or Method prefix continues outward;
- any other prefix is a type or namespace scope, and the step does a three-way lookup of `<prefix>.<head>` in the own file: one definition proves the call, else the call is not proven;
- the module top gives `Unbound`, and the core calls `scope`.

`scope` (`slang_resolve.rs:144`) proves a name through the own file and the module imports by the rule "exactly one module with exactly one definition". It gives no proof when the own file has `slang_scope_open`, when an import has no file, or when an imported module has `slang_exports_open`.

Facts that the lookup can read:
- An extension method of type `S` in module `b` has the QN `<top of b>.S.m` (`slang-first-class` D3). A function in `namespace N` of module `b` has the QN `<top of b>.N.g`.
- A type definition holds its base names in `Def::bases` (`facts.rs:18`), as source text, for example `IBxdf` or `IFoo<T>`.
- An interface requirement without a body gives no definition. An interface method with a body gives a Method.

Measured on `skinny` at `develop` `0007d80`: 950 `CALLS`, 512 cross-file, 11 from a Method. Of the `USAGE` edges from a Method, 74 name exactly one free function of an imported module and 22 name a free function of the own file. 15 structs have bases. No file has an `extension`.

## Goals / Non-Goals

**Goals:**
- A call in a method, extension or namespace body proves a member of the type, of an extension in a visible module, or of a resolved base.
- When no member can exist, the call proves a free function of the own file or of an imported module.
- No wrong `CALLS` edge: every proof keeps the rule "exactly one target" (D6 of `code-graph-engine`).

**Non-Goals:**
- Calls through a receiver (`t.eval()`, `this.k()`). They need the type of the receiver.
- QNs of generic types, which keep their parameters (`BDPTIntegrator<TC : ICamera>`). Calls in their methods keep the module as their scope. A later change can strip the parameters.
- Members of built-in Slang types and interfaces. A base that does not resolve is an unknown member source.
- Argument types and overload resolution.

## Decisions

### D1. Slang name lookup order

The resolver follows this model of unqualified lookup in Slang. It is the C++ model with extensions:
1. The members of the enclosing type `S`: the definitions in the body of `S` and in every visible `extension S`. If this level finds the name, the name hides the members of the bases and the outer scopes.
2. Else the members of the bases of `S`, and of their bases. Each base also has its visible extensions. A name in two base paths is ambiguous.
3. Else the enclosing scopes: an outer type, a namespace, and then the module scope.

A visible module is the own file or a module that the own file imports and that the resolver resolves. A namespace scope has level 1 only: its definitions in the own file and in visible modules.

### D2. The member lookup

For a prefix `P` of the call scope that is not a Function or Method definition, let `R` be the path of `P` below the module top (`S`, `N`, or `N.S`).

Level 1, own members. The candidates of `head` are:
- `<top of the own file>.R.head` in the own file;
- `<top of m>.R.head` in each visible imported module `m`.

Each lookup is three-way: absent, one, more than one. Exactly one candidate in total proves the call. More than one gives no proof.

Level 2, base members, only when level 1 finds nothing and `P` is a Class definition with bases:
- The resolver resolves each base name, without the type arguments after `<`, by the module-scope rule of the file that holds the type. For the own file this is `scope`. For a type in another file it is the same rule over that file and its module imports.
- A resolved base `B` gives the candidates `<B qn>.head` in the file of `B`, and `<top of m>.<B path>.head` in each visible module `m` of the call site (extensions of `B`).
- The walk continues to the bases of `B`. A visited set of definitions stops a cycle.
- Exactly one candidate over all base paths proves the call. More than one gives no proof.

### D3. When the lookup continues outward

The lookup finds no candidate at `P`. It continues to the next outer prefix only when every member source of `P` is known:
- the own file does not have `slang_scope_open`;
- every module import of the own file resolves to a file, and no imported module has `slang_exports_open`;
- every base on the walk resolves to a Class definition, and no file that holds a base has `slang_scope_open`.

Else the call has no proof. Through the outer prefixes the lookup reaches the module top and `scope`. So a call in a method proves a free function only when no member of that name can exist.

Discarded: always continue outward. A base that does not resolve, or an open scope, can hold a member that hides the free function. That is the wrong edge that the pre-merge review of `slang-first-class` found (B1).

### D4. Probes and versions

The lookup reads other files only through `ModuleView`. The base walk probes the module files of other files through the existing function `module_file`, so `graph::build` records each probe, present or absent, on the calling file. A change to a base file, to an extension module or to an import of a base file then re-resolves the calling file.

The `slang` resolver version changes from 1 to 2. The fingerprint changes once.

## TLA+ model

The design review models the lookup of D1 to D3 and checks the safety property: when the resolver proves a target, the Slang lookup of D1 gives the same target. The model covers base cycles, unknown bases, extensions in imported modules, and open scopes. The review adds the model files `design.tla` and `design.cfg` here.

## Risks / Trade-offs

- [D1 is a model of Slang, not the Slang compiler] → The model follows C++ name hiding. If Slang merges the members of a type and its bases into one overload set, the level-1 rule can hide a base member that Slang selects. The design review checks D1 against the Slang documentation.
- [Base resolution uses the rules of the file that holds the type] → It reads the imports of other files. More files become dependencies of the calling file, so a change re-resolves more files.
- [Unknown built-in interfaces] → A struct with a built-in base, such as `IDifferentiable`, stays unproven for every name that it does not define. The design accepts this.
