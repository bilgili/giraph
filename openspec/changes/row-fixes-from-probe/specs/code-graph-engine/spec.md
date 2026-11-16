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

## MODIFIED Requirements

### Requirement: Declared implementations
When the syntax of a file declares that a class-like type implements a named type, the engine SHALL record an IMPLEMENTS edge from the Class node of that type to the named type: to the node when the resolver proves it, whatever its label, else to the name reduced the same way the bases of that language are reduced. The declaring syntax is: the `implements` clause of a Java or Apex class, record, or enum; the `implements` clause of a PHP class or enum; the `implements` clause of a TypeScript, TSX, or ArkTS class; a Kotlin delegation specifier of a class or object that is a type or a delegation (`Store by impl`), not a constructor call or a function type, except in a class that has no primary constructor and has a secondary constructor; every base of a C# struct or `record struct`, every base but the first of a C# class or record, and the first base of a C# class or record when the same file defines exactly one class, struct, record, or interface with the last name of that base and that definition is an interface; every inheritance entry of a Swift struct, enum, actor, or extension, and every entry but the first of a Swift class; every parent after the first of a Scala class, object, or enum; and the arguments of `include` and `prepend` calls that are direct statements of a Ruby class or module body. A base that no declaration names SHALL keep the existing rule: a proven `Interface` gives IMPLEMENTS to the node, another proven target gives INHERITS to the node, and an unproven base gives INHERITS to the name. A base SHALL give exactly one edge. A Scala `extends A with B` SHALL give the bases `A` and `B`. A Swift type with several inheritance entries SHALL give one base per entry, without type arguments. A Ruby base or included name SHALL be the text after the last `::`.

#### Scenario: Java implements
- **WHEN** `src/Mem.java` defines `class Mem extends Base implements Store, Runnable {}`
- **THEN** the delta has an INHERITS edge from `Mem` with the target name `Base` and IMPLEMENTS edges with the target names `Store` and `Runnable`, and no INHERITS edge to `Store`

#### Scenario: PHP implements
- **WHEN** `src/Mem.php` defines `class Mem extends Base implements Store, \Countable {}`
- **THEN** the delta has an INHERITS edge from `Mem` with the target name `Base` and IMPLEMENTS edges with the target names `Store` and `Countable`

#### Scenario: TypeScript unresolved implements
- **WHEN** `src/mem.ts` defines `class Mem implements Iterable<number> {}` and no file defines `Iterable`
- **THEN** the delta has an IMPLEMENTS edge from `Mem` with the target name `Iterable`

#### Scenario: TypeScript resolved implements
- **WHEN** `src/mem.ts` defines `interface Store {}`, `type Shape = { x: number }`, and `class Mem implements Store, Shape {}`
- **THEN** the delta has exactly two IMPLEMENTS edges from `Mem`, to the node ids of `Store` and `Shape`, and no INHERITS edge from `Mem`

#### Scenario: Kotlin delegation specifiers
- **WHEN** a Kotlin file defines `class Mem : Base(), Store, Cache by impl {}`
- **THEN** the delta has an INHERITS edge from `Mem` with the target name `Base` and IMPLEMENTS edges with the target names `Store` and `Cache`

#### Scenario: C# base list
- **WHEN** a C# file defines `class Mem : Base, IStore {}` and `struct Pt : IStore, IEquatable<Pt> {}`
- **THEN** the delta has an INHERITS edge from `Mem` with the target name `Base`, an IMPLEMENTS edge from `Mem` with the target name `IStore`, and IMPLEMENTS edges from `Pt` with the target names `IStore` and `IEquatable`

#### Scenario: Swift class, struct, and extension
- **WHEN** a Swift file defines `class A: Base, P {}`, `struct S: Store, Equatable {}`, and `extension Mem: Hashable {}`
- **THEN** the delta has an INHERITS edge from `A` with the target name `Base`, IMPLEMENTS edges from `A` with the target name `P`, from `S` with the target names `Store` and `Equatable`, and from `Mem` with the target name `Hashable`

#### Scenario: Scala with
- **WHEN** a Scala file defines `class Mem extends Base with Store {}` and `trait T extends Base with Store {}`
- **THEN** the delta has an INHERITS edge from `Mem` with the target name `Base`, an IMPLEMENTS edge from `Mem` with the target name `Store`, and INHERITS edges from `T` with the target names `Base` and `Store`

#### Scenario: Ruby include
- **WHEN** a Ruby file defines `class Mem < ActiveRecord::Base; include ActiveSupport::Concern; extend Util; end`
- **THEN** the delta has an INHERITS edge from `Mem` with the target name `Base`, an IMPLEMENTS edge with the target name `Concern`, and no edge with the name `Util`

#### Scenario: C# interface in the same file
- **WHEN** `Widget.cs` defines `interface IShape` and `class Widget : IShape`
- **THEN** the delta has an `IMPLEMENTS` edge from the Class node `Widget` with the target name `IShape`

#### Scenario: C# interface after the class
- **WHEN** `Widget.cs` defines `class Widget : IShape` and then `interface IShape`
- **THEN** the delta has an `IMPLEMENTS` edge from the Class node `Widget` with the target name `IShape`

#### Scenario: C# interface in another file
- **WHEN** `Widget.cs` defines `class Widget : IShape` and no definition of `IShape`
- **THEN** the delta has an `INHERITS` edge from the Class node `Widget` with the target name `IShape`

