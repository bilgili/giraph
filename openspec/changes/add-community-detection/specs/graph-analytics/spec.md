## ADDED Requirements

### Requirement: Deterministic communities
giraph SHALL compute communities with the Leiden algorithm over the symbol nodes of a fold. Symbol nodes SHALL be the nodes of kind `Class`, `Function`, `Method`, and `Variable`. The input edges SHALL be the proven `CALLS`, `IMPORTS`, `INHERITS`, and `IMPLEMENTS` edges between symbol nodes. The algorithm SHALL visit nodes in id order and SHALL use a fixed seed. The same fold and the same giraph version SHALL give the same communities on every target.

#### Scenario: Two runs
- **WHEN** giraph computes the communities of one graph commit twice, in two processes
- **THEN** both results are byte-identical

### Requirement: Community label and cohesion
The label of a community SHALL be the longest common qualified-name prefix of its members when that prefix is not empty. Otherwise the label SHALL be the name of the member with the highest degree, with the lowest id on a tie. The cohesion of a community SHALL be its internal edge count divided by `n * (n - 1)`, where `n` is its size. A community of one node SHALL have cohesion 0.

#### Scenario: Shared prefix
- **WHEN** a community holds `store.sqlite.open` and `store.sqlite.read`
- **THEN** its label is `store.sqlite`

### Requirement: Derived data stays out of the graph
giraph SHALL NOT write communities to the deltas, the tags, or the graph repository. The index store MAY keep them, keyed by the graph commit and the algorithm version.

#### Scenario: Delete the store
- **WHEN** a user deletes the index store and a client calls `communities`
- **THEN** the server computes the same communities again
