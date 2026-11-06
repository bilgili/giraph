## ADDED Requirements

### Requirement: Callees with type arguments
For a C# file, a call whose function carries type arguments (`Helper<int>(..)`, `Enumerable.Empty<string>(..)`) SHALL record the callee the same call without the type arguments records (`Helper`, `Enumerable.Empty`). For a Scala file, a call whose function is a `generic_function` (`foo[Int](..)`, `Mem.make[Int](..)`) SHALL record the callee of the function without the type arguments (`foo`, `Mem.make`).

#### Scenario: C# generic member call
- **WHEN** `src/A.cs` contains `Enumerable.Empty<string>();` inside `void Go()`
- **THEN** the delta has a USAGE edge from `Go` with the callee text `Enumerable.Empty`

#### Scenario: C# generic bare call
- **WHEN** a C# method calls `Helper<int>(3)`
- **THEN** the delta has a USAGE edge with the callee text `Helper`

#### Scenario: Scala generic call
- **WHEN** a Scala method calls `foo[Int](3)` and `Mem.make[Int]()`
- **THEN** the delta has USAGE edges with the callee texts `foo` and `Mem.make`
