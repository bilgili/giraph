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

## MODIFIED Requirements

### Requirement: Slang declarations and imports
The Slang plugin SHALL claim the extensions `slang` and `slangh`. A function definition in a `struct`, `class` or `interface` body SHALL be a Method under the QN of that type. A function in a `namespace` body SHALL have the QN of the namespace as its scope. Each Slang function definition SHALL have the parameter list as its signature. An `interface` SHALL give a definition with the label `Interface`. An `extension` SHALL give no definition, and each function in its body SHALL be a Method under the QN of the extended type name. The plugin SHALL read each top-level `import a.b;` and `__exported import a.b;`, also in a preprocessor conditional block, as a module import with the text `a.b`.

#### Scenario: Struct method
- **WHEN** `a.slang` holds `struct S { float eval(float x) { return x; } };`
- **THEN** the graph has a Method `a.S.eval` with the signature `(float x)`

#### Scenario: Interface and namespace
- **WHEN** `a.slang` holds `interface I { float f(); };` and `namespace N { float g() { return 1.0; } }`
- **THEN** the graph has a definition `a.I` with the label `Interface` and a Function `a.N.g`

#### Scenario: Extension
- **WHEN** `a.slang` holds `struct S {};` and `extension S { float twice() { return k(); } }`
- **THEN** the graph has one Class `a.S` and a Method `a.S.twice`
- **AND** the call `k()` has the enclosing scope `a.S.twice`

#### Scenario: Header file
- **WHEN** the tree holds `h.slangh` with `float k() { return 0.0; }`
- **THEN** the graph has a Function `h.k`

#### Scenario: Import of an ancestor module
- **WHEN** `shaders/cam/p.slang` holds `import common;` and calls `f()`, and `shaders/common.slang` defines `f` and no `shaders/cam/common.slang` exists
- **THEN** the graph has an `IMPORTS` edge to the Module of `shaders/common.slang` and a `CALLS` edge to the node id of `f`

#### Scenario: Ambiguous imported name
- **WHEN** `a.slang` imports `b` and `c`, both define `f`, and `a.slang` calls `f()`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Unresolved import
- **WHEN** `a.slang` imports `b` and `missing`, `b.slang` defines `f`, no file for `missing` exists, and `a.slang` calls `f()`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Call in a type body
- **WHEN** `a.slang` imports `b`, `b.slang` defines a free function `helper`, and a method of `struct S` in `a.slang` calls `helper()`
- **THEN** the call gives a `CALLS` edge to `a.S.helper` when `S` defines `helper`
- **AND** the call gives a `CALLS` edge to the node id of `helper` in `b.slang` when `S` has no base and does not define `helper` (requirement "Slang member lookup")

#### Scenario: Open scope or open exports
- **WHEN** `a.slang` imports `d` and calls `f()`, `d.slang` defines `f`, and `a.slang` also holds `#include "c.slang"`, or `a.slang` also imports `b` and `b.slang` holds `__exported import c;`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Conditional import
- **WHEN** `a.slang` holds `#if defined(X)`, `import b;`, `#else`, `import c;`, `#endif` and calls `f()` at the top level, `b.slang` defines `f`, and `c.slang` does not define `f`
- **THEN** the graph has `IMPORTS` edges to the Modules of `b.slang` and `c.slang`, and a `CALLS` edge to the node id of `f` in `b.slang`
- **AND** when `c.slang` also defines `f`, the call gives a `USAGE` edge

#### Scenario: Include is not a module import
- **WHEN** `a.slang` holds `#include "b.slang"` and `b.slang` exists
- **THEN** the `IMPORTS` edge for the include targets the name `b.slang`, not the Module of `b.slang`
