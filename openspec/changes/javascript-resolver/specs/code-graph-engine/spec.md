## ADDED Requirements

### Requirement: JavaScript resolution
The TypeScript resolver SHALL resolve the files of the `javascript` row by the rules it applies to TypeScript files. For a file of the `javascript`, `typescript`, or `tsx` row, a variable whose value is a `require` call with one string argument SHALL bind the module for an identifier, and SHALL bind each shorthand property and each renamed property of an object pattern to the export of that name. Such a variable SHALL give no `Variable` node.

The `javascript` row SHALL record `module.exports = { .. }`, `module.exports = f`, `module.exports.a = x`, and `exports.a = x` as exports of the module, in source order. A statement `module.exports = ..` SHALL remove each CommonJS export of an earlier statement. `exports.a = x` SHALL NOT be an export in a file that has a statement `module.exports = ..`. In a file with a CommonJS export statement, a top-level definition SHALL be an export only when a statement exports it. A call of a name that a `require` binds to a module SHALL give a `CALLS` edge to the function that the module assigns to `module.exports`, and to nothing else.

The candidates of a module path SHALL be, in this order: the path itself with a TypeScript extension; the stem with `.ts`, `.tsx`, `.d.ts`, `.mts`, `.cts`; the path itself with a JavaScript extension; the stem with `.js`, `.jsx`, `.mjs`, `.cjs`; the TypeScript `index` files of the stem; the JavaScript `index` files of the stem. A specifier that resolves without the JavaScript candidates SHALL keep its target.

#### Scenario: Named require
- **WHEN** `util.js` contains `function helper(x) { return x; }` and `module.exports = { helper };`, and `main.js` contains `const { helper } = require("./util");` and a function that calls `helper(2)`
- **THEN** the graph has a `CALLS` edge from that function to the node of `helper` in `util.js`
- **AND** the graph has an `IMPORTS` edge from the Module node of `main.js` to the Module node of `util.js`
- **AND** `main.js` has no `Variable` node with the name `helper`

#### Scenario: Named require in a TypeScript file
- **WHEN** `main.ts` contains `const { helper } = require("./util");` and a function that calls `helper(2)`, and `util.ts` exports `helper`
- **THEN** the graph has a `CALLS` edge from that function to the node of `helper` in `util.ts`

#### Scenario: Namespace require
- **WHEN** `main.js` contains `const u = require("./util");` and a function that calls `u.helper(3)`
- **THEN** the graph has a `CALLS` edge from that function to the node of `helper` in `util.js`

#### Scenario: Whole-module require
- **WHEN** `m.js` contains `function run() {}` and `module.exports = run;`, and `main.js` contains `const f = require("./m");` and a function that calls `f()`
- **THEN** the graph has a `CALLS` edge from that function to the node of `run` in `m.js`

#### Scenario: Exports alias after a replacement
- **WHEN** `m.js` contains `exports.b = b;` and `module.exports = { a };`, and `main.js` contains `const { b } = require("./m");` and calls `b()`
- **THEN** the call gives a `USAGE` edge with the callee text `b`

#### Scenario: TypeScript imports JavaScript
- **WHEN** `a.ts` contains `import { helper } from "./util"` and calls `helper(1)`, and the tree has `util.js` and no `util.ts`
- **THEN** the graph has a `CALLS` edge from the caller to the node of `helper` in `util.js`

#### Scenario: TypeScript candidate wins
- **WHEN** the tree has `util.ts` and `util.js`, and `a.ts` imports `./util`
- **THEN** the `IMPORTS` edge of `a.ts` goes to the Module node of `util.ts`

#### Scenario: JavaScript extension in a TypeScript import
- **WHEN** the tree has `util.ts` and `util.js`, and `a.ts` contains `import { helper } from "./util.js"`
- **THEN** the `IMPORTS` edge of `a.ts` goes to the Module node of `util.ts`
