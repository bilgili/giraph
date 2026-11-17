## ADDED Requirements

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

## MODIFIED Requirements

### Requirement: Engine fingerprint
The delta header SHALL hold an engine fingerprint. The fingerprint SHALL be a hash over the giraph version, the linked grammar crate versions, the name, extensions, and version of each registered plugin and resolver, the list of node kinds, the map from node labels to node kinds, the list of edge kinds, and the name and version of each engine pass. An engine pass is a rule of the engine that is not part of one plugin, such as the manifest pass. It SHALL NOT contain a path, host data, or a time.

#### Scenario: Plugin version change
- **WHEN** a plugin increments its version
- **THEN** the engine fingerprint changes

#### Scenario: Engine pass version change
- **WHEN** the engine adds a node kind or an engine pass increments its version
- **THEN** the engine fingerprint changes
