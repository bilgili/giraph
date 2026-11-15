## Why

A benchmark of giraph 1.0.1 on the Python repository `skinny` (commit `fe91152f`) compared 20 agent tasks with `git grep` and file reads. The graph has 5,589 proven `CALLS` edges and 46,637 `USAGE` edges from Python files. Only 10.7 percent of the Python reference edges are proven. Five rules cause most of the gap, or give a wrong proof:

1. **A class binding is withheld.** `ns_class_safe` in `lang/python.rs` proves a class name only when the class has no base, no decorator, and a body of only functions, `pass`, and a docstring. The classes `Renderer`, `HeadlessRenderer`, and `BringupPlan` each have 0 proven callers. A call `Cls.method()` fails for the same reason.
2. **An import inside a function is invisible.** It gives no `IMPORTS` edge and binds no name. 1,681 of the 4,269 import lines of `skinny` have an indent. "Which files import `backend_select`" finds 26 of 43 files. 8 of the 21 callers of `select_backend` are unproven.
3. **A call `self.m()` is never proven.** The graph has 1,107 `USAGE` edges with the text `self.<name>`. `callers` of `Renderer._apply_camera_override` returns no item.
4. **A local binding does not stop a proof.** `def shadow(flag): f = None` .. `return f()` gets a `CALLS` edge to the module-level import of `f`. A function-scope `from b import f` loses against a module-level `from impl import f`.
5. **A call site probes paths that no import names.** The resolver walks the raw callee text as a module path. The graph has 26,156 dependency rows; 1,574 name a file of the repository. 2,068 rows hold call text, such as `numpy/array(n, dtype=np/float32)/copy.py`. `file_graph` of `renderer.py` returns 500 of these rows, 77 percent of the answer.

## What Changes

- A top-level `class` statement binds its name to the class, with any base list and any body.
- **BREAKING** (proof rule): a decorator on a top-level `def` or `class` does not withhold the proof of the name.
- An import statement at any depth gives an `IMPORTS` edge from the Module node of the file.
- The resolver looks up a name in the enclosing function scopes before the module scope. An import inside a function proves a call in that scope. **BREAKING** (proof rule): a name that the function binds in another way, such as an assignment, gets no proof through an outer scope.
- A call `self.m()` or `cls.m()` inside a class proves the method `m` of that class, or of its proven bases, when exactly one candidate exists. The same rule applies to `this.m()` in TypeScript, TSX, and JavaScript.
- A call site adds no probe for a path that no import statement on its binding chain names. A callee with a segment that cannot be a name, and a method call on a receiver that is not a name chain, prove no target.
- The plugin versions of `python`, `typescript`, `tsx`, and `javascript` and the versions of both resolvers go up.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: four new requirements: "Python class and decorated bindings", "Function-scope bindings", "Receiver calls inside a class", and "Probes of a call site".

## Impact

- `crates/gg-extract`: `src/facts.rs` (one call field, the scope bindings, the scoped imports), `src/lang/python.rs` (the scope bindings, the scoped imports, the receiver field), `src/lang/typescript.rs` (the receiver field for `this`), `src/resolve.rs` (the name guard, the scope walk, the receiver rule, the member hook), `src/py_resolve.rs` (the class and decorator policy, the scope hook, the member hook, the own-package import), `PORTING.md`, new fixture tests. The upstream namespace facts and their parity pins do not change.
- `crates/giraph`: `src/graph/build.rs` (an `IMPORTS` edge for each scoped import).
- The engine fingerprint changes once. The next delta extracts and resolves every Python, TypeScript, and JavaScript file again.
- Some `CALLS` edges of giraph 1.0.1 go away: a proof through the module scope for a name that the function binds, and `import pkg` with `pkg.sub.g()` when no import statement names `pkg.sub`.
- The number of dependency rows goes down. The number of `CALLS` edges goes up, so `impact` answers for Python code become larger and more complete.
