## 1. Facts

- [x] 1.1 Add `Call::self_class_qn` to `src/facts.rs` (design D2).
- [x] 1.2 Add `FileFacts::py_scope_bindings` and fill it in the unified walk of `src/lang/python.rs` (design D3).
- [x] 1.3 Add `FileFacts::scoped_imports` and fill it for each import statement below the top level; keep `FileFacts::imports` as it is (design D4).
- [x] 1.4 Set `self_class_qn` in the Python call hook for a direct `self` or `cls` receiver (design D2).
- [x] 1.5 Set `self_class_qn` in the shared JavaScript call hook of `src/lang/typescript.rs` for a direct `this` receiver (design D2).

## 2. Resolver core

- [x] 2.1 Return `None` from `value` when a callee segment holds a character that no name can hold (design D5, rule 1).
- [x] 2.2 Add the test of design D5, rule 2: a method call on a call result gives no `CALLS` edge to an imported function of the same name.
- [x] 2.3 Add `Lang::scope_binding` and replace `lexical` in `value` with the one walk over the enclosing scopes (design D3).
- [x] 2.4 Add `Lang::member_module` and call it from `member` (design D5, rule 3).
- [x] 2.5 Add the receiver rule to `run`, with the class-body bindings, the base walk, and the depth limit (design D2).
- [x] 2.6 Add the parallel vector of `scoped_imports` to `Resolution`, and make the builder write an `IMPORTS` edge for each fact of both lists (design D4).
- [x] 2.7 Replace the `self.x` sentence of the module comment of `resolve.rs` with the receiver rule.

## 3. Python resolver

- [x] 3.1 Resolve a `Shadow` fact with the reason `UnprovenClass` or `Decorated` to `def_val` in `py_resolve::lookup` (design D1).
- [x] 3.2 Implement `scope_binding` from `py_scope_bindings` (design D3).
- [x] 3.3 Implement `member_module` with the import-named submodules; add the absolute dotted name to `Mod` (design D5, rule 3).
- [x] 3.4 Take the submodule step for a from-import whose module is the file itself (design D5, rule 4).
- [x] 3.5 Bump the plugin versions of `python`, `typescript`, `tsx`, and `javascript` and the versions of both resolvers (design D6).

## 4. Tests and documents

- [x] 4.1 Add `crates/gg-extract/tests/python_proofs.rs` (design D7).
- [x] 4.2 Add `crates/gg-extract/tests/ts_this_calls.rs` (design D7).
- [x] 4.3 Add the two fixtures to `crates/giraph/tests/python_proofs_index.rs` (design D7).
- [x] 4.4 Record each deviation in `PORTING.md`. No parity pin of the namespace facts changes.
- [x] 4.5 Update the "What giraph records" section of `README.md` for the receiver rule and the function-scope imports.

## 5. Verify

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 5.2 Run `sany` and `tlc` on `design.tla` with `design.cfg`.
- [x] 5.3 Index `skinny` at `fe91152f`. Record the counts of `CALLS`, `USAGE`, and dependency rows before and after in `notes.md`.
- [x] 5.4 Run `openspec validate python-proof-coverage --strict`.

## 6. Review fixes

- [x] 6.1 Set the Python receiver class only for the first parameter of a method that is not a static method, with one binding in the method and none in a nested function or lambda (W1, W2, W3).
- [x] 6.2 Record the JS-family class fields that are not Method definitions, and treat them as class-body bindings (W4).
- [x] 6.3 Give no receiver class in a static method, a static field, or a static block (W5).
- [x] 6.4 Mark a callee whose head name is a comprehension target as locally bound (W7).
- [x] 6.5 Make a `global` or `nonlocal` name that the scope also assigns one `Other` binding (W8).
- [x] 6.6 Skip a declared implementation in the base walk of the receiver rule (M1).
- [x] 6.7 Put the imports that the `TYPE_CHECKING` rule drops into `scoped_imports` (S1).
- [x] 6.8 Walk the bases breadth first over distinct classes, and index the Python scope bindings per file (P1, P2).

## 7. Review fixes (branch review)

- [x] 7.1 Resolve a call from the scope of its site (design D3, review M1). A header call uses the scope around the definition. A call in a class body sees the class scope first. Keep `enclosing_func_qn` as the edge source.
- [x] 7.2 Keep the site context as a stack of the unified walk, so a site costs O(1) (design D3, review M3).
- [x] 7.3 Give each scope binding the span of its scope node (design D3, review m1). Select the scope node by the line of the site.
- [x] 7.4 Compute the receiver class from the site context of the method body (design D2).
- [x] 7.5 Make the comprehension filter of `each_binding_form_hides_the_module_name` exact, and add the dictionary and set comprehension forms (review m7).

## 8. Re-check fixes (branch re-check)

- [x] 8.1 Record the header site of each class, and resolve its bases from it (design D3, re-check B1).
- [x] 8.2 Treat a lambda as a header with no name (design D3, re-check B2). Its defaults keep the context around it. Its body skips the class scope.
- [x] 8.3 Give each scope binding its line, and count a class binding only when it starts before the site (design D3, re-check m1).
- [x] 8.4 Scan the header of a nested definition or lambda for walrus targets (design D3, re-check m2).
- [x] 8.5 Keep the kind of each scope node in the scope index (design D3, re-check m3).
- [x] 8.6 Use one parameter rule for calls and reads (re-check m4).
- [x] 8.7 Record the line of a binding as the last line of its statement (design D3, re-check N1).
- [x] 8.8 Mark a class binding under an `if`, a loop, a `match`, or a `with` as conditional (design D3, re-check N2). It proves nothing for a class-first site.
