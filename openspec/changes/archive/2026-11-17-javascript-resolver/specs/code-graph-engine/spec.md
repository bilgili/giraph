## ADDED Requirements

### Requirement: JavaScript resolution
The TypeScript resolver SHALL resolve the files of the `javascript` row by the rules it applies to TypeScript files. For a file of the `javascript`, `typescript`, or `tsx` row, a top-level variable whose value is a `require` call with exactly one argument that is a string literal SHALL bind the module for an identifier, and SHALL bind each shorthand property and each renamed property of an object pattern to the export of that name. A `require` variable inside a function or a block SHALL bind no name of the module scope, and a call of a name that it binds SHALL give no proven target. Such a variable SHALL give no `Variable` node. A name that a top-level statement declares with its own definition and that also has an import binding SHALL give no proven target. A call of a parameter of an enclosing function SHALL give no proven target. A definition with the QN of a module-level name SHALL be a proven target only when each top-level statement that declares that name has that definition as its declaring node; a call of a name that an enclosing function body, block, `catch` clause, `for` header, or named expression declares SHALL give the definition of that declaring node or no proven target.

The `javascript` row SHALL record `module.exports = { .. }`, `module.exports = f`, `module.exports.a = x`, and `exports.a = x` at the top level as exports of the module, in source order. A statement `module.exports = ..` SHALL remove each CommonJS export of an earlier statement. `exports.a = x` SHALL NOT be an export in a file that has a statement `module.exports = ..`. A file SHALL be a CommonJS file when it writes to `module.exports` or to a member of `module.exports` or `exports` at any depth, or calls `Object.assign` on one of them. In a CommonJS file, a top-level definition SHALL be an export only when a statement exports it, and an ES `export` declaration SHALL be such a statement. A call of a name that a `require` binds to a module SHALL give a `CALLS` edge to the function that the module assigns to `module.exports`, and to nothing else.

The candidates of a module path SHALL be, in this order: the path itself with a TypeScript extension; the stem with `.ts`, `.tsx`, `.d.ts`, `.mts`, `.cts`; the path itself with a JavaScript extension; the stem with `.js`, `.jsx`, `.mjs`, `.cjs`; the TypeScript `index` files of the stem; the JavaScript `index` files of the stem. For an importer of the `javascript` row, the list SHALL hold no `.d.ts` candidate. A specifier that resolves to a file without the JavaScript candidates SHALL keep its target. A specifier that resolved to a directory index MAY resolve to a JavaScript file of the same stem.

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

#### Scenario: Object-literal method with an imported namesake
- **WHEN** `wrap.js` contains `const { log } = require('./logger');` and `module.exports = { log(msg) { log(msg); } };`
- **THEN** the graph has no `CALLS` edge from the method `log` to itself

#### Scenario: Require inside a function
- **WHEN** `a.js` defines `function f() {}` and `function g() { const { f } = require('./b'); f(); }`
- **THEN** the call `f()` in `g` gives a `USAGE` edge

#### Scenario: CommonJS export in a branch
- **WHEN** `native.js` defines `function nat() {}`, `function natC() {}`, and `function natJs() {}`, and assigns `module.exports` in both branches of an `if`, and `main.js` contains `const { nat } = require('./native');` and calls `nat()`
- **THEN** the call gives a `USAGE` edge

#### Scenario: ES export in a CommonJS file
- **WHEN** `m.js` contains `export function h() {}` and `module.exports.z = h;`, and `a.js` contains `import { h } from './m'` and calls `h()`
- **THEN** the graph has a `CALLS` edge from the caller to the node of `h` in `m.js`

#### Scenario: File before a directory index
- **WHEN** the tree has `one.js` and `one/index.ts`, and `a.ts` contains `import { p } from './one'`
- **THEN** the `IMPORTS` edge of `a.ts` goes to the Module node of `one.js`

#### Scenario: Declaration file and a JavaScript importer
- **WHEN** the tree has `typed.js` and `typed.d.ts`, and `main.js` contains `const t = require('./typed');`
- **THEN** the `IMPORTS` edge of `main.js` goes to the Module node of `typed.js`

#### Scenario: Call of a parameter
- **WHEN** `a.js` defines `function f() {}` and `function h(f) { f(); }`
- **THEN** the call `f()` in `h` gives no `CALLS` edge

#### Scenario: Object-literal method and a global of the same name
- **WHEN** `a.js` or `a.ts` contains `const handlers = { fetch(u) { return u; } };` and `function go() { return fetch('x'); }`
- **THEN** the call `fetch('x')` gives no `CALLS` edge

#### Scenario: Nested function outside its scope
- **WHEN** `n.js` contains `function a() { function helper() {} helper(); }` and `function b() { helper(); }`
- **THEN** the call `helper()` in `b` gives no `CALLS` edge
- **AND** the call `helper()` in `a` gives a `CALLS` edge to the node of `helper`

#### Scenario: Object-literal method that calls its own name
- **WHEN** `n.js` contains `const api = { load(x) { return load(x); } };`
- **THEN** the graph has no `CALLS` edge from the method `load` to itself

#### Scenario: Block declaration hides a module name
- **WHEN** `b.js` defines `function f() {}` and `function g() { const f = make(); f(); }`
- **THEN** the call `f()` in `g` gives no `CALLS` edge

#### Scenario: Declaration without its own definition
- **WHEN** `a.js` contains `const h = function () {};`, `const o = { h(a) {} };`, and `function go() { h(); }`
- **THEN** the call `h()` gives no `CALLS` edge

#### Scenario: Import beside a nested definition
- **WHEN** `a.js` contains `import { h } from './d';`, `function f() { function h() {} }`, and `function g() { h(); }`, and `d.js` exports `function h() {}`
- **THEN** the call `h()` in `g` gives a `CALLS` edge to the node of `h` in `d.js`

#### Scenario: Anonymous class body
- **WHEN** `a.js` contains `const X = class { m(){ function h(){} h(); } }; const o = {h(){}};` on one line
- **THEN** the call `h()` gives no `CALLS` edge

#### Scenario: Declarator value that is a call of a named function
- **WHEN** `a.js` contains `function w() { const h = function f() { return 1; }(); h(); }`
- **THEN** the call `h()` gives no `CALLS` edge

#### Scenario: Function declaration and an assignment of one name
- **WHEN** `a.js` contains `var h = function () {};`, `function h() {}`, and `function g() { h(); }`
- **THEN** the call `h()` gives no `CALLS` edge
