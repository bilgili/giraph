## 1. Shared hooks

- [x] 1.1 Bind the names of an object pattern in `commonjs_require` (design D2).
- [x] 1.2 Give no `Variable` node for a `require` binding (design D3).
- [x] 1.3 Record the CommonJS export facts with the reset rule, for the `javascript` row (design D4).

## 2. Resolver

- [x] 2.1 Set the resolver of the `javascript` row to `TS_RESOLVER` (design D1).
- [x] 2.2 Add `Lang::call_module` to `src/resolve.rs` and implement it in `src/ts_resolve.rs` (design D5).
- [x] 2.3 Extend the candidate list in the order of design D6.
- [x] 2.4 Bump the row versions of `javascript`, `typescript`, and `tsx` and the version of the `typescript` resolver (design D7).

## 3. Tests and documents

- [x] 3.1 Add `crates/gg-extract/tests/js_resolution.rs` and the index fixture (design D7).
- [x] 3.2 Update the parity pins that change, and record each deviation in `PORTING.md` and `CHANGELOG.md`.
- [x] 3.3 Change the `README.md` sentences that say "Python and TypeScript only" to name JavaScript.

## 4. Verify

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 4.2 Run `openspec validate javascript-resolver --strict`.

## 5. Review findings

- [x] 5.1 W1: In `Ts::local`, give `Bound(None)` for a name with a definition and an import binding of the module scope. Apply the same rule to the implicit export of `Ts::export`.
- [x] 5.2 W2: Bind a `require` at the module scope only for a top-level declaration. Bind the names of a nested `require` as local names of the scope.
- [x] 5.3 W3: Set the CommonJS mark (`FileFacts::commonjs`) for a write to the exports at any depth and for `Object.assign`. Record the ES export declarations of a marked file as export facts.
- [x] 5.4 S1: Pin that a file of the stem wins over a directory index, and that a file target stays.
- [x] 5.5 W4: Drop the `.d.ts` candidates for a `javascript` importer.
- [x] 5.6 P1: Bind the parameters of a function in the shared JavaScript hooks (`js_params`), so a call of a parameter is locally bound.
- [x] 5.7 Accept a `require` binding only with exactly one string argument.
- [x] 5.8 Run the four checks again and re-run the review probes p1 to p8 (`notes.md`).

## 6. Review fixes (branch review)

- [x] 6.1 Write the probes first in `tests/js_resolution.rs`: an object-literal method and a global, a nested function outside its scope, an object-literal method that calls its own name. Add the positive controls of each top-level declaration form, an overload set through an import, and a namespace function.
- [x] 6.2 Record an `EsNsFact::Decl` fact for each top-level declared name in the shared import hook (design D8). Check the facts of the host rows.
- [x] 6.3 Prove a definition of the top-level QN in `Ts::local` and in the implicit export only for a declared name (design D8). Keep W1.
- [x] 6.4 Measure the change on three JavaScript and TypeScript repositories against the build of `995b38b`. Classify each lost class of edges.
- [x] 6.5 Bind the declarations of a block in the walk, and prove a call from `Call::local_def_qn` (design D9).
- [x] 6.6 Measure again, and record the result and the known limits in `design.md`, `PORTING.md`, and `CHANGELOG.md`.
- [x] 6.7 Run the four checks.

## 7. Re-review fixes (Opus review of `e338f91`)

- [x] 7.1 Write the probes first: a declaration without its own definition, the implicit export of one, an anonymous class body, a class merged with a namespace, a namespace `export`, a `catch` parameter, a `for` header, the own name of an expression, an import beside a nested definition, and the one-line bundle timing.
- [x] 7.2 Record the node of each `Function` and `Class` definition in `ExtractCtx::def_nodes`. Give `EsNsFact::Decl` the flag `own` from that map (M1).
- [x] 7.3 Take the QN of a block declaration from `def_nodes`. Remove the line check and the class guard (M2).
- [x] 7.4 Look up a walk binding in O(1) through a map from a name to a stack (M3).
- [x] 7.5 Bind `export` declarations of a block, `catch` parameters, `for` header variables, and the own name of a function or class expression (m1).
- [x] 7.6 Read the import binding when no top-level statement declares the name (m2).
- [x] 7.7 Port the property test `js_fold_equals_index` to `crates/giraph/src/graph/incremental_js_tests.rs`.
- [x] 7.8 Measure the three repositories against `995b38b` and `e338f91`. Results, `JS-family CALLS`:

  | Repository | `995b38b` | `e338f91` | now | lost from `995b38b` | gained |
  |---|---|---|---|---|---|
  | lse-terminal | 5309 | 5246 | 5246 | 64 | 1 |
  | TencentDB-Agent-Memory | 8448 | 8439 | 8441 | 9 | 2 |
  | rea | 12419 | 12413 | 12419 | 6 | 6 |

  The fix loses no edge of `e338f91`. Each of the 8 new edges is a call in an object-literal member that wraps its imported namesake (m2).
- [x] 7.9 Run the four checks.

## 8. Second re-check fixes (re-check of `f698527`)

- [x] 8.1 Write the probes first: a declarator value that is a call, a member, or a `bind` of a named function or class expression, in a block and at the top level; a value in parentheses or a cast; a name with a function declaration and an assignment, at the top level, in a block, and through the implicit export; an overload set.
- [x] 8.2 Take the definition of a declarator only from a value of the kind `arrow_function`, `function_expression`, `generator_function`, or `class` (N1).
- [x] 8.3 Prove a module name only when each declaration owns the definition; merge two declarations of one block the same way; give a non-kept overload signature no fact (N2).
- [x] 8.4 Measure the three repositories against the build of `f698527`, and run the four checks.
