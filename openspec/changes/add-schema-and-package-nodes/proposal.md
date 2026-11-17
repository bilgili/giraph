## Why

giraph has seven node kinds, all for code. Two kinds of structure are missing:

- Database schema. SQL (Structured Query Language) files define tables, views, and foreign keys. `docs/port-status.md` records that the SQL `Table` and `View` labels "are not node kinds in v1". An agent cannot ask "which code reads the table `orders`".
- Package dependencies. `Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, and `pom.xml` name packages and their dependencies. graphify reads Cargo and other manifests and makes package-to-package edges. giraph parses TOML (Tom's Obvious Minimal Language) and JSON (JavaScript Object Notation) files but emits no package node.

## Order

Order 4 of 17. This change adds node kinds and edge kinds. That changes the delta format, the codec, the engine fingerprint, every store schema, and the "fold equals full index" check. It is a persisted-format change, so it needs a `design.md` and an Opus design review before implementation. The review can record "no TLA+ model": the change has no new state machine, only new extraction.

## What Changes

- New node kinds `Table`, `View`, and `Package`.
- New edge kinds `REFERENCES` (a foreign key from a table to a table) and `DEPENDS_ON` (a package to a package).
- The SQL row emits `Table` and `View` nodes, and `REFERENCES` edges for `FOREIGN KEY ... REFERENCES` clauses. The `AC-17 pending` pair `sql Class` goes away.
- A manifest pass reads the five manifest formats. Each manifest gives one `Package` node, a `DEFINES` edge from its `File` node, and one `DEPENDS_ON` edge per dependency. A dependency on a package of the same tree is a resolved edge. A dependency on an outside package has a `to_name` only.
- A `USAGE` edge from code to a table name stays unproven. This change adds no proof rule for SQL strings in code.
- The engine fingerprint changes. `graph_status` shows `engine_match: false` for an old graph until the next commit or watcher cycle, as with `TYPE_REF`.
- The query tools accept the new kinds in `kinds` and `edge_kinds`. `impact` of a `Package` with `kinds: ["DEPENDS_ON"]` lists the packages that depend on it.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: the node kinds, the edge kinds, the SQL schema rule, and the manifest rule.
- `graph-query-server`: the new kinds in the query tools.

## Impact

- `crates/giraph/src/graph/model.rs`, `crates/giraph/src/graph/codec.rs`: the kinds.
- `crates/gg-extract/src/lang/sql.rs`: tables, views, foreign keys.
- `crates/gg-extract/src/manifest.rs` (new): the five manifest formats.
- `crates/giraph/src/store/sqlite.rs`, `crates/giraph/src/store/memory.rs`: the kind columns, and the conformance suite.
- `docs/port-status.md`, `README.md`, `docs/mcp-server.md`.

## Open questions

- Is SQL still an opt-in grammar? Tables need the `all-languages` feature today. Decided in `design.md` D3: yes.
- Does a `Package` own its folder through `CONTAINS`? This proposal says no: `DEFINES` from the manifest file is enough. Decided in `design.md` D6: no.

## Non-goals

- Live database introspection (`graphify --postgres`).
- Proof of SQL strings inside code.
