## Context

`ts_resolve.rs` resolves a module specifier to a file and a name to an export of that file. Its candidates for a path `p` are `p` itself with a `.ts` or `.tsx` extension, then the stem with `.ts`, `.tsx`, `.d.ts`, then `/index.ts`, `/index.tsx`, `/index.d.ts` (`ts_resolve.rs:153-166`). So `import { helper } from "./util.js"` resolves to `util.ts` today, the convention of TypeScript ES modules. The TypeScript row also indexes `.mts` and `.cts` files.

The rows `javascript`, `typescript`, and `tsx` share one set of hooks (`JS_BASE` in `lang/typescript.rs`). The shared hooks already record the namespace facts (`EsNsFact`) of `import`, `export`, and `require` for a JavaScript file. Three facts limit them:

- `commonjs_require` (`typescript.rs:519-527`) binds only an identifier declarator. `const { helper } = require("./util")` binds nothing.
- A destructured name is a `Variable` node, and `Ts::local` reads the definitions of the file before the import bindings (`ts_resolve.rs:289`). So the node hides a binding.
- A namespace `require` gives a module value, and `resolve::value` returns no target for a module value. So `const f = require("./m"); f()` proves nothing.

The `javascript` row has `resolver: None`.

## Goals / Non-Goals

**Goals:**
- A JavaScript call through `import` or `require` gets a proven target by the rules that TypeScript has.
- A TypeScript file can prove a call into a JavaScript file.
- No specifier that resolves today gets a different target.
- One resolver for both languages. JavaScript module rules are the TypeScript rules without types.

**Non-Goals:**
- Bare specifiers and `package.json` fields.
- `jsconfig.json`. A later change can read it as a `tsconfig.json`.
- Dynamic exports (`module.exports[name] = ..`, `Object.assign(module.exports, ..)`). They give no export fact; they mark the file as CommonJS (D4).
- A function-scope binding of a `require` inside a function. A nested `require` binds nothing. A local declaration binds by the rule of D9; a `var` of a nested block and a declaration of a `switch` case are known limits.
- A reassignment of a `require` binding (`let { c } = require(..); c = other;`), a local function named `require`, a call of an ES namespace object of a CommonJS module, and the pattern `exports = module.exports = f`. These are known limits.
- A dynamic `import()` call. It stays unresolved in each row.

## Decisions

### D1. The `javascript` row uses the TypeScript resolver

The row table sets `resolver: Some(&TS_RESOLVER)` for `javascript`. The resolver name in the engine fingerprint stays `typescript`; its version goes up.

Discarded: a second resolver for JavaScript. It would copy the specifier rules and the export rules, and a mixed repository would need both to agree.

### D2. A destructuring `require` binds its names

`commonjs_require` binds, for a top-level declarator whose value is a `require` call with exactly one argument that is a string literal:

- an identifier: the module, as today;
- an object pattern: each shorthand property `{ a }` as the import of the member `a` with the local name `a`, and each pair `{ a: b }` as the import of the member `a` with the local name `b`.

A rest element and a nested pattern bind nothing. The hook is shared, so TypeScript and TSX files get the same bindings.

A `require` declarator inside a function or a block binds nothing in the module scope. The module scope is the wrong scope for it: two functions that require different modules into one name would share the last binding. Instead, the declarator binds its names as local names of the enclosing scope, the same way a parameter binds (D2b). A call of such a name is locally bound and gets no proof. Without the local binding, `function f() {}` with `function g() { const { f } = require('./b'); f(); }` would prove the module-level `f`, because D3 removes the `Variable` node that blocked that proof before. The call stays a `USAGE` edge, and the `IMPORTS` edge stays.

### D2a. A name with a definition and an import binding

D8 narrows this rule after the re-review. The rule now applies only to a declaration that owns its definition. An object-literal method has no declaration, so in the example below the call `log(msg)` proves the import `log`, not the method.

`Ts::local` gives "bound, nothing proven" for a name that has both a definition of the module scope and an import binding (an ES import or a `require`). JavaScript and TypeScript reject that redeclaration, so one of the two is not a real module binding. The extractor gives an object-literal method or an arrow property a QN of the module scope (`wrap.log`), so without this rule `const { log } = require('./logger'); module.exports = { log(msg) { log(msg); } };` proves the method itself.

The same rule applies to the implicit export of a file with no CommonJS mark: a top-level definition whose name also has an import binding in that file is not an export. Without it, `const w = require('./wrap'); w.log()` proves the object-literal method `wrap.log` through the rule that the own top-level definitions of a module are exports.

### D2b. Parameters of the JavaScript family

The shared JavaScript hooks fill the parameter scope of the walk, as the Python row does. A call of a parameter of an enclosing function (a function, an arrow function, or a method) is locally bound and gets no proof: `function h(f) { f(); }` does not prove a module-level `f`. The rule "a bare parameter name passed as an argument records no `USAGE`" of the change `callee-name-chains` then applies to these rows too.

### D3. A `require` binding gives no node

A variable declarator whose value is a `require` call with one string argument gives no `Variable` node, for an identifier and for an object pattern. It is an import binding, like the names of an `import` declaration. Without this rule the node of a destructured name hides the binding of D2, so the rule is part of the proof, not only of the search result. The rule is in the shared hooks and changes the output of each row that uses them: `javascript`, `typescript`, `tsx`, `arkts`, and the embedded scripts of `html`, `vue`, `svelte`, and `astro`.

### D4. CommonJS exports

The `javascript` row records the CommonJS exports of the top-level statements of a file, in source order:

| Statement | Effect |
|---|---|
| `module.exports = { a, b: c };` | a reset, then export `a` as `a` and `c` as `b` |
| `module.exports = f;` | a reset, then `f` is the whole export of the module |
| `module.exports.a = x;` | export `x` as `a`, when `x` is an identifier |
| `exports.a = x;` | export `x` as `a`, when `x` is an identifier and the file has no `module.exports =` statement |
| `module.exports.a = function () {}` | no fact; the function has no name of the module scope |

A reset removes each CommonJS export that an earlier statement gave. So only the statements after the last `module.exports =` count, and `exports.a = ..` does not count in a file that replaces `module.exports`. That is the behaviour of Node.js.

A file that has both CommonJS exports and ES `export` statements keeps both sets of facts. In such a file an ES `export function f`, `export class C`, or `export const x` is an explicit export fact.

A file is a CommonJS file when it writes to `module.exports`, `module.exports.<x>`, `module.exports[..]`, or `exports.<x>` at any depth, or calls `Object.assign` on `module.exports` or `exports`. The mark is a field of `FileFacts`. The export facts and the reset rule come from the top-level statements only, so an assignment in an `if` branch marks the file and gives no export.

The resolver has one more export rule for a CommonJS file: a top-level definition of that file is not an export unless a statement exports it. Node.js exports only what the file assigns to `module.exports`. Without this rule, `exports.b = b; module.exports = { a };` with `function b() {}` would still prove `b` through the rule that the own top-level definitions of a module are exports. An `export * from` statement still counts, because it is an explicit fact. The rule of a file with no CommonJS export statement does not change.

### D5. A call of a module value

The trait `Lang` gets `call_module(m, depth) -> Option<Val>`, with a default that gives nothing. `value` calls it when the whole callee resolves to a module value. The TypeScript implementation gives the whole export of the module (`module.exports = f`) when the module has one. An ES namespace object is not callable, so it gives nothing.

Result: `const f = require("./m"); f()` proves the function that `m.js` assigns to `module.exports`.

### D6. Candidates

The candidates of a path `p` are, in this fixed order:

1. `p` itself when it has one of the extensions `.ts`, `.tsx`, `.mts`, `.cts`;
2. the stem with `.ts`, `.tsx`, `.d.ts`, `.mts`, `.cts`;
3. `p` itself when it has one of the extensions `.js`, `.jsx`, `.mjs`, `.cjs`;
4. the stem with `.js`, `.jsx`, `.mjs`, `.cjs`;
5. the stem with `/index.ts`, `/index.tsx`, `/index.d.ts`;
6. the stem with `/index.js`, `/index.jsx`, `/index.mjs`, `/index.cjs`.

The stem is `p` without one of the extensions of steps 1 and 3. The first indexable candidate wins. Steps 1, 2, and 5 hold the candidates of today in their order of today. A file of steps 3 and 4 comes before a directory index of step 5, as TypeScript resolves with `allowJs`. So a specifier that resolved to a directory index can now resolve to a JavaScript file of the same stem (`./one` with `one.js` and `one/index.ts`). Every specifier that resolved to a file keeps its target, and `./util.js` still resolves to `util.ts` when both files exist. Each probe is a dependency row, as today.

The candidate list takes the row of the importer. A `javascript` importer drops the `.d.ts` candidates of steps 2 and 5: Node.js loads `typed.js`, not `typed.d.ts`. A TypeScript importer keeps them.

### D7. Versions and tests

The row versions of `javascript`, `typescript`, `tsx`, `arkts`, `html`, `vue`, `svelte`, and `astro` and the version of the `typescript` resolver each go to one above their value at the time of the merge.

- `crates/gg-extract/tests/js_resolution.rs`: a named `require`, a renamed `require` (`{ a: b }`), a namespace `require`, a whole-module `require` with a call, an ES `import` between two `.js` files, each row of the table of D4, `exports.b = b` in a file that also assigns `module.exports`, two `module.exports =` statements, a TypeScript file that imports a `.js` file, `./util.js` with `util.ts` and `util.js` present, and a named `require` in a `.ts` file.
- `crates/giraph/tests/js_resolution_index.rs`: a JavaScript fixture that pins the `CALLS` edge, the `IMPORTS` edge to the Module node, and the absence of the `Variable` nodes of D3, and a fold test where a later commit adds `util.ts` next to `util.js`.
- The rules of D2, D2a, D2b, D4, and D6 each have a test with the snippet of the design review: an object-literal method that calls its imported namesake, a `require` inside a function, a CommonJS export in an `if` branch and through `Object.assign`, a mixed file with `export function`, `one.js` next to `one/index.ts`, `typed.js` next to `typed.d.ts` for a JavaScript importer, and a call of a parameter.
- After `python-proof-coverage`: `this.bump()` in a method of a JavaScript class gives a `CALLS` edge.

### D8. Only a declared name is a binding of the module scope

The branch review found this defect. The extractor gives a module-level QN to an object-literal method and to a function nested in another function. `Ts::local` proved each definition with the QN of a top-level name. So three wrong proofs occurred:

- `const handlers = { fetch(u) {} }; function go() { fetch('x'); }` proved the global `fetch` as the method `a.fetch`.
- `function a() { function helper() {} } function b() { helper(); }` proved `helper` in `b`, but that name is not in the scope of `b`.
- `const api = { load(x) { return load(x); } };` gave a self-edge to `n.load`.

The shared import hook records one fact `EsNsFact::Decl { name, own }` for each name that a top-level statement declares. These statements are a function, a generator function, a function signature, a class, an abstract class, an enum, an interface, a type alias, and a namespace. Each name of a `const`, `let`, or `var` pattern counts too, destructuring included. The hook reads these statements through `export`, `export default`, `declare`, and the expression statement that holds a `namespace`.

The definitions pass owns the answer to "this node has a definition". `extract_func_def` and `extract_class_def` record the start byte of each node that gets a `Function` or `Class` definition, with its QN, in the transient map `ExtractCtx::def_nodes`. The map is not part of the facts, so no row output changes. `own` is true when the declaring node is in the map with the QN of the top-level name. The declaring node is the declaration itself, or the value of an identifier declarator. The value counts only when its kind is `arrow_function`, `function_expression`, `generator_function`, or `class` (second re-check N1). A call or a member access starts at the same byte as its left end, so `const h = function f() {}()` and `const h = class K {}.s` would otherwise give `h` the definition of `f` or `K`. A value in parentheses or a cast has no definition: the definitions pass gives its declarator a `Variable`. A signature of an overload set that is not the kept member gives no fact, because it declares the same function.

`Ts::local` and the implicit export of `Ts::export` share one helper, `own_def`. It gives the definition of the top-level QN only when a `Decl` fact with `own` names the name. The rules of `Ts::local` are:

- The name proves the definition only when each of its `Decl` facts has `own` (N2). `var h = function () {}` with `function h() {}` assigns another value at run time, so the name proves nothing. W1 stays: with an import binding of the same name, the name proves nothing.
- A `Decl` fact without `own` hides the name, unless an import binding binds it (a `require` declarator is such a statement). Examples are `const h = function () {}`, `declare const fetch: any`, and `const { h } = obj`.
- With no `Decl` fact, the import binding decides (re-review m2). A definition with the top-level QN and no declaration (a nested function, an object-literal member) hides nothing. A method shorthand binds no name of its own, so `log(msg)` in `{ log(msg) { log(msg); } }` calls the import `log`.

The definition of an overload set has the top-level QN and an own `Decl` fact, so it keeps its proof.

The fact comes from the file itself, so the rule adds no probe. Each probe stays a dependency row, and "fold equals full index" holds. The hosts `html`, `vue`, `svelte`, and `astro` run the same hook for an embedded script, so they record the same facts. They have no resolver, so their graph output does not change.

Discarded: a flag on `Def`. `Def` is the upstream record of every row, and the flag would touch each row. Discarded: a nested QN for a nested function. It changes the node key of each nested function in every JavaScript and TypeScript graph.

### D9. A block binds the names that it declares

D8 alone removes the proof of a call of a nested function in its own scope. The corpus check found this loss: 1291 of 5309 `CALLS` edges in one TSX and vanilla-JS repository, 292 of 8448 and 323 of 12419 in two TypeScript repositories. Most of them are React handlers (`const onClick = () => ..` in a component) and the functions of a bundle in an immediately invoked function expression (IIFE). So the walk binds block declarations as a function scope.

The `params` hook of the shared hooks reads each `statement_block`, a function body included. It binds each name that a statement of the block declares, in the frame of that block. The frame ends with the block, so a block declaration is not visible outside its block. The rules are:

- The declaring node of D8 gives the QN: the QN of its entry in `ExtractCtx::def_nodes`, in O(1). The value kinds of N1 apply. A name that one block declares twice carries a QN only when each declaration has that QN (N2); a map from the name keeps this O(1) per declaration. A node with no entry gives no QN. The re-review found that a line check against the definitions picked a definition of another node on a one-line bundle, and that an anonymous class body had no class frame for a guard. The map has neither defect, and no guard is necessary.
- Each other declared name binds with no QN: a destructured name, a `const` whose value is a call.
- The hook reads a statement through `export`, so `namespace N { export function h() {} h(); }` proves `N.h`.
- A type alias and an interface bind nothing, because a type name is no value.
- A `catch` parameter, the variables of a `for` header, and the own name of a named function or class expression also bind, in the frame of that node. The own name of an expression carries the QN of its definition when it has one.

The walk keeps the open bindings in a map from a name to a stack, and the name list of each frame for the pop, as `param_counts` does. So the call hook looks up the innermost open binding of the callee head in O(1). A parameter makes the call locally bound, as P1 says. A declaration with a QN sets `Call::local_def_qn`. A declaration without a QN makes the call locally bound. The shared driver proves a call with `local_def_qn` from the one key of that QN, then takes the member steps. It never reads the module scope for that call. A JSX tag uses the same lookup.

So a name that a block declares hides the module name. `const { update } = useSettings(); update();` no longer proves an object-literal `update` of another function. The definitions pass does not walk a class body below its members, so a function nested in a class method has no definition. A block in a class body therefore carries no QN, also in an anonymous class expression, and a call of its names fails closed. A namespace body is no class body: its nested functions have definitions and keep their proofs.

The rule adds no probe: the definition is in the facts of the file. These are known limits, as before:

- A `var` of a nested block binds only in that block, not in the function.
- A declaration of a `switch` case binds nothing.
- A `namespace` import alias (`import h = M.h`) binds nothing in the block. A class base still resolves in the module scope. So a class that extends a class of the same IIFE (`!function () { class A {} class B extends A {} }()`) loses its base, and the receiver rule gives no proof through it. The corpus check found 18 such edges, all in one minified bundle.

Discarded: no function-scope rule. It loses the proofs above, and most of them are correct. Discarded: a table of scopes and parents in the facts. The QN of a nested function is flat, so a resolver cannot walk from a call to the scopes around it. The walk has the lexical frames already.

## No TLA+ model

No TLA+ model for D8 and D9: the facts and the bindings are a single-threaded derivation per file. Fold safety rests on the probe rule, and the property test `js_fold_equals_index` (`crates/giraph/src/graph/incremental_js_tests.rs`) covers it.

No TLA+ model for the rest: this change adds facts and candidates to a resolver whose probe rule does not change. Each probe stays a dependency row. The model of `python-proof-coverage` has a case for the candidate order; it failed for the first draft of D6, which tried `p` with a `.js` extension before the TypeScript stem, and it holds for the order above.

## Risks / Trade-offs

- [More candidates give more dependency rows per import] → Nine more absent probes at most for one specifier. The rows are small, and the change `query-answer-economy` gives them as a count.
- [A CommonJS module that builds its exports at run time gets no fact] → The call stays a `USAGE` edge, as today.
- [D3 removes `Variable` nodes that a TypeScript graph has today] → They were import bindings. `CHANGELOG.md` lists the change.
- [D8 and D9 remove proofs that relied on a module-level QN of a nested definition] → The corpus check after the re-review is in `tasks.md` section 7. Each lost edge of a hand-written file had a wrong target or a target that a dynamic `import()` hides. The class bases of an IIFE bundle are a known limit (D9).
- [The bindings of a one-line bundle] → `def_nodes` and the binding map make the cost of each declaration and each call constant. The test `one_line_bundle_extracts_in_linear_time` pins the growth.
- [`const f = require("./m")` binds the whole export, and the module also assigns properties to `f`] → A member step on a definition finds only nested definitions, so `f.x()` stays unproven.
