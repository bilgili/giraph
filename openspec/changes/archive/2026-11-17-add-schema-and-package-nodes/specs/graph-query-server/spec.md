## ADDED Requirements

### Requirement: Schema and package kinds in queries
`search_nodes` and `get_node` SHALL accept `Table`, `View`, and `Package` in `kinds` and `kind`. `impact` SHALL accept `REFERENCES` and `DEPENDS_ON` in `kinds`, and `file_graph` SHALL accept them in `edge_kinds`. An absent `kinds` of `impact` SHALL keep its current meaning and SHALL NOT include the new edge kinds. With `include_unproven`, `impact` SHALL also follow `REFERENCES` and `DEPENDS_ON` edges by name, for each of these kinds that the request names, and for both when `kinds` is empty. A `REFERENCES` edge SHALL match when its `to_name` matches the node name by the `callers` rule. A `DEPENDS_ON` edge SHALL match only when its source `Package` node and the target `Package` node have the same ecosystem label and their package keys are equal. The `DEPENDS_ON` match SHALL NOT use a `.` suffix rule.

#### Scenario: A dependency of another ecosystem does not match
- **WHEN** `pyproject.toml` depends on `core` by name, and a client calls `impact` of the Cargo `Package` node `core` with `kinds` `["DEPENDS_ON"]` and `include_unproven` true
- **THEN** the result does not hold the Python package

#### Scenario: Packages that depend on a package
- **WHEN** `app` and `cli` depend on `core`, and a client calls `impact` of the node `core` with `kinds` `["DEPENDS_ON"]`
- **THEN** the result holds `app` and `cli` at depth 1

#### Scenario: Tables that reference a table of another file
- **WHEN** the table `orders` of `002_orders.sql` has a `REFERENCES` edge with `to_name` `customers`, and a client calls `impact` of the `Table` node `customers` with `kinds` `["REFERENCES"]` and `include_unproven` true
- **THEN** the result holds `orders` at depth 1
- **AND** the same call with `include_unproven` false holds no node
