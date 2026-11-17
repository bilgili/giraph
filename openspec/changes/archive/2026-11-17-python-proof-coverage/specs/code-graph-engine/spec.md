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
For a Python file, an import statement at any depth SHALL give an `IMPORTS` edge from the Module node of the file. The resolver SHALL look up the head of a callee in the enclosing function scopes, innermost first, before the module scope. A scope that binds the name exactly one time, with a nested definition or with an import statement, SHALL give that definition or the target of that import. A scope that binds the name in any other way, or more than one time, SHALL give no proven target, and the resolver SHALL NOT look in an outer scope. A parameter, an assignment target, a loop target, a `with` or `except` target, a walrus target, a `match` capture, and a `del` target SHALL each be a binding. A name of a `global` or `nonlocal` statement SHALL NOT be a binding of that scope, unless the scope also assigns it. A call whose callee starts with a variable of an enclosing comprehension SHALL give no proven target. An import statement of an `if TYPE_CHECKING:` block, of each branch, SHALL give an `IMPORTS` edge. A call in a parameter default, a decorator, or a class base SHALL be resolved in the scope that encloses the definition. A base SHALL be resolved there too. A lambda default SHALL be resolved in the context around the lambda. A call directly in a class body SHALL see the class scope first. A lambda body, or a comprehension except its first iterable, between the call and the class body SHALL skip it. A class binding SHALL count only when the last line of its statement is before the call. When it is after the call, the module scope SHALL decide. A class binding under an `if`, a loop, a `match`, or a `with` SHALL give no proven target. A walrus target in the header of a nested definition or lambda SHALL be a binding of the enclosing scope. Two definitions with one qualified name, such as a property getter and setter, SHALL be two scopes.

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

#### Scenario: Comprehension variable
- **WHEN** `a.py` contains `from b import f` at the top level and `def g(fs): return [f() for f in fs]`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Global name that the function assigns
- **WHEN** `a.py` contains `from b import f` at the top level, and `def h(g):` contains `global f`, `f = g`, and `f()`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Call in a parameter default
- **WHEN** `r.py` defines `def helper():` at the top level and `def g(a=helper()):`, whose body defines a nested `def helper():`
- **THEN** the graph has a `CALLS` edge from `g` to the node of `r.helper` and none to `r.g.helper`

#### Scenario: Call in a class body
- **WHEN** `r.py` defines `def f():` at the top level and `class C:` with a method `def f():` and the statement `y = f()`
- **THEN** the call gives a `CALLS` edge from the Module node of `r.py` to the node of `r.C.f`

#### Scenario: Property getter and setter
- **WHEN** a class defines a property getter `x` with a nested `def helper():`, and a setter `x` that calls `helper()`, and the module defines `helper`
- **THEN** the call of the setter gives a `CALLS` edge to the node of the module `helper`

#### Scenario: Base in a class body
- **WHEN** `r.py` defines `class Base:` at the top level, and `class Outer:` with a nested `class Base:` and `class D(Base):`
- **THEN** the graph has an `INHERITS` edge from `D` to the node of `r.Outer.Base`

#### Scenario: Class binding after the call
- **WHEN** `r.py` defines `def q():` at the top level and `class E:` with the statement `y = q()` and then a method `def q():`
- **THEN** the call gives a `CALLS` edge to the node of the module `q`

#### Scenario: Default in a multi-line method header
- **WHEN** `r.py` defines `def r():` at the top level and `class H:` with a method `def r(self,` whose next line holds `a=r()):`
- **THEN** the call gives a `CALLS` edge to the node of the module `r`

#### Scenario: Conditional class import
- **WHEN** `class K:` holds `if not X:` with `from m import t`, and then `b = t()`, and `m.py` and the module define `t`
- **THEN** the call gives a `USAGE` edge with the callee text `t`

#### Scenario: Imports of a type-checking block
- **WHEN** `a.py` contains `if TYPE_CHECKING:` with `from x import A`, and an `else:` branch with `from y import A`, and the tree has `x.py` and `y.py`
- **THEN** the graph has `IMPORTS` edges from the Module node of `a.py` to the Module nodes of `x.py` and `y.py`

### Requirement: Receiver calls inside a class
For a Python file, a receiver call is a call `r.m()` whose direct receiver `r` is the first parameter of the nearest enclosing method of a class `C`, also from a function nested in that method. A call SHALL NOT be a receiver call when the method has a `staticmethod` decorator, when the method binds `r` a second time, or when a function between the method and the call binds `r`. A receiver call SHALL give a `CALLS` edge to the member `m` of `C` when the body of `C` binds `m` exactly one time and that binding is a method or function definition. When the body of `C` binds `m` in another way, the call SHALL give a `USAGE` edge. When the body of `C` does not bind `m`, the resolver SHALL apply the rule to the bases of `C` only if it proves every base, and SHALL give a `CALLS` edge only if the bases give exactly one distinct node. In every other case the call SHALL give a `USAGE` edge.

For a TypeScript, TSX, or JavaScript file, the same rule SHALL apply to a call `this.m()` with a direct receiver when the nearest enclosing function that is not an arrow function is an instance method of a class body, or when the call is in an instance field initializer of a class. A call `this.m()` inside an object-literal method, a `function` declaration, a `function` expression, a static method, a static field initializer, or a static block SHALL give a `USAGE` edge. A class field that is not a method definition SHALL be a binding of the class body that is not a definition. A base that the class only declares as an implementation SHALL NOT count as a base for this rule.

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

#### Scenario: Static method with a parameter named self
- **WHEN** a Python class `P` defines `m` and `@staticmethod def st(self): self.m()`
- **THEN** the call gives a `USAGE` edge with the callee text `self.m`

#### Scenario: Nested function with its own receiver
- **WHEN** a method `def outer(self):` of a Python class contains `def helper(self): self.m()`
- **THEN** the call in `helper` gives a `USAGE` edge

#### Scenario: Receiver assigned again
- **WHEN** a method `def r(self, other):` contains `self = other` and `self.build()`
- **THEN** the call gives a `USAGE` edge

#### Scenario: Renamed first parameter
- **WHEN** a Python class `W` defines `n` and `def m(this): this.n()`
- **THEN** the graph has a `CALLS` edge from `W.m` to `W.n`

#### Scenario: Field that hides a base method
- **WHEN** a TypeScript class `Base` defines the method `m`, and `class Shadow extends Base` has the field `m = 1` and a method `run` that calls `this.m()`
- **THEN** the call gives a `USAGE` edge, and the graph has no `CALLS` edge from `Shadow.run` to `Base.m`

#### Scenario: Static method
- **WHEN** a TypeScript class `W` defines the instance method `bump` and `static s() { this.bump(); }`
- **THEN** the call gives a `USAGE` edge

#### Scenario: Interface that the class implements
- **WHEN** a TypeScript class `C extends B implements OnInit` calls `this.m()` in a method, `B` defines `m`, the resolver proves `B`, and no file defines `OnInit`
- **THEN** the graph has a `CALLS` edge from the caller to `B.m`

#### Scenario: Deep class lattice
- **WHEN** a Python class has two bases, each base has two bases, down to 16 levels, and a method calls `self.missing()`
- **THEN** the resolution ends, and the call gives a `USAGE` edge

### Requirement: Probes of a call site
A call site SHALL NOT add a probe for a callee segment unless an import statement on its binding chain names the dotted path that gives that probe. The binding chain SHALL be the import statements of the file under resolution and of each module file that the resolution reads. The resolver SHALL take the submodule step for a module value only when an import statement of the file under resolution, or of the `__init__.py` of that package, names the submodule. Every probe SHALL stay a resolution dependency of the file. A callee with a segment that holds a white space character, a bracket, `<`, `>`, a comma, `=`, a quote, or a backtick SHALL give no proven target and SHALL cause no probe.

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
