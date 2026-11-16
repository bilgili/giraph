## ADDED Requirements

### Requirement: Schema nodes
The engine SHALL emit a `Table` node for each `CREATE TABLE` statement and a `View` node for each `CREATE VIEW` statement of a SQL file. The file SHALL `DEFINES` each such node. A `FOREIGN KEY ... REFERENCES t` clause SHALL give a `REFERENCES` edge from its table to the `Table` node of `t` when `t` is in the same tree, else an edge with `to_name` `t`.

#### Scenario: Foreign key
- **WHEN** `schema.sql` creates the tables `customers` and `orders`, and `orders` has a foreign key to `customers`
- **THEN** the delta has two `Table` nodes and a `REFERENCES` edge from `orders` to `customers`

### Requirement: Package nodes
The engine SHALL read `Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, and `pom.xml`. A manifest that names a package SHALL give one `Package` node with that name, and the manifest file SHALL `DEFINES` it. Each dependency SHALL give one `DEPENDS_ON` edge. When the tree has a `Package` node with the name of the dependency, the edge SHALL target that node. Otherwise the edge SHALL have `to_name` set to the dependency name.

#### Scenario: Workspace crate
- **WHEN** a Cargo workspace has the crates `app` and `core`, and `app` depends on `core` and on `serde`
- **THEN** the delta has a `DEPENDS_ON` edge from `app` to the node `core`, and a `DEPENDS_ON` edge from `app` with `to_name` `serde`

### Requirement: New kinds change the fingerprint
Adding the kinds `Table`, `View`, `Package`, `REFERENCES`, and `DEPENDS_ON` SHALL change the engine fingerprint. The fold of all deltas along the history of a commit SHALL equal a full index of that commit with the new kinds.

#### Scenario: Fold after a new dependency
- **WHEN** a commit adds a dependency to `Cargo.toml`
- **THEN** the fold at that commit equals `giraph index` of that commit
