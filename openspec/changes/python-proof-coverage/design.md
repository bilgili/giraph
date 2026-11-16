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

- Python: the callee is `<r>.<m>` with a direct receiver `<r>`, and `<r>` is the name of the first parameter of the nearest enclosing method (a `def` directly in a class body). The site context of the method body holds this rule (D3); a nested `def` or lambda that binds `<r>` clears it. The name can be `self`, `cls`, or any other name. The value is the QN of that class. Three cases give no value: the method has a `staticmethod` decorator; the method binds `<r>` a second time (`self = other`); a function between the method and the call binds `<r>` (a nested `def helper(self)`).
- TypeScript, TSX, and JavaScript: the callee is `this.<m>` with a direct receiver, and the nearest function that is not an arrow function is an instance method of a class body, or the call is in an instance field initializer of a class. The value is the QN of that class. An object-literal method and a `function` declaration or expression rebind `this`, so they give no value. In a static method, a static field initializer, and a static block, `this` is the constructor, so they give no value.

`receiver_is_self_attribute` keeps its upstream meaning.

`resolve::run` applies this rule before `value`, when `self_class_qn` is `C`:

1. If the body of `C` binds `m` exactly one time, and that binding is a `Method` or `Function` definition, that definition is the target.
2. If the body of `C` binds `m` in any other way (an assignment, two definitions), the call stays unproven.
3. If the body of `C` does not bind `m`, and the resolver proves every base of `C`, apply the rule to each base. If the bases give exactly one distinct key, that key is the target.
4. Else the call stays unproven.

The depth limit `MAX_DEPTH` applies to step 3. The rule needs no resolution order: one unproven base, a binding that is not a definition, or two different candidates gives no proof. Step 2 covers `m = staticmethod(..)` in a class between the caller and the base that defines `m`.

Three more rules make the walk correct and cheap:

- A class field that is not a method definition is a binding of the class body. For the JavaScript family, the shared hooks record the names of such fields (`m = 1`, `m = makeHandler()`, a declared field `m: () => void`), and step 2 applies to them. An arrow-function field is a method definition and stays a target.
- A base that the class only declares as an implementation (a TypeScript `implements` entry) gives no run-time method. The walk of step 3 skips it. So an external interface does not block the proof of an inherited method.
- The walk keeps a memo for one call of `resolve`, with the class key and the member name as its key. A class lattice then costs one lookup for each distinct class, not one for each path.

Discarded: derive the class from `enclosing_func_qn`. TypeScript gives an object-literal method inside `W.grow` the QN `W.<name>`, so a cut of the last segment names the wrong class. Also discarded: declaration-order depth-first search over the bases; it gives one answer for a diamond hierarchy, and Python can give another.

### D3. One binding fact for function and class scopes

`FileFacts` gets `py_scope_bindings`: for each function scope and each class scope of the file, the names it binds and the kind of each binding. The unified walk fills it, because that walk owns the enclosing QN. The kinds are:

- `Def`: a nested `def` or `class`.
- `Import(PyNsFact)`: a name of an import statement in that scope, the root name of `import a.b` included.
- `Other`: a parameter, an assignment target (also `+=` and a star target), a target of `for`, `with .. as`, or `except .. as`, a walrus target, a capture of a `match` pattern, a `del` target, and a type parameter.

Each binding records its line, and the kind of its scope node (function or class). A nested `def`, `class`, or lambda is a scope of its own. Its header runs in the scope around it: the parameters and their defaults, the annotations, the decorators, and the bases. So a walrus in a header binds the scope around the definition (re-check m2). The scan of a scope reads these header parts and skips the body of the nested definition.

A name of a `global` or `nonlocal` statement that the scope only reads is not a binding of the scope. When the scope also assigns that name, it is an `Other` binding: the assignment changes the outer name at run time, so the outer binding proves nothing for a call in this scope.

A comprehension variable is not a binding of the function; a comprehension has its own scope. The site context (below) holds the `for` targets of each open comprehension. The Python call hook sets `callee_is_locally_bound` when the head of the callee is one of these targets. Without this, `[f() for f in fs]` gets a proof through a module-level `f`.

`value` looks up the head of a callee in one walk over the enclosing function scopes, innermost first. The trait `Lang` gets `scope_binding(file, scope_qn, head)`; the Python resolver answers from the fact, through a map with the scope and the name as its key, built one time for each resolved file. The default is the nested-definition step that `lexical` had, so the TypeScript resolver keeps its proofs; it gives "bound, nothing proven" when two definitions of one scope have the name. For each scope:

1. No binding of the head: go on to the next outer scope.
2. Exactly one binding, of kind `Def`: the nested definition, as `lexical` gives it today.
3. Exactly one binding, of kind `Import`: the target of that import.
4. Any other case (an `Other` binding, or more than one binding): the head is bound and nothing is proven.

After the last function scope, the module scope applies as today. A class scope binds names for the class body only; a method does not see them, which is the scope rule of Python.

**The scope of a site.** One rule gives each call site and each read site its scope (branch review M1). The unified walk keeps a stack of site contexts, `Walk::py_sites`. The `boundary` hook pushes a context for a node whose children evaluate in another context. `pop_expired` removes the context with its node. A context holds these fields:

- `scope`: the QN of the scope where Python evaluates the site, and the first line of its definition. `None` is the module.
- `class_first`: the site is directly in the class body `scope`, so the class scope comes first.
- `reader`: the definition that holds the site (the source of a `READS` edge).
- `own_params`: the parameters of the `def` whose header holds the site.
- the visible `for` targets of the open comprehensions.
- `recv`: the receiver context of a method body (D2).
- `no_read` and `del_target`: the subtree gives no read (`proven-variable-reads` D3).

The contexts are:

1. The body of a `def` or `class`: the scope is the definition. `class_first` is true for a class.
2. The header of a definition (parameters, annotations, bases, keywords) and its decorators: the context around the definition. A default runs outside the `def`, so the parameters of the `def` do not bind a name of its header.
3. A lambda body: the context around the lambda, with `class_first` false. The defaults of a lambda run in the context around it, so a lambda is a header with no name (re-check B2). Its parameters do not bind a name of its defaults.
4. A comprehension: the context around it, with `class_first` false and its `for` targets visible.
5. The first iterable of a comprehension: the context around the comprehension. Python evaluates it there.

The call fact gets `scope_qn`, `scope_line`, and `class_first`, as the read fact has. `resolve::run` resolves a call and a read with the same `value` from these fields. `enclosing_func_qn` stays the source of a `CALLS` or `USAGE` edge. For a call directly in a class body, that source is the enclosing function, or the Module node at the top level. The Module or the function runs the class body, and the `USAGE` edges keep their upstream source.

A header records the context of the body it opens. The `pre_node` hook pushes that context when the walk reaches the body node, before the hooks of that node run. A lambda body can be a call or a name itself, so the context must cover the body node too.

The base list and the keywords of a class run in the header context of the class. The extractor records that context for each class in `FileFacts::class_sites`, keyed by the class QN and its first line. `resolve::run` and the receiver rule resolve each base from it (re-check B1). So `class Outer: class Base: ..; class D(Base)` gives `D` the base `Outer.Base`. A row with no such record resolves a base from the scope around the class, as before.

Each hook reads the top context and the node only. The only parent checks look at the direct parent and the grandparent. So a site costs O(1), and a deep expression extracts in linear time (branch review M3). Discarded: a scan of the ancestors for each identifier. It is O(depth) for each site, and `Node::parent` of tree-sitter is O(depth) itself.

**Two scopes with one QN.** A property getter and its setter have one QN, but they are two scopes (branch review m1). `PyScopeBinding` holds the span of its scope node. The scope index of the resolver keys the scope nodes by QN and name and keeps the span of each node. The site gives a line inside its scope node: the first line of the definition of its scope. Each outer scope node holds that line too, so the span selects the correct node at each step of the walk. The receiver rule gives no line; it reads every scope node of the QN, and two nodes that bind the name prove nothing. Discarded: no proof when two scope nodes share a QN. It is correct, but it removes every proof through a property. A class and a function can also share a QN (`if c: class X` .. `else: def X()`). The index keeps the kind of each scope node, and a class node counts only for a class-first site (re-check m3).

**Statement order.** In a function scope, a use before the binding is a run-time error in Python. So the rule ignores the order of statements there. A class body is different: Python reads a name of the class body with `LOAD_NAME`. A name that the class body binds only later comes from the module scope. The scopes of the enclosing functions do not count (re-check m1). So a call fact and a read fact carry `site_line`, the line of a class-first site. The line of a binding is the line where it takes effect: the last line of its statement (re-check N1). The scan records these lines:

- a `def` or `class`: the last line of the node, so its header and its decorators run before it;
- an assignment, an augmented assignment, a type alias, a walrus, an import, and a `del`: the last line of the statement;
- a `for` target: the last line of the iterable;
- an `as` name: the last line of the `as` pattern.

The class step compares the site line with the first binding of the name in the class body:

1. The first binding is on an earlier line: the class binding applies, as above.
2. The first binding is on the same line: the head is bound and nothing is proven. A header site of a one-line `def` gets this result.
3. The first binding is on a later line: the module scope decides.

A binding under an `if`, `while`, `for`, `match`, or `with` statement of the class body may not run (re-check N2). The class body then falls back to the module, so two targets are possible. Such a conditional binding makes the head bound with no proof for a class-first site, before the line test. A site in a loop also sees a binding that a later line of the loop makes on an earlier iteration. The same rule covers it. An `except` clause is conditional, because it runs only when the `try` body raises. A `try` body is not conditional: the trade-off keeps the common `try: from fast import f` .. `except ImportError:` proofs. Function scopes do not change, because an unexecuted binding there raises `UnboundLocalError`.

`ponytail: no statement order in a function scope, and a try binding in a class body counts as run. Add a check if a false proof appears.`

Result: `def run(c): from b import f` .. `f()` proves `b.f`, also when the module scope binds `f` to another module. `f = len` in the same function removes the proof. The change `proven-variable-reads` reads the same fact.

Discarded: a list of imports for each scope, checked after `lexical`. An assignment in the same function, or a nested `def` of an outer function, then gives a wrong proof.

### D4. Imports at any depth

`FileFacts` gets `scoped_imports`: one `Import` fact for each import statement below the top level. `FileFacts::imports` keeps its content, so `receiver_is_exempt` and its parity pins do not change. `Resolution` gets a parallel vector for the new list. The builder turns each fact of both lists into an `IMPORTS` edge from the Module node of the file. Two imports of one module give one edge.

The upstream rule for an `if TYPE_CHECKING:` block keeps only a part of its imports in `imports`: it drops the imports of the `else` branch and each import of the block that a later one rebinds. `scoped_imports` gets every import that the upstream rule drops, so each import statement of the block gives an `IMPORTS` edge. `imports` and its pins do not change.

### D5. The probes of a call site

Four rules bound the probes and the proofs of a call site:

1. `value` returns `None` at once when a segment of the callee holds a character that no name can hold: white space, a bracket, `<`, `>`, a comma, `=`, a quote, or a backtick. It makes no lookup and no probe.
2. A method call on a receiver that is not a name chain proves nothing. Today rule 1 gives that result, because the callee of `d.items().update()` holds call text. The change `callee-name-chains` makes that callee `update` and adds the call field `receiver_is_expression` with its check in `run`, so the result stays the same. That change owns the field; this change adds no code for rule 2.
3. The trait `Lang` gets `member_module(m, name, depth)`, which `member` calls for a module value. The default calls `attr`. The Python implementation reads the bindings of the module file first. It takes the submodule step only when an import statement on the binding chain names that submodule: an import statement of the file under resolution, or an import statement of the `__init__.py` of the package (`from .sub import x`, `from . import sub`, `import pkg.sub`). The check compares locations (`pkg/sub`), which `Mod` already carries; a dotted name would need the package root of each importer. An import statement of another module file does not count: `from b import pkg_alias` and `pkg_alias.sub.g()` stays unproven.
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

The model has a limit. Its `fixed` rule set is a table of the expected target and rows for each of its seven cases; it is not an encoding of the rules. It has no receiver rule, no class or decorator rule, no scoped `IMPORTS` edge, and no comprehension or `global` case. So the model proves the read set and the cases it lists, and it says nothing on the other rules. The fixture tests of D7 and a fold test over 13 two-commit scenarios, which the implementation review ran, cover those.

## Risks / Trade-offs

- [D1 gives a `CALLS` edge to a definition that a decorator replaces at run time] → The edge names the definition that the source names. `PORTING.md` records the deviation.
- [D2 gives a target that a subclass overrides at run time] → The same holds for every static call graph. The edge is the static target.
- [An instance attribute `self.x = f` hides a method `x` of the class] → Rare. The call then gets a wrong proven target. A later change can read the assignments of `__init__`.
- [A base that is an alias (`AliasBase = Base`) or a subscript (`Generic[T]`) is not proven] → An inherited method of such a class stays a `USAGE` edge. The rule gives no wrong proof.
- [`Walk` holds the Python scope bindings while it walks] → It follows the pattern of the parameter scope and the type map of the same struct. A slot for each row is a later refactor.
- [Rule 3 of D5 removes a `CALLS` edge that giraph 1.0.1 gives: `import pkg` and `pkg.sub.g()` when no import statement names `pkg.sub`] → Python raises an error for that code unless another module imported `pkg.sub` first. A scenario pins the new result.
- [D3 removes a `CALLS` edge that giraph 1.0.1 gives through the module scope when the function binds the name] → That edge was wrong. A scenario pins the new result.
- [More `CALLS` edges make `impact` answers larger] → The answers are also more complete. The limit of 1,000 nodes stays.
- [The fingerprint change forces one full extraction of Python, TypeScript, and JavaScript files] → Expected; the delta logic handles it.
