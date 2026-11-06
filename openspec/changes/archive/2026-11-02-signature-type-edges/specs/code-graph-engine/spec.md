## ADDED Requirements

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

## MODIFIED Requirements

### Requirement: Full index of a committed tree
The `giraph index <path> [--rev <rev>]` command SHALL read the committed tree at `<rev>` (default `HEAD`) from git. It SHALL write one root delta in the delta format to standard output or to the file named by `-o`. The delta SHALL create File, Folder, Module, Class, Function, Method, and Variable nodes. It SHALL create DEFINES, CONTAINS, IMPORTS, CALLS, USAGE, INHERITS, IMPLEMENTS, and TYPE_REF edges where the source has those constructs. The command SHALL NOT read the working tree and SHALL NOT write to the graph repository.

#### Scenario: Python repository (AC-1)
- **WHEN** a user runs `giraph index` on a Python fixture repository that has a package folder, a class with a method and a base class, a function, a module variable, an import, a resolved call, and an unresolved call
- **THEN** the delta contains `add_node` records of kinds File, Folder, Module, Class, Function, Method, and Variable
- **AND** the delta contains `add_edge` records of kinds DEFINES, CONTAINS, IMPORTS, CALLS, USAGE, and INHERITS

#### Scenario: TypeScript repository (AC-1)
- **WHEN** a user runs `giraph index` on a TypeScript fixture repository with an interface and a class that implements it
- **THEN** the delta contains an `add_edge` record of kind IMPLEMENTS and the same node kinds as the Python scenario
