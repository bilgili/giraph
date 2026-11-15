## ADDED Requirements

### Requirement: Member call callees
For a file of the `python`, `typescript`, `tsx`, `arkts`, `javascript`, `java`, `c`, `cpp`, `cuda`, or `kotlin` row, a method call whose receiver is a name chain SHALL record the chain as its callee, with the parts joined by `.` and no white space. A name chain is an identifier, the receiver keyword of the row (`self`, `this`, `super`), a path of names with `::`, or a member access on a name chain. A member access with `->`, with `?.`, or with a non-null assertion SHALL be part of a name chain, and the callee SHALL join it with `.`. A member name SHALL have no template or type arguments. A method call on any other receiver SHALL record the method name as its callee, unless the method name is a keyword of the row; such a call SHALL record no callee. A C++ member call whose member is a destructor or an operator SHALL record no callee. A callee text SHALL NOT hold a `(`, a `[`, a `<`, a `?`, the text `->`, a comment, or a white space character. The rows `html`, `vue`, `svelte`, and `astro` SHALL apply the rule of the `javascript` row to their embedded scripts. A chain of any length SHALL NOT end the index run.

A call whose callee is only the method name, because its receiver is not a name chain, SHALL give no proven target. It SHALL give a `USAGE` edge.

#### Scenario: Python call on a call result
- **WHEN** a Python function contains `os.path.join("a", "b").strip()`
- **THEN** the delta has `USAGE` edges from that function with the callee texts `os.path.join` and `strip`
- **AND** no edge of the delta has a callee text with a `(`

#### Scenario: Dropped receiver and a function of the same name
- **WHEN** `m.py` defines `def strip(x)` at module level, and a function of `m.py` contains `os.path.join(a, b).strip()`
- **THEN** the call gives a `USAGE` edge with the callee text `strip`
- **AND** the delta has no `CALLS` edge from that function to the node of `strip`

#### Scenario: Java chain
- **WHEN** a Java method contains `Paths.get("a", "b").toString().trim()`
- **THEN** the delta has `USAGE` edges with the callee texts `Paths.get`, `toString`, and `trim`

#### Scenario: Call through a pointer
- **WHEN** a C++ function contains `p->bump();`, a method contains `this->bump();`, and a C function contains `s->ops->read();`
- **THEN** the delta has `USAGE` edges with the callee texts `p.bump`, `this.bump`, and `s.ops.read`

#### Scenario: Member with template arguments
- **WHEN** a C++ function contains `a.b<int>();` and `obj.template get<int>();`
- **THEN** the delta has `USAGE` edges with the callee texts `a.b` and `obj.get`

#### Scenario: Kotlin safe call and call result
- **WHEN** a Kotlin function contains `w?.bump()` and `f().g()`
- **THEN** the delta has `USAGE` edges with the callee texts `w.bump`, `f`, and `g`

#### Scenario: Kotlin non-null assertion and super
- **WHEN** a Kotlin method contains `a!!.b!!.c()` and `super.m()`
- **THEN** the delta has `USAGE` edges with the callee texts `a.b.c` and `super.m`

#### Scenario: Destructor and operator call
- **WHEN** a C++ function contains `p->~W();` and `obj.operator()();`
- **THEN** the delta has no edge whose callee text holds `->` or `(`

#### Scenario: Script in a Vue file
- **WHEN** the script block of `a.vue` contains `path.join("a").trim()` inside a function
- **THEN** the delta has `USAGE` edges from that function with the callee texts `path.join` and `trim`

#### Scenario: Very long chain
- **WHEN** a Python function contains a call on a member chain of 50,000 links
- **THEN** the index run ends with no error

#### Scenario: Chain on several lines
- **WHEN** a TypeScript function contains `a.b` and, on the next line with an indent, `.c()`
- **THEN** the delta has a `USAGE` edge with the callee text `a.b.c`

#### Scenario: Rust output unchanged
- **WHEN** a Rust function contains `Foo::BAR.m()` and `a.b().c()`
- **THEN** the delta has `USAGE` edges with the callee texts `Foo::BAR.m`, `a.b`, and `c`, as before this change

### Requirement: Parameters as arguments
For a file of a row that records the parameters of the enclosing functions, a call argument that is the bare name of such a parameter SHALL NOT record a `USAGE` edge, as a positional argument, as the value of a keyword argument, and in parentheses. An argument that is a member access SHALL keep its edge. A call of a parameter SHALL keep its `USAGE` edge. The `python` row records the parameters.

#### Scenario: Parameter passed on
- **WHEN** a Python function `run(args, prog)` calls `check(args)` and `apply(helper)`, and `helper` is a function of the module
- **THEN** the delta has a `USAGE` edge from `run` with the name `helper`
- **AND** the delta has no `USAGE` edge from `run` with the name `args`

#### Scenario: Member of the same name as a parameter
- **WHEN** a Python function `run(cb, obj)` calls `apply(obj.cb)`
- **THEN** the delta has a `USAGE` edge from `run` with the name `cb`
