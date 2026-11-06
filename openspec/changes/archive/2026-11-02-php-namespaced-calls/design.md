## Context

The PHP hooks (`src/lang/php.rs`) set a `callee` hook: the text of the `function` field, else the `name` field. The generic `calls::callee_from_fields` runs first. It matches a `function` field of kind `member_access_expression` and the `name` field of a `scoped_call_expression`; it does not match a `name`, a `qualified_name`, or a `relative_name`, so the `callee` hook returns the raw text for those: `helper` for a bare call, and the raw path text for a namespaced call.

In tree-sitter-php 0.24.2, a `function_call_expression` has the fields `function` and `arguments`. The `function` is a `name` (`helper`), a `qualified_name` (`\App\Util\helper`, `App\Util\helper`), a `relative_name` (`namespace\foo`), or an expression. A `qualified_name` holds its prefix parts in the field `prefix` and ends with a `name` child. A `relative_name` has the same shape with a `namespace` keyword prefix. A `scoped_call_expression` has the fields `scope` and `name`; the generic branch already records its `name`.

## Goals / Non-Goals

**Goals:**
- A namespaced function call gives the same USAGE name as a bare call.
- One owner: the PHP `callee` hook owns the PHP spelling.

**Non-Goals:**
- A PHP resolver. The callee stays an unproven name target.
- A string callable. `'App\Mem::make'` is a `string` argument, not a path.
- The `Route::` special case. It stays as upstream defines it.
- An IMPLEMENTS edge for `implements`. The change `declared-implements-edges` owns that.

## Decisions

### D1. The callee of a namespaced call is the `name` child of the path

The `callee` hook of `php.rs` changes: when the `function` field is a `qualified_name` or a `relative_name`, the hook returns the text of its last `name` child. Every other `function` kind keeps its text, as today. The hook runs after the generic branch, so a `scoped_call_expression` is unchanged.

The `name` child is the right source, not a split on `\`: the `prefix` field can hold several parts, and the child is what the grammar names as the function.

Discarded: a `callee_first` hook. The generic branch records nothing for these kinds, so the existing `callee` hook is the one that sees them, and one hook is enough.

### D2. Version

`php::SPEC.version` goes up by one from its value at the time the change lands; `declared-implements-edges` bumps the same row, and each change that lands adds one. The plugin version enters the engine fingerprint, so the next delta re-extracts every PHP file.

### D3. Tests

- No parity pin changes. The PHP pins with `\` are import `module_path` pins and base pins, which this change does not touch. `PORTING.md` gets a "Deliberate deviations" entry under the PHP row of batch B3: the callee of a namespaced function call is its last name, where upstream keeps the path.
- `crates/gg-extract/tests/php_namespaced_calls.rs`: one source with a bare call, a `\A\B\f` call, an `A\B\f` call, a `namespace\f` call, a `\count($x)` call (the PHP row uses the generic keyword table, which holds no `count`, so it records `count`), a `Mem::make` call, a `\App\Mem::make` call, a `self::make` call, a `$o->m` call, and `Route::get`. The test compares the `(callee, enclosing)` rows with a literal expected vector.

## No TLA+ model

No TLA+ model: this change adds one branch to a pure per-file hook. It has no state machine, no concurrency, and no ordering between steps.

## Risks / Trade-offs

- [`helper` from `\App\Util\helper` can match a function `helper` of another namespace by name] → The same holds for a bare call today. A resolver, not the extractor, is the place to tell them apart.
- [The fingerprint change forces one full re-extraction of PHP files] → Expected; the delta logic handles it.
