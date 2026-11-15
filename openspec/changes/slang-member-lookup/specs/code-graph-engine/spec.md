## ADDED Requirements

### Requirement: Slang member lookup
The Slang resolver SHALL prove an unqualified call in a type, extension or namespace body by this order: the members of the enclosing type in the own file and in the visible imported modules; then the members of the resolved bases and of their visible extensions; then the enclosing scopes up to the module scope. A visible imported module SHALL be a module import of the own file that resolves to a file. A level with exactly one candidate SHALL prove the call. A level with more than one candidate SHALL give no proof. The lookup SHALL continue to an outer scope only when every member source of the inner scope is known: no open scope in the own file or in a base file, every module import resolved, no imported module with open exports, and every base resolved to a Class definition.

#### Scenario: Method calls an imported free function
- **WHEN** `a.slang` imports `b`, `b.slang` defines a free function `helper`, and a method of `struct S` in `a.slang` calls `helper()`, and `S` has no base and defines no `helper`
- **THEN** the call gives a `CALLS` edge to the node id of `helper` in `b.slang`

#### Scenario: Method calls a free function of its own file
- **WHEN** `a.slang` defines a free function `helper` and a method of `struct S` calls `helper()`, and `S` has no base and defines no `helper`
- **THEN** the call gives a `CALLS` edge to the node id of `a.helper`

#### Scenario: Member hides a free function
- **WHEN** `struct S` defines `helper`, a method of `S` calls `helper()`, and an imported module defines a free function `helper`
- **THEN** the call gives a `CALLS` edge to `a.S.helper`

#### Scenario: Extension in an imported module
- **WHEN** `b.slang` holds `extension S { float k() { return 1.0; } }`, `a.slang` imports `b` and defines `struct S`, and a method of `S` calls `k()`
- **THEN** the call gives a `CALLS` edge to the node id of `b.S.k`

#### Scenario: Member of a base
- **WHEN** `struct S : B` in `a.slang` calls `k()` in a method, `b.slang` defines `struct B` with the method `k`, and `a.slang` imports `b`
- **THEN** the call gives a `CALLS` edge to the node id of `b.B.k`

#### Scenario: Unknown base
- **WHEN** `struct S : IDifferentiable` in `a.slang` calls `helper()` in a method, no file defines `IDifferentiable`, and `a.slang` defines a free function `helper`
- **THEN** the call gives a `USAGE` edge with the callee text `helper`

#### Scenario: Base cycle
- **WHEN** `struct A : B` and `struct B : A` are in `a.slang`, and a method of `A` calls `k()`, and no type and no module defines `k`
- **THEN** the resolver terminates, and the call gives a `USAGE` edge
