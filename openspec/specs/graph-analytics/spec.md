# graph-analytics Specification

## Purpose
TBD - created by archiving change add-hub-and-cycle-analysis. Update Purpose after archive.
## Requirements
### Requirement: Hub score
The hub score of a node SHALL be its count of proven `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS` edges in the requested direction. A proven edge SHALL be an edge whose target is a node. `USAGE` and `TYPE_REF` edges SHALL NOT count. An edge from a node to itself SHALL NOT count. A node with the score 0 SHALL NOT be ranked. Nodes SHALL be ranked by score, highest first, with ties by node id.

#### Scenario: Star
- **WHEN** five functions call `log`, and two functions call `parse`
- **THEN** `log` ranks above `parse` with direction `in`

#### Scenario: Unresolved base
- **WHEN** a class has an `INHERITS` edge to the name `Base` and no proven base
- **THEN** that edge does not count for the class with direction `out`

### Requirement: Dependency cycles
At the `file` level, the cycle graph SHALL have one vertex per `File` node and an edge from `a` to `b` when a node of file `a` has an `IMPORTS` edge to a node whose file is `b` and `a` is not `b`. At the `symbol` level, the cycle graph SHALL have the proven `CALLS` edges between nodes of kind `Class`, `Function`, `Method`, or `Variable`. A cycle SHALL be a strongly connected component with two or more vertices. The algorithm SHALL visit the vertices in id order and their neighbours in id order. Components SHALL be sorted by size, largest first, then by their lowest vertex id. The members of a component SHALL be sorted by id.

#### Scenario: Import cycle
- **WHEN** `a.py` imports `b`, `b.py` imports `c`, and `c.py` imports `a`
- **THEN** the file level has one cycle with `a.py`, `b.py`, and `c.py`

#### Scenario: Recursion
- **WHEN** the function `walk` calls itself and no other function
- **THEN** the symbol level has no cycle

#### Scenario: Self-import
- **WHEN** `a.py` imports a module of `a.py` and no other file imports `a.py`
- **THEN** the file level has no cycle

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

### Requirement: Orientation report
`giraph report [--rev <rev>] [-o <file>]` SHALL write one Markdown page for the fold of the accepted tag of `<rev>` (default `HEAD`). The command SHALL NOT write the graph repository. The page SHALL name the source commit, the graph commit, and the giraph version. The page SHALL have the sections Summary, Hubs, Cycles, Communities, Bridges, and Suggested questions, in this order. A section with no data SHALL hold the line `None.` The Summary SHALL give the node and edge counts per kind, the `CALLS` share of all `CALLS` and `USAGE` edges, and the languages with file counts. Hubs SHALL hold at most 10 nodes by the hub score with direction `in`. Cycles SHALL hold at most 5 file-level cycles. Communities SHALL hold at most 10 communities. Bridges SHALL hold at most 5 bridges. Suggested questions SHALL come from fixed templates over the other sections, SHALL name the tool to call, and SHALL be at most 7. The same fold and the same giraph version SHALL give byte-identical pages. The page SHALL be at most 16,000 bytes.

#### Scenario: Empty graph
- **WHEN** the fold has no proven edge, and a user runs `giraph report`
- **THEN** the page has all six sections, and Hubs, Cycles, Communities, and Bridges each hold `None.`

#### Scenario: Size limit
- **WHEN** the fold has 200,000 nodes
- **THEN** the page is at most 16,000 bytes

#### Scenario: No graph commit
- **WHEN** a user runs `giraph report --rev <rev>` and `<rev>` has no accepted tag
- **THEN** the command exits with status 1 and names `giraph backfill`

