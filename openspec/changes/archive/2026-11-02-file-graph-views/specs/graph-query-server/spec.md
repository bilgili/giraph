## ADDED Requirements

### Requirement: File graph arguments
`file_graph` SHALL accept an optional `edge_kinds` list. The server SHALL filter `out_edges` and `in_edges` to those kinds before the 500-item limit of each list. An absent or empty list SHALL mean every kind. `edge_kinds` SHALL NOT change `deps`.

`file_graph` SHALL accept an optional `shape`: `full` (the default) or `names`. In the `names` shape each node SHALL carry only `id`, `kind`, `name`, `qn`, and `span`. In the `names` shape `out_edges` and `in_edges` SHALL each be an object with `count` and `truncated` and no `items`. `count` SHALL be the number of edges that the `full` shape lists before the 1 MiB cap, at most 500. `truncated` SHALL be true when the 500-item limit cut the list. In the `names` shape `deps` SHALL be as in the `full` shape.

A `shape` other than `full` or `names` SHALL be a tool error. A call with only `path` SHALL return the same result as a call with `shape` `full` and `edge_kinds` `[]`.

#### Scenario: File graph names shape
- **WHEN** `a.py` defines `f` and `C.m`, `C.m` calls `f`, and a client calls `file_graph` with `path` `a.py` and `shape` `names`
- **THEN** each node in `nodes.items` has exactly the keys `id`, `kind`, `name`, `qn`, and `span`
- **AND** `out_edges` and `in_edges` are objects with exactly the keys `count` and `truncated`
- **AND** `out_edges.count` equals the length of `out_edges.items` of the `full` shape, and `deps` holds the same items as the `full` shape

#### Scenario: File graph edge kinds
- **WHEN** the nodes of `a.py` have outgoing `CALLS` and `USAGE` edges, and a client calls `file_graph` with `path` `a.py` and `edge_kinds` `["CALLS"]`
- **THEN** every edge in `out_edges.items` and `in_edges.items` has `kind` `CALLS`
- **AND** the same call without `edge_kinds` holds the `USAGE` edges too

#### Scenario: Filter before the limit
- **WHEN** the nodes of a file have 501 outgoing `CALLS` edges and one outgoing `USAGE` edge, and a client calls `file_graph` with `edge_kinds` `["USAGE"]`
- **THEN** `out_edges` holds that one `USAGE` edge and `truncated` is false
- **AND** the same call without `edge_kinds` holds 500 `CALLS` edges and `truncated` is true

#### Scenario: File graph default unchanged
- **WHEN** a client calls `file_graph` with only `path`, and again with `shape` `full` and `edge_kinds` `[]`
- **THEN** both results are equal
- **AND** each node carries `id`, `kind`, `label`, `file`, `qn`, `sig`, `name`, `span`, and `exported`

#### Scenario: Bad arguments
- **WHEN** a client calls `file_graph` with `shape` `other`, or with `shape` `3`, or with `edge_kinds` `["NOPE"]`
- **THEN** each call is a tool error
