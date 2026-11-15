## Context

The resolver contract is in `crates/gg-extract/src/resolve.rs`. A name gives a target only when its binding chain ends at exactly one `NodeKey` (design D6 of `add-giraph-v1`). The shared driver `run` resolves each call fact with `value(cx, file, encl, callee)`. `value` splits the callee text at each `.`, looks up the head in the lexical scopes (`lexical`: the definitions nested in an enclosing function) and then in the module scope, and takes one member step for each further segment. The module view records every path that the resolver probes, present or absent, as a dependency row of the file (design D5 of `add-giraph-v1`).

Facts about the current code that matter:

- `ns_statement` (`lang/python.rs:759`) is a port of the upstream namespace facts, and parity tests pin its output. For a class that `ns_class_safe` rejects (a base, an assignment in the body, a decorated method) it records a `Shadow` fact with the reason `UnprovenClass`. For a decorated `def` or `class` it records a `Shadow` fact with the reason `Decorated`. `py_resolve::lookup` maps each `Shadow` fact to "bound, not proven".
- The namespace facts and the `Import` facts cover the top-level statements only. An import inside a function gives neither.
- `lexical` runs before the module scope and knows only nested definitions. A function that assigns a name (`f = len`) and calls it gets a proof through the module-level binding of `f`. giraph 1.0.1 gives `CALLS` to `b.f` for `def shadow(flag): f = None` .. `return f()`.
- `receiver_is_self_attribute` of a call fact is true for a receiver that is an attribute rooted at `self` (`self.x.m()`), not for `self.m()`. The TypeScript hooks never set it.
- `Py::submodule` returns a module with a directory and no file when neither `m/__init__.py` nor `m.py` exists. `Py::attr` then treats each further segment of a callee as a submodule and probes two paths for it. For `import numpy as np` and `np.array(n, dtype=np.float32).copy()`, the segments are `array(n, dtype=np`, `float32)`, and `copy`.
- A from-import of a package from its own `__init__.py` (`from . import sub`) loops on its own binding until `MAX_DEPTH`. giraph 1.0.1 gives `USAGE` for `from pkg import sub` and `sub.g()`.

## Goals / Non-Goals

**Goals:**
- A call to a class, to a decorated definition, through an import inside a function, and through `self` gets a proven target when exactly one candidate exists.
- A name that a function binds in another way gets no proof through an outer scope.
- Every import statement gives an `IMPORTS` edge.
- A call site adds no probe for a path that no import statement names.
- One owner per rule: the upstream facts stay as they are, `py_resolve::lookup` owns the Python proof policy, and `resolve.rs` owns the rules that both resolvers share.

**Non-Goals:**
- Type inference. A call `obj.m()` on a local variable stays unproven.
- The C3 method resolution order of Python. D2 uses a rule that needs no order.
- The callee text of a Python method chain. The change `callee-name-chains` owns it.
- A resolver for any other language.

## Decisions

### D1. A class statement and a decorated statement bind their name

`py_resolve::lookup` resolves a last binding fact `Shadow` with the reason `UnprovenClass` or `Decorated` to `def_val` of the name, the same value as an `OwnDef` fact. The namespace facts, `ns_class_safe`, and the parity pins do not change.

The base list and the body of a class do not change which object the name binds. A decorated statement still binds one name to one definition node, so the contract "exactly one `NodeKey`" holds. A `CALLS` edge means that the call site names that definition. What a decorator returns at run time is outside a static graph, as is dynamic dispatch.

Discarded: a change of `ns_statement`. It breaks the port and its pins, and the proof policy would have two owners. Also discarded: a list of decorators that return their argument. The list needs maintenance, and a decorator of a library gives an arbitrary gap.

### D2. Receiver calls inside a class

The call fact gets `self_class_qn: Option<String>`. The hooks set it from the syntax tree:

- Python: the callee is `self.<m>` or `cls.<m>` with a direct receiver, inside a method of a class. The value is the QN of that class. A function nested in the method keeps the class.
- TypeScript, TSX, and JavaScript: the callee is `this.<m>` with a direct receiver, and the nearest function that is not an arrow function is a method of a class body, or the call is in a field initializer of a class. The value is the QN of that class. An object-literal method and a `function` declaration or expression rebind `this`, so they give no value.

`receiver_is_self_attribute` keeps its upstream meaning.

`resolve::run` applies this rule before `value`, when `self_class_qn` is `C`:

1. If the body of `C` binds `m` exactly one time, and that binding is a `Method` or `Function` definition, that definition is the target.
2. If the body of `C` binds `m` in any other way (an assignment, two definitions), the call stays unproven.
3. If the body of `C` does not bind `m`, and the resolver proves every base of `C`, apply the rule to each base. If the bases give exactly one distinct key, that key is the target.
4. Else the call stays unproven.

The depth limit `MAX_DEPTH` applies to step 3. The rule needs no resolution order: one unproven base, a binding that is not a definition, or two different candidates gives no proof. Step 2 covers `m = staticmethod(..)` in a class between the caller and the base that defines `m`.

Discarded: derive the class from `enclosing_func_qn`. TypeScript gives an object-literal method inside `W.grow` the QN `W.<name>`, so a cut of the last segment names the wrong class. Also discarded: declaration-order depth-first search over the bases; it gives one answer for a diamond hierarchy, and Python can give another.

### D3. One binding fact for function and class scopes

`FileFacts` gets `py_scope_bindings`: for each function scope and each class scope of the file, the names it binds and the kind of each binding. The unified walk fills it, because that walk owns the enclosing QN. The kinds are:

- `Def`: a nested `def` or `class`.
- `Import(PyNsFact)`: a name of an import statement in that scope, the root name of `import a.b` included.
- `Other`: a parameter, an assignment target (also `+=` and a star target), a target of `for`, `with .. as`, or `except .. as`, a walrus target, a capture of a `match` pattern, a `del` target, and a type parameter.

A name of a `global` or `nonlocal` statement of the scope is not a binding of the scope. A comprehension variable is not a binding of the function; a comprehension has its own scope.

`value` looks up the head of a callee in one walk over the enclosing function scopes, innermost first. The trait `Lang` gets `scope_binding(file, scope_qn, head)`; the Python resolver answers from the fact, and the default gives "no binding". For each scope:

1. No binding of the head: go on to the next outer scope.
2. Exactly one binding, of kind `Def`: the nested definition, as `lexical` gives it today.
3. Exactly one binding, of kind `Import`: the target of that import.
4. Any other case (an `Other` binding, or more than one binding): the head is bound and nothing is proven.

After the last function scope, the module scope applies as today. A class scope binds names for the class body only; a method does not see them, which is the scope rule of Python.

The rule ignores the order of statements inside a scope.
`ponytail: no statement order inside a scope; a use before the binding is a run-time error in Python. Add a line check if a false proof appears.`

Result: `def run(c): from b import f` .. `f()` proves `b.f`, also when the module scope binds `f` to another module. `f = len` in the same function removes the proof. The change `proven-variable-reads` reads the same fact.

Discarded: a list of imports for each scope, checked after `lexical`. An assignment in the same function, or a nested `def` of an outer function, then gives a wrong proof.

### D4. Imports at any depth

`FileFacts` gets `scoped_imports`: one `Import` fact for each import statement below the top level. `FileFacts::imports` keeps its content, so `receiver_is_exempt` and its parity pins do not change. `Resolution` gets a parallel vector for the new list. The builder turns each fact of both lists into an `IMPORTS` edge from the Module node of the file. Two imports of one module give one edge.

### D5. The probes of a call site

Four rules bound the probes and the proofs of a call site:

1. `value` returns `None` at once when a segment of the callee holds a character that no name can hold: white space, a bracket, a comma, `=`, or a quote. It makes no lookup and no probe.
2. A method call on a receiver that is not a name chain proves nothing. Today rule 1 gives that result, because the callee of `d.items().update()` holds call text. The change `callee-name-chains` makes that callee `update` and adds the call field `receiver_is_expression` with its check in `run`, so the result stays the same. That change owns the field; this change adds no code for rule 2.
3. The trait `Lang` gets `member_module(m, name, depth)`, which `member` calls for a module value. The default calls `attr`. The Python implementation reads the bindings of the module file first. It takes the submodule step only when an import statement on the binding chain names that submodule: an import statement of the file under resolution, or an import statement of the `__init__.py` of the package (`from .sub import x`, `from . import sub`, `import pkg.sub`). `Mod` carries its absolute dotted name for that check.
4. In `lookup`, a from-import whose module is the file itself (`from . import sub` in `pkg/__init__.py`) takes the submodule step and does not read its own binding again.

`attr` keeps its submodule step for the resolution of an import statement (`from pkg import mod`).

Every probe stays a dependency row. The read set holds for the reason it holds today: the view records each probe, on the binding chain of the file and of each module file that the chain reads. Rule 3 only removes probes whose answer the resolver no longer uses.

This change and `callee-name-chains` can land in either order. A scenario of this change pins the result of rule 2 for both orders.

### D6. Versions

The plugin versions of `python`, `typescript`, `tsx`, and `javascript` and the versions of the resolvers `python` and `typescript` each go to one above their value at the time of the merge. All enter the engine fingerprint.

### D7. Tests

- `crates/gg-extract/tests/python_proofs.rs`:
  - D1: a class with a base and an attribute, a decorated class, a decorated function, `Cls.method()`.
  - D2: `self.m()` and `cls.m()` in the class, in a proven base, with an unproven base, with two candidate bases, with `m = staticmethod(..)` in a class between, and in a function nested in a method.
  - D3: an import inside a function with and without an alias; two imports of one name in one function; an assignment of the name in the same function; a nested `def` of the name in an outer function with an import in the inner one; a function-scope import that differs from the module-level import of the same name; an import in a class body inside a function.
  - D5: `import pkg; pkg.sub.h()` with and without an import of `sub` in `pkg/__init__.py`; `from . import sub` in `pkg/__init__.py`; a method call on a call result whose method name is also an imported function.
- `crates/gg-extract/tests/ts_this_calls.rs`: `this.m()` in a method, in an arrow function, in a field initializer, in a `function` expression, in a `function` declaration, and in an object-literal method.
- `crates/giraph/tests/index.rs`: a Python fixture with `import numpy as np` and a call chain; the test pins the dependency rows of the file. A fixture where a commit changes the target of a re-export; the test pins that the fold equals a full index.
- `PORTING.md` records each deviation from upstream under the Python row.

## TLA+ model

`design.tla` and `design.cfg` model one file under resolution over a universe of six paths, seven source cases, and four rule sets (`v101`, `asWritten`, `specRows`, `fixed`). Every tree is an initial state, so one step covers every commit between two trees. The design review wrote the model and ran TLC.

- `fixed` (this document): 734,832 states, 2,268 distinct. `TypeOK`, `FoldEqualsFull` (target and rows), `ProvenIsTrue`, `KeepsV101Proofs`, and `NoCallSiteProbe` hold.
- `asWritten` (the first draft): `ProvenIsTrue` fails for an assignment in the function and for a nested `def` of an outer function. `KeepsV101Proofs` fails for a package whose `__init__.py` imports the submodule. D3 and rule 3 of D5 are the result.
- `specRows` (a rule that keeps only the rows of the import statements of the file): `FoldEqualsFull` fails in two states. `b.py` holds `from impl import f`; a commit deletes `impl.py`; no kept row changes, and the stored target stays `impl.f`. So the specification does not limit the rows of a file, only the probes that a call site adds.
- `v101` (giraph 1.0.1): `ProvenIsTrue` fails for a function-scope import, and `NoCallSiteProbe` fails.

The changes `proven-variable-reads` and `javascript-resolver` need no model of their own: they use the same `value` and the same view.

## Risks / Trade-offs

- [D1 gives a `CALLS` edge to a definition that a decorator replaces at run time] → The edge names the definition that the source names. `PORTING.md` records the deviation.
- [D2 gives a target that a subclass overrides at run time] → The same holds for every static call graph. The edge is the static target.
- [An instance attribute `self.x = f` hides a method `x` of the class] → Rare. The call then gets a wrong proven target. A later change can read the assignments of `__init__`.
- [Rule 3 of D5 removes a `CALLS` edge that giraph 1.0.1 gives: `import pkg` and `pkg.sub.g()` when no import statement names `pkg.sub`] → Python raises an error for that code unless another module imported `pkg.sub` first. A scenario pins the new result.
- [D3 removes a `CALLS` edge that giraph 1.0.1 gives through the module scope when the function binds the name] → That edge was wrong. A scenario pins the new result.
- [More `CALLS` edges make `impact` answers larger] → The answers are also more complete. The limit of 1,000 nodes stays.
- [The fingerprint change forces one full extraction of Python, TypeScript, and JavaScript files] → Expected; the delta logic handles it.
