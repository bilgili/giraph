## ADDED Requirements

### Requirement: Rust path calls and trait implementations
For a Rust file, a call whose function is a path (`a::b::f(..)`, `crate::m::f(..)`, `Self::f(..)`, `Type::method(..)`, with or without generic arguments) SHALL record its callee as the last segment of the path, the same name a bare call `f(..)` records, unless that segment is a keyword of the row. A call with a turbofish on a bare name or a method (`parse::<u32>(..)`, `s.parse::<u32>()`) SHALL record the callee the same call without the turbofish records. A path without generic arguments that is a direct call argument SHALL record a USAGE of its last segment, unless that segment is a keyword of the row. An `impl Trait for Type` block SHALL record one IMPLEMENTS edge from the Class node of `Type` in the same file to the trait name, the last segment of the trait path without generic arguments. An inherent `impl Type` block, a negative `impl !Trait for Type` block, and a blanket `impl<T> Trait for T` block over a type parameter SHALL record no IMPLEMENTS edge. When `Type` has no Class node in the same file, the engine SHALL record no IMPLEMENTS edge for that block.

#### Scenario: Path call
- **WHEN** `src/hook.rs` contains `let c = supervise::cancel_on_signals();` inside `fn run`
- **THEN** the delta has a USAGE edge from `run` with the callee text `cancel_on_signals`

#### Scenario: Path with generic arguments
- **WHEN** a Rust function calls `Vec::<u8>::new()`, `parse::<u32>(s)`, and `s.parse::<u32>()`
- **THEN** the delta has USAGE edges with the callee texts `new`, `parse`, and `s.parse`

#### Scenario: Path passed as a value
- **WHEN** a Rust function contains `xs.iter().map(Self::conv)`
- **THEN** the delta has a USAGE edge from that function with the name `conv`, and no edge with the name `Self::conv`

#### Scenario: Trait implementation
- **WHEN** `src/store/sqlite.rs` defines `pub struct SqliteStore` and holds `impl IndexStore for SqliteStore { .. }`
- **THEN** the delta has an IMPLEMENTS edge from the Class node `SqliteStore` with the target name `IndexStore`

#### Scenario: Generic trait implementation
- **WHEN** a file defines `struct Buffer<T>` and holds `impl<T> From<Vec<T>> for Buffer<T> { .. }`
- **THEN** the delta has an IMPLEMENTS edge from the Class node `Buffer` with the target name `From`

#### Scenario: Inherent implementation
- **WHEN** a file defines `struct S` and holds `impl S { fn m(&self) {} }`
- **THEN** the delta has no IMPLEMENTS edge from `S`, and the Method `m` is defined by `S`

#### Scenario: Type of another file
- **WHEN** `src/a.rs` holds `impl Store for crate::b::Other { .. }` and defines no `Other`
- **THEN** the delta has no IMPLEMENTS edge for that block

#### Scenario: Negative implementation
- **WHEN** a file defines `struct S` and holds `impl !Send for S {}`
- **THEN** the delta has no IMPLEMENTS edge from `S`

#### Scenario: Blanket implementation
- **WHEN** a file defines `struct T` and holds `impl<T: Clone> Store for T { .. }`
- **THEN** the delta has no IMPLEMENTS edge from `T`
