## ADDED Requirements

### Requirement: Slang member lookup
The Slang resolver SHALL prove an unqualified call only when the Slang candidate set of the call has exactly one definition, of the kind Function, Method or Class. The candidate set SHALL hold the members of each facet in the file of that facet, the extension methods in the visible modules whose target type resolves to a facet, the members of each enclosing namespace in each visible module, and the module-scope definitions of each visible module. The facets SHALL be the enclosing types of the call and the closure over their bases and the bases of their visible extensions. A visible module SHALL be the own file or the file of one of its module imports. An overload SHALL count as two candidates. The resolver SHALL give no proof when a member source is unknown: an open scope in the own file or in the file of a facet, an unresolved module import, an imported module with open exports, a base or extension target that does not resolve to exactly one `Class` or `Interface` definition, a qualified base text, a generic parameter of an enclosing declaration named like the callee, or a member of a facet that gives no definition, fields included. A dotted callee whose head resolves to a type SHALL give no proof.

#### Scenario: Method calls an imported free function
- **WHEN** `a.slang` imports `b`, `b.slang` defines a free function `helper`, and a method of `struct S` in `a.slang` calls `helper()`, and `S` has no base and defines no `helper`
- **THEN** the call gives a `CALLS` edge to the node id of `helper` in `b.slang`

#### Scenario: Method calls a free function of its own file
- **WHEN** `a.slang` defines a free function `helper` and a method of `struct S` calls `helper()`, and `S` has no base and defines no `helper`
- **THEN** the call gives a `CALLS` edge to the node id of `a.helper`

#### Scenario: Member and free function of one name
- **WHEN** `struct S` defines `helper`, a method of `S` calls `helper()`, and an imported module defines a free function `helper`
- **THEN** the call gives a `USAGE` edge with the callee text `helper`

#### Scenario: Own file and import of one name
- **WHEN** `a.slang` and `b.slang` both define a free function `f`, `a.slang` imports `b`, and a top-level function of `a.slang` calls `f()`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Member of a base
- **WHEN** `struct S : B` in `a.slang` calls `k()` in a method, `b.slang` defines `struct B` with the method `k` and no base, and `a.slang` imports `b`
- **THEN** the call gives a `CALLS` edge to the node id of `b.B.k`

#### Scenario: Interface requirement
- **WHEN** `b.slang` defines `interface I { float pdf(); }`, `struct S : I` in `a.slang` calls `pdf()` in a method, `S` defines no `pdf`, and `b.slang` also defines a free function `pdf`
- **THEN** the call gives a `USAGE` edge with the callee text `pdf`

#### Scenario: Extension of an imported type
- **WHEN** `c.slang` defines `struct S {}`, `b.slang` imports `c` and holds `extension S { float k() { return 1.0; } }`, and `a.slang` imports `b` and `c` and holds `extension S { float twice() { return k(); } }`
- **THEN** the call `k()` gives a `CALLS` edge to the node id of `b.S.k`

#### Scenario: Extension adds a base
- **WHEN** `a.slang` defines `struct S {}` and `struct C { float h() { return 1.0; } }`, holds `extension S : C {}`, imports `d`, and a method of `S` calls `h()`, and `d.slang` defines a free function `h`
- **THEN** the call gives a `USAGE` edge with the callee text `h`

#### Scenario: Generic extension
- **WHEN** `b.slang` holds `extension<T : I> T { float h() { return 1.0; } }` and a free function `h`, `a.slang` imports `b`, and a method of `struct S : I` in `a.slang` calls `h()`
- **THEN** the call gives a `USAGE` edge with the callee text `h`

#### Scenario: Unknown base
- **WHEN** `struct S : IDifferentiable` in `a.slang` calls `helper()` in a method, no file defines `IDifferentiable`, and `a.slang` defines a free function `helper`
- **THEN** the call gives a `USAGE` edge with the callee text `helper`

#### Scenario: Implementing and using
- **WHEN** `a.slang` defines a free function `f`, calls `f()` in a method of `struct S`, and also holds `implementing m;` or `using namespace N;`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Callable field
- **WHEN** `a.slang` defines `struct F { float operator()() { return 1.0; } }`, a free function `h`, and `struct S { F h; float e() { return h(); } }`
- **THEN** the call `h()` gives a `USAGE` edge with the callee text `h`

#### Scenario: Dotted callee with a type head
- **WHEN** `c.slang` defines `struct S { static float k(float x) { return x; } }`, `b.slang` imports `c` and holds `extension S { static float k(int x) { return 1.0; } }`, and a method of `struct T` in `a.slang` calls `S.k(1)`, and `a.slang` imports `b` and `c`
- **THEN** the call gives a `USAGE` edge with the callee text `S.k`

#### Scenario: Generic parameter
- **WHEN** `b.slang` defines `struct T {}`, `a.slang` imports `b`, and `a.slang` holds `struct G<T> { T make() { return T(); } }`
- **THEN** the call `T()` gives a `USAGE` edge with the callee text `T`

#### Scenario: Qualified base
- **WHEN** `a.slang` defines a free function `k`, `namespace N { struct S { float k(int x) { return 1.0; } } }`, and `struct T : N::S { float e() { return k(1); } }`
- **THEN** the call gives a `USAGE` edge with the callee text `k`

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
- **THEN** the call gives a `USAGE` edge when `S` also defines `helper`, because the Slang candidate set holds `a.S.helper` and `b.helper` (requirement "Slang member lookup")
- **AND** the call gives a `CALLS` edge to the node id of `helper` in `b.slang` when `S` has no base and does not define `helper`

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
