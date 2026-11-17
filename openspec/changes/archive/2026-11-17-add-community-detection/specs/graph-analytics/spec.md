## ADDED Requirements

### Requirement: Deterministic communities
giraph SHALL compute communities by a local search for high modularity at resolution 1 over the symbol nodes of a fold. Each community SHALL be connected by its input edges. Symbol nodes SHALL be the nodes of kind `Class`, `Function`, `Method`, and `Variable`. The input edges SHALL be the proven `CALLS`, `INHERITS`, `IMPLEMENTS`, and `READS` edges between two different symbol nodes. A proven edge SHALL be an edge whose target is a node. A symbol node with no input edge SHALL NOT be a member of a community. The algorithm SHALL visit nodes in id order, SHALL make no random choice, and SHALL break each tie by the lowest label. The same fold and the same giraph version SHALL give the same communities on every target.

#### Scenario: Two runs
- **WHEN** giraph computes the communities of one graph commit twice, in two processes
- **THEN** both results are byte-identical

#### Scenario: Isolated function
- **WHEN** a function has no input edge
- **THEN** no community holds it

### Requirement: Community label and cohesion
The id of a community SHALL be the lowest node id of its members. The label of a community SHALL be the longest common prefix of whole `.`-separated segments of the member qualified names, when that prefix is not empty. Otherwise the label SHALL be the name of the member with the highest degree, with the lowest id on a tie. When two or more communities have the same label, each of these labels SHALL get the suffix ` (<name>)`, where `<name>` is the name of its member with the highest degree, with the lowest id on a tie. The internal pair count of a community SHALL be the count of distinct ordered member pairs `(u, v)`, with `u` not `v`, that have an input edge from `u` to `v`. The cohesion SHALL be the internal pair count divided by `n * (n - 1)`, where `n` is the size, rounded to 3 decimals. A community of one node SHALL have cohesion 0.

#### Scenario: Shared prefix
- **WHEN** a community holds `store.sqlite.open` and `store.sqlite.read`
- **THEN** its label is `store.sqlite`

#### Scenario: Partial segment
- **WHEN** a community holds `store.sqlite_x.f` and `store.sqlite.g`
- **THEN** its label is `store`

#### Scenario: Same label
- **WHEN** two communities both get the label `store.sqlite`, and their members with the highest degree are `open` and `read`
- **THEN** their labels are `store.sqlite (open)` and `store.sqlite (read)`

### Requirement: Bridge rule
A bridge SHALL be an input edge whose two ends are in two different communities. Bridges SHALL be sorted by the number of input edges between the same two communities, lowest first, then by the product of the two community sizes, highest first, then by the edge in canonical order.

#### Scenario: Single link first
- **WHEN** communities `A` and `B` have one edge between them, and communities `A` and `C` have three edges between them
- **THEN** the edge between `A` and `B` comes before each edge between `A` and `C`

### Requirement: Derived data stays out of the graph
giraph SHALL NOT write communities to the deltas, the tags, or the graph repository. The server MAY keep them in memory or in the index store, keyed by the graph commit.

#### Scenario: Delete the store
- **WHEN** a user deletes the index store and a client calls `communities`
- **THEN** the server computes the same communities again
