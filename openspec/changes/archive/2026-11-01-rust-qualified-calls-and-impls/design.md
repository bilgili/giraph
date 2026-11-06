## Context

`crates/gg-extract` ports the upstream extractor as a generic core plus one `LangHooks` value per language (design D4 of `add-giraph-v1`). The core reads the callee of a call in `calls::callee_from_fields`: a `function` field of kind `scoped_identifier` gives its full text; a `generic_function` (`f::<T>()`, `s.parse::<u32>()`) matches no case, so such a call records nothing. The core reads a value usage in `usages::handle_usages`: the text of the node that the `usage_site` hook accepts. The Rust `usage_site` hook accepts a `scoped_identifier` that is a direct argument and rejects its `identifier` children.

The graph builder (`graph::build::file_partition`) owns every edge. It joins a Method to its Class node by `NodeKey::new(Kind::Class, path, parent_qn, "")` in the same file. A base of a Class def gives IMPLEMENTS when the resolver proves a target with label `Interface`, else INHERITS; an unproven base gives INHERITS to its name. A call with no proven target gives USAGE to the callee text; a usage gives USAGE to its name.

The query layer matches an unproven edge by the last `.`-segment of its name (D13 of `add-mcp-query-server`): `query::unproven_to` reads USAGE edges through `GraphRead::edges_to_last`, and the SQLite store keeps that segment in the column `to_last`. `callers` and `impact` call it with `include_unproven`. A Rust path uses `::`, so `supervise::cancel_on_signals` has one segment and never matches `cancel_on_signals`.

Rust has no resolver. Every Rust call and base is unproven.

## Goals / Non-Goals

**Goals:**
- A path call gives the same USAGE name as a bare call.
- `impl Trait for Type` gives one IMPLEMENTS edge from the Type node to the trait name.
- `impact` with `include_unproven` reaches the implementors of a trait through those edges.
- One owner per rule: the Rust hooks own the Rust spelling, the builder owns the edge, the query layer owns the name match.

**Non-Goals:**
- A Rust resolver (use paths, `crate::`, `super::`, `mod.rs`). The trait name and the callee stay unproven name targets.
- An IMPLEMENTS edge for a type that is not defined in the same file (`impl Trait for Vec<T>`, `impl Trait for crate::other::T`, `impl Trait for &T`). The builder has no node to start from and no cross-file lookup inside a partition.
- An IMPLEMENTS edge for a self type written as a path to a type of the same file (`impl Trait for m::Inner` with `mod m { struct Inner; }`). The impl's `type_qn` keeps the path text, as the Method QNs do today, so it does not join the struct node.
- A macro called through a path (`anyhow::bail!`, `tracing::info!`). A `macro_invocation` records nothing today and keeps doing so.
- An IMPLEMENTS edge for a `#[derive(..)]` attribute.

## Decisions

### D1. The callee of a path call is the `name` field of the path

`rust.rs` sets `callee_first`. For a `call_expression`, the hook reads the `function` field and unwraps a `generic_function` to its `function` field. Then:

- a `scoped_identifier` gives the text of its `name` field (`a::b::f` → `f`, `Self::f` → `f`, `Vec::<u8>::new` → `new`, `<T as Trait>::f` → `f`, `Mem::make::<u8>` → `make`);
- an `identifier` or a `field_expression` that came out of a `generic_function` gives its own text (`parse::<u32>` → `parse`, `s.parse::<u32>` → `s.parse`), the same text the generic path gives the call without the turbofish;
- every other function node gives `None`, so the generic path runs as before (an `identifier` gives its text, a `field_expression` gives `recv.method`).

The `name` field is the right source, not a split on `::`: a path can hold generic arguments or a qualified self type, and the `name` field skips both. The keyword table still filters the result: `Option::Some(..)`, `io::write(..)` and `Result::Ok(..)` record nothing, the same as the bare calls `Some(..)`, `write(..)`, `Ok(..)`.

Discarded: rewrite `::` to `.` so the D13 suffix rule matches and the qualifier survives in `to_name`. A path can hold `<u8>` and `<T as Trait>` parts that have no `.` spelling, and no resolver reads the path.

Discarded: split on `::` in the query layer's `last_segment`. That would also serve C++ and PHP paths, but the SQLite store persists the segment in `to_last`, so the rule change needs a store migration of every row. The extractor change needs only the fingerprint bump that the spec already requires.

Discarded: the change in the generic `callee_from_fields`. Other languages (Java, C#) also use `scoped_identifier`, and their callee text is upstream behaviour that the parity suites pin.

### D2. A path passed as a value names its last segment

The Rust `usage_site` hook changes: a `scoped_identifier` is no site. Its `identifier` child is a site when it is the `name` field of that `scoped_identifier` and the `scoped_identifier` is a direct argument: with the ancestors nearest last, the check is `is_direct_argument_value(scoped, rest)`, where `scoped` is the last ancestor and `rest` is the slice without it. The core then records the text of the `identifier`, the last segment. The `identifier` children of the `path` field stay no sites, so `a::b::f` gives one usage, `f`.

The `path` field holds `self`, `super`, `crate`, an `identifier`, a nested `scoped_identifier`, a `generic_type`, or a `bracketed_type`; none is the `name` field, so none is a site. A path in parentheses, `go((a::f))`, and a path with a turbofish, `map(Self::f::<u8>)` or `map(parse::<u8>)`, stay unrecorded, as they are today: the argument node is then a `parenthesized_expression` or a `generic_function`, not the path. The keyword table filters `map(Option::Some)` to nothing, the same as `map(Some)`.

### D3. An `Impl` fact, joined by the builder

`facts.rs` gets:

```rust
/// Rust `impl Trait for Type`: the QN of the implementing type and the
/// trait name (last path segment, no generic arguments).
pub struct Impl { pub type_qn: String, pub trait_name: String }
```

and `FileFacts::impls: Vec<Impl>`. `rust::extract_rust_impl` pushes one `Impl` when the `impl_item` has a `trait` field, no `!` child (`impl !Send for T` is a negative impl, not an implementation), and a type that is not one of its own type parameters (`impl<T: Clone> Trait for T` is a blanket impl; a `struct T` in the same file would otherwise take the edge). `type_qn` is the same QN the Method defs use (`ctx.fqn(type text up to the first '<')`), so the impl and the methods of one block name one node. `trait_name` is the `trait` field with a `generic_type` unwrapped to its `type` field and a `scoped_type_identifier` reduced to its `name` field.

`graph::build::file_partition` adds, per `Impl`, the edge `IMPLEMENTS` from `NodeKey::new(Kind::Class, path, &type_qn, "")` to `Target::Name(trait_name)` when that key is in the partition. Struct, enum, union, trait, and type defs all get that key: `new_def` leaves the signature empty and `kind_for_label` maps their labels to Class. When the key is absent (the type lives in another file, or is a reference or a foreign type), the builder records nothing; it does not invent a node. The edge set is a `BTreeSet`, so two impl blocks of one trait for one type give one edge.

Discarded: push the trait onto `Def::bases` of the type def. The builder types an unproven base as INHERITS, and a Rust impl is an IMPLEMENTS fact by construction, not by the label of a resolved target. An `impl` block can also precede the `struct` in the file, so the def hook cannot find the def at that time; a `post_extract` pass would need a side list that `ExtractCtx` has no slot for. A separate fact has no ordering problem and keeps `Def` as upstream defines it.

Discarded: a parallel `Resolution::impls` for a future Rust resolver. No resolver produces it, and the builder branch for a proven trait is one line that the resolver change adds together with its producer.

Discarded: an edge from the Module node when the type is not in the file. It would say "this module implements T", which is false.

### D4. `impact` reads name-targeted INHERITS and IMPLEMENTS edges

`query::unproven_to` takes the edge kinds to read. `callers` passes `[USAGE]`, as today. `impact` with `include_unproven` passes `[USAGE]` plus the kinds of `{INHERITS, IMPLEMENTS}` that the request names (an empty `kinds` names every kind, as it does for `edges_to`). The `impact` tool description and `docs/mcp-server.md` say so, because the tool default of `include_unproven` is `false`. So `impact` of the trait node `IndexStore` with `kinds: [IMPLEMENTS]` and `include_unproven` returns the Class nodes whose IMPLEMENTS edge names `IndexStore`, and an unresolved TypeScript base reaches its class the same way. USAGE stays unconditional under `include_unproven`, the behaviour the tool has today. The spec of `graph-query-server` gets this rule in the "Query tools" requirement.

Without this, the IMPLEMENTS edges exist in the delta but no MCP tool reaches them: `edges_to` matches node targets only, and `unproven_to` was fixed to USAGE.

### D5. Versions

`rust::SPEC.version` 2 → 3 and `rustai::SPEC.version` 1 → 2 (`rustai` reuses the Rust hooks, so its output changes too). The plugin version enters the engine fingerprint (D3 of `add-giraph-v1`), so the next delta re-extracts every file. The existing scenario "Plugin version change" of the requirement "Engine fingerprint" covers this; the spec delta adds no version-pinned scenario.

### D6. Deviation record and tests

- `tests/parity_b4_special.rs` pins the upstream callee text `Self::make` and the upstream usage text `a::b::c`. The pins become `make` and `c`, and `PORTING.md` gets a "Deliberate deviations" entry under "Batch B4".
- `crates/gg-extract/tests/rust_paths_and_impls.rs`: one source with a bare call, a `mod::f` call, a `crate::m::f` call, a `Self::f` call, a `Type::f` call, a `Vec::<u8>::new` call, a `<T as Trait>::f` call, a `parse::<u32>` call, a `Type::f::<T>` call, a `s.parse::<u32>` call, a path passed as a value, a nested path passed as a value, `map(Option::Some)`, an inherent impl, `impl Trait for Type`, `impl<T> Trait<X> for Type<T>`, `impl path::Trait for Type`, an impl whose type is not in the file, and `impl !Send for Type`. The test compares the `(callee, enclosing)` rows, the `(usage, enclosing)` rows, and the `(type_qn, trait_name)` rows with literal expected vectors. A second test checks that the `rustai` row gives the same rows.
- `crates/giraph/tests/index.rs`: a Rust fixture repository with a trait in `src/store.rs`, three implementors (one in `src/store.rs`, two in `src/sqlite.rs`), an impl for a type of another file, and a `src/hook.rs` that calls through paths. The test asserts the IMPLEMENTS edges to `name:Store` and `name:From` from each implementor node, exactly three IMPLEMENTS edges, the USAGE edges of `run` by last segment, and no USAGE edge of `run` with `::` in its name.
- `crates/giraph/tests/query.rs`: `impact` with `include_unproven` and `kinds: [IMPLEMENTS]` reaches a node through an IMPLEMENTS edge to its name; without `include_unproven`, or with `kinds: [CALLS]`, it does not; an INHERITS edge to `x.Name` reaches it when the request names INHERITS.

## No TLA+ model

No TLA+ model: this change adds one fact, one hook branch, one edge rule to a pure per-file function, and one kind filter to a read. It has no state machine, no concurrency, and no ordering between steps.

## Risks / Trade-offs

- [The IMPLEMENTS target is a name; `impact` needs `include_unproven` to follow it] → The tool default is `false`, the same as for USAGE callers. A client that wants implementors sets it, as the benchmark recipe does for `callers`. A Rust resolver can later turn the edge into a node target.
- [Method calls `recv.method()` keep the text `recv.method`; a path receiver keeps its `::`] → Unchanged. The D13 suffix rule matches `.method`, so `callers` finds them today.
- [`new`, `from`, `default` become frequent USAGE names] → The same holds for bare calls in every language; `callers` on such a node lists more unproven sites. A resolver, not the extractor, is the place to cut them.
- [A path whose last segment is a keyword of the row records nothing] → `Option::Some`, `io::write`, and a user `crate::x::format` record no call and no usage. Today they record a full path that nothing matches. The rule equals the bare-call rule.
- [The fingerprint change forces one full re-extraction] → Expected; the delta logic handles it.
