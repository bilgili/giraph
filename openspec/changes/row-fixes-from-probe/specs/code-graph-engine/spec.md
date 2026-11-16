## ADDED Requirements

### Requirement: Rust use declarations
For a file of the `rust` or `rustai` row, each leaf of a `use` tree SHALL record one import with the full path of the leaf, joined by `::`, with no visibility prefix and no leading `::`. A `use` declaration at any depth of the file SHALL record its imports. An `extern crate` declaration SHALL record one import of the crate name. A call whose function is a plain identifier that is an alias of a `use` leaf at the top level of the same file SHALL record the last name of that leaf as its callee, unless the file has a definition with the alias name. A path call SHALL keep its callee. The cost of the alias rule SHALL be linear in the size of the file.

#### Scenario: Use list
- **WHEN** `src/main.rs` contains `use util::{helper, Widget};`
- **THEN** the delta has two `IMPORTS` edges from the Module node of the file, with the target names `util::helper` and `util::Widget`

#### Scenario: Self in a use list
- **WHEN** a Rust file contains `use std::io::{self, Write};`
- **THEN** the delta has `IMPORTS` edges with the target names `std::io` and `std::io::Write`

#### Scenario: Public use
- **WHEN** a Rust file contains `pub(crate) use j::k;`
- **THEN** the delta has an `IMPORTS` edge with the target name `j::k`

#### Scenario: Use inside a function
- **WHEN** a function of `src/main.rs` contains `use crate::other::helper;`
- **THEN** the delta has an `IMPORTS` edge from the Module node of the file with the target name `crate::other::helper`

#### Scenario: Call through an alias
- **WHEN** a Rust file contains `use crate::other::helper as h2;` at the top level, and a function calls `h2(3)`
- **THEN** the delta has a `USAGE` edge from that function with the callee text `helper`
- **AND** the delta has no edge with the callee text `h2`

#### Scenario: Path call with an alias name
- **WHEN** a Rust file contains `use crate::other::helper as h2;` at the top level, and a function calls `x::h2()`
- **THEN** the delta has a `USAGE` edge from that function with the callee text `h2`

#### Scenario: Alias with a definition of the same name
- **WHEN** a Rust file contains `use crate::other::helper as h2;` and also defines `fn h2()`, and a function calls `h2()`
- **THEN** the delta has a `USAGE` edge with the callee text `h2`

### Requirement: C# first base in the same file
For a file of the `csharp` row, the first base of a class or record SHALL be a declared implementation when the same file defines exactly one class, struct, record, or interface with the last name of that base, and that definition is an interface. The order of the two declarations in the file SHALL NOT matter. In every other case the first base SHALL give an `INHERITS` edge.

#### Scenario: Interface in the same file
- **WHEN** `Widget.cs` defines `interface IShape` and `class Widget : IShape`
- **THEN** the delta has an `IMPLEMENTS` edge from the Class node `Widget` with the target name `IShape`

#### Scenario: Interface after the class
- **WHEN** `Widget.cs` defines `class Widget : IShape` and then `interface IShape`
- **THEN** the delta has an `IMPLEMENTS` edge from the Class node `Widget` with the target name `IShape`

#### Scenario: Interface in another file
- **WHEN** `Widget.cs` defines `class Widget : IShape` and no definition of `IShape`
- **THEN** the delta has an `INHERITS` edge from the Class node `Widget` with the target name `IShape`

### Requirement: Kotlin member names
For a file of the `kotlin` row, the member name of a member access SHALL give a `USAGE` edge of its own only when the member access is a direct call argument, also in parentheses. A call on a member access SHALL give exactly one `USAGE` edge.

#### Scenario: Call on this
- **WHEN** a Kotlin method contains `this.bump()`
- **THEN** the delta has exactly one `USAGE` edge from that method for that statement

#### Scenario: Chain of members
- **WHEN** a Kotlin function contains `a.b.c()`
- **THEN** the delta has exactly one `USAGE` edge from that function for that statement, and none with the name `b`

#### Scenario: Member as an argument
- **WHEN** a Kotlin function contains `other(x.y)`
- **THEN** the delta has a `USAGE` edge from that function with the name `y`
