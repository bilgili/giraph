## ADDED Requirements

### Requirement: Reads in impact and file graph
`impact` SHALL accept `READS` in `kinds`, and `file_graph` SHALL accept `READS` in `edge_kinds`. An absent `kinds` of `impact` SHALL NOT include `READS`. An empty `kinds` SHALL include it. An edge item of the `full` shape with the kind `READS` SHALL carry `strength` `proven`.

#### Scenario: Readers of a constant
- **WHEN** `a` and `b` have `READS` edges to the Variable node `LIMIT`, and a client calls `impact` of `LIMIT` with `kinds` `["READS"]` and `depth` 1
- **THEN** the result holds `a` and `b` at depth 1

#### Scenario: Default kinds
- **WHEN** a client calls `impact` of `LIMIT` with no `kinds`
- **THEN** no node is in the result only because of a `READS` edge
