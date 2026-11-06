## Context

The extractor (`crates/gg-extract`) turns a file into `FileFacts`. Every def goes through `defs::new_def(ctx, node, label, name, qn)`: function and method defs, Rust impl methods (`extract_rust_impl`), class defs, and the `Field` defs of `extract_class_fields`. `new_def` has the def node, the row spec, and the source. The def keeps the raw parameter text in `signature` and the raw return type text in `return_type`.

The builder (`crates/giraph/src/graph/build.rs`, `file_partition`) turns facts into one partition per file. The edge set is a `BTreeSet<Edge>`. An edge is `(kind, from, to)`, with `to` either a node id or a name. The edge has no payload field. `EdgeKind` declares its variants in the byte order of their wire names, so the derived `Ord` is the canonical order of the delta (D3 of `add-giraph-v1`). The codec writes the kind as its wire name. The SQLite index stores the kind as `TEXT`, so the index schema needs no change.

The engine fingerprint hashes the engine version, the grammar versions, and the name, extensions, and version of each plugin. When the fingerprint of the folded base differs from the fingerprint of the binary, the next delta rebuilds every partition (D7 fingerprint rule, `graph/affected.rs`).

Grammar facts (vendored versions, read from parse trees of sample sources):

- Rust (tree-sitter-rust 0.24.2): `function_item` and `function_signature_item` have the fields `parameters`, `return_type`, and `type_parameters`, and a `where_clause` child. A `parameter` has the field `type`; a `self_parameter` has none. A named type is a `type_identifier`; `Self` is a `type_identifier` with the text `Self`. A path type is a `scoped_type_identifier` with the fields `path` and `name`. Primitive types are `primitive_type` nodes. A `type_parameter` has the fields `name` and `bounds`. A `where_predicate` has the fields `left` and `bounds`. A `field_declaration` has the field `type`. A tuple struct body is an `ordered_field_declaration_list` with `type` children. An `enum_variant` body is an `ordered_field_declaration_list` or a `field_declaration_list`. A `type_item` has the field `type`.
- TypeScript and TSX (tree-sitter-typescript 0.23.2): `function_declaration`, `generator_function_declaration`, `function_expression`, `arrow_function`, `method_definition`, and `function_signature` have the fields `parameters`, `return_type`, and `type_parameters`. A `required_parameter` or `optional_parameter` has the field `type` (a `type_annotation`). A named type is a `type_identifier`; a qualified type is a `nested_type_identifier`. `string`, `number`, and the other primitives are `predefined_type` nodes. `typeof x` is a `type_query`. A `type_parameter` has the fields `name`, `constraint`, and `value`. An `interface_declaration` has a `body` of `property_signature` and `method_signature` children. A `class_declaration` body holds `public_field_definition` children with the fields `name`, `type`, and `value`. A `type_alias_declaration` has the field `value`.
- Python (vendored tree-sitter-python): a `function_definition` has the fields `parameters`, `return_type`, and `type_parameters`. A `typed_parameter` or `typed_default_parameter` has the field `type`. An annotation is a `type` node that holds an expression: an `identifier`, an `attribute`, a `generic_type` (`Optional[Foo]`), a `union_type`, a `string` (a forward reference), or `none`. A class body attribute `x: Foo = 1` is an `expression_statement` that holds an `assignment` with the field `type`.

Defs that the extractor emits today (checked on sample sources):

- Rust: a struct, an enum, a union, a trait, and a type alias are Class nodes (labels `Struct`, `Enum`, `Class`, `Interface`, `Type`). A named struct or union field is a `Field` def. A tuple struct field and an enum variant field are no def.
- TypeScript: an interface, a class, an enum, and a type alias are Class nodes. An interface member and a class property are no def. A class property that holds an arrow function is a `Method` def.
- Python: a class body attribute is no def.

## Goals / Non-Goals

**Goals:**
- One edge kind answers "which symbols take, return, or hold type `X`" through `impact`, and "which types does symbol `Y` name" through the outgoing edges of `Y`.
- One owner per rule: the language hook owns the syntax, `new_def` owns the fact, the builder owns the edge, the query owns the name match.
- Graph commit ids stay byte-identical across machines that run the same binary.
- No change to the delta record grammar, the node keys, the SQLite schema, or the resolvers.

**Non-Goals:**
- A role (parameter, return, field, bound) on the edge.
- A proven `TYPE_REF` to a node id. No resolver resolves type names in this change.
- Variables and constants with a type annotation.
- Python bounds of PEP 695 type parameters and `TypeVar` detection.
- Languages other than Rust, RustAI, TypeScript, TSX, and Python.

## Decisions

### D1. The kind `TYPE_REF`, without a role

`EdgeKind` gets the variant `TypeRef` with the wire name `TYPE_REF`. The variant goes between `RenamedFrom` and `Usage`, because `RENAMED_FROM` < `TYPE_REF` < `USAGE` in byte order. The existing test `edge_kind_ord_is_wire_byte_order` checks this. `EdgeKind::ALL` grows to nine entries, so the `kinds` enum of `impact` and the `edge_kinds` enum of `file_graph` accept the kind with no tool change.

Discarded: a role field on the edge. The edge identity is `(kind, from, to)`. A role needs a fourth key field, which changes the codec, the SQLite primary key, the store conformance suite, and the `remove_edge` records. The question "which functions take or return `X`" is one question, and the union answers it.

Discarded: four kinds (`TYPE_PARAM`, `TYPE_RETURN`, `TYPE_FIELD`, `TYPE_BOUND`). The kind enum and every tool filter grow by four, and a client that wants "all type dependencies" must name all four. A later change can split the kind if agents need the role.

### D2. The fact `Def::type_refs` and the hook `type_refs`

`Def` gets `type_refs: Vec<String>`: the type names of the def, in source order, each name once. `LangHooks` gets `type_refs: Option<fn(&ExtractCtx, Node) -> Vec<String>>`. `new_def` sets `def.type_refs` from the hook of the row, with the def node as the argument. A hook returns an empty list for a node kind that it does not read. `spec.rs` documents the hook in the shared-hooks table.

`new_def` is the one place that every def path goes through, so no call site changes. The hook reads only the type positions of the node, never a body, so the cost per def is small.

Discarded: a fact list `Vec<TypeRef { enclosing_qn, name }>` beside `usages`. The builder finds the enclosing node of a usage by QN among Function and Method keys only. A `Field` or a Class source needs the exact key of its def (kind, path, QN, signature), and only the def has it.

Discarded: parsing the `signature` and `return_type` text. The text loses the tree. Generic arguments, paths, and type parameters need the grammar.

### D3. Sources per language

The hook reads these positions. A def kind that is not in the list gets no names.

| Row | Def node | Type positions |
|---|---|---|
| `rust`, `rustai` | `function_item`, `function_signature_item` | the `type` of each `parameter`, `return_type`, the `bounds` of each `type_parameter`, the `where_clause` |
| `rust`, `rustai` | `field_declaration` (a `Field`) | `type` |
| `rust`, `rustai` | `struct_item` | the `type` children of an `ordered_field_declaration_list` body (a tuple struct) |
| `rust`, `rustai` | `enum_item` | the field types of each `enum_variant` body |
| `rust`, `rustai` | `type_item` | `type` |
| `typescript`, `tsx` | the six function node kinds | the `type` of each parameter, `return_type`, the `constraint` and `value` of each `type_parameter`, and the `type` of the `public_field_definition` whose `value` is the function |
| `typescript`, `tsx` | `interface_declaration` | the whole `body`: property, method, call, construct, and index signatures |
| `typescript`, `tsx` | `class_declaration`, `abstract_class_declaration`, `class` | the `type` of each `public_field_definition` whose `value` is not a function, and each `abstract_method_signature`, `method_signature`, and `index_signature` of the body |
| `typescript`, `tsx` | `type_alias_declaration` | the `constraint` and `value` of each `type_parameter`, and `value` |
| `python` | `function_definition` | the `type` of each `typed_parameter` and `typed_default_parameter`, `return_type` |
| `python` | `class_definition` | the `type` of each `assignment` that is a direct statement of the body |

A named Rust field is its own `Field` def, so its struct does not repeat its type. A TypeScript interface member, a TypeScript class property, a Rust tuple field, an enum variant field, and a Python class attribute have no def, so the Class node holds their types.

A Rust method reads the bounds of its own type parameters and its own `where` clause only. The bounds of an enclosing `impl<T: Store>` are not repeated on each method.

The hook sits on the Rust `HOOKS`, which RustAI reuses (its grammar keeps every Rust node name), and on `TS_HOOKS` and `TSX_HOOKS`. It does not sit on `TS_BASE`, so `javascript` does not change.

A row does not own its output when another row copies or embeds its hooks:

- `arkts` copies `TYPESCRIPT.hooks` (`..*TYPESCRIPT.hooks`). ArkTS sets `type_refs: None`, so its output does not change. Its `public_field_definition` is a `Field` def and its `struct_declaration` is a class kind, so it needs its own hook; that is a follow-up.
- `html`, `vue`, and `svelte` extract a `<script lang="ts">` block with the linked `typescript` row (`embedded.rs`), and `astro` extracts its frontmatter and scripts with it. These four rows get `TYPE_REF` edges from their TypeScript blocks, so their versions go up too (D8).

### D4. The name of a type

Each hook walks the named descendants of each type position and collects names:

- Rust: a `type_identifier` gives its text. A `scoped_type_identifier` gives its `name` field (`crate::repo::GraphRepo` gives `GraphRepo`), the same last-segment rule that Rust calls and trait names use. A `scoped_type_identifier` whose first path segment is `Self`, a type parameter, or a `bracketed_type` (`<T as Tr>::Assoc`) is an associated type (`Self::Err`, `T::Item`, `T::A::B`) and gives no name. The `name` of a `type_binding` (`Item` in `Iterator<Item = X>`) gives no name; its type does. A `macro_invocation` gives no name. `Self` in a def inside an `impl_item` gives the name of the head of the impl type node: the `type` of a `generic_type`, the `name` of a `scoped_type_identifier`, or the text of a `type_identifier`. Any other impl type (`&T`, `[T]`) gives no name. So `fn open() -> Result<Self>` in `impl GraphRepo` gives `GraphRepo`. `Self` in a struct, enum, or union (`next: Option<Box<Self>>`) gives the name of that item. `Self` in a trait gives no name. The hook replaces `Self` before the keyword drop, because `Self` is in `RUST_KEYWORDS`.
- TypeScript: a `type_identifier` gives its text. A `nested_type_identifier` gives its full text (`ns.Bar`). A `type_query` gives no name. The type parameters of a member (`map<U>(f: (x: T) => U): U`) are dropped as the type parameters of the def are.
- Python: the walk descends only into type-like nodes: `type`, `union_type`, `binary_operator`, `generic_type`, `type_parameter`, `subscript`, `list`, and `tuple`. It never descends into a `call` or another expression. An `identifier` gives its text. An `attribute` gives its full text (`mod.Baz`). A `string` gives its content when the content is a dotted identifier (`'Bar'` gives `Bar`). A `generic_type` or `subscript` whose head has the last segment `Literal` gives no name for its arguments. A head with the last segment `Annotated` gives the names of its first argument only, so `Annotated[S, Depends(get_db)]` gives `S`.

A dotted name stays dotted, as `USAGE` names do. The `impact` name rule matches `to_name` equal to the node name or ending with `.` and the node name, so `ns.Bar` reaches the node `Bar`.

A name is dropped when it is one of these:

- a type parameter of the def or of an enclosing item (`impl<T>`, `struct S<U>`, `class C<V>`, `fn f<T>`, `def g[T]`);
- a keyword of the row (`LangHooks::keywords`, the table that `USAGE` already uses; for Rust it holds `Option`, `Result`, `Vec`, `String`, `Box`, `Rc`, and `Arc`);
- a name in the type-builtin list of the language, by its last segment:
  - Rust: the collections `HashMap`, `HashSet`, `BTreeMap`, `BTreeSet`, `VecDeque`; the wrappers `Cow`, `Cell`, `RefCell`, `Mutex`, `RwLock`, `Weak`, `Pin`, `PhantomData`; the closure and marker traits `Fn`, `FnMut`, `FnOnce`, `Send`, `Sync`, `Sized`, `Unpin`; and the prelude and derive traits `Clone`, `Copy`, `Default`, `Debug`, `Drop`, `Eq`, `PartialEq`, `Ord`, `PartialOrd`, `Hash`, `From`, `Into`, `AsRef`, `AsMut`, `Iterator`, `IntoIterator`, `ToString`, `ToOwned`.
  - TypeScript: `Array`, `ReadonlyArray`, `Promise`, `PromiseLike`, `Awaited`, `Record`, `Partial`, `Required`, `Readonly`, `Pick`, `Omit`, `Exclude`, `Extract`, `NonNullable`, `ReturnType`, `Parameters`, `InstanceType`, `Map`, `Set`, `WeakMap`, `WeakSet`, `ReadonlyMap`, `ReadonlySet`, `Iterable`, `Iterator`, `IterableIterator`, `AsyncIterable`, `AsyncIterator`, `Generator`, `AsyncGenerator`, `Object`, `String`, `Number`, `Boolean`, `Symbol`, `BigInt`, `Function`.
  - Python: `int`, `float`, `complex`, `str`, `bytes`, `bytearray`, `bool`, `object`, `list`, `dict`, `set`, `frozenset`, `tuple`, `type`, `Any`, `Optional`, `Union`, `List`, `Dict`, `Set`, `FrozenSet`, `Tuple`, `Type`, `Callable`, `Iterable`, `Iterator`, `Generator`, `AsyncIterable`, `AsyncIterator`, `AsyncGenerator`, `Awaitable`, `Coroutine`, `Sequence`, `MutableSequence`, `Mapping`, `MutableMapping`, `Literal`, `Final`, `ClassVar`, `Annotated`, `TypeVar`, `Generic`, `Self`, `NoReturn`, `Never`.

Primitive types need no list: the grammars give them their own node kinds (`primitive_type`, `predefined_type`, `none`), which the walk does not collect. The arguments of a dropped generic stay: `Option<Vec<GraphRepo>>` gives `GraphRepo`.

The lists hold containers, wrappers, utility types, and marker traits. A plain-name query of these names matches every use in every module and so says nothing about one type. A repository that defines its own `Result` alias loses the `TYPE_REF` edges to it; the names stay in the `signature` and `return_type` fields.

Discarded: keep every name and let the query filter. The query cannot tell the standard `Option` from a user type by name, so the filter would need the same list. Each skipped name is one edge less per def.

### D5. The builder

In the def loop of `file_partition`, after the node of a def is added, the builder adds one `TYPE_REF` edge from the key of that def to `Target::Name(name)` for each name of `def.type_refs`. The edge belongs to the partition of its `from` node, as every edge does. Two defs that fold to one key (D2 of `add-giraph-v1`) give the union of their edges. The edge set removes duplicates.

A `TYPE_REF` edge always has a name target, also when a node with that name is in the same file. The builder has no cross-file lookup, and a resolver change is out of scope. One target shape keeps one query rule.

### D6. Delta format, determinism, and old graph repositories

- The record grammar does not change: a `TYPE_REF` edge is an `add_edge` or `remove_edge` record with `kind`, `from`, and `to_name`. The header stays at `v` 1. A binary without this change rejects such a record with `unknown edge kind`, so it fails closed and never folds a partial graph. Discarded: header `v` 2. The old binary fails closed either way, and a second version needs a reader for both values.
- The canonical order is the byte order of the wire name (D1), so the order of `TYPE_REF` records among the other records depends only on the edges. The names come from the source bytes and fixed lists. No input depends on a path outside the repository, the host, the time, or a hash order. So two machines with the same binary write byte-identical deltas and the same graph commit ids.
- The plugin versions of `rust`, `rustai`, `typescript`, `tsx`, and `python` go up by one. The fingerprint changes. The next delta of an existing graph repository rebuilds every partition by the D7 fingerprint rule and adds the `TYPE_REF` edges. The fold then equals a full index again. No re-backfill is necessary. The graph commits of old source commits keep their deltas without `TYPE_REF`; a user who wants the edges in history runs `giraph backfill` into a new graph repository.
- As for every fingerprint change, two machines on different binaries write different deltas for the same source commit. The tag rule of `graph-repo-sync` keeps the local tag. Users upgrade every machine of a shared graph repository together.
- Tags are create-only. When the old binary already tagged `HEAD`, `sync` does not tag it again after the upgrade. The view of `HEAD` then has no `TYPE_REF` edge until the next commit or the next watcher cycle, which writes a working delta against the tag with the new fingerprint (a full rebuild). `graph_status` reports `engine_match: false` in that state. `docs/mcp-server.md` and the `impact` description say so.
- The D8 version bumps are load-bearing. The fingerprint is one hash over every plugin line (`plugin.rs`), and the `build.rs` change is not fingerprinted by itself. Without the bumps, a delta after the upgrade rebuilds only the changed files, and the fold holds `TYPE_REF` edges for those files only.

### D7. Queries and tools

- `impact`: under `include_unproven`, the name-matched kinds are the kinds of the request among `USAGE`, `INHERITS`, `IMPLEMENTS`, and `TYPE_REF`, plus `USAGE` when the request names `CALLS`. An empty `kinds` matches all four. An absent `kinds` is `IMPACT_KINDS`, which holds `CALLS`, so the default call keeps `USAGE` by name.
  - So "which functions take or return `GraphRepo`" is `impact` of the node `GraphRepo` with `kinds: ["TYPE_REF"]`, `include_unproven: true`, `depth: 1`. The answer holds no `USAGE` hit: a constructor call `GraphRepo(...)` or an `isinstance(x, GraphRepo)` is no type reference.
  - Without `include_unproven` the call holds no node, as for `IMPLEMENTS` by name. The tool description says so.
  - Today `USAGE` by name is always on under `include_unproven`. The new rule drops it from a request that names neither `CALLS` nor `USAGE` (for example `kinds: ["IMPLEMENTS"]`). That removes call-name noise from the implementor and type answers, and leaves the default call and the `CALLS` calls as they are.
  - Discarded: keep `USAGE` always on. At depth 1 it adds every unresolved constructor call of the type, and at depth 2 and more the frontier holds functions and fields, so every level adds call names only.
- `file_graph`: `edge_kinds: ["TYPE_REF"]` gives the outgoing `TYPE_REF` edges of the nodes of a file. This answers "which types does `Y` name" for the defs of one file.
- `get_node`: the edge counts per kind count `TYPE_REF` with no change.
- `Strength::of(TypeRef)` is `None`, as for every kind other than `CALLS` and `USAGE`.
- The descriptions of `impact` and `file_graph` in `serve/tools.rs` and `docs/mcp-server.md` name the recipe.

### D8. Versions

`rust` 3 → 4, `rustai` 2 → 3, `typescript` 3 → 4, `tsx` 3 → 4, `python` 2 → 3, and the TypeScript hosts `html` 2 → 3, `vue` 2 → 3, `svelte` 2 → 3, `astro` 2 → 3. `arkts` (with `type_refs: None`), `javascript`, and every other row stay. The crate version stays; the release process owns it.

The codec error for an unknown edge kind names the kind (`unknown edge kind TYPE_REF`), so a newer delta read by a later binary that drops a kind says which one.

### D9. Tests

- `crates/gg-extract/tests/type_refs.rs`: one source per row with the forms of D3 and D4, compared with literal expected `(label, qn, type_refs)` rows: a Rust impl method with a path parameter, `Option<Vec<T>>`, `impl Fn(X) -> Y`, `Self::Err`, `u32`, `Result<Self>`, a `where` bound, a tuple struct, an enum with tuple and struct variants, a named field, a type alias, and a trait method that returns `Self`; a TypeScript function with a constraint, a nested type, `Promise<Baz[]>`, a union return, a class with a field, a constructor parameter property and an arrow-function field, an interface, and a type alias; a Python function with a forward reference, `Optional[mod.Baz]`, `*args` and `**kw` annotations, `Literal["a"]`, a class with annotated attributes, and a PEP 695 function. A row without the hook (JavaScript) gives empty lists.
- `crates/giraph/tests/index.rs`: a Rust fixture where `fn open() -> Result<Self>` in `impl GraphRepo`, a free function `fn run(r: &GraphRepo)`, and a field `repo: GraphRepo` give `TYPE_REF` edges with `to_name` `GraphRepo`. An `impact` fixture in the query tests: `impact` of `GraphRepo` with `kinds: ["TYPE_REF"]` and `include_unproven: true` holds the three defs at depth 1; without `include_unproven` it holds none.
- `model.rs`: the existing order test covers the new variant. `graph/tests.rs` draws edge kinds from `0..EdgeKind::ALL.len()`, not a literal `8`.
- An ArkTS file and a `.vue` file with `<script lang="ts">` pin the D3 host rule: the ArkTS defs have no names, the Vue defs have them.

## TLA+ model

The change itself is pure per-file code. D6 rests on an existing state machine: create-only tags, a full or a partial rebuild by the fingerprint rule, fail-closed decoding, and the watcher. The design review modelled it in `design.tla` with `design.cfg`. A file partition is abstracted to its content and a flag "has `TYPE_REF`"; the old binary extracts the flag false, the new binary true.

- Invariants: `FoldEqualsIndex`, `NoPartialGraph`, `WorkingEqualsIndex`, `FingerprintDeterminesGraph`, `OldFailsClosed`. Liveness: `UpgradeReachesView` (after the upgrade, the view of `HEAD` eventually has `TYPE_REF`).
- Main config (the D8 bumps, mixed old and new binaries, fair `sync` and `watch`): 3,328 distinct states, no error (TLC, re-run for this design).
- Variant `SameFP = TRUE` (no bumps): `NoPartialGraph` fails. The old binary tags a commit, one file changes, the upgrade happens, and the partial delta gives `TYPE_REF` for that file only. So the D8 bumps are load-bearing (D6).
- Variant without `watch`: `UpgradeReachesView` fails. The old binary tags `HEAD`, the upgrade happens, and the view stays without `TYPE_REF` until a commit. D6 documents this state.

## Risks / Trade-offs

- [A user type with a builtin-list name, such as a `Result` alias, gets no `TYPE_REF` edges] → The list is short and holds standard containers and wrappers. The raw text stays in `signature` and `return_type`.
- [A name target can match a same-named type of another module] → The match is unproven, as `USAGE` and the name-targeted `IMPLEMENTS` are. `impact` reads it only under `include_unproven`.
- [Rust `io::Error` and `fmt::Error` give `Error`, which matches every type named `Error`] → The last-segment rule is the Rust rule of calls and trait names. A query on a local `Error` type also lists functions that name `io::Error`.
- [TypeScript mapped-type keys (`[K in keyof T]`) and `infer U` give single-letter names] → They are rare in application signatures and match no node in practice.
- [Python `TypeVar` names (`T = TypeVar("T")`) give `TYPE_REF` edges to `T`] → `T` is also a Variable node, so `impact` of that Variable lists those defs. The edges are true references to the module variable.
- [A binary without the change cannot read the new deltas] → It fails closed with `unknown edge kind`. Users upgrade the binaries of a shared graph repository together.
- [The edges grow the deltas and the index] → The measured growth is in `measurements.md` of this change: +5.1 % root delta bytes and +4.5 % full-backfill delta bytes on this repository.
- [Some type syntax gives no name] → A TypeScript import type (`import('./x').Imp`) and a Python string annotation that is not a dotted identifier (`"Foo | None"`) give no name.
- [`Def` gains a public field] → An out-of-tree `LanguagePlugin` crate that builds a `Def` literal must add `type_refs`. The release notes say so.

## Follow-ups

- A role on `TYPE_REF` (D1), if agents need to tell parameters from returns.
- A resolver pass that proves a type name to a node, at least for a type of the same file and for a TypeScript or Python import.
- `TYPE_REF` from variables and constants with a type annotation.
- Python bounds and constraints of PEP 695 type parameters; `TypeVar` detection.
- The bounds and `where` clause of a Rust `impl` block on its methods (D3).
- An ArkTS hook (its fields are `Field` defs, its `struct_declaration` is a class kind).
- Derive the fingerprint line of a host row from the rows it embeds or copies, so a hook change of one row cannot leave a host unbumped (D3).
- A per-node outgoing-edge filter on `callees` or `get_node`, so "which types does `Y` name" needs no file read.
- The other typed languages: Go, Java, Kotlin, C#, C, C++, Swift, Scala, PHP, Dart, ArkTS, and the remaining rows with typed signatures.
