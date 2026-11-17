## Context

giraph has seven node kinds (`gg_extract::Kind`) and ten edge kinds (`graph::model::EdgeKind`). The SQL (Structured Query Language) row already emits `Table` and `View` definitions (`crates/gg-extract/src/lang/sql.rs`, `ddl_class_def`). `kind_for_label` maps neither label to a kind, so `file_partition` drops them and logs the label count. The SQL row also pushes one `Usage` per `FROM` or `JOIN` relation, with the view as the enclosing QN (qualified name). The builder looks up the enclosing node among Function and Method keys only, so that `USAGE` edge starts at the Module node today.

The manifest files are indexable today: `Cargo.toml` and `pyproject.toml` go to the `toml` row, `package.json` to `json`, `go.mod` to `gomod`, and `pom.xml` to `xml`. All four rows are in the default features. No row reads the package name or the dependencies.

Facts that constrain the design (source of this snapshot: `crates/giraph/src/graph/{model,codec,build,affected,diff}.rs`, `crates/gg-extract/src/{lib,plugin,facts,defs,coverage}.rs`, `crates/giraph/src/store/{sqlite,memory}.rs`, `crates/giraph/src/query/mod.rs`, `crates/giraph/src/serve/tools.rs`):

- `EdgeKind` declares its variants in the byte order of their wire names. The derived `Ord` is the canonical delta order. The test `edge_kind_ord_is_wire_byte_order` checks this.
- The `Kind` order is the declaration order. No delta byte depends on it: the codec writes `Kind::as_str`, and the graph keys nodes by id. The builder reads the `Kind` order only to pick the first Function or Method key of a QN.
- The SQLite store keeps `kind` as `TEXT` and orders edges by `kind` text. The memory store orders by `EdgeKind`. Both orders are equal while `EdgeKind` stays in wire byte order.
- The builder has no cross-file lookup. Cross-file facts reach a partition only through a resolver and its `Dep` records, or through the D7 manifest rule (`affected.rs`).
- The engine fingerprint hashes the giraph version and the `gg-extract` inputs: grammar versions, features, plugin lines, and the routing probe. A change in `build.rs` or in `kind_for_label` is not fingerprinted by itself. The archived `signature-type-edges` review showed that an output change without a fingerprint change gives a partial graph (`NoPartialGraph` fails).

## Goals / Non-Goals

**Goals:**
- An agent can find the tables and views of a schema, the foreign keys between tables, the packages of a tree, and the packages that depend on a package.
- One owner per rule: `gg-extract` owns the syntax of SQL and of the manifest formats, `graph::build` owns node keys, edges, and the tree-wide package lookup, `graph::affected` owns the rebuild set, `query` owns the name match.
- Fold equals full index, byte-deterministic deltas, and a fingerprint change for every output change.
- A shared mechanism that the later format changes (`add-rationale-and-section-nodes`, `add-index-exclude-file`) extend without a new spec change: the kind list and the engine pass list in the fingerprint.

**Non-Goals:**
- Live database introspection.
- Proof of SQL strings inside code. A `USAGE` edge from code to a table name stays unproven.
- `ALTER TABLE ... ADD FOREIGN KEY`. Only a `REFERENCES` clause inside a `CREATE TABLE` gives an edge.
- Version constraints, dependency groups, or features on a `DEPENDS_ON` edge.
- Lock files (`Cargo.lock`, `package-lock.json`, `uv.lock`, `go.sum`).
- Gradle, Bundler, Composer, and other manifest formats.
- A `CONTAINS` edge from a `Package` to its folder (open question 2, decided in D6).

## Decisions

### D1. Three node kinds and two edge kinds

`gg_extract::Kind` gets `Table`, `View`, and `Package`, appended after `Variable`. `Kind::ALL` grows to ten entries. Appending keeps the existing relative order, so the "first Function or Method key" rule of the builder does not change.

`kind_for_label` maps `Table` to `Kind::Table` and `View` to `Kind::View` through `Kind::parse`. No row emits a `Package` label; the manifest pass (D4) builds the Package node in the builder. `coverage.rs` already skips a `Package` def, so no coverage rule changes.

`EdgeKind` gets `DependsOn` (`DEPENDS_ON`) between `Defines` and `Implements`, and `References` (`REFERENCES`) between `Reads` and `RenamedFrom`. Byte order: `DEFINES` < `DEPENDS_ON` < `IMPLEMENTS`, and `READS` < `REFERENCES` < `RENAMED_FROM`. The existing order test covers both. `EdgeKind::ALL` grows to twelve entries.

`NodeKey::new` does not change. A Table and a View key take the normalised signature of the def, which is empty for SQL. A Package key has the empty signature (D5).

Discarded: one kind `Schema` with the role in the label. A query for "all tables" then needs a label filter, which no tool has.

### D2. Codec, stores, and old binaries

- The record grammar does not change. The header stays at `v` 1. A new kind is a new string value of the existing `kind` field.
- `decode` already rejects an unknown edge kind with `unknown edge kind <kind>`. The node branch gets the same message: `unknown node kind <kind>`. A binary without this change fails closed on a new delta. It never folds a partial graph.
- The SQLite schema does not change: `gg_s2_node.kind` and `gg_s2_edge.kind` are `TEXT`. The memory store holds the enums. No store schema version changes. The index store is derived data that `advance` rebuilds from the graph commits.
- The conformance suite (`store/conformance.rs`) adds one node of each new kind and one edge of each new edge kind. It checks the round trip and the edge order on both backends.

Discarded: header `v` 2. The old binary fails closed in both designs, and a second version needs a reader for two values.

### D3. SQL tables, views, and foreign keys

The SQL row keeps its definitions and adds one fact. `Def` gets `references: Vec<String>`: the referenced table names of a `Table` def, in source order, each name once. Other defs keep the empty list.

`ddl_class_def` fills `references` for a `create_table` node. It walks the subtree of the node. For each anonymous `keyword_references` token, it takes the next named sibling of kind `object_reference`. The name is the last `identifier` below that reference (`last_identifier`), the same rule as the table name. So `REFERENCES app.customers(id)` gives `customers`. This covers a column-level `REFERENCES` and a table-level `FOREIGN KEY (...) REFERENCES`. An empty name gives no entry.

The builder (`file_partition`, def loop) turns each entry into one `REFERENCES` edge from the Table key:

- When the facts of the file hold exactly one `Table` def whose `name` equals the entry, the target is the Table node of that def.
- Otherwise the target is `Target::Name(entry)`.

The name match is exact (byte equality). The builder already holds the defs of the file, so the rule needs no lookup.

The rule counts `Table` defs, not Table nodes. `app.customers` and `billing.customers` in one file give two defs with one name. The `Part::add` hull rule merges them into one Table node, because the QN (qualified name) is the last identifier. A node count is then always one and proves nothing. A def count of two gives a name target. A file that creates one table twice (for example, a `DROP` and a new `CREATE`) also gives a name target. That edge stays unproven but reachable under `include_unproven`. This rule needs no schema qualifier on `Def`.

The enclosing-node rule of usages (`encl`) also admits Table and View keys. So a `FROM orders` in `CREATE VIEW v` gives `USAGE` from the View `v` to the name `orders`, not from the Module. `impact` of the Table `orders` with `include_unproven` then lists the views that read it.

The `sql` row version goes from 2 to 3. SQL stays opt-in (open question 1): the grammar is one of the eight heavy grammars, and the release package has the default features only. The README and `docs/port-status.md` say that schema nodes need `all-languages` or `lang-sql`.

Discarded: a tree-wide table lookup, as for packages (D5). A schema is often split over many migration files, and migration files change often. The D5 rule would rebuild every `.sql` file on each commit that touches one. A name target keeps the edge partition-local. The query reaches a table of another file by name under `include_unproven` (D7).

### D4. The manifest pass in `gg-extract`

A new module `crates/gg-extract/src/manifest.rs` owns the five formats. It exports:

- `pub const MANIFEST_NAMES: [&str; 5] = ["Cargo.toml", "go.mod", "package.json", "pom.xml", "pyproject.toml"]` (byte order).
- `pub fn ecosystem(basename: &str) -> Option<&'static str>`: `cargo`, `go`, `npm`, `maven`, or `python`.
- `pub fn package_key(ecosystem: &str, name: &str) -> String`: the match key. For `python` it is the PEP 503 normal form (lowercase, each run of `-`, `_`, `.` becomes one `-`). For the other ecosystems it is the name as written.
- `pub const VERSION: u32 = 1`: the pass version (D8).

`FileFacts` gets `package: Option<PackageFact>`:

```rust
pub struct PackageFact {
    pub ecosystem: &'static str,
    pub name: String,      // as written
    pub deps: Vec<String>, // as written, sorted by package_key, each key once
}
```

The scan builds `deps` in two steps. First, it collects the names in source order. Then it calls the stable `sort_by_key(package_key)` and `dedup_by_key(package_key)`. So the first spelling of a key in source order survives. `Foo_Bar` before `foo-bar` gives the one entry `Foo_Bar`. An unstable sort or a hash map is not permitted here, because it makes the `to_name` bytes depend on the run.

`extract_with` calls `manifest::scan(&mut ctx)` after the `post_extract` hook. The scan runs only when `ecosystem(basename(path))` is `Some`. It reads the tree that the row already parsed, so it adds no parse and no crate. The path routing guarantees the grammar: TOML for `Cargo.toml` and `pyproject.toml`, JSON for `package.json`, gomod for `go.mod`, XML for `pom.xml`.

The format rules:

| File | Package name | Dependencies |
|---|---|---|
| `Cargo.toml` | `[package] name` | the keys of `[dependencies]`, `[dev-dependencies]`, `[build-dependencies]`, and the same three tables under `[target.<cfg>]`, as inline tables or dotted tables. A `package = "<real>"` value replaces the key of its own table entry, so one key in two tables can name two packages. |
| `package.json` | top-level `"name"` string | the keys of `dependencies`, `devDependencies`, `peerDependencies`, and `optionalDependencies` |
| `pyproject.toml` | `[project] name`, else `[tool.poetry] name` | the PEP 508 name (the leading run of letters, digits, `.`, `_`, `-`) of each string of `[project] dependencies`, of each array of `[project.optional-dependencies]`, and of each array of `[dependency-groups]`; the keys of `[tool.poetry.dependencies]`, `[tool.poetry.dev-dependencies]`, and `[tool.poetry.group.<g>.dependencies]` except `python` |
| `go.mod` | the `module` path | the module path of each `require` line, in a single line or a block |
| `pom.xml` | `<groupId>:<artifactId>` of `<project>`; the `groupId` of `<parent>` when the project has none | `<groupId>:<artifactId>` of each `<dependency>` in `<project><dependencies>`; not those in `<dependencyManagement>` |

A manifest without a package name gives `package: None`. Examples: a Cargo workspace root without `[package]`, a `package.json` without `"name"`. Such a manifest gives no Package node and no `DEPENDS_ON` edge.

Maven properties: a multi-module project names a sibling module as `${project.groupId}:<artifactId>`. Before it builds a name, the scan replaces `${project.groupId}` and `${groupId}` with the project `groupId` of the same `pom.xml` (its own, else the `groupId` of `<parent>`). It replaces `${project.parent.groupId}` with the `groupId` of `<parent>`. A value that holds any other `${` property stays as written, so it matches no package. The substitution reads the same file only, so the partition stays a function of the file bytes and of the package index.

Discarded: hooks on the four rows (`toml`, `json`, `gomod`, `xml`), each with a version bump. The rule is one rule over five file names. Four hooks split one owner over four files, and the `json` and `toml` hooks would each need a basename switch.

Discarded: a TOML or XML crate. The rows already parse the file, and the tree gives the lines.

Untrusted bytes: the TOML walk does not recurse once per key segment. `toml_key` reads a `dotted_key` with an explicit stack, because tree-sitter-toml nests a `dotted_key` once per `.`. `toml_pairs` descends into an inline table only while the key path has fewer than 8 segments (`MAX_KEY_PATH`). No rule of this table reads a path longer than 6 segments (`tool.poetry.group.<g>.dependencies.<dep>`). The bound keeps the walk shallow and linear in the file bytes, and the result stays a function of the bytes.

### D5. Package nodes and the tree-wide package lookup in the builder

For a file whose facts hold a `PackageFact`, `file_partition` adds one node:

- key `(Package, <path>, <name>, "")`; `name` = the package name; `label` = the ecosystem (`cargo`, `npm`, `python`, `go`, `maven`); span = `[1, <last line of the file>]` (the module span); `body_hash` = the hash of the file bytes; `exported` = true.
- one `DEFINES` edge from the Module node of the file to the Package node.
- one `DEPENDS_ON` edge per entry of `deps`, from the Package node.

The QN of a Package is its plain name. `short_qn` then gives the name, and `search_nodes` with `match: "exact"` on `qn` finds `core`.

The target of a `DEPENDS_ON` edge comes from the package index of the build. `Ctx` gets a lazy field `packages: Option<BTreeMap<(&'static str, String), Vec<NodeKey>>>`. The first manifest partition of a build fills it. It visits each path of `Ctx::indexable` (the tree domain) whose basename is in `MANIFEST_NAMES`, reads its facts through `Ctx::facts` (cached), and maps `(ecosystem, package_key(name))` to the Package key. The map is a `BTreeMap`, and the paths come in sorted order, so the result is independent of the visit order.

The index stays in `Ctx`, and `file_partition` stays a pure function of one file. `file_part` owns the lookup:

1. `file_part` fills `cx.packages` when it is `None`.
2. `file_part` checks `cx.err` right after the fill, and returns the I/O (input/output) error before it calls `file_partition`.
3. `file_part` computes `deps_targets: Vec<Option<NodeKey>>`, parallel to `PackageFact::deps`. `Some(key)` is a node target, and `None` is a name target.
4. `file_part` passes `deps_targets` to `file_partition`, with the same shape as `Resolution`.

`file_partition` does not read `Ctx`. A unit test can call it with a literal `deps_targets`.

For an entry `d` of `deps`:

- When the index holds exactly one key for `(ecosystem, package_key(d))`, and that key is not the Package of this file, the target is that node.
- Otherwise the target is `Target::Name(d)`. This covers an outside package, two manifests with one name, and a package that names itself.

The rule counts every key of the index, the key of this file included. A self-named dependency beside a second package of that name has two keys, so it gets a name target. A rule that counts only the other keys would give a node target to the second package, from one candidate out of two. The design review TLC (TLA+ model checker) run showed this case as the `DesignEqualsSpec` counterexample, and the spec delta now uses the D5 wording.

The lookup records no `Dep`. A `Dep` per manifest pair would add M² records to the fold for M manifests.

Instead, `affected::manifest_rules()` appends one rule, the package rule: `ManifestRule { manifests: &MANIFEST_NAMES, extensions: &MANIFEST_NAMES }`. A changed path whose basename is a manifest name makes every manifest file of the domain affected. The `extensions` field already accepts a whole file name.

Why the rule is complete: the partition of a manifest `F` is a function of the bytes of `F` and of the package index. The index is a function of the set of manifest paths in the domain and of their bytes. A change of either puts a manifest path in `changes.changed`: a modified, added, deleted, or renamed manifest is a changed path. A path that `add-index-exclude-file` moves in or out of the domain is also a changed path (its D4). So each delta rebuilds every partition whose output can differ, and the fold equals a full index.

Cost: a commit that touches a manifest rebuilds M small manifest files. A commit that touches no manifest rebuilds none.

Discarded: a package resolver behind `ModuleView`. `ModuleView` has no file listing, and each probe records a `Dep`, which gives the M² records above.

Discarded: name targets only, matched at query time. The spec asks for a node target for a package of the same tree, and a node target is a proven edge that `impact` follows without `include_unproven`.

Discarded: the smallest path wins on a name collision. A fixture `package.json` named `test` would then capture every dependency on `test`. Two candidates are no proof, as for calls.

### D6. No `CONTAINS` from a Package to its folder

Open question 2 is decided: no. The Module of the manifest `DEFINES` the Package, as for every other definition. A folder edge would make the Package partition depend on the folder partition and would need a second containment rule. An agent finds the folder from the `file` of the Package.

### D7. Queries and tools

- `search_nodes` and `get_node` accept the new node kinds through the `Kind::ALL` enum of the schema. No tool code changes.
- `impact` and `file_graph` accept the new edge kinds through the `EdgeKind::ALL` enum. `IMPACT_KINDS` does not change, so an absent `kinds` keeps its meaning.
- The name-matched kinds of `impact` under `include_unproven` add `DEPENDS_ON` and `REFERENCES`. So a foreign key to a table of another file and a dependency on an ambiguous package name reach the node by name, only when the request names the kind (or `kinds` is empty).
- `REFERENCES` uses the `callers` rule (`name_hit` and the language family), as before.
- `DEPENDS_ON` uses its own rule in `query::impact`. The source Package node and the target Package node must have equal labels (the ecosystem). `gg_extract::manifest::package_key(label, to_name)` must equal `package_key(label, node.name)`. The rule has no `.` suffix match and no file family. Reason: `name_hit` accepts `zope.interface` for a Package named `interface`, and the `toml` family joins `Cargo.toml` and `pyproject.toml`. The callers rule would then join a Python `core` to a Cargo `core`, and would miss `Foo_Bar` against `foo-bar`.
- The read of the `DEPENDS_ON` name edges (implementation deviation). The `edges_to_last` read matches the last segment (after the last `.`) byte for byte. A key of `cargo`, `go`, `npm`, or `maven` is the name as written, so equal keys have equal last segments, and that read is complete. A PEP 503 key can have a different last segment: `Foo_Bar`, `foo.bar`, and `foo-bar` have one key. So a frontier of Python Package nodes does not use `edges_to_last`. `impact` reads every Package node (`find_nodes`, at most 8,001), keeps the Python nodes, and reads their `DEPENDS_ON` edges (`edges_from`). The rule then decides as above. Both reads count against the one name budget. Reason: the last-segment read alone misses `Foo_Bar` for the Package `foo-bar`, which the rule must match. `impact` does these two reads once per call, at the first depth level with a Python frontier, and charges the edges to the name budget once. It keeps the edges with a name target and filters them at each level with the rule. Reason: a read per level charges the same edges again at each level, and a deep walk then runs out of budget with few matches.
- `Strength::of` gives `None` for both new kinds, as for `IMPORTS`.
- `name_class` (the `same_name` classes) gets `Table | View` → `[Table, View]` and `Package` → `[Package]`. The match is exhaustive, so the compiler finds it.
- `callees` has no `kinds` argument. The spec delta names `impact` and `file_graph` only.
- The descriptions of `impact` and `file_graph` in `serve/tools.rs` and `docs/mcp-server.md` add two recipes: the dependents of a package (`impact`, `kinds: ["DEPENDS_ON"]`) and the tables that reference a table (`impact`, `kinds: ["REFERENCES"]`, `include_unproven: true` for other files).

### D8. The engine fingerprint: kind list, edge list, and engine passes

The output of this change comes from `kind_for_label`, `manifest.rs`, and `build.rs`. The current inputs fingerprint none of them. Bumping every row is wrong: the kind map and the passes are engine-wide. So the fingerprint gets engine-wide inputs:

- `gg_extract::fingerprint_inputs()` appends `kinds <Kind::ALL as_str, joined by ",">` and one line `pass <name> v<version>` for each entry of `gg_extract::PASSES: &[(&str, u32)]`, in name order. This change adds `("manifest", manifest::VERSION)`.
- `graph::build::fingerprint()` appends `edges <EdgeKind::ALL as_str, joined by ",">` and one line `pass <name> v<version>` for each entry of `graph::build::PASSES`, in name order. This change adds `("packages", 1)` for the package index and the package rule.
- The `sql` row version goes from 2 to 3 (D3).
- `kind_for_label` gets a const table `LABEL_KINDS: &[(&str, Kind)]` in label byte order. It holds the current alias arms (`Enum`, `Field`, `Constant`, `Interface`, `Struct`, `Type`). `kind_for_label` looks up the table first, and calls `Kind::parse` as the fallback. `fingerprint_inputs()` appends `labels <label=Kind, joined by ",">` beside the `kinds` line. A later alias, such as `Trait` → `Class`, then changes the fingerprint with no extra step.

A later change that adds a kind changes the `kinds` or `edges` line with no extra step. A later change that changes a pass bumps its entry. `add-rationale-and-section-nodes` adds `("notes", 1)` to the `gg-extract` list. `add-index-exclude-file` adds `("domain", 1)` to the giraph list.

`fingerprint_of(inputs)` stays the same function, so `tests/plugin.rs` keeps its plugin-set checks. The fingerprint test of `tests/plugin.rs` also covers the `labels` line.

This change owns the format of the `kinds`, `labels`, `edges`, and `pass` lines, the two `PASSES` lists, and `LABEL_KINDS`. The group lands this mechanism once, as the first commit of the group. The three format changes of the group ship in one release, so each user rebuilds every partition once. The spec requirement "Engine fingerprint" names the new inputs (MODIFIED in this change).

Discarded: bump the plugin version of `toml`, `json`, `gomod`, and `xml`. It fingerprints the manifest pass, but not `kind_for_label` and not the builder rule.

### D9. Migration of old graphs

The fingerprint changes. The next delta of an existing graph repository rebuilds every partition by the D7 fingerprint rule and adds the new nodes and edges. No re-backfill is necessary. Tags are create-only, so a `HEAD` that the old binary tagged shows no new kind until the next commit or the next watcher cycle. `graph_status` reports `engine_match: false` in that state, as for `TYPE_REF`. Old graph commits keep their deltas. A user who wants the kinds in history runs `giraph backfill` into a new graph repository. Users upgrade every machine of a shared graph repository together.

Rollback: an older binary cannot read a delta with a new kind and fails closed. A rollback needs a new graph repository or a backfill with the older binary.

### D10. Determinism

- The SQL names, manifest names, and dependency names come from the source bytes only.
- The package index is a `BTreeMap` over the sorted domain paths. `deps` is sorted by `package_key` with a stable sort and deduplicated, and the first spelling in source order survives. The edge set removes duplicates.
- The ecosystem comes from a fixed basename table, and the PEP 503 rule is a pure function.
- No input depends on the host, the time, a hash order, or a path outside the repository.

## Seams

| Seam | Producer → consumer | What crosses | Owner of the rule |
|---|---|---|---|
| `Kind`, `kind_for_label` | `gg-extract` → `graph` | `Table`, `View`, `Package` in `NodeKey` | `gg-extract` |
| `Def::references` | SQL row → `file_partition` | referenced table names | SQL row (syntax), builder (edge) |
| `FileFacts::package` | `manifest.rs` → `file_partition`, `Ctx::packages` | ecosystem, name, dependency names | `manifest.rs` |
| package index | `Ctx` → `file_part` → `file_partition` | `deps_targets: Vec<Option<NodeKey>>` | `graph::build` (`file_part`) |
| package rule | `affected::manifest_rules` → `affected` | `MANIFEST_NAMES` | `graph::affected` |
| fingerprint inputs | `gg-extract`, `graph::build` → header | `kinds`, `labels`, `edges`, `pass` lines | each crate for its own passes |
| name-matched kinds | `query::impact` | `DEPENDS_ON` by package key, `REFERENCES` by name | `query` (calls `manifest::package_key`) |

## Error cases

- A manifest that does not parse: the row already fails the extraction (`ExtractError::Parse`), as today. No new error path.
- A manifest over 1 MiB: a `skipped:size` File node, no facts, so no Package node. It is absent from the package index in a full and in an incremental build alike.
- A manifest with a name but malformed dependency tables: the scan takes the entries that it can read and skips the rest. The rule is a function of the bytes.
- An old binary reads a new delta: `unknown node kind Table` or `unknown edge kind DEPENDS_ON`; the fold fails closed.

## Test plan

- `model.rs`: the existing order test covers the new edge variants. `graph/tests.rs` draws kinds from `0..Kind::ALL.len()` and `0..EdgeKind::ALL.len()`.
- `codec.rs`: a round trip of a delta with each new kind; `unknown node kind X` for an unknown kind.
- `store/conformance.rs`: the new kinds on both backends, with equal edge order.
- `gg-extract` unit tests for `manifest.rs`: one fixture per format with every table of D4, a renamed Cargo dependency, a Poetry `python` entry, a Maven parent `groupId`, a Maven `${project.groupId}:core` dependency, a `go.mod` require block, PEP 503 keys (`Foo_Bar` = `foo-bar`), `Foo_Bar` before `foo-bar` keeps `Foo_Bar`, and a manifest without a name.
- `gg-extract` SQL test (`all-languages`): `schema.sql` with `customers`, `orders`, a column-level and a table-level `REFERENCES`, a schema-qualified reference, and a view with `FROM orders`. A second fixture creates `app.customers` and `billing.customers`, and its `REFERENCES customers` gives a name target.
- `tests/index.rs`: the Cargo workspace of the spec scenario (`app` depends on `core` and `serde`); two `package.json` files with one name give name targets; a dependency on itself gives a name target; a self-named dependency beside a second package of that name gives a name target; a Maven sibling module gives a node target.
- `build.rs` unit test: `file_partition` with a literal `deps_targets` gives the node and name targets in order.
- `incremental_tests.rs`: a commit that adds a dependency to `app/Cargo.toml` (spec "Fold after a new dependency"); a commit that adds `core/Cargo.toml` after `app` names `core` (the edge turns into a node target); a commit that deletes `core/Cargo.toml` (the edge turns into a name target); each with fold equals full index.
- `affected.rs`: the package rule makes every manifest of `files` affected.
- `query` tests: `impact` of `core` with `kinds: ["DEPENDS_ON"]` holds `app` and `cli` at depth 1; `impact` of a Table with `kinds: ["REFERENCES"]` and `include_unproven` reaches a table of another file; a Python dependency `core` does not reach a Cargo `core`; a `DEPENDS_ON` name `zope.interface` does not reach a Package named `interface`.
- `tests/plugin.rs`: the fingerprint changes when `PASSES`, `Kind::ALL`, or `LABEL_KINDS` changes.
- `linked_rows.rs` (AC-17): the class-kind set of the check becomes `[Class, Table, View]`, and the pair `("sql", "Class")` leaves `PENDING`.

## TLA+ model

The design review models the package rule in `design.tla` with `design.cfg` (TLA+ is the Temporal Logic of Actions). The model checks commits, checkouts, and the working delta, and manifests that move in or out of the domain. The invariants are `TypeOK`, `FoldEqualsIndex`, `WorkingEqualsIndex`, and `TargetsSound`. Two controls show what carries the result:

- `PackageRule = FALSE`: `WorkingEqualsIndex` fails. A manifest keeps a stale name edge after a second manifest changes its name. So the D5 package rule is load-bearing.
- `INVARIANT DesignEqualsSpec`: fails in the initial state. The old spec wording gave a node target to a second package of the same name. The spec delta now uses the D5 rule.

The upgrade path (fingerprint rule, create-only tags, fail-closed decode, watcher) is the state machine of the archived `signature-type-edges` model. D8 makes the fingerprint change load-bearing in the same way as the row bumps there.

## Risks / Trade-offs

- [A foreign key to a table of another file is a name target] → `impact` with `include_unproven` reaches it by name. A later change can add a schema index if agents need proof.
- [SQL identifiers are case-insensitive, and the match is exact] → `REFERENCES Customers` does not reach `customers` in the same file; it stays a name target. The name match of `impact` is exact too.
- [A commit that touches a manifest rebuilds every manifest] → M is small in practice (tens to hundreds of files), and each manifest is small.
- [A monorepo with many fixture manifests of one name gets name targets] → Correct by the proof rule: two candidates are no proof.
- [`FileFacts` and `Def` gain public fields] → An out-of-tree plugin crate that builds a literal must add them. The release notes say so.
- [The fingerprint changes for every user] → One full rebuild per graph repository on upgrade, as for every engine change.
- [Two tables with one last identifier in one file merge into one Table node] → The hull rule of `Part::add` merges `app.customers` and `billing.customers`. The `REFERENCES` edges to that name stay name targets (D3), so no edge claims a proof. A later change can put the schema into the QN if agents need two nodes.
- [Package names do not follow the "last segment" rule of `query::last_segment`] → `github.com/acme/core`, `com.acme:core`, `@scope/pkg`, and `zope.interface` are whole names. A later proven link through Package nodes (for example in `add-multi-repo-graph`) must use `manifest::package_key`, not `last_segment`.

## Open questions of the proposal

- Is SQL still an opt-in grammar? Yes (D3). The schema nodes need `all-languages` or `lang-sql`.
- Does a `Package` own its folder through `CONTAINS`? No (D6).

## Composition with the other changes of this group

- `add-rationale-and-section-nodes` appends `Section` and `Note` to `Kind` after `Package`, and `ANNOTATES` before `CALLS` in `EdgeKind`. It adds `("notes", 1)` to `gg_extract::PASSES`. It extends `name_class` and the AC-17 class-kind set.
- `add-index-exclude-file` adds `graph::domain`, which feeds `Ctx::indexable`. The package index reads only `Ctx::indexable`, so an excluded manifest has no Package node in a full and in an incremental build. Its domain diff puts each path that moves in or out of the domain into `changes.changed`, which fires the package rule of D5. It adds `("domain", 1)` to `graph::build::PASSES`.
- This change merges first in the group. It lands the D8 mechanism as the first commit. `add-rationale-and-section-nodes` then merges its enum variants, `name_class` arms, and AC-17 kinds as a union. The order rules of D1 hold for any merge order: `ANNOTATES` < `CALLS`, `DEFINES` < `DEPENDS_ON` < `IMPLEMENTS`, and `READS` < `REFERENCES` < `RENAMED_FROM`.
- `add-index-exclude-file` and this change compose: the exclude domain diff puts a manifest that moves in or out of the domain into `changes.changed`, which fires the package rule. This model abstracts that step, and the exclude model checks it.

## Sources

- `crates/gg-extract/src/lang/sql.rs` (`ddl_class_def`, `collect_relation_usages`), `crates/gg-extract/src/lib.rs` (`Kind`, `kind_for_label`, `extract_with`), `crates/gg-extract/src/plugin.rs` (`fingerprint_inputs`), `crates/gg-extract/src/coverage.rs:176`.
- `crates/giraph/src/graph/build.rs` (`file_partition`, `Ctx`, `fingerprint`), `crates/giraph/src/graph/affected.rs` (`ManifestRule`, `manifest_rules`), `crates/giraph/src/graph/codec.rs:233,261`.
- `crates/giraph/src/query/mod.rs` (`impact` name-matched kinds, `name_class`, `Strength`), `crates/giraph/src/serve/tools.rs:32-36`.
- SQL grammar symbols `keyword_references`, `keyword_foreign`, `object_reference` (`third_party/grammars/sql/parser.c`).
- `openspec/changes/archive/2026-11-02-signature-type-edges/design.md` (D6, TLA+ model).

## Review outcome

TLA+ result: `design.tla` with `design.cfg` (`Man = {1, 2, 3}`, `PackageRule = TRUE`). SANY (the TLA+ parser) gives no error. TLC gives no error: 520,192 states generated, 4,096 distinct, depth 2. `TypeOK`, `FoldEqualsIndex`, `WorkingEqualsIndex`, and `TargetsSound` hold. The control `PackageRule = FALSE` fails `WorkingEqualsIndex` in 2 states. The control `DesignEqualsSpec` fails in the initial state `<<core, core, other>>`.

Findings:

1. The spec and D5 disagree on the target rule (minor). Fixed: the spec requirement "Package nodes" now uses the D5 rule, with the scenario "Self-named dependency beside a second package of that name". D5 records the counterexample.
2. The surviving spelling of a deduplicated dependency is not defined (minor). Fixed: D4 uses a stable `sort_by_key` and `dedup_by_key`, so the first spelling in source order survives. The spec names the first spelling, and a fixture covers `Foo_Bar` before `foo-bar`.
3. The `DEPENDS_ON` name match crosses ecosystems and misses PEP 503 variants (minor). Fixed: D7 gives `DEPENDS_ON` an own rule in `query::impact` (equal labels, equal `package_key`, no suffix rule). The query spec delta states it, with a scenario.
4. `kind_for_label` is not fingerprinted (minor). Fixed: D8 adds the `LABEL_KINDS` table and the `labels` line, and `tests/plugin.rs` covers it.
5. The seam of the package index (minor). Fixed: D5 keeps the index in `Ctx`. `file_part` checks `cx.err` after the fill and passes `deps_targets` to `file_partition`.
6. Maven `${project.groupId}` siblings never resolve (minor). Fixed: D4 replaces the three `groupId` properties from the same `pom.xml`. The spec has the scenario "Maven sibling module", and a fixture covers it.
7. Two tables with one last identifier merge, and the edge claims a proof (minor). Fixed with a smaller rule than the proposed fix: D3 counts `Table` defs, not nodes, so two defs with one name give a name target. This needs no schema qualifier on `Def`. The node merge stays a known limit in Risks. The spec has the scenario "Two tables with one name in one file".
8. The "No TLA+ model" section and task 1.2 are out of date (minor). Fixed: the section "TLA+ model" points to `design.tla` and `design.cfg` with the two controls. Task 1.2 refers to the model run.

Cross-change items:

- Shared fingerprint mechanism. Fixed: D8 makes this change the owner, and the group lands D8 first and ships the three format changes in one release.
- Order dependency with `add-rationale-and-section-nodes`. Fixed: this change merges first, and the other change merges as a union (section "Composition").
- Package names and `last_segment` in `add-multi-repo-graph`. Recorded in Risks. That change owns its follow-up design.

Implementation model: Opus. The change crosses `gg-extract`, `graph::build`, `graph::affected`, the codec, both stores, and `query`. It must keep the fold equals full index invariant through the package rule and the fingerprint mechanism.

Dependencies: none. This change merges first in the group, because it owns the D8 fingerprint mechanism.

## Pre-merge review

The pre-merge review of `git diff main...gf/add-schema-and-package-nodes` gave four findings. All four are fixed.

1. Stack overflow in the TOML walk on untrusted bytes (blocker). Fixed: `toml_key` uses an explicit stack, and `toml_pairs` descends into an inline table only below `MAX_KEY_PATH` (8) segments (D4). This also removes the O(depth^2) prefix copies. The test `deep_toml_does_not_overflow` extracts a `Cargo.toml` and a `pyproject.toml` with 100,000 nested inline tables and 100,000 dotted key segments, in a dependency table and in an unrelated table.
2. The Python `DEPENDS_ON` read is charged at each depth level (minor). Fixed: `impact` reads the Python Package nodes and their `DEPENDS_ON` edges once per call, charges the budget once, and keeps the name targets (D7). The test `python_package_read_once_per_call` walks depth 3 over 154 Python packages with 3,003 edges and checks `truncated` is false.
3. A Cargo rename is kept per key, not per table entry (minor). Fixed: `cargo()` maps each table entry to its real name, and `sorted_deps` removes the duplicates (D4). The test `cargo_rename_per_table_entry` renames `foo` to `a` and to `b` in two tables. `manifest::VERSION` stays 1, because no binary with this pass has shipped.
4. The fold property misses PEP 503 collisions, Maven siblings, and the size cap (minor). Fixed: `manifest_fold_equals_index` adds two `pyproject.toml` paths with one PEP 503 key in two spellings, and two `pom.xml` sibling paths. The test `fold_after_a_manifest_crosses_the_size_cap` grows `core/Cargo.toml` past `MAX_FILE_BYTES` and back. The dependent edge turns into a name target and back, and the fold equals the full index at each step.
