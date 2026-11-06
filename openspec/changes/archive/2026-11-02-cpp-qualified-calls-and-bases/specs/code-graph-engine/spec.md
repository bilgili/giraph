## ADDED Requirements

### Requirement: C++ path calls and bases
For a file of the `cpp` or `cuda` row, a call whose function is a `qualified_identifier` (`ns::f(..)`, `ns::Base::m(..)`, `::f(..)`, `Box<int>::make(..)`, `std::make_unique<Mem>(..)`) SHALL record its callee as the innermost name of the path without template arguments, the same name a bare call records, unless that name is a keyword of the row. A `qualified_identifier` that is a direct call argument SHALL record a USAGE of its innermost name. For a file of the `cpp`, `cuda`, `hlsl`, or `slang` row, a base of a class, struct, or union that is a `qualified_identifier` SHALL record its innermost name without template arguments as the base name.

#### Scenario: Namespaced call
- **WHEN** `src/a.cpp` contains `ns::f(x);` inside `void run()`
- **THEN** the delta has a USAGE edge from `run` with the callee text `f`

#### Scenario: Static member call through a template type
- **WHEN** a C++ function calls `Box<int>::make()` and `std::make_unique<Mem>()`
- **THEN** the delta has USAGE edges with the callee texts `make` and `make_unique`

#### Scenario: Path passed as a value
- **WHEN** a C++ function contains `apply(ns::f)`
- **THEN** the delta has a USAGE edge from that function with the name `f`, and no edge with the name `ns::f`

#### Scenario: Qualified base
- **WHEN** a file defines `struct D : public ns::Base, public IFace {}`
- **THEN** the delta has INHERITS edges from the Class node `D` with the target names `Base` and `IFace`

#### Scenario: Template base
- **WHEN** a file defines `class V : public std::vector<int> {}`
- **THEN** the delta has an INHERITS edge from `V` with the target name `vector`
