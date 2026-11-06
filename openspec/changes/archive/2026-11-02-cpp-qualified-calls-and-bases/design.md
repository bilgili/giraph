## Context

`crates/gg-extract` reads the callee of a call in `calls::callee_from_fields`: a `function` field of kind `qualified_identifier` gives its full text, and a `template_function` gives its `name` field. The rows `c`, `cpp`, `cuda`, and `objc` each hold their own `HOOKS` static that points at the functions of `src/lang/c_family.rs`; `glsl`, `hlsl`, `ispc`, `slang`, and `dlang` use only its `def_hook`. No row sets `callee_first` or `callee`; `objc` sets no `usage_site`. Of these grammars, only tree-sitter-cpp, cuda, hlsl, and slang produce a `qualified_identifier` and a `base_class_clause`. The `usage_site` hook accepts a bare `identifier` that is a direct or parenthesised argument. `emit_class_def` collects bases with its own walk of `base_class_clause` (`base_classes`): a `type_identifier`, `qualified_identifier`, or `scoped_identifier` child gives its text cut at `<`, and a `template_type` gives its `name` field.

In tree-sitter-cpp (vendored `8b5b49eb196b`), a `qualified_identifier` has the fields `scope` and `name`. The `scope` is a `namespace_identifier`, a `template_type`, a `decltype`, or a `dependent_name`. The `name` is an `identifier`, a nested `qualified_identifier`, a `template_function`, a `template_type`, an `operator_name`, or a `destructor_name`. A path nests to the right: `ns::Base::m` is `qualified_identifier(scope: ns, name: qualified_identifier(scope: Base, name: m))`. A base `ns::Base` in a `base_class_clause` is a `qualified_identifier` whose `name` is a `type_identifier`; `ns::Foo<T>` has a `name` of kind `template_type`.

The query layer matches an unproven edge by the last `.`-segment of its name (D13). A C++ path uses `::`, so `ns::f` is one segment and never matches `f`.

## Goals / Non-Goals

**Goals:**
- A path call gives the same USAGE name as a bare call.
- A path passed as a value gives a USAGE of its last segment.
- A qualified base gives the same INHERITS name as a bare base.
- One owner: the `c_family` hooks own the C++ spelling.

**Non-Goals:**
- A C++ resolver. The callee and the base stay unproven name targets.
- A macro called through a path. A `call_expression` whose function is a macro name records its bare text today, which is enough.
- `&ns::f` as a value. The argument node is a `pointer_expression`, not the path, and a bare `&f` records nothing today.
- A member call through a path receiver (`ns::obj.m()`). The receiver text stays; the D13 rule matches `.m`.
- An IMPLEMENTS edge. C++ has no syntax that separates an interface base from a class base; the change `declared-implements-edges` names C++ as a non-goal.

## Decisions

### D1. The callee of a path call is the innermost `name` of the path

`c_family.rs` gets a `callee_first` function, and the `HOOKS` of `cpp` and `cuda` point at it. `hlsl` and `slang` do not: their rows use only `def_hook`, and this change does not widen their hook set. For a `call_expression`, the hook reads the `function` field. When it is a `qualified_identifier`, the hook follows the `name` field while the node is a `qualified_identifier`, then:

- an `identifier` gives its text (`ns::f` gives `f`, `ns::Base::m` gives `m`, `::f` gives `f`);
- a `template_function` gives its `name` field (`std::make_unique<Mem>` gives `make_unique`, `ns::g<int>` gives `g`);
- a `dependent_name` (`T::template get<0>`) is unwrapped to the node it holds, then the rules above apply (`get`);
- a `template_type` gives its `name` field (`ns::Foo<int>(x)`, a functional cast, gives `Foo`);
- an `operator_name` or a `destructor_name` gives its text (`ns::operator+` gives `operator+`);
- every other kind gives `None`, so the generic path runs as before.

A `function` field that is not a `qualified_identifier` gives `None`: an `identifier`, a `field_expression`, and a `template_function` keep the generic result.

The `name` field is the right source, not a split on `::`: a `scope` can hold template arguments (`Box<int>::make`) and a `decltype`, and the field skips both. The keyword table of the row still filters the result.

Discarded: rewrite `::` to `.` so the qualifier survives in `to_name`. The scope can hold `<int>` and `decltype(x)` parts that have no `.` spelling, and the Rust rule (D1 of `rust-qualified-calls-and-impls`) already chose the last segment. One rule for every `::` language is easier to explain than two.

Discarded: the change in the generic `callee_from_fields`. Java and C# also route through that branch, and their callee text is upstream behaviour that the parity suites pin.

### D2. A path passed as a value names its innermost `name`

The `usage_site` hook of `c_family.rs` changes. Today it accepts an `identifier` that is a direct or parenthesised argument. It also accepts an `identifier` that is the innermost `name` of a `qualified_identifier` chain whose outermost node is a direct argument. With the ancestors nearest last, the hook walks up through the `qualified_identifier` ancestors that hold the node in their `name` field, then checks `is_direct_argument_value(outermost, rest)` or `paren_wrapped_direct_argument(outermost, rest)`, the same two checks a bare name gets, so `apply((ns::f))` records `f` as `apply((f))` records `f`. The `identifier` children of a `scope` field stay no sites, so `apply(ns::f)` gives one usage, `f`.

### D3. A qualified base names its innermost `name`

`base_classes` in `c_family.rs` changes its `qualified_identifier` branch: it follows the `name` field while the node is a `qualified_identifier` and unwraps a `dependent_name`, then a `type_identifier` gives its text and a `template_type` gives its `name` field. The `type_identifier` and `template_type` branches stay as they are. `ns::Base` gives `Base`, `std::vector<int>` gives `vector`, `boost::static_visitor<int>` gives `static_visitor`. The builder emits INHERITS to that name, as before.

Discarded: keep the path and rewrite `::` to `.` (`std.vector`). The last-segment rule of D1 then differs from the base rule, and no resolver reads the qualifier.

### D4. Versions

`cpp` and `cuda` go up by one: their calls, usages, and bases change. `hlsl` and `slang` go up by one: their grammars produce a `qualified_identifier` in a `base_class_clause`, and `emit_class_def` applies D3 to them. `c`, `objc`, `glsl`, `ispc`, and `dlang` stay: their grammars have no `qualified_identifier`, so no output changes, and a bump would only force a needless re-extraction.

### D5. Deviation record and tests

- `tests/parity_b1.rs` pins the four bases `std::vector`, `std::ostream`, `std::runtime_error`, and `boost::static_visitor`. The pins become `vector`, `ostream`, `runtime_error`, and `static_visitor`. `PORTING.md` gets an entry under the "Divergences" heading of "Batch B1" that names the callee rule (D1), the usage rule (D2), and the base rule (D3).
- `crates/gg-extract/tests/cpp_paths_and_bases.rs`: one source with a bare call, a `ns::f` call, a `ns::Base::m` call, a `::f` call, a `Box<int>::make` call, a `std::make_unique<Mem>` call, a bare `g<int>` call, a member call `obj.m` and `p->m`, `apply(ns::f)`, `apply(f)`, and classes with the bases `ns::Base`, `IFace`, `std::vector<int>`, and `Base<T>`. The test compares the `(callee, enclosing)` rows, the `(usage, enclosing)` rows, and the bases of each class with literal expected vectors. The test runs the same source through the `cpp` and `cuda` rows.

## No TLA+ model

No TLA+ model: this change adds one hook branch, one site rule, and one base rule to pure per-file functions. It has no state machine, no concurrency, and no ordering between steps.

## Risks / Trade-offs

- [`new`, `make`, `get` become frequent USAGE names] → The same holds for bare calls in every language. A resolver, not the extractor, is the place to cut them.
- [`std::move`, `std::find`, `std::swap`, `std::begin` become `move`, `find`, `swap`, `begin`] → `callers` of a user function with one of these names lists every standard-library call site. One rule for every path is simpler than a `std` exception, and a resolver is the place to tell them apart.
- [A base loses its namespace] → `std::vector` matched nothing; `vector` can now match a user type named `vector` by name. The same holds for a bare base today.
- [The fingerprint change forces one full re-extraction of the C family files] → Expected; the delta logic handles it.
