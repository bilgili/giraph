# graph-index-store Specification

## Purpose
TBD - created by archiving change add-mcp-query-server. Update Purpose after archive.
## Requirements
### Requirement: Index store is a cache
An index store SHALL hold only data that the server derives from the graph repository. The graph repository SHALL stay the only source of truth. No giraph command SHALL commit, push, or fetch an index store. Deletion of an index store SHALL be safe at any time, and the server SHALL rebuild it from the graph repository. Every table name SHALL carry the schema version. A server SHALL NOT drop a table of another schema version in a shared database. A SQLite slot file of another schema version, or one that SQLite reports as corrupt, SHALL be removed and rebuilt.

#### Scenario: Deleted store
- **WHEN** a user deletes the `index` directory while no server runs and then calls `graph_status`
- **THEN** the server rebuilds the store and the result equals the result before the deletion

#### Scenario: Not in a graph commit
- **WHEN** a hook writes a graph commit while a store file exists
- **THEN** the tree of the graph commit holds only `deltas/<sha>.jsonl` entries

### Requirement: Slots
An index store SHALL hold at most one graph revision for each slot. The slot key SHALL be the pair of a namespace and a worktree id. The worktree id SHALL be `main` for the graph repository and `<id>` for the graph worktree `<graph repo>.worktrees/<id>`. For SQLite the namespace SHALL be `local`. For a network store the namespace SHALL default to `<host name>:<absolute path of the graph common dir>`, `GIRAPH_INDEX_NAMESPACE` SHALL override it, and the server SHALL drop each slot whose last use is older than 30 days. A slot SHALL record its graph commit id, the engine fingerprint of its fold, and the schema version. At start, the server SHALL drop each slot whose graph worktree no longer exists under the `prunable` rule of `graph-repo-sync`.

#### Scenario: Two worktrees
- **WHEN** servers run in the main worktree and in a linked worktree at different commits
- **THEN** each server answers from its own slot and neither slot changes the other

#### Scenario: Two clones in one store
- **WHEN** two clones with different graph repository paths use one store
- **THEN** their slots have different namespaces and neither clone changes a slot of the other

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

### Requirement: Validated advance with compare-and-set
The generic driver SHALL move a slot from revision `from` to revision `to` only when the slot holds `from` at the start of the write transaction. Otherwise it SHALL change nothing and report the current revision. Before it writes each delta, it SHALL load the pre-state rows of the keys that the delta touches and SHALL validate the delta with the shared validator of `graph::fold`. The validator SHALL fail with an error when it needs a key that the loader did not load. A rejected delta SHALL roll back the whole transaction. A full reset SHALL clear the slot and write the full fold in one transaction. Backends SHALL NOT validate deltas themselves.

#### Scenario: Two servers advance one slot
- **WHEN** two servers for one worktree both try to advance the slot from `R` to `G`
- **THEN** one advance commits and the other reports that the slot holds `G`
- **AND** the slot holds the fold of `G` once

#### Scenario: Rejected delta
- **WHEN** a delta in the chain removes an edge that the slot does not hold
- **THEN** the slot keeps its old revision and its old rows

### Requirement: Shared delta validator
`graph::fold` SHALL provide one validator over a pre-state reader. It SHALL accept a delta exactly when `fold::apply` accepts it on the same pre-state. The working overlay and the store driver SHALL use it, with the pre-state that the shared loader reads for the touched keys.

#### Scenario: Validator equals apply
- **WHEN** a property test generates random pre-states and random deltas
- **THEN** the validator, with a pre-state that the shared loader read from the `memory` backend, accepts a delta exactly when `fold::apply` succeeds on a copy of the full pre-state

### Requirement: Connection interface
The `store` module SHALL open every backend through one function `store::connect(url, options)`. The URL type SHALL accept `memory:`, `sqlite:`, `sqlite:<absolute directory>`, `postgres://...`, and `postgresql://...`. The options SHALL hold the maximum pool size, the acquire timeout, the statement timeout, and the namespace. `connect` SHALL create the schema with statements that do nothing when the schema exists, and SHALL drop and create the schema again when its version differs from the binary. A URL that holds a password SHALL print with the password replaced by `***` in every log line, error, and result.

#### Scenario: Password redaction
- **WHEN** the server gets `--store postgres://u:secret@h/db` and the connection fails
- **THEN** no log line, error, or result contains `secret`

### Requirement: Backends and selection
The binary SHALL provide the backend `memory` and, with the default cargo feature `store-sqlite`, the backend `sqlite`. The server SHALL select the backend from `--store <url>`, else from `GIRAPH_INDEX_URL`, else from the git config key `giraph.indexUrl` in the source common config, else from the default. The server SHALL refuse a URL with a password in a git config key, with a message that names the key. The default SHALL be `sqlite:` when the binary has `store-sqlite`, else `memory:`. A `postgres://` value in a binary without the cargo feature `store-postgres` SHALL fail with the message `postgres index backend not built`, and this change SHALL NOT provide that feature. A later Postgres backend SHALL need no change to the driver, the server, the query layer, or the conformance suite. The server SHALL NOT read a store URL from `.giraph.toml`. When the selected store cannot open, the server SHALL log the error and use `memory:` for the session.

#### Scenario: Git config selects the store
- **WHEN** `git config giraph.indexUrl memory:` is set, no `--store` is given, and `GIRAPH_INDEX_URL` is unset
- **THEN** `graph_status` has `view.store` `memory`

#### Scenario: Password in git config
- **WHEN** `giraph.indexUrl` is `postgres://u:secret@h/db`
- **THEN** the server refuses the URL, names `giraph.indexUrl`, and prints no part of `secret`

#### Scenario: Environment selects memory
- **WHEN** `GIRAPH_INDEX_URL` is `memory:` and a client calls `graph_status`
- **THEN** `view.store` is `memory` and no store file exists

#### Scenario: Unusable store file
- **WHEN** the store directory belongs to another user
- **THEN** the server logs one line, `graph_status` answers with `view.store` `memory`, and the server changes no file in that directory

### Requirement: Store location and permissions
The `sqlite` backend with the default path SHALL keep one file per slot, `<graph common dir>/giraph/index/<worktree>.sqlite`. The server SHALL create the directories `giraph` and `index` with mode 0700. It SHALL refuse a directory that is a symbolic link, belongs to another user, or others can open. Before it connects, it SHALL check that the database file and its `-wal` and `-shm` files are each absent or a regular file of this user.

#### Scenario: Symbolic link
- **WHEN** `<graph common dir>/giraph/index/main.sqlite-wal` is a symbolic link
- **THEN** the server does not open the store file and uses `memory:`

#### Scenario: Long reset in another worktree
- **WHEN** a server resets the slot of one worktree for a long time
- **THEN** a server of another worktree reads and writes its own slot without a busy error

### Requirement: Conformance suite
Each backend SHALL pass one generic conformance suite. The suite SHALL check that after an advance or a reset to a graph commit, every primitive read equals the same read over the in-memory fold of that commit, on random commit sequences. It SHALL check that a rejected delta and a compare-and-set failure change nothing, and that a read transaction sees one committed state. It SHALL check that two concurrent advances of one slot from two connections commit once, also when the slot is empty. For persistent backends it SHALL check that a process killed during a write leaves the old state.

#### Scenario: Conformance run
- **WHEN** a developer runs `cargo test --test store_conformance`
- **THEN** the suite passes for `memory` and for `sqlite`

