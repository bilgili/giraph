# code-graph-engine Specification

## Purpose
TBD - created by archiving change add-giraph-v1. Update Purpose after archive.
## Requirements
### Requirement: Full index of a committed tree
The `giraph index <path> [--rev <rev>]` command SHALL read the committed tree at `<rev>` (default `HEAD`) from git. It SHALL write one root delta in the delta format to standard output or to the file named by `-o`. The delta SHALL create File, Folder, Module, Class, Function, Method, and Variable nodes. It SHALL create DEFINES, CONTAINS, IMPORTS, CALLS, USAGE, INHERITS, IMPLEMENTS, and TYPE_REF edges where the source has those constructs. The command SHALL NOT read the working tree and SHALL NOT write to the graph repository.

#### Scenario: Python repository (AC-1)
- **WHEN** a user runs `giraph index` on a Python fixture repository that has a package folder, a class with a method and a base class, a function, a module variable, an import, a resolved call, and an unresolved call
- **THEN** the delta contains `add_node` records of kinds File, Folder, Module, Class, Function, Method, and Variable
- **AND** the delta contains `add_edge` records of kinds DEFINES, CONTAINS, IMPORTS, CALLS, USAGE, and INHERITS

#### Scenario: TypeScript repository (AC-1)
- **WHEN** a user runs `giraph index` on a TypeScript fixture repository with an interface and a class that implements it
- **THEN** the delta contains an `add_edge` record of kind IMPLEMENTS and the same node kinds as the Python scenario

### Requirement: Deterministic delta bytes
The engine SHALL produce byte-identical delta output for identical input. Node ids SHALL be `blake3(kind, file_path, qualified_name, signature)` truncated to 128 bits, as lowercase hex. The id input SHALL be length-prefixed fields. Qualified names SHALL NOT contain the checkout directory name. The delta SHALL contain no timestamp, no absolute path, and no host data.

#### Scenario: Index twice (AC-2)
- **WHEN** a user runs `giraph index` twice on the same commit
- **THEN** the two outputs are byte-identical

#### Scenario: Index in two clones
- **WHEN** a user runs `giraph index` on the same commit in two clones with different directory names
- **THEN** the two outputs are byte-identical

### Requirement: Language plugin registration
A language plugin SHALL implement the `LanguagePlugin` trait and SHALL register itself with a `linkme` distributed slice. The engine SHALL select a plugin by file extension. Adding a plugin SHALL NOT need a change to engine code. Two plugins that claim the same extension SHALL make the registry check fail.

#### Scenario: Toy extractor (AC-3)
- **WHEN** a test crate adds a toy plugin for the extension `.toy` that emits one Function per line
- **THEN** `giraph index` on a tree with `x.toy` emits Function nodes for that file
- **AND** no file under the engine modules changes

### Requirement: Table-driven LangSpec port
The extractor SHALL be a Rust port of the upstream extractor core at commit `d4980ad7570b`. It SHALL keep one `LangSpec` row per upstream language. A first-party language SHALL have one `LangSpec` row in the hand-written list `FIRST_PARTY_ROWS`, outside the generated upstream table. A first-party change to the data of an upstream row SHALL be a patched row in the hand-written list `PATCHED_ROWS`, which replaces the upstream row of the same name. Per-language special cases SHALL be Rust functions in a `LangHooks` value attached to the row. A row whose grammar is not linked SHALL have `grammar: None`.

#### Scenario: Iterate the table (AC-17)
- **WHEN** a test iterates every `LangSpec` row whose grammar is linked and extracts a minimal fixture with one function and one class
- **THEN** each row yields one Function definition and one Class definition through the table-driven path

#### Scenario: A RustAI file
- **WHEN** the extractor reads `a.rai` that holds `spec { requires x > 0; } pub fn f(x: i32) -> i32 { x }` and `struct S;`
- **THEN** it selects the `rustai` row and yields the same Function and Struct definitions as for the same text in `a.rs` without the `spec` block

#### Scenario: A RustAI body file
- **WHEN** the extractor reads `rai.gen/<sha>.rs` that holds one block
- **THEN** it selects the `rust` row, and the calls of the block belong to the module of that file

#### Scenario: Rust uses the vendored grammar
- **WHEN** giraph is built with the default features
- **THEN** the engine fingerprint holds `vendored/rust` and `vendored/rustai`, and holds no `tree-sitter-rust` crate

#### Scenario: A patched row
- **WHEN** a test compares each linked row with its data row
- **THEN** the data row of `slang` is the patched row, and the extension `slangh` is unique among all data rows

### Requirement: Upstream test parity
For TypeScript, TSX, and Python, the extractor SHALL pass a Rust port of every case for those languages in the upstream files `tests/test_extraction*.c`, `tests/test_grammar_imports.c`, and `tests/test_grammar_regression.c`, except N/A cases. Each ported case SHALL keep the upstream source snippet and the expected definitions, calls, and imports. Each case SHALL cite the upstream file and test name. A case SHALL be N/A only for one of these reasons: (a) it asserts only dropped fields; (b) it depends on the upstream language-server pass (`cbm_run_py_lsp`, `cbm_run_ts_lsp`), including `py_builtins` pseudo-definitions, synthetic calls, and `resolved_calls`; (c) it tests C memory or IO internals or an environment test seam. The parity suite SHALL run the port with the project prefix `t`. A definition in a pseudo-file SHALL NOT become a node.

#### Scenario: Parity suite (AC-18)
- **WHEN** a developer runs `cargo test --test upstream_parity`
- **THEN** every ported case in the parity inventory passes
- **AND** the inventory count equals the ported count plus the N/A count, and equals the count from the pinned upstream source
- **AND** each N/A case names its reason letter

### Requirement: Import-aware resolution with edge strength
The resolver SHALL read only git content: blobs and manifests (`package.json`, `tsconfig.json`, `pyproject.toml`) at the indexed commit. The watcher overlay is the one exception (see `working-tree-watcher`). A call with exactly one proven target SHALL give a `CALLS` edge to the target node id. A call with no proven target or more than one SHALL give a `USAGE` edge that keeps the callee text. The resolver SHALL record every path that it probes, present or absent, as a resolution dependency of the calling file. The resolver SHALL parse `tsconfig.json` as JSONC, SHALL follow its `extends` chain as recorded probes, and SHALL treat an invalid manifest as an empty manifest. The Python resolver SHALL try the package `m/__init__.py` before the module `m.py`. The Slang resolver SHALL map a module name `a.b` to the relative path `a/b.slang`, and then to the same path with each `_` changed to `-`. It SHALL probe both paths in the directory of the importing file, then in each parent directory up to the tree top, and the first present file SHALL win.

#### Scenario: Python import (AC-15)
- **WHEN** `a.py` contains `from b import f` and calls `f()`, and `b.py` defines `f`
- **THEN** the graph has a `CALLS` edge from the caller to the node id of `b.f`
- **AND** a call to a name that no import or local definition proves gives a `USAGE` edge

#### Scenario: Probe of an absent path
- **WHEN** `a.py` imports `c` and no `c.py` or `c/__init__.py` exists, and a later commit adds `c.py`
- **THEN** the delta of that commit replaces the partition of `a.py`
- **AND** the fold at that commit equals a full index of that commit

#### Scenario: TypeScript import (AC-15)
- **WHEN** `a.ts` contains `import { f } from './b'` and calls `f()`, and `b.ts` exports `f`
- **THEN** the graph has a `CALLS` edge from the caller to the node id of `f` in `b.ts`

#### Scenario: Slang nearer module wins
- **WHEN** `s/cam/p.slang` imports `common`, and both `s/cam/common.slang` and `s/common.slang` exist
- **THEN** the import resolves to `s/cam/common.slang`
- **AND** a later commit that deletes `s/cam/common.slang` re-resolves `s/cam/p.slang` to `s/common.slang`
- **AND** the fold at that commit equals a full index of that commit

### Requirement: Dependent re-resolution
A delta for a change to file B SHALL also replace the outgoing edges of every file whose resolution dependencies contain a changed, added, deleted, or renamed path. A change to a manifest SHALL re-resolve every file of the languages that read that manifest. If the engine fingerprint in the header of the base graph commit differs from the current engine fingerprint, the delta SHALL re-extract and re-resolve every file. The changed-path set SHALL NOT be filtered by file extension.

#### Scenario: Callee renamed (AC-16)
- **WHEN** a commit renames `b.f` to `b.g` and changes only `b.py`
- **THEN** the delta removes the `CALLS` edge from `a.py` and adds a `USAGE` edge with callee text `f`
- **AND** the fold at that commit equals a full index of that commit

#### Scenario: Engine upgrade
- **WHEN** a user installs a giraph binary with a new engine fingerprint and makes a commit that changes one file
- **THEN** the delta compares every file against the fold of the base
- **AND** the delta header holds the new fingerprint, also when the delta has no records

### Requirement: Engine fingerprint
The delta header SHALL hold an engine fingerprint. The fingerprint SHALL be a hash over the giraph version, the linked grammar crate versions, the name, extensions, and version of each registered plugin and resolver, the list of node kinds, the map from node labels to node kinds, the list of edge kinds, and the name and version of each engine pass. An engine pass is a rule of the engine that is not part of one plugin, such as the manifest pass. It SHALL NOT contain a path, host data, or a time.

#### Scenario: Plugin version change
- **WHEN** a plugin increments its version
- **THEN** the engine fingerprint changes

#### Scenario: Engine pass version change
- **WHEN** the engine adds a node kind or an engine pass increments its version
- **THEN** the engine fingerprint changes

### Requirement: Node key uniqueness
When two definitions in one file have the same kind, file, qualified name, and signature, the engine SHALL merge them into one node. The node SHALL take the payload of the definition with the lowest start line and the union of the spans. No engine decision SHALL depend on hash map iteration order.

#### Scenario: Conditional redefinition
- **WHEN** a Python file defines `f()` in both branches of an `if`
- **THEN** the delta has one `add_node` record for `f`, and two runs give equal bytes

### Requirement: Tree domain
The engine SHALL index only blobs with mode `100644` or `100755` whose extension a plugin registers. It SHALL skip symbolic links, gitlinks, and paths that are not valid UTF-8. A Folder node SHALL exist for each ancestor directory of an indexed file.

#### Scenario: Symbolic link
- **WHEN** a tree has a symbolic link `l.py` to `a.py`
- **THEN** the delta has no node with file `l.py`

### Requirement: Rename lineage
When git reports a rename and a removed and an added definition have equal qualified-name suffix, kind, and signature, or when a removed and an added definition have equal body hashes that are unique in the delta, the delta SHALL contain the remove record, the add record, and one `RENAMED_FROM` edge from the new node to the old node for each moved node. `RENAMED_FROM` edges SHALL be lineage records. The fold SHALL keep them apart from the node and edge sets. The qualified-name suffix SHALL be the name inside the file: the qualified name without the definition scope of the file and its `.`. File nodes and file modules SHALL have the empty suffix. The engine SHALL skip a pairing when a key matches more than one candidate. The engine SHALL detect renames with pinned settings that do not depend on user git config.

#### Scenario: File rename with the same body (AC-10)
- **WHEN** a commit renames `a.py` to `b.py` with no content change
- **THEN** the next delta has, for the File node, one `remove_node`, one `add_node`, and one `RENAMED_FROM` edge
- **AND** each definition in the file has its own triple

#### Scenario: Rename from a barrel file
- **WHEN** a commit renames `src/index.ts` to `src/app.ts`, and the file holds the class `index` with the method `m`
- **THEN** the delta has one `RENAMED_FROM` edge from the new node of `m` to the old node of `m`

### Requirement: Fold equals full index
The fold of the delta chain of a tagged commit SHALL equal the full index of that commit, compared as sorted node sets, sorted edge sets, and sorted dependency sets. Lineage records SHALL be excluded from the comparison.

#### Scenario: Fold check (AC-5)
- **WHEN** a test folds every delta along the chain of `<sha>` and runs `giraph index --rev <sha>`
- **THEN** both give equal sorted node, edge, and dependency sets

### Requirement: Version flag
The binary SHALL accept `--version` and `-V` as its only argument. It SHALL print `giraph <version>` on one line to standard output and exit with status 0. The line SHALL equal the `engine` name that the delta header holds. The command SHALL NOT open a repository and SHALL NOT read the current directory, so it works outside a git repository and in a deleted directory. Any other argument together with the flag SHALL be a usage error with status 2.

#### Scenario: Version outside a repository
- **WHEN** a user runs `giraph --version` in a directory that is not a git repository
- **THEN** the output is `giraph <version>` with the package version, and the status is 0

#### Scenario: Short flag
- **WHEN** a user runs `giraph -V`
- **THEN** the output and status equal those of `giraph --version`

#### Scenario: Flag with another argument
- **WHEN** a user runs `giraph --version index`
- **THEN** the command prints the usage text and exits with status 2

#### Scenario: Deleted working directory
- **WHEN** a user runs `giraph --version` in a directory that another process removed
- **THEN** the output is `giraph <version>` and the status is 0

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

### Requirement: PHP namespaced calls
For a PHP file, a function call whose function is a namespace path (`\App\Util\helper(..)`, `App\Util\helper(..)`, `namespace\foo(..)`) SHALL record its callee as the last name of the path, the same name a bare call `helper(..)` records, unless that name is a keyword of the row. A static call `Type::method(..)` SHALL record the callee `method`, except the `Route::` forms that keep their scope.

#### Scenario: Namespaced function call
- **WHEN** `src/a.php` contains `\App\Util\helper($s);` inside `function run($s)`
- **THEN** the delta has a USAGE edge from `run` with the callee text `helper`

#### Scenario: Relative name call
- **WHEN** a PHP function calls `namespace\foo()`
- **THEN** the delta has a USAGE edge with the callee text `foo`

#### Scenario: Global function through the root namespace
- **WHEN** a PHP function calls `\count($xs)`
- **THEN** the delta has a USAGE edge with the callee text `count`, and no edge with the callee text `\count`

#### Scenario: Static call keeps its last segment
- **WHEN** a PHP function calls `\App\Mem::make()` and `Route::get('/')`
- **THEN** the delta has USAGE edges with the callee texts `make` and `Route::get`

### Requirement: Perl package calls
For a Perl file, a function call whose function is a package path (`Util::helper(..)`, `Foo::Bar::baz ..`) SHALL record its callee as the text after the last `::`, the same name a bare call `helper(..)` records, unless that name is a keyword of the row. A method call whose method is a package path (`$self->SUPER::init(..)`, `$o->Pkg::m()`) SHALL record the callee `init` and `m`, unless that name is a keyword of the row (`SUPER::new` records nothing, as `Foo->new` does). A code reference `\&Pkg::name` passed as a call argument SHALL record a USAGE of `name`.

#### Scenario: Package call
- **WHEN** `lib/a.pl` contains `Util::helper($x);` inside `sub run`
- **THEN** the delta has a USAGE edge from `run` with the callee text `helper`

#### Scenario: Qualified method call
- **WHEN** a Perl sub contains `$self->SUPER::init(@_)`
- **THEN** the delta has a USAGE edge from that sub with the callee text `init`

#### Scenario: Code reference as a value
- **WHEN** a Perl sub contains `apply(\&Util::cmp, @xs)`
- **THEN** the delta has a USAGE edge from that sub with the name `cmp`, and no edge with the name `Util::cmp`

#### Scenario: Method call is unchanged
- **WHEN** a Perl sub calls `Foo::Bar->make()`
- **THEN** the delta has a USAGE edge with the callee text `make`

### Requirement: Signature type references
For a file of the `rust`, `rustai`, `typescript`, `tsx`, or `python` row, and for a TypeScript block of an `html`, `vue`, `svelte`, or `astro` file, the engine SHALL record one `TYPE_REF` edge from the node of a def to the name of each type that the type positions of the def name. The type positions SHALL be: the parameter types, the return type, the bounds of the type parameters, and the `where` clause of a Rust function or method; the type of a Rust named field; the field types of a Rust tuple struct and of each variant of a Rust enum, from the Class node; the target of a Rust type alias; the target and the type-parameter constraints and defaults of a TypeScript type alias; the parameter types, the return type, and the constraints and defaults of the type parameters of a TypeScript function or method, and the declared type of the class field that holds it; the member, call, construct, and index signature types of a TypeScript interface, and the property, abstract method, and index signature types of a TypeScript class, from the Class node; the parameter annotations and the return annotation of a Python function or method; and the annotations of the direct attribute statements of a Python class body, from the Class node. A `TYPE_REF` edge SHALL always have a name target. The name SHALL be the last segment of a Rust path type, the full dotted text of a TypeScript nested type or a Python attribute, and the content of a Python string annotation that is a dotted identifier. A Python annotation SHALL give names only from type-like expressions: the arguments of `Literal` SHALL give no name, `Annotated` SHALL give the names of its first argument only, and a call SHALL give no name. A Rust `Self` in a def inside an `impl` block SHALL give the name of the impl type without generic arguments, and a `Self` in a struct, enum, or union SHALL give the name of that item. The engine SHALL record no `TYPE_REF` edge for a primitive type, a type parameter of the def or of an enclosing item, a Rust associated type (`Self::Err`, `T::Item`, `T::A::B`, `<T as Tr>::Assoc`), a type parameter of a TypeScript member within that member, the name of a Rust associated-type binding (`Item` in `Iterator<Item = X>`), a keyword of the row, or a name in the type-builtin list of the language, and SHALL record the arguments of a dropped generic type. Each pair of a def and a name SHALL give exactly one edge.

#### Scenario: Rust function, method, and field
- **WHEN** `src/repo.rs` defines `struct GraphRepo { root: PathBuf }`, `impl GraphRepo { fn open(p: &Path) -> Result<Self> {..} }`, `fn run(r: &crate::repo::GraphRepo, n: u32) -> Option<Vec<Out>> {..}`, and `struct Holder { repo: GraphRepo }`
- **THEN** the delta has `TYPE_REF` edges with the target name `GraphRepo` from `GraphRepo.open`, from `run`, and from the Field `Holder.repo`, and a `TYPE_REF` edge with the target name `Out` from `run`
- **AND** the delta has no `TYPE_REF` edge with the target name `u32`, `Option`, `Vec`, `Result`, or `Self`

#### Scenario: Rust generics and associated types
- **WHEN** a Rust file defines `impl<T: Store> W<T> { fn get(&self, k: T::Key, e: Self::Err) -> T where T: Cache {..} }`
- **THEN** the delta has exactly one `TYPE_REF` edge from `W.get`, with the target name `Cache`

#### Scenario: TypeScript interface and function
- **WHEN** `src/a.ts` defines `interface Shape { area: Area; scale(f: Factor): Shape }` and `function draw<T extends Canvas>(s: ns.Shape, p: Promise<Pen[]>, c: string): T | Frame {}`
- **THEN** the delta has `TYPE_REF` edges from `Shape` with the target names `Area`, `Factor`, and `Shape`, and from `draw` with the target names `Canvas`, `ns.Shape`, `Pen`, and `Frame`

#### Scenario: Python annotations
- **WHEN** `a.py` defines `class C:` with the body `x: Field = 1` and `def m(self, z: 'Zed') -> Optional[mod.Ret]: ...`
- **THEN** the delta has a `TYPE_REF` edge from `C` with the target name `Field`, and `TYPE_REF` edges from `C.m` with the target names `Zed` and `mod.Ret`
- **AND** the delta has no `TYPE_REF` edge with the target name `Optional`

#### Scenario: Python Literal and Annotated
- **WHEN** `a.py` defines `def f(m: typing.Literal["fast"], s: Annotated[Session, Depends(get_db)]) -> None: ...`
- **THEN** the delta has exactly one `TYPE_REF` edge from `f`, with the target name `Session`

#### Scenario: Rows without the hook
- **WHEN** a JavaScript file defines `function f(a) { return a; }` and an ArkTS file defines `function g(a: Foo): Bar {}`
- **THEN** the delta has no `TYPE_REF` edge

#### Scenario: TypeScript block of a host file
- **WHEN** `App.vue` holds `<script lang="ts">function load(r: Repo): Page { return r.page(); }</script>`
- **THEN** the delta has `TYPE_REF` edges from `load` with the target names `Repo` and `Page`

### Requirement: Rust method call callees
For a Rust file, a method call whose receiver is not a name chain SHALL record its callee as the method name. When the receiver is not a name chain, a method name that is a keyword of the row SHALL record no callee. A call on a name chain, such as `file.write(x)`, keeps its chain as the callee. A name chain is an identifier, `self`, a path whose parts are only names (`Foo::BAR`, `crate::a::X`), or a field access on a name chain. A method call on a name chain SHALL record the chain and the method name joined by `.`, with no white space. A turbofish on the method SHALL not change the callee. No Rust callee SHALL hold `(`, `[`, `"`, `!`, `?`, or white space.

#### Scenario: Method chain on a call result
- **WHEN** a Rust function `run` contains `String::from_utf8_lossy(&out.stdout).trim().to_owned()`
- **THEN** the delta has USAGE edges from `run` with the callee texts `from_utf8_lossy`, `trim`, and `to_owned`
- **AND** no USAGE edge from `run` has a `to_name` that holds `(`

#### Scenario: Method call on a name chain
- **WHEN** a Rust function contains `self.entries.clear()`, and `f.defs` and `.iter()` on two lines
- **THEN** the delta has USAGE edges with the callee texts `self.entries.clear` and `f.defs.iter`

#### Scenario: Method call on another receiver
- **WHEN** a Rust function contains `xs[0].len()`, `x.await.poll()`, `<T as Tr>::X.q()`, and `xs.iter().collect::<Vec<_>>()`
- **THEN** the delta has USAGE edges with the callee texts `len`, `poll`, `q`, and `collect`

#### Scenario: Keyword method on a call result
- **WHEN** a Rust function contains `OpenOptions::new().write(true).open(p)`
- **THEN** the delta has USAGE edges with the callee texts `new` and `open`
- **AND** the delta has no USAGE edge for `write`, because `write` is a keyword of the Rust row

### Requirement: Definition scope
The engine SHALL expose one function that gives the definition scope of a file. The definition scope SHALL be the qualified-name prefix of the top-level definitions of the file. The input SHALL be the path and the module qualified name of the file. For a language whose module is its folder (`module_is_dir`), the definition scope SHALL be the module qualified name. For another language, let S be the last segment of the path without its extension, by the rule of the module qualified name. A package segment SHALL be `__init__` or `index`. When S is a package segment and the module qualified name ends with `.` and S, the definition scope SHALL be the module qualified name without that end. When S is a package segment and the module qualified name is S, the definition scope SHALL be empty. In all other cases the definition scope SHALL be the module qualified name. The qualified-name builder of the extractor and the resolver SHALL use this rule. A plugin SHALL tell the engine whether its module is its folder. A plugin that does not tell SHALL count as a plugin whose module is not its folder.

#### Scenario: Python package module
- **WHEN** the path is `pkg/__init__.py` and the module qualified name is `pkg.__init__`
- **THEN** the definition scope is `pkg`

#### Scenario: TypeScript barrel module
- **WHEN** the path is `src/index.ts` and the module qualified name is `t.src.index`
- **THEN** the definition scope is `t.src`

#### Scenario: Go folder named index
- **WHEN** the path is `pkg/index/index.go` and the module qualified name is `pkg.index`
- **THEN** the definition scope is `pkg.index`

#### Scenario: Declaration file
- **WHEN** the path is `src/index.d.ts` and the module qualified name is `t.src.index.d`
- **THEN** the definition scope is `t.src.index.d`

#### Scenario: Builder and scope agree
- **WHEN** the extractor builds the qualified name of a top-level definition `n` of any file
- **THEN** the qualified name is the definition scope of the file, a `.`, and `n`, or `n` when the definition scope is empty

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

### Requirement: Schema nodes
The engine SHALL emit a `Table` node for each `CREATE TABLE` statement and a `View` node for each `CREATE VIEW` or `CREATE MATERIALIZED VIEW` statement of a SQL file. The Module node of the file SHALL `DEFINES` each such node. Each `REFERENCES t` clause inside a `CREATE TABLE` statement, at column level or in a `FOREIGN KEY` constraint, SHALL give one `REFERENCES` edge from its table. The edge SHALL target the `Table` node of `t` when the same file has exactly one `CREATE TABLE` statement with the name `t`, else the edge SHALL have `to_name` `t`. The name of `t` SHALL be its last identifier, without a schema. A `FROM` or `JOIN` relation of a view SHALL give a `USAGE` edge from the `View` node to the name of the relation. SQL SHALL stay an opt-in language of the `all-languages` build feature.

#### Scenario: Foreign key
- **WHEN** `schema.sql` creates the tables `customers` and `orders`, and `orders` has a foreign key to `customers`
- **THEN** the delta has two `Table` nodes and a `REFERENCES` edge from `orders` to the node `customers`

#### Scenario: Foreign key to a table of another file
- **WHEN** `002_orders.sql` creates `orders` with `REFERENCES app.customers(id)`, and `001_customers.sql` creates `customers`
- **THEN** the `REFERENCES` edge from `orders` has `to_name` `customers`

#### Scenario: Two tables with one name in one file
- **WHEN** `schema.sql` creates `app.customers` and `billing.customers`, and `orders` has `REFERENCES app.customers(id)`
- **THEN** the `REFERENCES` edge from `orders` has `to_name` `customers`

#### Scenario: View reads a table
- **WHEN** `views.sql` creates the view `open_orders` with `SELECT * FROM orders`
- **THEN** the delta has a `USAGE` edge from the `View` node `open_orders` with `to_name` `orders`

### Requirement: Package nodes
The engine SHALL read `Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, and `pom.xml`. A manifest that names a package SHALL give one `Package` node with that name as its name and its qualified name, and the Module node of the manifest file SHALL `DEFINES` it. A manifest without a package name SHALL give no `Package` node. Each distinct package key of a dependency SHALL give one `DEPENDS_ON` edge from the `Package` node, named by the first spelling of that key in source order. When the tree domain has exactly one `Package` node of the same ecosystem whose package key equals the key of the dependency, and that node is not the depending package, the edge SHALL target it. Otherwise the edge SHALL have `to_name` set to the dependency name. The package key of a Python name SHALL be its normal form of PEP 503 (Python Enhancement Proposal 503). The package key of a name of another ecosystem SHALL be the name as written. In `pom.xml`, the engine SHALL replace `${project.groupId}`, `${groupId}`, and `${project.parent.groupId}` with the matching `groupId` of the same file before it builds a key. A change of any manifest file SHALL rebuild the partition of every manifest file, so that the fold equals a full index.

#### Scenario: Workspace crate
- **WHEN** a Cargo workspace has the crates `app` and `core`, and `app` depends on `core` and on `serde`
- **THEN** the delta has a `DEPENDS_ON` edge from `app` to the node `core`, and a `DEPENDS_ON` edge from `app` with `to_name` `serde`

#### Scenario: Two packages with one name
- **WHEN** the tree has two `package.json` files with the name `fixture`, and a third package depends on `fixture`
- **THEN** the `DEPENDS_ON` edge of the third package has `to_name` `fixture`

#### Scenario: Self-named dependency beside a second package of that name
- **WHEN** the package `core` of `a/package.json` depends on `core`, and `b/package.json` also has the name `core`
- **THEN** the `DEPENDS_ON` edge of `a/package.json` has `to_name` `core`

#### Scenario: Two spellings of one Python dependency
- **WHEN** `pyproject.toml` lists `Foo_Bar` and then `foo-bar` as dependencies
- **THEN** the delta has one `DEPENDS_ON` edge for the key `foo-bar`, with `to_name` `Foo_Bar` when it has no node target

#### Scenario: Maven sibling module
- **WHEN** the module `com.acme:app` of a multi-module Maven project depends on `${project.groupId}:core`, and the tree has the module `com.acme:core`
- **THEN** the `DEPENDS_ON` edge of `com.acme:app` targets the node `com.acme:core`

#### Scenario: Workspace root without a package
- **WHEN** the root `Cargo.toml` has a `[workspace]` table and no `[package]` table
- **THEN** the delta has no `Package` node for the root `Cargo.toml`

### Requirement: New kinds change the fingerprint
Adding the kinds `Table`, `View`, `Package`, `REFERENCES`, and `DEPENDS_ON` SHALL change the engine fingerprint. The fold of all deltas along the history of a commit SHALL equal a full index of that commit with the new kinds.

#### Scenario: Fold after a new dependency
- **WHEN** a commit adds a dependency to `Cargo.toml`
- **THEN** the fold at that commit equals `giraph index` of that commit

#### Scenario: Fold after a new workspace package
- **WHEN** `app/Cargo.toml` depends on `core`, and a commit adds `core/Cargo.toml` with the package `core`
- **THEN** the delta of that commit replaces the edge with `to_name` `core` by an edge to the node `core`
- **AND** the fold at that commit equals `giraph index` of that commit

### Requirement: Exclude file
When the indexed tree has a file `.giraphignore` at its root, the engine SHALL read patterns from it in the gitignore syntax. A `{` or a `}` in a pattern SHALL be a literal character, as in git, which has no `{a,b}` alternation. A path that the patterns exclude SHALL be outside the tree domain. A path SHALL be excluded when the patterns exclude the path or one of its parent folders, so a `!` pattern SHALL NOT re-include a file of an excluded folder, as in git. The match SHALL be case-sensitive on every host. The engine SHALL ignore a leading UTF-8 byte order mark of `.giraphignore`, as git does. The engine SHALL read `.giraphignore` only from the tree that it indexes, and only at the root of that tree. A Folder node SHALL exist only for an ancestor of an indexed file. The engine fingerprint SHALL NOT depend on the content of `.giraphignore`. The exclude rule SHALL be one engine pass of the fingerprint.

#### Scenario: Excluded folder
- **WHEN** `.giraphignore` holds `vendor/` and the tree has `vendor/lib.py` and `src/app.py`
- **THEN** the delta has nodes for `src/app.py` and no node with a file under `vendor/`
- **AND** the delta has no Folder node `vendor`

#### Scenario: Re-included file
- **WHEN** `.giraphignore` holds `gen/*` and `!gen/api.py`
- **THEN** the delta has nodes for `gen/api.py` and no node for other files under `gen/`

#### Scenario: File of an excluded folder
- **WHEN** `.giraphignore` holds `gen/` and `!gen/api.py`
- **THEN** the delta has no node with a file under `gen/`

#### Scenario: Byte order mark
- **WHEN** `.giraphignore` starts with a UTF-8 byte order mark followed by `vendor/`
- **THEN** the delta has no node with a file under `vendor/`

#### Scenario: Braces are literal characters
- **WHEN** `.giraphignore` holds `*.{js,ts}` and the tree has `a.js` and `x.{js,ts}`
- **THEN** the engine excludes `x.{js,ts}` and does not exclude `a.js`

#### Scenario: Exclude file below the root
- **WHEN** `src/.giraphignore` holds `*.py` and the tree has `src/app.py`
- **THEN** the delta has nodes for `src/app.py`

### Requirement: Domain change by commit
When a commit changes `.giraphignore`, the delta of that commit SHALL remove the nodes of each newly excluded path and SHALL add the nodes of each newly included path. The delta SHALL also re-resolve each file whose resolution probed such a path. The fold at that commit SHALL equal a full index of that commit.

#### Scenario: Commit that only edits the exclude file
- **WHEN** a commit adds the line `tests/` to `.giraphignore` and changes no other file
- **THEN** the delta removes every node with a file under `tests/`
- **AND** the fold at that commit equals `giraph index` of that commit

#### Scenario: Excluded import target
- **WHEN** `app.py` imports `lib.util`, and a commit adds `lib/` to `.giraphignore`
- **THEN** the `IMPORTS` edge of `app.py` in the fold at that commit has `to_name` `lib.util`
- **AND** the fold at that commit equals `giraph index` of that commit

### Requirement: Section nodes
The Markdown and RST rows SHALL emit one `Section` node per heading with a name. The name of a section SHALL be its heading text. The qualified name of a section inside its file SHALL be the names of its parent headings and its own name, each with whitespace runs replaced by `-`, joined by `.`. The level of a Markdown heading SHALL be its ATX or setext level. The level of an RST heading SHALL be the order of the first appearance of its adornment style in the file. The span SHALL run from the heading line to the line before the next named heading of the same or a higher level, or to the last line of the file. A heading with an empty name SHALL give no section, SHALL end no span, and SHALL be no parent. Two sections with one qualified name SHALL stay two nodes, in document order. A section SHALL `CONTAINS` each direct sub-section. The Module node of the file SHALL `DEFINES` each top-level section.

#### Scenario: Nested headings
- **WHEN** `README.md` has the heading `## Install` and below it `### With uv`
- **THEN** the delta has the `Section` nodes `Install` and `With uv`, with the qualified names inside the file `Install` and `Install.With-uv`, and a `CONTAINS` edge from the first to the second

#### Scenario: Repeated heading
- **WHEN** a Markdown file has two `## Usage` headings below one `# Tool` heading
- **THEN** the delta has two `Section` nodes named `Usage`

#### Scenario: Empty heading
- **WHEN** a Markdown file has `# A`, then `## B`, then an empty `#` heading, then `### C`
- **THEN** the delta has no `Section` node for the empty heading, the span of `B` runs past the empty heading, and `B` `CONTAINS` `C`

### Requirement: Rationale notes
The engine SHALL scan the comment nodes of each file for the markers `NOTE:`, `WHY:`, `SAFETY:`, and `HACK:` at the start of a comment line, after the comment opener, and for `ADR-` followed by digits anywhere in a comment. A comment node SHALL be a node that the grammar marks as an extra and whose kind contains `comment`. A comment group SHALL be a run of comment nodes on adjacent lines, each at the start of its line, or one comment that does not start its line. Each comment group SHALL give at most one `Note` node per marker name. The name of a note SHALL be the marker without its colon, or the whole `ADR-` reference. The span of a note SHALL be the span of its comment group. The engine SHALL NOT treat `TODO:` as a marker. An `ANNOTATES` edge SHALL go from the note to one target definition, by the first rule that gives one:
1. When the comment group starts its line, and the next statement starts on the line after the group, the definition that begins that statement, after attributes, decorators, and annotations. A definition nested inside that statement SHALL NOT be a target of this rule. A blank line between the group and the next statement SHALL disable this rule. A Rust inner doc comment (`//!`, `/*!`) SHALL NOT use this rule.
2. The innermost definition whose span holds the comment group.

When neither rule gives a definition, the note SHALL have no `ANNOTATES` edge. The Module node of the file SHALL `DEFINES` each note. The node SHALL NOT store the comment text.

#### Scenario: Safety comment
- **WHEN** a Rust function `read_raw` has the comment `// SAFETY: the buffer outlives the call` on its own line inside its body
- **THEN** the delta has a `Note` node `SAFETY` and an `ANNOTATES` edge to `read_raw`

#### Scenario: Multi-line safety comment
- **WHEN** a Rust function body has three adjacent `//` lines, the first of which starts with `// SAFETY:`
- **THEN** the delta has one `Note` node `SAFETY` whose span covers all three lines

#### Scenario: Comment above a statement that holds a definition
- **WHEN** the comment `// NOTE: generated` is on the line above a multi-line `impl Foo` block, and the block holds the method `a` on a later line
- **THEN** the `ANNOTATES` edge of the note does not go to `a`

#### Scenario: Comment above a function
- **WHEN** the comment `# WHY: retries hide flaky disks` is on the line above `def fetch`
- **THEN** the `ANNOTATES` edge of the note goes to `fetch`

#### Scenario: Comment above a method
- **WHEN** a Python class `Store` has the comment `# NOTE: callers hold the lock` on the line above its method `put`
- **THEN** the `ANNOTATES` edge of the note goes to `put`, not to `Store`

#### Scenario: File header note
- **WHEN** a file starts with `// NOTE: a`, then a blank line, then `// WHY: b` on the line above `fn f`
- **THEN** the `NOTE` note has no `ANNOTATES` edge, and the `WHY` note `ANNOTATES` `f`

#### Scenario: Inner doc comment
- **WHEN** a Rust file starts with `//! NOTE: module rationale` on the line above `fn f`
- **THEN** the note has no `ANNOTATES` edge

#### Scenario: Task marker
- **WHEN** a function has the comment `// TODO: remove this`
- **THEN** the delta has no `Note` node for that comment

### Requirement: Section and note kinds change the fingerprint
Adding `Section`, `Note`, and `ANNOTATES` SHALL change the engine fingerprint. The fold of all deltas along the history of a commit SHALL equal a full index of that commit with the new kinds.

#### Scenario: Fold after an edit of a comment
- **WHEN** a commit adds a `NOTE:` comment to a function
- **THEN** the fold at that commit equals `giraph index` of that commit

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

### Requirement: Go method names
For a file of the `go` or `templ` row, the qualified name of a method SHALL be the qualified name of its receiver type, then `.`, then the method name. The receiver type name SHALL have no pointer star, no parentheses, and no type parameters. The receiver type segment SHALL come after the definition scope of the file. Two methods of one name on different receiver types SHALL be two nodes. A call inside a method SHALL give an edge from the node of that method.

#### Scenario: One method name on two types
- **WHEN** `util/util.go` defines `func (w *Widget) Bump() int` and `func (b *Box) Bump() int`
- **THEN** the delta has two Method nodes with the qualified names `util.Widget.Bump` and `util.Box.Bump`
- **AND** each node has the span of its own declaration

#### Scenario: Generic receiver
- **WHEN** a Go file defines `func (s *Stack[T]) Push(v T)`
- **THEN** the qualified name of the method ends with `Stack.Push`

#### Scenario: Call inside a method
- **WHEN** `util/util.go` defines `func (w *Widget) Grow() int { return w.Bump() }`
- **THEN** the delta has a `USAGE` edge with the callee text `w.Bump` from the Method node `util.Widget.Grow`
- **AND** the Module node of the file is not the source of that edge

### Requirement: TypeScript overload sets
For a file of the `typescript`, `tsx`, or `arkts` row, the overload signatures of one function name in one scope and the implementation of that name SHALL give one node. The scope SHALL be a module, a namespace, or an ambient block; an `export` and a `declare` keyword SHALL NOT split a set. The node SHALL have the signature of the implementation, or the signature of the first overload when the set has no implementation. The node SHALL start at the first line of the set and SHALL have the union of the spans. The body hash of the node SHALL cover the text of the whole set. The node SHALL have the type references of every member of the set. A call whose callee resolves to that name SHALL give a `CALLS` edge to that node.

#### Scenario: Overloaded function
- **WHEN** `util.ts` declares `export function over(a: number): number;`, `export function over(a: string): string;`, and `export function over(a: any): any { return a; }`
- **THEN** the delta has one Function node with the name `over`, and its span covers the three declarations

#### Scenario: Call of an overloaded function
- **WHEN** `main.ts` contains `import { over } from "./util"` and a function of `main.ts` calls `over(1)`
- **THEN** the graph has a `CALLS` edge from that function to the node of `over`

#### Scenario: Type references of the overloads
- **WHEN** `util.ts` declares `function load(p: Plan): Result;`, `function load(p: string): Result;`, and `function load(p: any): any { return p; }`
- **THEN** the node of `load` has `TYPE_REF` edges with the target names `Plan` and `Result`

#### Scenario: Edit of an overload signature
- **WHEN** a commit changes only the second overload signature of `over` in `util.ts`
- **THEN** the node of `over` differs between the two commits, and `commit_changes` lists `over` in `changed`

#### Scenario: Parenthesised receiver
- **WHEN** `util/util.go` defines `func (w (*Widget)) Same() {}` and `func (b (*Box)) Same() {}`
- **THEN** the delta has two Method nodes with the qualified names `util.Widget.Same` and `util.Box.Same`

#### Scenario: Ambient set
- **WHEN** `types.d.ts` declares `declare function dd(a: number): void;` and `declare function dd(a: string): void;`
- **THEN** the delta has one Function node with the name `dd`

### Requirement: Data rows
Each language plugin SHALL say if it is a data row. One table in `gg-extract`, keyed by row name, SHALL list the data rows. The table SHALL hold `json`, `json5`, `yaml`, `toml`, `ini`, `csv`, `xml`, `properties`, `dotenv`, `markdown`, `rst`, `po`, `kdl`, `ron`, `requirements`, `gitignore`, `gitattributes`, `sshconfig`, `diff`, `bibtex`, `hyprlang`, and `kconfig`. Each name of the table SHALL be a row of the registry. The value SHALL NOT enter the engine fingerprint.

#### Scenario: JSON and Python
- **WHEN** a caller asks if the plugin of `a.json` and the plugin of `a.py` are data rows
- **THEN** the answer is yes for `a.json` and no for `a.py`

#### Scenario: Row with embedded code
- **WHEN** a caller asks if the plugin of `comp.vue` is a data row
- **THEN** the answer is no

### Requirement: Language families
Each language plugin SHALL name one language family. One table in `gg-extract`, keyed by row name, SHALL hold the families. A row that is not in the table SHALL be its own family, with the name of the plugin. The table SHALL give these families: `c` for `c`, `cpp`, and `cuda`; `ecmascript` for `javascript`, `typescript`, `tsx`, `arkts`, `vue`, `svelte`, `astro`, `html`, and `qml`; `jvm` for `java`, `kotlin`, `scala`, and `groovy`; `dotnet` for `csharp` and `fsharp`; `shader` for `glsl`, `hlsl`, `slang`, and `wgsl`; `rust` for `rust` and `rustai`; `go` for `go` and `templ`; `php` for `php` and `blade`; `lua` for `lua`, `luau`, `teal`, and `fennel`; `beam` for `erlang`, `elixir`, and `gleam`; `cfml` for `cfml` and `cfscript`; `objectscript` for `objectscript_routine` and `objectscript_udl`; and `verilog` for `verilog` and `systemverilog`. Each name of the table SHALL be a row of the registry of a build with the feature `all-languages`. The family SHALL NOT enter the engine fingerprint.

#### Scenario: Family of a path
- **WHEN** a caller asks for the family of `src/a.tsx` and of `src/b.js`
- **THEN** both answers are `ecmascript`

#### Scenario: Row with no shared family
- **WHEN** a caller asks for the family of `a.py` and of `a.swift`
- **THEN** the answers are `python` and `swift`

### Requirement: Proven variable reads
For a Python file, a read of a name inside a function, a method, or a class body SHALL give a `READS` edge from the node of the nearest enclosing function, method, or class to a `Variable` node when the resolver proves that the name is exactly that one node of a module scope. A read that is a call argument SHALL count. The resolver SHALL look up the name in the enclosing scopes by the rule of "Function-scope bindings", with the class scope first for a read directly in a class body. A lambda body, or a comprehension except its first iterable, between the read and the class body SHALL skip the class scope. A lambda default SHALL be read in the context around the lambda. A class binding SHALL count only when the last line of its statement is before the read. A class binding under an `if`, a loop, a `match`, or a `with` SHALL give no edge. A name that an enclosing scope binds with a parameter or an assignment SHALL give no edge. A read that the resolver does not prove SHALL give no edge. Two reads of one variable in one function SHALL give one edge. A module-level assignment of one name SHALL prove the `Variable` node of that name. A parameter default, a decorator, and a class base SHALL be read in the scope that encloses the definition. The edge SHALL come from the node of the definition that holds the read.

#### Scenario: Read in a comparison and as an operand
- **WHEN** `r.py` defines `LIMIT = 2` at module level, `def a(n): return n < LIMIT + 1`, and `def b(f): return (f + 1) % LIMIT`
- **THEN** the delta has a `READS` edge from `a` to the Variable node `LIMIT` and one from `b` to it

#### Scenario: Read as a call argument
- **WHEN** `r.py` defines `LIMIT = 2` at module level and `def c(): return make(LIMIT)`
- **THEN** the delta has a `READS` edge from `c` to the Variable node `LIMIT`
- **AND** the delta has a `USAGE` edge from `c` with the name `LIMIT`

#### Scenario: Read through an import
- **WHEN** `c.py` defines `LIMIT = 2`, `d.py` contains `from c import LIMIT` at module level, and a function of `d.py` reads `LIMIT`
- **THEN** the graph has a `READS` edge from that function to the Variable node `LIMIT` of `c.py`

#### Scenario: Local name of the same spelling
- **WHEN** `r.py` defines `LIMIT = 2` at module level and `def c(): LIMIT = 5; return LIMIT`
- **THEN** the delta has no `READS` edge from `c`

#### Scenario: Class attribute of the same spelling
- **WHEN** `r.py` defines `LIMIT = 2` at module level and `class K:` with the body `LIMIT = 5` and `x = LIMIT`
- **THEN** the delta has no `READS` edge from `K`

#### Scenario: Two reads in one function
- **WHEN** a function reads `LIMIT` on two lines
- **THEN** the delta has exactly one `READS` edge from that function to `LIMIT`

#### Scenario: Parameter default and a local import of the same name
- **WHEN** `q.py` defines `LIMIT = 1` at module level and `def f(n=LIMIT):` with the body `from c import LIMIT`
- **THEN** the delta has a `READS` edge from `f` to the Variable node `LIMIT` of `q.py`, and none to `c.LIMIT`

#### Scenario: Class base and a class-body import
- **WHEN** `q.py` defines `class KB(CX):` with the body `from c import CX`, and the module defines no `CX`
- **THEN** the delta has no `READS` edge from `KB`

#### Scenario: Lambda in a comprehension
- **WHEN** `q.py` defines `LIMIT = 1` at module level and `def f(): return [lambda: LIMIT for LIMIT in range(3)]`
- **THEN** the delta has no `READS` edge from `f`

#### Scenario: Property setter
- **WHEN** a class defines a property getter `v` and a setter `v` that reads `OTHER`
- **THEN** the `READS` edge to `OTHER` comes from the node of the setter

#### Scenario: Lambda in a class body
- **WHEN** `r.py` defines `V = 0` at module level and `class C:` with the body `from m import V` and `f = lambda: V`
- **THEN** the delta has a `READS` edge from `C` to the Variable node `V` of `r.py`, and none to `m.V`

#### Scenario: Class binding after the read
- **WHEN** `r.py` defines `LIMIT = 2` at module level and `class E:` with the body `z = LIMIT` and then `LIMIT = 3`
- **THEN** the delta has a `READS` edge from `E` to the Variable node `LIMIT` of `r.py`

#### Scenario: Conditional class import
- **WHEN** `c.py` defines `LIMIT = 10`, and `class K:` in `r.py` holds `if X:` with `from c import LIMIT`, and then `z = LIMIT`
- **THEN** the delta has no `READS` edge from `K`

### Requirement: Python class and decorated bindings
For a Python file, a top-level `class` statement SHALL bind its name to the class node, with any base list and any body. A decorator on a top-level `def` or `class` statement SHALL NOT withhold the proof of the name. A call whose callee resolves to such a name SHALL give a `CALLS` edge to the node of the definition. A call `Cls.m()` SHALL give a `CALLS` edge to the member `m` of the class when the class defines exactly one member of that name.

#### Scenario: Class with a base and an attribute
- **WHEN** `b.py` defines `class W(Base):` with a class attribute `n = 1`, and `a.py` contains `from b import W` and calls `W()`
- **THEN** the graph has a `CALLS` edge from the caller to the Class node of `W`

#### Scenario: Decorated class
- **WHEN** `b.py` defines `@dataclass class Plan:` and a function of `b.py` calls `Plan(n=1)`
- **THEN** the graph has a `CALLS` edge from that function to the Class node of `Plan`

#### Scenario: Call through the class name
- **WHEN** `b.py` defines `class W:` with a `@classmethod def make(cls)`, and `a.py` imports `W` and calls `W.make()`
- **THEN** the graph has a `CALLS` edge from the caller to the node of `W.make`

### Requirement: Function-scope bindings
For a Python file, an import statement at any depth SHALL give an `IMPORTS` edge from the Module node of the file. The resolver SHALL look up the head of a callee in the enclosing function scopes, innermost first, before the module scope. A scope that binds the name exactly one time, with a nested definition or with an import statement, SHALL give that definition or the target of that import. A scope that binds the name in any other way, or more than one time, SHALL give no proven target, and the resolver SHALL NOT look in an outer scope. A parameter, an assignment target, a loop target, a `with` or `except` target, a walrus target, a `match` capture, and a `del` target SHALL each be a binding. A name of a `global` or `nonlocal` statement SHALL NOT be a binding of that scope, unless the scope also assigns it. A call whose callee starts with a variable of an enclosing comprehension SHALL give no proven target. An import statement of an `if TYPE_CHECKING:` block, of each branch, SHALL give an `IMPORTS` edge. A call in a parameter default, a decorator, or a class base SHALL be resolved in the scope that encloses the definition. A base SHALL be resolved there too. A lambda default SHALL be resolved in the context around the lambda. A call directly in a class body SHALL see the class scope first. A lambda body, or a comprehension except its first iterable, between the call and the class body SHALL skip it. A class binding SHALL count only when the last line of its statement is before the call. When it is after the call, the module scope SHALL decide. A class binding under an `if`, a loop, a `match`, or a `with` SHALL give no proven target. A walrus target in the header of a nested definition or lambda SHALL be a binding of the enclosing scope. Two definitions with one qualified name, such as a property getter and setter, SHALL be two scopes.

#### Scenario: Import inside a function
- **WHEN** `a.py` defines `def run():` with the body `from b import f` and `f()`, and `b.py` defines `f`
- **THEN** the graph has an `IMPORTS` edge from the Module node of `a.py` to the Module node of `b.py`
- **AND** the graph has a `CALLS` edge from `run` to the node of `b.f`

#### Scenario: Alias inside a function
- **WHEN** a function contains `from b import f as g` and calls `g()`
- **THEN** the graph has a `CALLS` edge from the function to the node of `b.f`

#### Scenario: Function import differs from the module import
- **WHEN** `a.py` contains `from impl import f` at the top level, and `def run():` contains `from b import f` and `f()`
- **THEN** the graph has a `CALLS` edge from `run` to the node of `b.f` and none to `impl.f`

#### Scenario: Two imports of one name
- **WHEN** a function contains `from b import f` in one branch of an `if` and `from c import f` in the other, and calls `f()`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Assignment in the function
- **WHEN** `a.py` contains `from b import f` at the top level, and `def shadow(flag):` contains `f = None` and `return f()`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Import in an inner function
- **WHEN** `def outer():` defines a nested `def f():` and a nested `def g():` with the body `from b import f` and `f()`
- **THEN** the graph has a `CALLS` edge from `g` to the node of `b.f`

#### Scenario: Comprehension variable
- **WHEN** `a.py` contains `from b import f` at the top level and `def g(fs): return [f() for f in fs]`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Global name that the function assigns
- **WHEN** `a.py` contains `from b import f` at the top level, and `def h(g):` contains `global f`, `f = g`, and `f()`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Call in a parameter default
- **WHEN** `r.py` defines `def helper():` at the top level and `def g(a=helper()):`, whose body defines a nested `def helper():`
- **THEN** the graph has a `CALLS` edge from `g` to the node of `r.helper` and none to `r.g.helper`

#### Scenario: Call in a class body
- **WHEN** `r.py` defines `def f():` at the top level and `class C:` with a method `def f():` and the statement `y = f()`
- **THEN** the call gives a `CALLS` edge from the Module node of `r.py` to the node of `r.C.f`

#### Scenario: Property getter and setter
- **WHEN** a class defines a property getter `x` with a nested `def helper():`, and a setter `x` that calls `helper()`, and the module defines `helper`
- **THEN** the call of the setter gives a `CALLS` edge to the node of the module `helper`

#### Scenario: Base in a class body
- **WHEN** `r.py` defines `class Base:` at the top level, and `class Outer:` with a nested `class Base:` and `class D(Base):`
- **THEN** the graph has an `INHERITS` edge from `D` to the node of `r.Outer.Base`

#### Scenario: Class binding after the call
- **WHEN** `r.py` defines `def q():` at the top level and `class E:` with the statement `y = q()` and then a method `def q():`
- **THEN** the call gives a `CALLS` edge to the node of the module `q`

#### Scenario: Default in a multi-line method header
- **WHEN** `r.py` defines `def r():` at the top level and `class H:` with a method `def r(self,` whose next line holds `a=r()):`
- **THEN** the call gives a `CALLS` edge to the node of the module `r`

#### Scenario: Conditional class import
- **WHEN** `class K:` holds `if not X:` with `from m import t`, and then `b = t()`, and `m.py` and the module define `t`
- **THEN** the call gives a `USAGE` edge with the callee text `t`

#### Scenario: Imports of a type-checking block
- **WHEN** `a.py` contains `if TYPE_CHECKING:` with `from x import A`, and an `else:` branch with `from y import A`, and the tree has `x.py` and `y.py`
- **THEN** the graph has `IMPORTS` edges from the Module node of `a.py` to the Module nodes of `x.py` and `y.py`

### Requirement: Receiver calls inside a class
For a Python file, a receiver call is a call `r.m()` whose direct receiver `r` is the first parameter of the nearest enclosing method of a class `C`, also from a function nested in that method. A call SHALL NOT be a receiver call when the method has a `staticmethod` decorator, when the method binds `r` a second time, or when a function between the method and the call binds `r`. A receiver call SHALL give a `CALLS` edge to the member `m` of `C` when the body of `C` binds `m` exactly one time and that binding is a method or function definition. When the body of `C` binds `m` in another way, the call SHALL give a `USAGE` edge. When the body of `C` does not bind `m`, the resolver SHALL apply the rule to the bases of `C` only if it proves every base, and SHALL give a `CALLS` edge only if the bases give exactly one distinct node. In every other case the call SHALL give a `USAGE` edge.

For a TypeScript, TSX, or JavaScript file, the same rule SHALL apply to a call `this.m()` with a direct receiver when the nearest enclosing function that is not an arrow function is an instance method of a class body, or when the call is in an instance field initializer of a class. A call `this.m()` inside an object-literal method, a `function` declaration, a `function` expression, a static method, a static field initializer, or a static block SHALL give a `USAGE` edge. A class field that is not a method definition SHALL be a binding of the class body that is not a definition. A base that the class only declares as an implementation SHALL NOT count as a base for this rule.

#### Scenario: Method of the same class
- **WHEN** a Python class `W` defines `grow` and `bump`, and `grow` calls `self.bump()`
- **THEN** the graph has a `CALLS` edge from `W.grow` to `W.bump`

#### Scenario: Method of a proven base
- **WHEN** `class D(B)` calls `self.m()`, `D` does not bind `m`, and the resolver proves `B`, which defines `m`
- **THEN** the graph has a `CALLS` edge from the caller to `B.m`

#### Scenario: Unproven base
- **WHEN** `class D(lib.Base)` calls `self.m()`, `D` does not bind `m`, and the resolver does not prove `lib.Base`
- **THEN** the call gives a `USAGE` edge with the callee text `self.m`

#### Scenario: Assignment in a class between
- **WHEN** `class A` defines `m`, `class B(A)` contains `m = staticmethod(helper)`, and a method of `class C(B)` calls `self.m()`
- **THEN** the call gives a `USAGE` edge, and the graph has no `CALLS` edge from that method to `A.m`

#### Scenario: TypeScript this
- **WHEN** a TypeScript class `W` defines `grow` and `bump`, and `grow` calls `this.bump()`
- **THEN** the graph has a `CALLS` edge from `W.grow` to `W.bump`

#### Scenario: Object-literal method
- **WHEN** the method `W.grow` of a TypeScript class contains `const o = { run() { this.bump(); } };`, and `W` defines `bump`
- **THEN** the call `this.bump()` gives a `USAGE` edge

#### Scenario: Static method with a parameter named self
- **WHEN** a Python class `P` defines `m` and `@staticmethod def st(self): self.m()`
- **THEN** the call gives a `USAGE` edge with the callee text `self.m`

#### Scenario: Nested function with its own receiver
- **WHEN** a method `def outer(self):` of a Python class contains `def helper(self): self.m()`
- **THEN** the call in `helper` gives a `USAGE` edge

#### Scenario: Receiver assigned again
- **WHEN** a method `def r(self, other):` contains `self = other` and `self.build()`
- **THEN** the call gives a `USAGE` edge

#### Scenario: Renamed first parameter
- **WHEN** a Python class `W` defines `n` and `def m(this): this.n()`
- **THEN** the graph has a `CALLS` edge from `W.m` to `W.n`

#### Scenario: Field that hides a base method
- **WHEN** a TypeScript class `Base` defines the method `m`, and `class Shadow extends Base` has the field `m = 1` and a method `run` that calls `this.m()`
- **THEN** the call gives a `USAGE` edge, and the graph has no `CALLS` edge from `Shadow.run` to `Base.m`

#### Scenario: Static method
- **WHEN** a TypeScript class `W` defines the instance method `bump` and `static s() { this.bump(); }`
- **THEN** the call gives a `USAGE` edge

#### Scenario: Interface that the class implements
- **WHEN** a TypeScript class `C extends B implements OnInit` calls `this.m()` in a method, `B` defines `m`, the resolver proves `B`, and no file defines `OnInit`
- **THEN** the graph has a `CALLS` edge from the caller to `B.m`

#### Scenario: Deep class lattice
- **WHEN** a Python class has two bases, each base has two bases, down to 16 levels, and a method calls `self.missing()`
- **THEN** the resolution ends, and the call gives a `USAGE` edge

### Requirement: Probes of a call site
A call site SHALL NOT add a probe for a callee segment unless an import statement on its binding chain names the dotted path that gives that probe. The binding chain SHALL be the import statements of the file under resolution and of each module file that the resolution reads. The resolver SHALL take the submodule step for a module value only when an import statement of the file under resolution, or of the `__init__.py` of that package, names the submodule. Every probe SHALL stay a resolution dependency of the file. A callee with a segment that holds a white space character, a bracket, `<`, `>`, a comma, `=`, a quote, or a backtick SHALL give no proven target and SHALL cause no probe.

#### Scenario: Call chain on an external module
- **WHEN** `a.py` contains `import numpy as np` and calls `np.array(n, dtype=np.float32).copy()`, and the tree has no `numpy` directory
- **THEN** the resolution dependencies of `a.py` are the candidate paths of the module `numpy` and the manifest `pyproject.toml`
- **AND** no dependency path holds a `(` or a white space character

#### Scenario: Submodule that an import of the file names
- **WHEN** `a.py` contains `import pkg.sub` and calls `pkg.sub.f()`, and `pkg/sub.py` defines `f`
- **THEN** the graph has a `CALLS` edge from the caller to the node of `pkg.sub.f`

#### Scenario: Submodule that the package imports
- **WHEN** `pkg/__init__.py` contains `from .sub import h`, and `a.py` contains `import pkg` and calls `pkg.sub.h()`
- **THEN** the graph has a `CALLS` edge from the caller to the node of `h` in `pkg/sub.py`

#### Scenario: Submodule that no import names
- **WHEN** `pkg/__init__.py` is empty, `pkg/sub.py` defines `g`, and `a.py` contains `import pkg` and calls `pkg.sub.g()`
- **THEN** the call gives a `USAGE` edge, and `a.py` has no resolution dependency on `pkg/sub.py`

#### Scenario: Package that imports its own submodule
- **WHEN** `pkg/__init__.py` contains `from . import sub`, `pkg/sub.py` defines `g`, and `a.py` contains `from pkg import sub` and calls `sub.g()`
- **THEN** the graph has a `CALLS` edge from the caller to the node of `g` in `pkg/sub.py`

#### Scenario: Re-export target changes
- **WHEN** `a.py` contains `from b import f` and calls `f()`, `b.py` contains `from impl import f`, and a later commit deletes `impl.py`
- **THEN** the delta of that commit replaces the partition of `a.py`
- **AND** the fold at that commit equals a full index of that commit

#### Scenario: Method call on a call result
- **WHEN** `a.py` contains `from util import update`, and a function calls `d.items().update()`
- **THEN** the graph has no `CALLS` edge from that function to the node of `util.update`

### Requirement: JavaScript resolution
The TypeScript resolver SHALL resolve the files of the `javascript` row by the rules it applies to TypeScript files. For a file of the `javascript`, `typescript`, or `tsx` row, a top-level variable whose value is a `require` call with exactly one argument that is a string literal SHALL bind the module for an identifier, and SHALL bind each shorthand property and each renamed property of an object pattern to the export of that name. A `require` variable inside a function or a block SHALL bind no name of the module scope, and a call of a name that it binds SHALL give no proven target. Such a variable SHALL give no `Variable` node. A name that a top-level statement declares with its own definition and that also has an import binding SHALL give no proven target. A call of a parameter of an enclosing function SHALL give no proven target. A definition with the QN of a module-level name SHALL be a proven target only when each top-level statement that declares that name has that definition as its declaring node; a call of a name that an enclosing function body, block, `catch` clause, `for` header, or named expression declares SHALL give the definition of that declaring node or no proven target.

The `javascript` row SHALL record `module.exports = { .. }`, `module.exports = f`, `module.exports.a = x`, and `exports.a = x` at the top level as exports of the module, in source order. A statement `module.exports = ..` SHALL remove each CommonJS export of an earlier statement. `exports.a = x` SHALL NOT be an export in a file that has a statement `module.exports = ..`. A file SHALL be a CommonJS file when it writes to `module.exports` or to a member of `module.exports` or `exports` at any depth, or calls `Object.assign` on one of them. In a CommonJS file, a top-level definition SHALL be an export only when a statement exports it, and an ES `export` declaration SHALL be such a statement. A call of a name that a `require` binds to a module SHALL give a `CALLS` edge to the function that the module assigns to `module.exports`, and to nothing else.

The candidates of a module path SHALL be, in this order: the path itself with a TypeScript extension; the stem with `.ts`, `.tsx`, `.d.ts`, `.mts`, `.cts`; the path itself with a JavaScript extension; the stem with `.js`, `.jsx`, `.mjs`, `.cjs`; the TypeScript `index` files of the stem; the JavaScript `index` files of the stem. For an importer of the `javascript` row, the list SHALL hold no `.d.ts` candidate. A specifier that resolves to a file without the JavaScript candidates SHALL keep its target. A specifier that resolved to a directory index MAY resolve to a JavaScript file of the same stem.

#### Scenario: Named require
- **WHEN** `util.js` contains `function helper(x) { return x; }` and `module.exports = { helper };`, and `main.js` contains `const { helper } = require("./util");` and a function that calls `helper(2)`
- **THEN** the graph has a `CALLS` edge from that function to the node of `helper` in `util.js`
- **AND** the graph has an `IMPORTS` edge from the Module node of `main.js` to the Module node of `util.js`
- **AND** `main.js` has no `Variable` node with the name `helper`

#### Scenario: Named require in a TypeScript file
- **WHEN** `main.ts` contains `const { helper } = require("./util");` and a function that calls `helper(2)`, and `util.ts` exports `helper`
- **THEN** the graph has a `CALLS` edge from that function to the node of `helper` in `util.ts`

#### Scenario: Namespace require
- **WHEN** `main.js` contains `const u = require("./util");` and a function that calls `u.helper(3)`
- **THEN** the graph has a `CALLS` edge from that function to the node of `helper` in `util.js`

#### Scenario: Whole-module require
- **WHEN** `m.js` contains `function run() {}` and `module.exports = run;`, and `main.js` contains `const f = require("./m");` and a function that calls `f()`
- **THEN** the graph has a `CALLS` edge from that function to the node of `run` in `m.js`

#### Scenario: Exports alias after a replacement
- **WHEN** `m.js` contains `exports.b = b;` and `module.exports = { a };`, and `main.js` contains `const { b } = require("./m");` and calls `b()`
- **THEN** the call gives a `USAGE` edge with the callee text `b`

#### Scenario: TypeScript imports JavaScript
- **WHEN** `a.ts` contains `import { helper } from "./util"` and calls `helper(1)`, and the tree has `util.js` and no `util.ts`
- **THEN** the graph has a `CALLS` edge from the caller to the node of `helper` in `util.js`

#### Scenario: TypeScript candidate wins
- **WHEN** the tree has `util.ts` and `util.js`, and `a.ts` imports `./util`
- **THEN** the `IMPORTS` edge of `a.ts` goes to the Module node of `util.ts`

#### Scenario: JavaScript extension in a TypeScript import
- **WHEN** the tree has `util.ts` and `util.js`, and `a.ts` contains `import { helper } from "./util.js"`
- **THEN** the `IMPORTS` edge of `a.ts` goes to the Module node of `util.ts`

#### Scenario: Object-literal method with an imported namesake
- **WHEN** `wrap.js` contains `const { log } = require('./logger');` and `module.exports = { log(msg) { log(msg); } };`
- **THEN** the graph has no `CALLS` edge from the method `log` to itself

#### Scenario: Require inside a function
- **WHEN** `a.js` defines `function f() {}` and `function g() { const { f } = require('./b'); f(); }`
- **THEN** the call `f()` in `g` gives a `USAGE` edge

#### Scenario: CommonJS export in a branch
- **WHEN** `native.js` defines `function nat() {}`, `function natC() {}`, and `function natJs() {}`, and assigns `module.exports` in both branches of an `if`, and `main.js` contains `const { nat } = require('./native');` and calls `nat()`
- **THEN** the call gives a `USAGE` edge

#### Scenario: ES export in a CommonJS file
- **WHEN** `m.js` contains `export function h() {}` and `module.exports.z = h;`, and `a.js` contains `import { h } from './m'` and calls `h()`
- **THEN** the graph has a `CALLS` edge from the caller to the node of `h` in `m.js`

#### Scenario: File before a directory index
- **WHEN** the tree has `one.js` and `one/index.ts`, and `a.ts` contains `import { p } from './one'`
- **THEN** the `IMPORTS` edge of `a.ts` goes to the Module node of `one.js`

#### Scenario: Declaration file and a JavaScript importer
- **WHEN** the tree has `typed.js` and `typed.d.ts`, and `main.js` contains `const t = require('./typed');`
- **THEN** the `IMPORTS` edge of `main.js` goes to the Module node of `typed.js`

#### Scenario: Call of a parameter
- **WHEN** `a.js` defines `function f() {}` and `function h(f) { f(); }`
- **THEN** the call `f()` in `h` gives no `CALLS` edge

#### Scenario: Object-literal method and a global of the same name
- **WHEN** `a.js` or `a.ts` contains `const handlers = { fetch(u) { return u; } };` and `function go() { return fetch('x'); }`
- **THEN** the call `fetch('x')` gives no `CALLS` edge

#### Scenario: Nested function outside its scope
- **WHEN** `n.js` contains `function a() { function helper() {} helper(); }` and `function b() { helper(); }`
- **THEN** the call `helper()` in `b` gives no `CALLS` edge
- **AND** the call `helper()` in `a` gives a `CALLS` edge to the node of `helper`

#### Scenario: Object-literal method that calls its own name
- **WHEN** `n.js` contains `const api = { load(x) { return load(x); } };`
- **THEN** the graph has no `CALLS` edge from the method `load` to itself

#### Scenario: Block declaration hides a module name
- **WHEN** `b.js` defines `function f() {}` and `function g() { const f = make(); f(); }`
- **THEN** the call `f()` in `g` gives no `CALLS` edge

#### Scenario: Declaration without its own definition
- **WHEN** `a.js` contains `const h = function () {};`, `const o = { h(a) {} };`, and `function go() { h(); }`
- **THEN** the call `h()` gives no `CALLS` edge

#### Scenario: Import beside a nested definition
- **WHEN** `a.js` contains `import { h } from './d';`, `function f() { function h() {} }`, and `function g() { h(); }`, and `d.js` exports `function h() {}`
- **THEN** the call `h()` in `g` gives a `CALLS` edge to the node of `h` in `d.js`

#### Scenario: Anonymous class body
- **WHEN** `a.js` contains `const X = class { m(){ function h(){} h(); } }; const o = {h(){}};` on one line
- **THEN** the call `h()` gives no `CALLS` edge

#### Scenario: Declarator value that is a call of a named function
- **WHEN** `a.js` contains `function w() { const h = function f() { return 1; }(); h(); }`
- **THEN** the call `h()` gives no `CALLS` edge

#### Scenario: Function declaration and an assignment of one name
- **WHEN** `a.js` contains `var h = function () {};`, `function h() {}`, and `function g() { h(); }`
- **THEN** the call `h()` gives no `CALLS` edge

