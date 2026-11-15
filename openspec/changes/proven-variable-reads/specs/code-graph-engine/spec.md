## ADDED Requirements

### Requirement: Proven variable reads
For a Python file, a read of a name inside a function, a method, or a class body SHALL give a `READS` edge from the node of the nearest enclosing function, method, or class to a `Variable` node when the resolver proves that the name is exactly that one node of a module scope. A read that is a call argument SHALL count. The resolver SHALL look up the name in the enclosing scopes by the rule of "Function-scope bindings", with the class scope first for a read in a class body. A name that an enclosing scope binds with a parameter or an assignment SHALL give no edge. A read that the resolver does not prove SHALL give no edge. Two reads of one variable in one function SHALL give one edge. A module-level assignment of one name SHALL prove the `Variable` node of that name.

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
