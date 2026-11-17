## ADDED Requirements

### Requirement: Branch impact tool
The server SHALL list the tool `branch_impact` with the optional arguments `base` (default `main`), `head` (default `HEAD`), `depth` (default 3), `shape` (`files` by default, or `names`), and `limit`. The source repository SHALL resolve `base` and `head` to commits and SHALL compute their merge base `m`. When the commits have more than one merge base, `m` SHALL be the byte-smallest sha of them. The tool SHALL compare the fold of the accepted tag of `m` with the fold of the accepted tag of `head` by the rules of the commit changes tool, through a fold cache that the slot advance of the server does not use. After its deadline or a cancel, the tool SHALL stop its work before its next fold, or before the walk.

The start set SHALL hold the nodes of the fold of `m` that the comparison lists as `changed` or `removed`. For a `changed` node whose id is not in the fold of `m`, the start SHALL be the node of `m` with the same kind, file, and qualified name. The tool SHALL map each start to the fold of the accepted tag of `base` by id, else by the same kind, file, and qualified name. The tool SHALL walk reverse edges from the whole start set in the fold of `base` by the default kinds of `impact` and `READS`, up to `depth`. `affected` SHALL hold each reached node with its smallest depth over all starts, without the start nodes. With `shape` `files`, `affected` SHALL group the nodes by file as `{file, depth, count}`. With `shape` `names`, it SHALL give `{id, name, kind, file, depth}`. `changes` and `affected` SHALL each be a page of at most `limit` items.

The result SHALL carry `base`, `head`, and `merge_base` as full shas, `changes` (file entries as in `commit_changes`), and `affected`. It SHALL carry `engine_changed` true when the folds of `m` and `head` have different engine fingerprints. It SHALL carry `base_moved` true when `base` and `m` have different accepted tags. It SHALL NOT carry a `view` block and SHALL NOT read the index store or the working delta. A missing accepted tag for `m`, `base`, or `head` SHALL be a tool error that names `giraph backfill`. Two commits with no common ancestor SHALL be a tool error.

#### Scenario: Changed function with callers
- **WHEN** a branch changes the body of `parse` in `a.py`, and `b.py` and `c.py` call `parse` on `main`
- **THEN** `changes` lists `parse` in `changed` of `a.py`
- **AND** `affected` with `shape` `files` holds `b.py` and `c.py` at depth 1

#### Scenario: Added function only
- **WHEN** a branch only adds the function `new_fn`
- **THEN** `changes` lists `new_fn` in `added`, and `affected` is empty

#### Scenario: Untagged head
- **WHEN** `head` has no accepted tag
- **THEN** the result has `isError` true and names `giraph backfill`

#### Scenario: Signature change
- **WHEN** a branch changes the parameters of `parse`, so that its node id changes, and `b.py` calls `parse` on `main`
- **THEN** `affected` holds `b.py` at depth 1

#### Scenario: Caller added on the base
- **WHEN** a branch changes the body of `parse`, and after the merge base `main` adds `d.py`, which calls `parse`
- **THEN** `affected` holds `d.py` at depth 1, and `base_moved` is true
