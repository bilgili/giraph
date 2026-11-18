## ADDED Requirements

### Requirement: Strict tool arguments
A tool call with an argument name that the input schema of the tool does not define SHALL be a tool error. The rule SHALL hold for every tool of the tool list. The error text SHALL name the argument and SHALL list the argument names of the tool. The tool SHALL NOT run. A known argument with the value `null` SHALL count as absent. Each input schema SHALL carry `additionalProperties` false.

#### Scenario: Wrong argument name
- **WHEN** a client calls `search_nodes` with `query` `Buffer` and `match` `exact`
- **THEN** the result has `isError` true and names `match`
- **AND** the error text lists `mode`

#### Scenario: History tool
- **WHEN** a client calls `history` with `name` `f` and `sort` `oldest`
- **THEN** the result has `isError` true and names `sort`

#### Scenario: Null value
- **WHEN** a client calls `search_nodes` with `query` `f` and `file_prefix` `null`
- **THEN** the result equals the result of the call without `file_prefix`

### Requirement: Node reference by qualified name
`callers`, `callees`, and `impact` SHALL accept one of three node references: `id`; `qn` with the optional arguments `file`, `kind`, and `line`; or `file` with `kind` `Module` or `File` and no `qn`. Any other mix of these arguments SHALL be a tool error. `kind` SHALL be a node kind, and `line` SHALL be the first line of the node.

With `qn`, the candidates SHALL be the nodes whose qualified name equals the text, or, when `file` is given, whose name inside that file equals the text, and that pass `file`, `kind`, and `line`. `file` SHALL match the file of a node and the partition `<dir>/` of a Folder node. When there is no such node, the candidates SHALL be the nodes whose qualified name ends with `.` and the text and that pass the same arguments; the store SHALL select them by a suffix match, so a count of other nodes that only contain the text does not limit the result. With no `file` and no `kind`, a node of a data row SHALL NOT be a candidate. One candidate SHALL be the target. No candidate, or more than one candidate, SHALL be a tool error; the error for more than one candidate SHALL list at most 10 of them with their qualified name, kind, file, and line. A reference with `file` and `kind` `Module` SHALL name the file module of that path, and with `kind` `File` the File node of that path. `get_node` with `qn` SHALL use the same candidate rule, SHALL accept `line`, and SHALL return every candidate.

#### Scenario: Callers by name
- **WHEN** one node of the view has the qualified name `src.skinny.bringup.plan_bringup`, and a client calls `callers` with `qn` `plan_bringup`
- **THEN** the result is the result of `callers` with the id of that node

#### Scenario: Import path
- **WHEN** a client calls `get_node` with `qn` `skinny.gfx.resources.Buffer`, and one node has the qualified name `src.skinny.gfx.resources.Buffer`
- **THEN** the result holds that node

#### Scenario: Two matches
- **WHEN** `backend_select.py` and `gfx/__init__.py` each define `select_backend`, a JSON file has a key `select_backend`, and a client calls `callers` with `qn` `select_backend`
- **THEN** the result has `isError` true and lists the two functions with their files, and not the key
- **AND** the same call with `file` `src/skinny/backend_select.py` returns the callers of that node

#### Scenario: Root file with a shared name
- **WHEN** `index.ts` and `pkg/__init__.py` each define a function with the qualified name `f`, and a client calls `callees` with `qn` `f` and `file` `pkg/__init__.py`
- **THEN** the result is the result of `callees` with the id of the function of `pkg/__init__.py`

#### Scenario: Two nodes of one name in one file
- **WHEN** a Python class has a property getter `x` at line 8 and its setter `x` at line 12, and a client calls `callers` with `qn` `Widget.x`, the file, and `line` 12
- **THEN** the result is the result of `callers` with the id of the setter

#### Scenario: Module reference
- **WHEN** a client calls `impact` with `file` `src/skinny/backend_select.py`, `kind` `Module`, `kinds` `["IMPORTS"]`, and `depth` 1
- **THEN** the result is the result of `impact` with the id of the file module of that path

#### Scenario: Edge kind in place of a node kind
- **WHEN** a client calls `callers` with `qn` `f` and `kind` `CALLS`
- **THEN** the result has `isError` true and names `kinds`

### Requirement: Search field default
`search_nodes` with no `field` SHALL match the query against the qualified name and against the name of a node. With `mode` `exact`, a node SHALL match when either equals the query. With `mode` `prefix`, a node SHALL match when either starts with the query. With `field`, only that field SHALL match.

#### Scenario: Exact bare name
- **WHEN** a client calls `search_nodes` with `query` `Buffer` and `mode` `exact`, and a class has the name `Buffer` and the qualified name `src.skinny.gfx.resources.Buffer`
- **THEN** the result holds that class
- **AND** the result does not hold the class `BufferUsage`

### Requirement: Brief shape
In the `brief` shape of `search_nodes`, `callers`, `callees`, and `impact`, the result SHALL have `groups` in place of `items`, and SHALL keep every other top-level field of the tool. Each group SHALL be `{file, hits}`. The file of a Folder node SHALL be `<dir>/`. The groups SHALL be in the byte order of `file`. The hits of a group SHALL be in the order of line, then name, then node id. A hit SHALL be a list: the name of the node inside its file by the `qn` rule of `commit_changes`, the first line of the node, and then, for `search_nodes` the kind, for a `USAGE` hit of `callers` or `callees` the text `?`, and for `impact` the depth. A hit that is the file module SHALL have the name `<module>`, and a hit that is the File node SHALL have the name `<file>`. The `callees` result SHALL also have `names`: the sorted, distinct names of its name-targeted edges. A `brief` result SHALL hold no node id. `limit` SHALL count hits. The `impact` limit of 1,000 nodes SHALL apply before the grouping. For each hit, a node reference with `qn` set to the name of the hit, `file` set to the file of its group, and `line` set to its line SHALL name that node, unless two nodes of the group have the same name and the same line. The 1 MiB cap SHALL apply to a `brief` result: the server SHALL cut it at the last whole hit and set `truncated` true.

#### Scenario: Brief callers
- **WHEN** `HeadlessRenderer.__init__` at line 156 of `src/skinny/headless.py` has a `CALLS` edge to a node, and `render_linear` at line 90 of `src/skinny/pbrt/parity.py` has a `USAGE` edge with the name of that node
- **THEN** `callers` with `include_unproven` true and `shape` `brief` returns the group `{"file":"src/skinny/headless.py","hits":[["HeadlessRenderer.__init__",156]]}` and the group `{"file":"src/skinny/pbrt/parity.py","hits":[["render_linear",90,"?"]]}`

#### Scenario: Follow-up call
- **WHEN** a client takes the hit `["HeadlessRenderer.__init__",156]` of the group with the file `src/skinny/headless.py` and calls `callees` with `qn` `HeadlessRenderer.__init__` and that `file`
- **THEN** the result is the result of `callees` with the id of that node

#### Scenario: Caller at module level
- **WHEN** the module-level code of `tools/run.py` calls a function, and a client calls `callers` of that function with `shape` `brief`
- **THEN** the group of `tools/run.py` has the hit `["<module>",1]`

#### Scenario: Every hit names its node
- **WHEN** a client takes each hit of a `brief` answer and calls `get_node` with `qn` set to the name of the hit, `file` set to the file of its group, and `line` set to its line
- **THEN** each call returns exactly the node of the hit, also for a Folder hit, for a function `run` next to a method `A.run` in the same file, and for a property getter and setter of one name

#### Scenario: Brief answer over the size cap
- **WHEN** a `brief` answer of `search_nodes` would hold more than 1 MiB
- **THEN** the result holds at most 1 MiB, ends at a whole hit, and has `truncated` true

#### Scenario: Suffix with many similar names
- **WHEN** one node has the qualified name `a.f`, 10,001 nodes have qualified names that start with `big.f_`, and a client calls `callers` with `qn` `f`
- **THEN** the result is the result of `callers` with the id of `a.f`

### Requirement: Search order, total, and data files
`search_nodes` SHALL return the matches of the request in this order: the nodes whose name equals the query, then the nodes whose name starts with the query, then the other matches. Inside each part the order SHALL be the byte order of the qualified name, then the node id. `kinds`, `file_prefix`, `field`, and `mode` SHALL select the matches before the order applies. A result that `limit` cuts SHALL carry `total`: the number of matches, which the server SHALL stop counting at 10,000. When the request has no `kinds` and no `file_prefix`, and `include_data` is not `true`, a node of a file of a data row SHALL NOT be a match, except a File node or a Folder node. `limit`, `truncated`, and `total` SHALL apply to the matches after that rule.

#### Scenario: Exact name first
- **WHEN** 60 nodes have a qualified name that contains `restir`, one of them has the name `restir`, and a client calls `search_nodes` with `query` `restir`
- **THEN** the node with the name `restir` is the first item
- **AND** the result has `truncated` true and `total` 60

#### Scenario: Kinds before the order
- **WHEN** a function and a class both have the name `Plan`, and a client calls `search_nodes` with `query` `Plan` and `kinds` `["Class"]`
- **THEN** the result holds the class and not the function

#### Scenario: Data file left out
- **WHEN** `tests/assets/snapshot.json` has a key `helper` and `util.py` defines the function `helper`, and a client calls `search_nodes` with `query` `helper` and `mode` `exact`
- **THEN** the result holds the function and not the key
- **AND** the same call with `include_data` true holds both

#### Scenario: Data nodes do not empty a page
- **WHEN** 60 keys of JSON files and 5 Python functions match a query, and a client calls `search_nodes` with `limit` 50
- **THEN** the result holds the 5 functions, `truncated` is false, and the result has no `total`

### Requirement: Commit subjects in history
The `history` result SHALL carry `commits`: an object that maps the full sha of each commit of the page to `subject` and `date`. `subject` SHALL be the subject of the commit as git gives it with `%s` (the first paragraph of the message on one line), cut at 72 characters. After the 1 MiB cap cuts the items, `commits` SHALL hold only the commits of the items that stay. `date` SHALL be the committer date as `YYYY-MM-DD`.

#### Scenario: History page
- **WHEN** a client calls `history` with `name` `select_backend`, and the page has items of four commits
- **THEN** `commits` has four entries, and each has a `subject` and a `date`

## MODIFIED Requirements

### Requirement: Lookup and hit shapes
`search_nodes`, `callers`, and `callees` SHALL each accept an optional `shape`: `full` (the default), `names`, or `brief`. In the `names` shape of `search_nodes` each node SHALL carry only `id`, `kind`, `name`, `qn`, `file`, and `span`. In the `names` shape of `callers` and `callees` each hit SHALL carry `kind`, the kind of its edge. When the hit has a node, the hit SHALL carry `id`, `name`, and `file` of that node. When the hit has no node, a `callers` hit SHALL carry `from` (the id of the caller), and a `callees` hit SHALL carry `to` (the id of the target) when the edge targets a node. When the edge targets a name, the hit SHALL carry `to_name`. A hit SHALL carry no other key. The items of a `names` shape SHALL be the items of the `full` shape of the same call, in the same order. The requirement "Brief shape" describes the `brief` shape. A `shape` other than `full`, `names`, or `brief` SHALL be a tool error. A call without `shape` SHALL return the same result as a call with `shape` `full`.

#### Scenario: Search names shape
- **WHEN** a client calls `search_nodes` with `query` `f` and `shape` `names`
- **THEN** each item has exactly the keys `id`, `kind`, `name`, `qn`, `file`, and `span`
- **AND** the ids are the ids of the `full` shape, in the same order

#### Scenario: Callers names shape
- **WHEN** `C.m` calls `f`, and a client calls `callers` of `f` with `include_unproven` true and `shape` `names`
- **THEN** each `CALLS` item has exactly the keys `kind`, `id`, `name`, and `file`, and each `USAGE` item has these keys and `to_name`
- **AND** one item has `name` `m`

#### Scenario: Callee by name
- **WHEN** a callee of a node is a `USAGE` edge with a name target and no node, and a client calls `callees` of that node with `shape` `names`
- **THEN** the item of that edge has exactly the keys `kind` and `to_name`

#### Scenario: Hit shapes default unchanged
- **WHEN** a client calls `search_nodes`, `callers`, or `callees` without `shape`, and again with `shape` `full`
- **THEN** both results are equal

#### Scenario: Bad hit shape
- **WHEN** a client calls `search_nodes`, `callers`, or `callees` with `shape` `other`, or with `shape` `3`
- **THEN** each call is a tool error

### Requirement: Impact shape
`impact` SHALL accept an optional `shape`: `full` (the default), `names`, `files`, or `brief`. In the `full` shape each item SHALL be `depth` and the full `node`. In the `names` shape each item SHALL carry only `id`, `name`, `kind`, `file`, and `depth`, in the order of the `full` shape. In the `files` shape the server SHALL group the reached nodes by their partition: the `file` of the node, and `<dir>/` for a Folder node. Each item SHALL carry only `file`, `depth`, and `count`. `depth` SHALL be the smallest depth of a reached node in that partition. `count` SHALL be the number of reached nodes in that partition. The items SHALL be in order of `depth`, then the byte order of `file`. The requirement "Brief shape" describes the `brief` shape.

The limit of 1,000 nodes SHALL apply to the walk, before the grouping. Before the 1 MiB cap, `truncated` SHALL be the same in every shape of one call; the 1 MiB cap MAY also set it. A `shape` other than `full`, `names`, `files`, or `brief` SHALL be a tool error. A call without `shape` SHALL return the same result as a call with `shape` `full`.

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
- **THEN** `truncated` is true in the `full`, `names`, `files`, and `brief` shapes
- **AND** the `files` shape has the one item `{file: c.py, depth: 1, count: 1000}`

#### Scenario: Impact brief shape
- **WHEN** `y` at line 4 of `a.py` calls `z`, `x` at line 9 of `a.py` calls `y`, and a client calls `impact` of `z` with `shape` `brief`
- **THEN** the result has the one group `{"file":"a.py","hits":[["y",4,1],["x",9,2]]}`

#### Scenario: Impact default unchanged
- **WHEN** a client calls `impact` without `shape`, and again with `shape` `full`
- **THEN** both results are equal

#### Scenario: Bad impact shape
- **WHEN** a client calls `impact` with `shape` `other`, or with `shape` `3`
- **THEN** each call is a tool error

### Requirement: File graph arguments
`file_graph` SHALL accept an optional `edge_kinds` list. The server SHALL filter `out_edges` and `in_edges` to those kinds before the 500-item limit of each list. An absent or empty list SHALL mean every kind. `edge_kinds` SHALL NOT change `deps`.

`file_graph` SHALL accept an optional `shape`: `full` (the default), `names`, `edges`, or `outline`. In the `names` shape each node SHALL carry only `id`, `kind`, `name`, `qn`, and `span`. In the `names` shape `out_edges` and `in_edges` SHALL each be an object with `count` and `truncated` and no `items`. `count` SHALL be the number of edges that the `full` shape lists before the 1 MiB cap, at most 500. `truncated` SHALL be true when the 500-item limit cut the list. In the `names`, `edges`, and `outline` shapes `deps` SHALL be an object with exactly the key `count`, the number of dependency rows of the partition. In the `edges` shape `nodes` SHALL be an object with `count` and `truncated` and no `items`. In the `edges` shape `out_edges` and `in_edges` SHALL hold the items of the `full` shape before the 1 MiB cap, in the same order; an item of `out_edges` whose target is a node SHALL also carry `to_file`, the file of that node, and an item of `in_edges` SHALL also carry `from_file`, the file of its source node.

In the `outline` shape `nodes` SHALL be an object with exactly the keys `outline` and `truncated`. `truncated` SHALL be true when the 500-item limit cut the node list. `outline` SHALL map the kind of each listed node to an object. The `File` node, the `Folder` node, and the file module of the partition SHALL NOT be listed; any other `Module` node, such as a namespace, SHALL be listed under `Module`. The object of a kind SHALL map the name inside the file of each node, by the `qn` rule of `commit_changes`, to the first line of its span. When two or more listed nodes have the same kind and the same name inside the file, the value SHALL be the list of their first lines in ascending order, and a list SHALL have two or more entries. The server SHALL find the file module before the 500-item limit. In the `outline` shape `out_edges` and `in_edges` SHALL be as in the `names` shape.

A `shape` other than `full`, `names`, `edges`, or `outline` SHALL be a tool error. A call with only `path` SHALL return the same result as a call with `shape` `full` and `edge_kinds` `[]`.

#### Scenario: File graph names shape
- **WHEN** `a.py` defines `f` and `C.m`, `C.m` calls `f`, and a client calls `file_graph` with `path` `a.py` and `shape` `names`
- **THEN** each node in `nodes.items` has exactly the keys `id`, `kind`, `name`, `qn`, and `span`
- **AND** `out_edges` and `in_edges` are objects with exactly the keys `count` and `truncated`
- **AND** `out_edges.count` equals the length of `out_edges.items` of the `full` shape, and `deps.count` equals the length of `deps.items` of the `full` shape

#### Scenario: File graph edges shape
- **WHEN** `a.py` imports `g` from `b.py` and imports the module `os`, and a client calls `file_graph` with `path` `a.py`, `shape` `edges`, and `edge_kinds` `["IMPORTS"]`
- **THEN** `nodes` is an object with exactly the keys `count` and `truncated`, and `count` equals the length of `nodes.items` of the `full` shape
- **AND** `out_edges` holds the edges of the same call with `shape` `full`, in the same order
- **AND** the edge to the module of `b.py` has `to_file` `b.py`, and the edge to `os` has `to_name` `os` and no `to_file`
- **AND** `deps` is an object with exactly the key `count`

#### Scenario: File graph outline shape
- **WHEN** `a.py` defines the function `f` at line 1 and the class `C` at line 3 with the method `m` at line 4, and a client calls `file_graph` with `path` `a.py` and `shape` `outline`
- **THEN** `nodes` is an object with exactly the keys `outline` and `truncated`
- **AND** `nodes.outline` equals `{"Class": {"C": 3}, "Function": {"f": 1}, "Method": {"C.m": 4}}`
- **AND** `out_edges` and `in_edges` are objects with exactly the keys `count` and `truncated`, and `deps` is an object with exactly the key `count`

#### Scenario: File graph outline with a repeated name
- **WHEN** a file defines two nodes of one kind with the same name inside the file and different signatures, at lines 3 and 9, and a client calls `file_graph` with `shape` `outline`
- **THEN** the value of that name under that kind is `[3, 9]`

#### Scenario: File graph outline of a folder
- **WHEN** a client calls `file_graph` with `path` `src/` and `shape` `outline`
- **THEN** `nodes.outline` is `{}`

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
