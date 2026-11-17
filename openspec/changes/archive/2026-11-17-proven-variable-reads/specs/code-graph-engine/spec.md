## ADDED Requirements

### Requirement: Proven variable reads
For a Python file, a read of a name inside a function, a method, or a class body SHALL give a `READS` edge from the node of the nearest enclosing function, method, or class to a `Variable` node when the resolver proves that the name is exactly that one node of a module scope. A read that is a call argument SHALL count. The resolver SHALL look up the name in the enclosing scopes by the rule of "Function-scope bindings", with the class scope first for a read directly in a class body. A lambda body, or a comprehension except its first iterable, between the read and the class body SHALL skip the class scope. A lambda default SHALL be read in the context around the lambda. A class binding SHALL count only when the last line of its statement is before the read. A class binding under an `if`, a loop, a `match`, or a `with` SHALL give no edge. A name that an enclosing scope binds with a parameter or an assignment SHALL give no edge. A read that the resolver does not prove SHALL give no edge. Two reads of one variable in one function SHALL give one edge. A module-level assignment of one name SHALL prove the `Variable` node of that name. A parameter default, a decorator, and a class base SHALL be read in the scope that encloses the definition. The edge SHALL come from the node of the definition that holds the read.

#### Scenario: Read in a comparison and as an operand
- **WHEN** `r.py` defines `LIMIT = 2` at module level, `def a(n): return n < LIMIT + 1`, and `def b(f): return (f + 1) % LIMIT`
- **THEN** the delta has a `READS` edge from `a` to the Variable node `LIMIT` and one from `b` to it

#### Scenario: Read as a call argument
- **WHEN** `r.py` defines `LIMIT = 2` at module level and `def c(): return make(LIMIT)`
- **THEN** the delta has a `READS` edge from `c` to the Variable node `LIMIT`
- **AND** the delta has a `USAGE` edge from `c` with the name `LIMIT`

#### Scenario: Read through an import
- **WHEN** `c.py` defines `LIMIT = 2`, `d.py` contains `from c import LIMIT` at module level, and a function of `d.py` reads `LIMIT`
- **THEN** the graph has a `READS` edge from that function to the Variable node `LIMIT` of `c.py`

#### Scenario: Local name of the same spelling
- **WHEN** `r.py` defines `LIMIT = 2` at module level and `def c(): LIMIT = 5; return LIMIT`
- **THEN** the delta has no `READS` edge from `c`

#### Scenario: Class attribute of the same spelling
- **WHEN** `r.py` defines `LIMIT = 2` at module level and `class K:` with the body `LIMIT = 5` and `x = LIMIT`
- **THEN** the delta has no `READS` edge from `K`

#### Scenario: Two reads in one function
- **WHEN** a function reads `LIMIT` on two lines
- **THEN** the delta has exactly one `READS` edge from that function to `LIMIT`

#### Scenario: Parameter default and a local import of the same name
- **WHEN** `q.py` defines `LIMIT = 1` at module level and `def f(n=LIMIT):` with the body `from c import LIMIT`
- **THEN** the delta has a `READS` edge from `f` to the Variable node `LIMIT` of `q.py`, and none to `c.LIMIT`

#### Scenario: Class base and a class-body import
- **WHEN** `q.py` defines `class KB(CX):` with the body `from c import CX`, and the module defines no `CX`
- **THEN** the delta has no `READS` edge from `KB`

#### Scenario: Lambda in a comprehension
- **WHEN** `q.py` defines `LIMIT = 1` at module level and `def f(): return [lambda: LIMIT for LIMIT in range(3)]`
- **THEN** the delta has no `READS` edge from `f`

#### Scenario: Property setter
- **WHEN** a class defines a property getter `v` and a setter `v` that reads `OTHER`
- **THEN** the `READS` edge to `OTHER` comes from the node of the setter

#### Scenario: Lambda in a class body
- **WHEN** `r.py` defines `V = 0` at module level and `class C:` with the body `from m import V` and `f = lambda: V`
- **THEN** the delta has a `READS` edge from `C` to the Variable node `V` of `r.py`, and none to `m.V`

#### Scenario: Class binding after the read
- **WHEN** `r.py` defines `LIMIT = 2` at module level and `class E:` with the body `z = LIMIT` and then `LIMIT = 3`
- **THEN** the delta has a `READS` edge from `E` to the Variable node `LIMIT` of `r.py`

#### Scenario: Conditional class import
- **WHEN** `c.py` defines `LIMIT = 10`, and `class K:` in `r.py` holds `if X:` with `from c import LIMIT`, and then `z = LIMIT`
- **THEN** the delta has no `READS` edge from `K`
