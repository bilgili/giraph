## ADDED Requirements

### Requirement: Schema and package kinds in queries
`search_nodes` and `get_node` SHALL accept `Table`, `View`, and `Package` in `kinds`. `impact`, `file_graph`, and `callees` SHALL accept `REFERENCES` and `DEPENDS_ON` in `kinds` and `edge_kinds`. An absent `kinds` of `impact` SHALL keep its current meaning and SHALL NOT include the new edge kinds.

#### Scenario: Packages that depend on a package
- **WHEN** `app` and `cli` depend on `core`, and a client calls `impact` of the node `core` with `kinds` `["DEPENDS_ON"]`
- **THEN** the result holds `app` and `cli` at depth 1
