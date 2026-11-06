## ADDED Requirements

### Requirement: Declared implementations
When the syntax of a file declares that a class-like type implements a named type, the engine SHALL record an IMPLEMENTS edge from the Class node of that type to the named type: to the node when the resolver proves it, whatever its label, else to the name reduced the same way the bases of that language are reduced. The declaring syntax is: the `implements` clause of a Java or Apex class, record, or enum; the `implements` clause of a PHP class or enum; the `implements` clause of a TypeScript, TSX, or ArkTS class; a Kotlin delegation specifier of a class or object that is a type or a delegation (`Store by impl`), not a constructor call or a function type, except in a class that has no primary constructor and has a secondary constructor; every base of a C# struct or `record struct` and every base but the first of a C# class or record; every inheritance entry of a Swift struct, enum, actor, or extension, and every entry but the first of a Swift class; every parent after the first of a Scala class, object, or enum; and the arguments of `include` and `prepend` calls that are direct statements of a Ruby class or module body. A base that no declaration names SHALL keep the existing rule: a proven `Interface` gives IMPLEMENTS to the node, another proven target gives INHERITS to the node, and an unproven base gives INHERITS to the name. A base SHALL give exactly one edge. A Scala `extends A with B` SHALL give the bases `A` and `B`. A Swift type with several inheritance entries SHALL give one base per entry, without type arguments. A Ruby base or included name SHALL be the text after the last `::`.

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
