## ADDED Requirements

### Requirement: Hub score
The hub score of a node SHALL be its count of proven `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS` edges in the requested direction. `USAGE` and `TYPE_REF` edges SHALL NOT count. Nodes SHALL be ranked by score, highest first, with ties by node id.

#### Scenario: Star
- **WHEN** five functions call `log`, and two functions call `parse`
- **THEN** `log` ranks above `parse` with direction `in`

### Requirement: Dependency cycles
At the `file` level, the cycle graph SHALL have one vertex per `File` node and an edge from `a` to `b` when `a` has a resolved `IMPORTS` edge to a node whose file is `b` and `a` is not `b`. At the `symbol` level, the cycle graph SHALL have the proven `CALLS` edges between symbol nodes. A cycle SHALL be a strongly connected component with two or more vertices. Components SHALL be sorted by size, largest first, then by their lowest vertex id. The members of a component SHALL be sorted by id.

#### Scenario: Import cycle
- **WHEN** `a.py` imports `b`, `b.py` imports `c`, and `c.py` imports `a`
- **THEN** the file level has one cycle with `a.py`, `b.py`, and `c.py`

#### Scenario: Recursion
- **WHEN** the function `walk` calls itself and no other function
- **THEN** the symbol level has no cycle
