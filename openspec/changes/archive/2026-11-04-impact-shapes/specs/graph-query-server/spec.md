## ADDED Requirements

### Requirement: Impact shape
`impact` SHALL accept an optional `shape`: `full` (the default), `names`, or `files`. In the `full` shape each item SHALL be `depth` and the full `node`. In the `names` shape each item SHALL carry only `id`, `name`, `kind`, `file`, and `depth`, in the order of the `full` shape. In the `files` shape the server SHALL group the reached nodes by their partition: the `file` of the node, and `<dir>/` for a Folder node. Each item SHALL carry only `file`, `depth`, and `count`. `depth` SHALL be the smallest depth of a reached node in that partition. `count` SHALL be the number of reached nodes in that partition. The items SHALL be in order of `depth`, then the byte order of `file`.

The limit of 1,000 nodes SHALL apply to the walk, before the grouping. Before the 1 MiB cap, `truncated` SHALL be the same in every shape of one call; the 1 MiB cap MAY also set it. A `shape` other than `full`, `names`, or `files` SHALL be a tool error. A call without `shape` SHALL return the same result as a call with `shape` `full`.

#### Scenario: Impact names shape
- **WHEN** `x` calls `y` and `y` calls `z`, and a client calls `impact` of `z` with `shape` `names`
- **THEN** each item has exactly the keys `id`, `name`, `kind`, `file`, and `depth`
- **AND** the ids are the ids of the `full` shape, in the same order

#### Scenario: Impact files shape
- **WHEN** the reached nodes of an `impact` call lie in `a.py` at depth 1 and 2 and in `b.py` at depth 2, and a client calls `impact` with `shape` `files`
- **THEN** the items are `{file: a.py, depth: 1, count: 2}` and `{file: b.py, depth: 2, count: 1}`, in that order
- **AND** the sum of `count` equals the number of items of the `names` shape

#### Scenario: Files at one depth
- **WHEN** the reached nodes at depth 1 lie in `b.py` and `a.py`, and a client calls `impact` with `shape` `files`
- **THEN** the item of `a.py` comes before the item of `b.py`, whatever the order of the node ids

#### Scenario: Truncated in every shape
- **WHEN** 1,100 functions in `c.py` call one function, and a client calls `impact` of that function in each shape
- **THEN** `truncated` is true in the `full`, `names`, and `files` shapes
- **AND** the `files` shape has the one item `{file: c.py, depth: 1, count: 1000}`

#### Scenario: Impact default unchanged
- **WHEN** a client calls `impact` without `shape`, and again with `shape` `full`
- **THEN** both results are equal

#### Scenario: Bad impact shape
- **WHEN** a client calls `impact` with `shape` `other`, or with `shape` `3`
- **THEN** each call is a tool error
