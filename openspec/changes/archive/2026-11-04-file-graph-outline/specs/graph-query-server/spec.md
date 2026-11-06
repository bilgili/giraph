## MODIFIED Requirements

### Requirement: File graph arguments
`file_graph` SHALL accept an optional `edge_kinds` list. The server SHALL filter `out_edges` and `in_edges` to those kinds before the 500-item limit of each list. An absent or empty list SHALL mean every kind. `edge_kinds` SHALL NOT change `deps`.

`file_graph` SHALL accept an optional `shape`: `full` (the default), `names`, `edges`, or `outline`. In the `names` shape each node SHALL carry only `id`, `kind`, `name`, `qn`, and `span`. In the `names` shape `out_edges` and `in_edges` SHALL each be an object with `count` and `truncated` and no `items`. `count` SHALL be the number of edges that the `full` shape lists before the 1 MiB cap, at most 500. `truncated` SHALL be true when the 500-item limit cut the list. In the `names` shape `deps` SHALL be as in the `full` shape. In the `edges` shape `nodes` SHALL be an object with `count` and `truncated` and no `items`, and `out_edges`, `in_edges`, and `deps` SHALL be as in the `full` shape before the 1 MiB cap.

In the `outline` shape `nodes` SHALL be an object with exactly the keys `outline` and `truncated`. `truncated` SHALL be true when the 500-item limit cut the node list. `outline` SHALL map the kind of each listed node to an object. The `File` node, the `Folder` node, and the file module of the partition SHALL NOT be listed; any other `Module` node, such as a namespace, SHALL be listed under `Module`. The object of a kind SHALL map the name inside the file of each node, by the `qn` rule of `commit_changes`, to the first line of its span. When two or more listed nodes have the same kind and the same name inside the file, the value SHALL be the list of their first lines in ascending order, and a list SHALL have two or more entries. The server SHALL find the file module before the 500-item limit. In the `outline` shape `out_edges`, `in_edges`, and `deps` SHALL be as in the `names` shape.

A `shape` other than `full`, `names`, `edges`, or `outline` SHALL be a tool error. A call with only `path` SHALL return the same result as a call with `shape` `full` and `edge_kinds` `[]`.

#### Scenario: File graph names shape
- **WHEN** `a.py` defines `f` and `C.m`, `C.m` calls `f`, and a client calls `file_graph` with `path` `a.py` and `shape` `names`
- **THEN** each node in `nodes.items` has exactly the keys `id`, `kind`, `name`, `qn`, and `span`
- **AND** `out_edges` and `in_edges` are objects with exactly the keys `count` and `truncated`
- **AND** `out_edges.count` equals the length of `out_edges.items` of the `full` shape, and `deps` holds the same items as the `full` shape

#### Scenario: File graph edges shape
- **WHEN** `a.py` imports `g` from `b.py` and imports the module `os`, and a client calls `file_graph` with `path` `a.py`, `shape` `edges`, and `edge_kinds` `["IMPORTS"]`
- **THEN** `nodes` is an object with exactly the keys `count` and `truncated`, and `count` equals the length of `nodes.items` of the `full` shape
- **AND** `out_edges`, `in_edges`, and `deps` equal those of the same call with `shape` `full`
- **AND** `deps` names `b.py`

#### Scenario: File graph outline shape
- **WHEN** `a.py` defines the function `f` at line 1 and the class `C` at line 3 with the method `m` at line 4, and a client calls `file_graph` with `path` `a.py` and `shape` `outline`
- **THEN** `nodes` is an object with exactly the keys `outline` and `truncated`
- **AND** `nodes.outline` equals `{"Class": {"C": 3}, "Function": {"f": 1}, "Method": {"C.m": 4}}`
- **AND** `out_edges` and `in_edges` are objects with exactly the keys `count` and `truncated`, and `deps` holds the same items as the `full` shape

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

### Requirement: Commit changes tool
The server SHALL list the tool `commit_changes` with the required argument `rev` and the optional arguments `path` and `limit`. The source repository SHALL resolve `rev` to a commit `sha`. The base `b` SHALL be the nearest first-parent ancestor of `sha` whose tag passes the tag acceptance rule now, the base rule of the hook. The tool SHALL compare the fold of the accepted tag of `b` with the fold of the accepted tag of `sha`, through the fold cache of the server. When `sha` has no git parent, the first fold SHALL be the empty graph. The tool SHALL NOT read the index store or the working delta, and its result SHALL NOT carry a `view` block.

The result SHALL carry `commit` (the full sha), `parents` (the git parents of `sha`), `base` (`b`, or null when `sha` has no git parent), and `files`. `files` SHALL be a page of file entries, sorted by file path, with at most `limit` entries. When `path` is present, only files whose path starts with `path` SHALL count. Each entry SHALL carry `file` and, when not empty, `added`, `changed`, and `removed` lists of `{name, kind, qn?, sig?}`, a `moved` count, and `status` (`added` or `removed`, when the commit added or removed the file).

Nodes of kind `File`, `Module`, and `Folder` SHALL NOT appear in a list. A node with the same id in both folds SHALL count in `moved` when only its span differs, and SHALL be `changed` when any other field differs. A removed node and an added node with the same kind, file, and qualified name SHALL count as one `changed` node when each is the only node with that key in its graph. A file entry SHALL exist only when the `File` node of the file or a node of a list kind differs between the two folds. `qn` SHALL be the name inside the file: the qualified name without the qualified name of its file module and its `.`. The file module SHALL be the `Module` node whose `name` is the path of the file. When the last segment of the file module qn is `__init__` or `index`, the prefix SHALL be the file module qn without that segment. A qualified name that does not start with the prefix SHALL stay whole. `qn` SHALL be present only when it differs from `name`. `sig` SHALL be present only when two entries of one list have the same `name` and `qn`.

When the two tags point to the same graph commit, `files` SHALL be empty. When the two folds have different engine fingerprints, the result SHALL carry `engine_changed` true. For a merge commit, the result SHALL be the change against the first parent. An unknown `rev`, a `sha` with no accepted tag, and a `sha` with a git parent but no accepted tag on its first-parent chain SHALL be tool errors that name `giraph backfill` where a tag is missing.

#### Scenario: Body change and span move
- **WHEN** a commit changes the body of `f` in `a.py` and adds two lines above `g`, whose body stays the same, and a client calls `commit_changes` with that commit
- **THEN** the entry of `a.py` lists `f` in `changed`
- **AND** `g` is in no list, and `moved` of the entry is at least 1

#### Scenario: Removal names the node
- **WHEN** a commit deletes the function `h` from `a.py`
- **THEN** the entry of `a.py` lists `{name: "h", kind: "Function"}` in `removed`

#### Scenario: Merge commit
- **WHEN** a branch adds the function `k` in `b.py`, and `main` merges the branch with a merge commit
- **THEN** `commit_changes` of the merge commit lists `k` in `added` of `b.py`
- **AND** `parents` holds two shas, and `base` is the first of them

#### Scenario: Commit with no graph change
- **WHEN** a commit changes only a file that the engine does not index, and a client calls `commit_changes` with that commit
- **THEN** `files.items` is empty and `base` is the parent commit

#### Scenario: Snapshot root after a backfill
- **WHEN** `giraph init` wrote a root delta at commit `c`, and a later backfill tagged the parent of `c`
- **THEN** `commit_changes` of `c` compares against the fold of the parent, not against the empty graph

#### Scenario: No graph commit
- **WHEN** a client calls `commit_changes` with a commit that has no tag, or with a `rev` that the source repository does not know
- **THEN** the result has `isError` true

#### Scenario: Name inside a package module
- **WHEN** a commit adds the function `f` to `pkg/__init__.py`, whose file module qn is `pkg.__init__` and whose `f` has the qn `pkg.f`, and a client calls `commit_changes` for that commit
- **THEN** the added entry of `f` has `name` `f` and no `qn`
