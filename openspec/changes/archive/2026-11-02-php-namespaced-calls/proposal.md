## Why

A PHP call through a namespace path records its callee as the full path text: `\App\Util\helper($s)` gives `\App\Util\helper`, `App\Util\helper($s)` gives `App\Util\helper`, and `namespace\foo()` gives `namespace\foo`. The query layer matches an unproven edge by its last `.`-segment, so a `\` path never matches the function name, and the MCP tools `callers` and `impact` miss every such call site. A static call already records its last segment (`Mem::make()` gives `make`, `\App\Mem::make()` gives `make`), and a path passed as a value already records `f`, so the function call is the one form left.

## What Changes

- The callee of a `function_call_expression` whose function is a `qualified_name` or a `relative_name` is the text of its `name` child: `\App\Util\helper(..)`, `App\Util\helper(..)`, and `namespace\foo(..)` give `helper`, `helper`, and `foo`, the same as a bare `helper(..)`.
- The `Route::` special case (`Route::get(..)` keeps the callee `Route::get`) is unchanged.
- The `php` row version goes up by one. The engine fingerprint changes and the next delta re-extracts every PHP file.
- No parity pin changes: no PHP pin holds a `\` callee. `PORTING.md` records the deviation under the PHP row of batch B3.
- A fixture test in `crates/gg-extract/tests` pins the callee rows.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: a new requirement "PHP namespaced calls".

## Impact

- `crates/gg-extract`: `src/lang/php.rs` (the `callee` hook, the version bump), `PORTING.md`, a new `tests/php_namespaced_calls.rs`.
- `crates/giraph`: no change.
- Not in this change: a PHP resolver, and a string callable (`array_map('App\Mem::make', ..)`).
