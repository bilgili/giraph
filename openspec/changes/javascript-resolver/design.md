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
- Dynamic exports (`module.exports[name] = ..`, `Object.assign(module.exports, ..)`). They give no fact.
- A dynamic `import()` call. It stays unresolved in each row.

## Decisions

### D1. The `javascript` row uses the TypeScript resolver

The row table sets `resolver: Some(&TS_RESOLVER)` for `javascript`. The resolver name in the engine fingerprint stays `typescript`; its version goes up.

Discarded: a second resolver for JavaScript. It would copy the specifier rules and the export rules, and a mixed repository would need both to agree.

### D2. A destructuring `require` binds its names

`commonjs_require` binds, for a declarator whose value is a `require` call with one string argument:

- an identifier: the module, as today;
- an object pattern: each shorthand property `{ a }` as the import of the member `a` with the local name `a`, and each pair `{ a: b }` as the import of the member `a` with the local name `b`.

A rest element and a nested pattern bind nothing. The hook is shared, so TypeScript and TSX files get the same bindings.

### D3. A `require` binding gives no node

A variable declarator whose value is a `require` call with one string argument gives no `Variable` node, for an identifier and for an object pattern. It is an import binding, like the names of an `import` declaration. Without this rule the node of a destructured name hides the binding of D2, so the rule is part of the proof, not only of the search result. The rule is in the shared hooks and changes the output of the three rows.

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

A file that has both CommonJS exports and ES `export` statements keeps both sets of facts.

The resolver has one more export rule for a file with a CommonJS export statement: a top-level definition of that file is not an export unless a statement exports it. Node.js exports only what the file assigns to `module.exports`. Without this rule, `exports.b = b; module.exports = { a };` with `function b() {}` would still prove `b` through the rule that the own top-level definitions of a module are exports. An `export * from` statement still counts, because it is an explicit fact. The rule of a file with no CommonJS export statement does not change.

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

The stem is `p` without one of the extensions of steps 1 and 3. The first indexable candidate wins. Steps 1, 2, and 5 hold the candidates of today in their order of today, and each new candidate comes after them, so no specifier that resolves today gets another target. `./util.js` still resolves to `util.ts` when both files exist. Each probe is a dependency row, as today.

### D7. Versions and tests

The row versions of `javascript`, `typescript`, and `tsx` and the version of the `typescript` resolver each go to one above their value at the time of the merge.

- `crates/gg-extract/tests/js_resolution.rs`: a named `require`, a renamed `require` (`{ a: b }`), a namespace `require`, a whole-module `require` with a call, an ES `import` between two `.js` files, each row of the table of D4, `exports.b = b` in a file that also assigns `module.exports`, two `module.exports =` statements, a TypeScript file that imports a `.js` file, `./util.js` with `util.ts` and `util.js` present, and a named `require` in a `.ts` file.
- `crates/giraph/tests/index.rs`: a JavaScript fixture that pins the `CALLS` edge, the `IMPORTS` edge to the Module node, and the absence of the `Variable` nodes of D3.
- After `python-proof-coverage`: `this.bump()` in a method of a JavaScript class gives a `CALLS` edge.

## No TLA+ model

No TLA+ model: this change adds facts and candidates to a resolver whose probe rule does not change. Each probe stays a dependency row. The model of `python-proof-coverage` has a case for the candidate order; it failed for the first draft of D6, which tried `p` with a `.js` extension before the TypeScript stem, and it holds for the order above.

## Risks / Trade-offs

- [More candidates give more dependency rows per import] → Nine more absent probes at most for one specifier. The rows are small, and the change `query-answer-economy` gives them as a count.
- [A CommonJS module that builds its exports at run time gets no fact] → The call stays a `USAGE` edge, as today.
- [D3 removes `Variable` nodes that a TypeScript graph has today] → They were import bindings. `CHANGELOG.md` lists the change.
- [`const f = require("./m")` binds the whole export, and the module also assigns properties to `f`] → A member step on a definition finds only nested definitions, so `f.x()` stays unproven.
