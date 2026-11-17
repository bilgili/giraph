## Why

Only the Python and the TypeScript rows have a resolver. A JavaScript file gets no proof. A probe with giraph 1.0.1 (`js/main.js` and `js/util.js`) shows the result:

- `const { Widget, helper } = require("./util");` and `helper(2)` give a `USAGE` edge.
- The import is an `IMPORTS` edge to the text `./util`. The text depends on the directory of the importer, so no query can list the files that import `util.js`.
- The destructuring `require` gives three `Variable` nodes in `main.js` (`Widget`, `helper`, `LIMIT`). A search for `helper` returns the definition and the import binding.

The same probe in a `.ts` file shows a second gap. `const u = require("./util"); u.helper(1)` gives a `CALLS` edge, but the destructuring form gives a `USAGE` edge: the hook binds only an identifier, and the `Variable` node of the destructured name hides the import.

Most TypeScript repositories also hold JavaScript files (configuration, scripts, older modules). A call from TypeScript into such a file is unproven today, because the candidate list of the resolver has no `.js` file.

## What Changes

- The TypeScript resolver also resolves the files of the `javascript` row.
- A destructuring `require` binds each of its names, in JavaScript, TypeScript, and TSX files.
- A variable whose value is a `require` call gives no `Variable` node, in the same three rows.
- The `javascript` row records CommonJS exports as export facts: `module.exports = { a, b }`, `module.exports = f`, `module.exports.a = ..`, and `exports.a = ..`, with the reset rule of `module.exports =`.
- A call of a name that a `require` binds to a whole module resolves to the function that the module assigns to `module.exports`.
- The candidate list of a module specifier gets the JavaScript extensions. Each TypeScript candidate of a step stays before the JavaScript candidate of that step.
- The row versions of `javascript`, `typescript`, and `tsx` and the version of the `typescript` resolver go up.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: a new requirement "JavaScript resolution".

## Impact

- `crates/gg-extract`: `src/lang/typescript.rs` (the shared hooks of the three rows: the `require` bindings, the `Variable` rule, the CommonJS export facts), `src/lang/javascript.rs` (the resolver entry, the version), `src/lang/tsx.rs` (the version), `src/ts_resolve.rs` (the candidate list, the module call, the version), `src/resolve.rs` (the hook for a call of a module value), `PORTING.md`, new fixture tests.
- `crates/giraph`: no code change.
- The engine fingerprint changes once. JavaScript and TypeScript files get new dependency rows for the new candidates.
- Not in this change: a bare specifier (`require("lodash")`), the `exports` and `main` fields of `package.json`, and `jsconfig.json`.
