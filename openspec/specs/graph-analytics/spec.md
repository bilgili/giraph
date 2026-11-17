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

