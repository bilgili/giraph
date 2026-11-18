## MODIFIED Requirements

### Requirement: Store contract
The `IndexStore` interface SHALL be asynchronous. Every store read and every store write SHALL be an `async` operation. The interface SHALL provide read transactions and write transactions per slot. A read transaction SHALL see one committed state of the slot. A write transaction SHALL be all or nothing, SHALL be exclusive for its slot, and SHALL see its own writes. A backend that locks a slot row SHALL create that row before the write transaction starts, so that the lock exists also for an empty slot. Every returned future SHALL be `Send`. A read transaction SHALL implement the primitive reads `nodes`, `find_nodes`, `count_nodes`, `nodes_in_files`, `edges_from`, `edges_to`, `edges_to_last`, `count_edges`, `deps_of`, `has_edges`, `has_deps`, and `counts`. Each SHALL take a batch of keys. One shared adapter SHALL sort every result except `find_nodes` in the canonical order of the delta format; `find_nodes` SHALL sort and cut in the backend with byte-exact matching and byte order. A dropped write transaction SHALL roll back. Lineage records SHALL NOT enter a store.

A node row SHALL carry the name of the language row of its file path, or the empty text when the path has no row. `find_nodes` and `count_nodes` SHALL accept a set of language rows to leave out; they SHALL leave out each node with one of those languages, except a File node or a Folder node, before `find_nodes` cuts and before `count_nodes` counts. `count_nodes` SHALL return the number of matches of a node query and SHALL stop at the limit of that query. `edges_to_last` SHALL accept, for each name, an optional set of language rows, and SHALL then return an edge only when the language of its source node is in that set, before its limit applies. A store file that an older schema version wrote SHALL be built again. A slot that a binary with another table of language rows wrote SHALL be built again.

#### Scenario: Dropped write transaction
- **WHEN** a caller drops a write transaction before `commit`
- **THEN** the slot keeps its old revision and its old rows

#### Scenario: Read across a commit
- **WHEN** a read transaction is open and a write transaction on the same slot commits
- **THEN** the open read transaction still sees the state before the commit

#### Scenario: Language filter before the cut
- **WHEN** a slot holds 60 nodes of `.json` files and 5 nodes of `.py` files that match a node query, and a caller reads `find_nodes` with a limit of 50 and the language row `json` left out
- **THEN** the read returns the 5 nodes of the `.py` files
- **AND** `count_nodes` of the same query returns 5

#### Scenario: Source language of a name-targeted edge
- **WHEN** a function of `a.java` and a function of `b.cpp` each have a `USAGE` edge with the name `bump`, and a caller reads `edges_to_last` for `bump` with the language set `{cpp}`
- **THEN** the read returns only the edge from `b.cpp`
