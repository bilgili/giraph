## Context

`calls::callee_from_fields` (`calls.rs:59-120`) records the `function` field of a call as its full text when the field is an identifier or a member access. For Java it joins the text of the `object` field, `.`, and the `name` field. When the receiver is a call, a subscript, or another expression, that text is source code.

`lang/rust.rs` has the function `name_chain` (line 286). It implements the rule of the archived change `rust-method-chain-callees`: a name chain is an identifier, `self`, a path of names, or a field access on a name chain. The Rust pins keep `::` inside a chain (`Foo::BAR.m`, `crate::a::X.t`). Other rows have no such rule.

`read::last_segment` gives the text after the last `.` of an unresolved name. The overlay and both stores match by it. A name with `->` has no `.`, so its last segment is the whole name.

`resolve::run` resolves each `callee_name` with `value`. It skips a call only for `callee_is_locally_bound`. Today a callee such as `os.path.join("a",` .. `.strip` stays unproven because its head is not a name. A callee `strip` would be looked up in the scope and proven to a function `strip` of the module. Rust has no resolver, so the Rust rule never had this effect.

`Walk::param_is_bound` knows the parameters of the enclosing functions. Only the Python hooks fill it (`python.rs:1038`). A nested function and a lambda keep the parameters of the outer function bound, which is correct for a closure. `usages.rs` does not read it.

The `arkts` row copies the hooks of the `typescript` row.

## Goals / Non-Goals

**Goals:**
- A callee text holds only names, `.`, and the `::` of a path.
- One owner of the name-chain rule for every row that uses it.
- A call through a pointer matches by the method name.
- A dropped receiver never gives a proof.

**Non-Goals:**
- A change of `last_segment` or of a store. The extractor owns the spelling of a callee.
- Rows with no probe: C#, PHP, Scala, Swift.
- Local variables as arguments. `Walk` does not track assignments.
- The Rust path rule (`Type::method` gives `method`). The archived change `rust-qualified-calls-and-impls` owns it.
- A change of the Rust output. The Rust pins stay as they are.

## Decisions

### D1. One shared rule; each row gives its grammar

`calls.rs` gets `chain_callee`. It owns the recursion over a chain, the joining, the receiver flag of D4, and the keyword filter. A row gives it a `ChainSpec` with accessor functions, because a kind and two field names do not describe every grammar:

- the call kinds, and how to reach the callee (a field, a named child, or a wrapper to unwrap);
- the link kinds of a member access, with one accessor for the receiver and one for the member;
- the terminal kinds that end a chain as a name;
- the member name of a member node (some grammars wrap it).

The rule:

1. If the callee is not a member access, the rule gives `None` and the generic path runs.
2. If the receiver is a name chain, the callee is the chain parts joined by `.`, with no white space. A terminal that is a path keeps its `::`.
3. Else the callee is the member name, and the call gets the flag of D4.
4. The keyword filter of the row applies to the callee of rule 3 as to a bare callee. A member name that is a keyword of the row records no call, as in the Rust rule today.

A receiver that is a call gets its own call fact from its own node, as today. So `a.b().c()` gives the callees `a.b` and `c`.

The rule runs in the core call path of `calls.rs`, before the row hooks `callee_first` and `callee`, so that one place sets the flag. `lang/rust.rs` gives a Rust `ChainSpec` and removes its own `name_chain`. The Rust pins of `tests/rust_method_chains.rs` and `tests/rust_paths_and_impls.rs` must stay green with no change.

Discarded: one hook per row with its own copy of the rule, as the archived change proposed. Ten copies of one rule have ten owners.

### D2. Row tables

The design review checked each row against its grammar (`node-types.json` or the vendored parser) and with a parse.

| Row | Call node and callee | Member access: receiver, member | Chain terminals | Member name |
|---|---|---|---|---|
| `python` | `call`, field `function` | `attribute`: `object`, `attribute` | `identifier` (`self` and `cls` are identifiers) | `identifier` |
| `typescript`, `tsx`, `arkts`, `javascript` | `call_expression`, field `function` | `member_expression`: `object`, `property`; `?.` is the field `optional_chain` | `identifier`, `this`, `super` | `property_identifier`, `private_property_identifier` |
| `java` | `method_invocation`: `object` (optional), `name` | links: `field_access`: `object`, `field` | `identifier`, `this`, `super` | `identifier`; the `field` of a link can be `this` |
| `c`, `cpp`, `cuda` | `call_expression`, field `function` | `field_expression`: `argument`, `field`; the operator is `.` or `->` | `identifier`, `this`, `qualified_identifier` | `field_identifier`; `template_method` gives its `name`; `dependent_name` gives the `name` of its child; a `qualified_identifier` gives its innermost name |
| `rust`, `rustai` | `call_expression`, field `function`; a `generic_function` gives its `function` | `field_expression`: `value`, `field` | `identifier`, `self`, a `scoped_identifier` that is a path of names | `field_identifier`, `integer_literal` |
| `kotlin` | `call_expression`: named child 0 | `navigation_expression`: named child 0, then the `simple_identifier` of the `navigation_suffix` | `simple_identifier`, `this_expression` | `simple_identifier` |

Notes:

- An optional chain (`a?.b()`), a non-null assertion (`a!.b()`, Kotlin `a!!.b()`), and a Kotlin safe call (`w?.bump()`) are transparent: the callee is `a.b` and `w.bump`. In Kotlin a non-null assertion is a `postfix_expression` with the operator `!!`, and `super` is a `super_expression`.
- A C++ member with template arguments (`a.b<int>()`, `obj.template get<int>()`) gives the member name without them: `a.b` and `obj.get`.
- A C++ member that is a `destructor_name` or an `operator_name` records no call (`p->~W()`, `obj.operator()()`). Its text is not a name.
- A path terminal takes its text from its name nodes, so a comment inside the path is not in the callee.
- A Kotlin call whose callee is not a member access and not a `simple_identifier` records no callee (`f()()`, `xs[0]()`). The row hook gave the source text of the first child before.
- The chain walk is a loop, not a recursion. A chain of 50,000 links must not overflow the stack.
- Task 1.1 confirms the `c` row and the `tsx` and `cuda` parses, which the review read only from `node-types.json`.

### D3. Pointer access joins with `.`

For `c`, `cpp`, and `cuda`, a `field_expression` with the operator `->` is a member access like one with `.`. The chain text uses `.` for both. `p->bump()` gives `p.bump`; `this->bump()` gives `this.bump`; `s->ops->read()` gives `s.ops.read`.

No reader of a callee text has a rule for `->`: these rows have no resolver, and the stores read the last segment.

Discarded: teach `last_segment` to cut at `->`. Four places read that rule, and each index store would need a new key.

### D4. A dropped receiver gives no proof

The call fact gets `receiver_is_expression`. `chain_callee` sets it in rule 3. `resolve::run` returns no target for such a call, in the place that checks `callee_is_locally_bound`. So `"".join(parts)`, `super().setup()`, and `xs.map(f).join(",")` stay `USAGE` edges when the module defines or imports a `join` or a `setup`.

The change `python-proof-coverage` relies on this rule for the same calls.

The Python hook `string_dispatch` matches a callee that ends with `.classMethodValue` and four more suffixes. It also accepts the bare name for a call that has the flag, because rule 3 can now give it. A bare call with no receiver gets no dispatch, as before.

The Python call hook rewrites `iris.cls("P.X").M()` to the callee `P.X.M`. Its receiver is a call, so rule 3 sets the flag first; the hook clears it, because the rewritten callee is a full name. This is the one second writer of the flag, and a test pins it.

### D5. A parameter as an argument

`usages.rs` records no `Usage` fact for a call argument that is a bare `identifier` whose name `Walk::param_is_bound` reports as bound. The argument can be positional, the value of a keyword argument (`apply(key=cb)`), or in parentheses (`apply((cb))`). The rule applies where the row fills the parameter scope, which is `python` today. An attribute argument (`apply(obj.cb)`) keeps its `Usage` fact of the member name, also when a parameter has that name. A call of a parameter (`cb(x)`) keeps its `USAGE` edge.

`Walk` does not track assignments. A parameter that the function assigns again (`cb = helper`) and then passes on loses the edge to `helper`. That is a known limit.

### D6. Versions

The row versions of `python`, `typescript`, `tsx`, `arkts`, `javascript`, `java`, `c`, `cpp`, `cuda`, and `kotlin` and the versions of the resolvers `python` and `typescript` each go to one above their value at the time of the merge. The rows `html`, `vue`, `svelte`, and `astro` extract their embedded scripts with the shared JavaScript hooks, so their output changes too, and their versions go up by one. The `rust` and `rustai` rows keep their versions, because their output does not change.

### D7. Tests

- `crates/gg-extract/tests/member_call_chains.rs`: for each row of D2, a bare call, a call on a name chain, a call on a call result, a call on a subscript, and a chain on several lines. The test compares the `(callee, enclosing, receiver_is_expression)` rows with a literal vector. More cases:
  - C and C++: `p->m()`, `this->m()`, `a.b->c()`, `ns::obj.m()`, `a.b<int>()`, `obj.template get<int>()`.
  - Java: `A.this.m()`, `super.m()`.
  - TypeScript: `a?.b()`, `a!.b()`, `super.m()`.
  - Kotlin: `f().g()`, `w?.bump()`, `a.b.c()`.
  - Python: `x().classMethodValue("C", "m")`, and a dropped receiver whose member name is a keyword of the row.
- `crates/gg-extract/tests/python_proofs.rs` or a new test: a module with `def strip(x)` and a call `os.path.join(a, b).strip()` gives a `USAGE` edge `strip` and no `CALLS` edge. The same for TypeScript with `new Foo().bar()` and a local `bar`.
- The Python fixture for D5: a parameter and a module-level function as arguments, and `apply(obj.cb)` with a parameter `cb`.
- `PORTING.md` records the deviation under each row.

## No TLA+ model

No TLA+ model: this change replaces the callee text of pure per-file functions and adds one flag that the resolver reads. It has no state machine, no concurrency, and no ordering between steps. The design review confirmed this.

## Risks / Trade-offs

- [A callee `c` for `a.b().c()` matches every `c` in the repository by name] → The text was not matchable before. The flag of D4 keeps it out of the proofs.
- [Rule 4 drops a call such as `df.groupby(k).filter(f)` when `filter` is a keyword of the row] → The same filter already drops a bare `filter(..)`. The edge would match each `filter` of the repository.
- [A parity pin of a row holds a callee with call text] → Update the pin and record the deviation in `PORTING.md`.
- [The fingerprint change forces one full extraction of ten rows] → Expected; the delta logic handles it.
