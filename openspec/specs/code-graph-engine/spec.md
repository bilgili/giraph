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

