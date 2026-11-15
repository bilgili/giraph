## ADDED Requirements

### Requirement: Python class and decorated bindings
For a Python file, a top-level `class` statement SHALL bind its name to the class node, with any base list and any body. A decorator on a top-level `def` or `class` statement SHALL NOT withhold the proof of the name. A call whose callee resolves to such a name SHALL give a `CALLS` edge to the node of the definition. A call `Cls.m()` SHALL give a `CALLS` edge to the member `m` of the class when the class defines exactly one member of that name.

#### Scenario: Class with a base and an attribute
- **WHEN** `b.py` defines `class W(Base):` with a class attribute `n = 1`, and `a.py` contains `from b import W` and calls `W()`
- **THEN** the graph has a `CALLS` edge from the caller to the Class node of `W`

#### Scenario: Decorated class
- **WHEN** `b.py` defines `@dataclass class Plan:` and a function of `b.py` calls `Plan(n=1)`
- **THEN** the graph has a `CALLS` edge from that function to the Class node of `Plan`

#### Scenario: Call through the class name
- **WHEN** `b.py` defines `class W:` with a `@classmethod def make(cls)`, and `a.py` imports `W` and calls `W.make()`
- **THEN** the graph has a `CALLS` edge from the caller to the node of `W.make`

### Requirement: Function-scope bindings
For a Python file, an import statement at any depth SHALL give an `IMPORTS` edge from the Module node of the file. The resolver SHALL look up the head of a callee in the enclosing function scopes, innermost first, before the module scope. A scope that binds the name exactly one time, with a nested definition or with an import statement, SHALL give that definition or the target of that import. A scope that binds the name in any other way, or more than one time, SHALL give no proven target, and the resolver SHALL NOT look in an outer scope. A parameter, an assignment target, a loop target, a `with` or `except` target, a walrus target, a `match` capture, and a `del` target SHALL each be a binding. A name of a `global` or `nonlocal` statement SHALL NOT be a binding of that scope.

#### Scenario: Import inside a function
- **WHEN** `a.py` defines `def run():` with the body `from b import f` and `f()`, and `b.py` defines `f`
- **THEN** the graph has an `IMPORTS` edge from the Module node of `a.py` to the Module node of `b.py`
- **AND** the graph has a `CALLS` edge from `run` to the node of `b.f`

#### Scenario: Alias inside a function
- **WHEN** a function contains `from b import f as g` and calls `g()`
- **THEN** the graph has a `CALLS` edge from the function to the node of `b.f`

#### Scenario: Function import differs from the module import
- **WHEN** `a.py` contains `from impl import f` at the top level, and `def run():` contains `from b import f` and `f()`
- **THEN** the graph has a `CALLS` edge from `run` to the node of `b.f` and none to `impl.f`

#### Scenario: Two imports of one name
- **WHEN** a function contains `from b import f` in one branch of an `if` and `from c import f` in the other, and calls `f()`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Assignment in the function
- **WHEN** `a.py` contains `from b import f` at the top level, and `def shadow(flag):` contains `f = None` and `return f()`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Import in an inner function
- **WHEN** `def outer():` defines a nested `def f():` and a nested `def g():` with the body `from b import f` and `f()`
- **THEN** the graph has a `CALLS` edge from `g` to the node of `b.f`

### Requirement: Receiver calls inside a class
For a Python file, a call `self.m()` or `cls.m()` with a direct receiver, inside a method of a class `C` or a function nested in that method, SHALL give a `CALLS` edge to the member `m` of `C` when the body of `C` binds `m` exactly one time and that binding is a method or function definition. When the body of `C` binds `m` in another way, the call SHALL give a `USAGE` edge. When the body of `C` does not bind `m`, the resolver SHALL apply the rule to the bases of `C` only if it proves every base, and SHALL give a `CALLS` edge only if the bases give exactly one distinct node. In every other case the call SHALL give a `USAGE` edge.

For a TypeScript, TSX, or JavaScript file, the same rule SHALL apply to a call `this.m()` with a direct receiver when the nearest enclosing function that is not an arrow function is a method of a class body, or when the call is in a field initializer of a class. A call `this.m()` inside an object-literal method, a `function` declaration, or a `function` expression SHALL give a `USAGE` edge.

#### Scenario: Method of the same class
- **WHEN** a Python class `W` defines `grow` and `bump`, and `grow` calls `self.bump()`
- **THEN** the graph has a `CALLS` edge from `W.grow` to `W.bump`

#### Scenario: Method of a proven base
- **WHEN** `class D(B)` calls `self.m()`, `D` does not bind `m`, and the resolver proves `B`, which defines `m`
- **THEN** the graph has a `CALLS` edge from the caller to `B.m`

#### Scenario: Unproven base
- **WHEN** `class D(lib.Base)` calls `self.m()`, `D` does not bind `m`, and the resolver does not prove `lib.Base`
- **THEN** the call gives a `USAGE` edge with the callee text `self.m`

#### Scenario: Assignment in a class between
- **WHEN** `class A` defines `m`, `class B(A)` contains `m = staticmethod(helper)`, and a method of `class C(B)` calls `self.m()`
- **THEN** the call gives a `USAGE` edge, and the graph has no `CALLS` edge from that method to `A.m`

#### Scenario: TypeScript this
- **WHEN** a TypeScript class `W` defines `grow` and `bump`, and `grow` calls `this.bump()`
- **THEN** the graph has a `CALLS` edge from `W.grow` to `W.bump`

#### Scenario: Object-literal method
- **WHEN** the method `W.grow` of a TypeScript class contains `const o = { run() { this.bump(); } };`, and `W` defines `bump`
- **THEN** the call `this.bump()` gives a `USAGE` edge

### Requirement: Probes of a call site
A call site SHALL NOT add a probe for a callee segment unless an import statement on its binding chain names the dotted path that gives that probe. The binding chain SHALL be the import statements of the file under resolution and of each module file that the resolution reads. Every probe SHALL stay a resolution dependency of the file. A callee with a segment that holds a white space character, a bracket, a comma, `=`, or a quote SHALL give no proven target and SHALL cause no probe.

#### Scenario: Call chain on an external module
- **WHEN** `a.py` contains `import numpy as np` and calls `np.array(n, dtype=np.float32).copy()`, and the tree has no `numpy` directory
- **THEN** the resolution dependencies of `a.py` are the candidate paths of the module `numpy` and the manifest `pyproject.toml`
- **AND** no dependency path holds a `(` or a white space character

#### Scenario: Submodule that an import of the file names
- **WHEN** `a.py` contains `import pkg.sub` and calls `pkg.sub.f()`, and `pkg/sub.py` defines `f`
- **THEN** the graph has a `CALLS` edge from the caller to the node of `pkg.sub.f`

#### Scenario: Submodule that the package imports
- **WHEN** `pkg/__init__.py` contains `from .sub import h`, and `a.py` contains `import pkg` and calls `pkg.sub.h()`
- **THEN** the graph has a `CALLS` edge from the caller to the node of `h` in `pkg/sub.py`

#### Scenario: Submodule that no import names
- **WHEN** `pkg/__init__.py` is empty, `pkg/sub.py` defines `g`, and `a.py` contains `import pkg` and calls `pkg.sub.g()`
- **THEN** the call gives a `USAGE` edge, and `a.py` has no resolution dependency on `pkg/sub.py`

#### Scenario: Package that imports its own submodule
- **WHEN** `pkg/__init__.py` contains `from . import sub`, `pkg/sub.py` defines `g`, and `a.py` contains `from pkg import sub` and calls `sub.g()`
- **THEN** the graph has a `CALLS` edge from the caller to the node of `g` in `pkg/sub.py`

#### Scenario: Re-export target changes
- **WHEN** `a.py` contains `from b import f` and calls `f()`, `b.py` contains `from impl import f`, and a later commit deletes `impl.py`
- **THEN** the delta of that commit replaces the partition of `a.py`
- **AND** the fold at that commit equals a full index of that commit

#### Scenario: Method call on a call result
- **WHEN** `a.py` contains `from util import update`, and a function calls `d.items().update()`
- **THEN** the graph has no `CALLS` edge from that function to the node of `util.update`
