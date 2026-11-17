## ADDED Requirements

### Requirement: Branch impact tool
The server SHALL list the tool `branch_impact` with the optional arguments `base` (default `main`), `head` (default `HEAD`), `depth` (default 2), `shape` (`files` by default, or `names`), and `limit`. The source repository SHALL resolve `base` and `head` to commits and SHALL compute their merge base `m`. The tool SHALL compare the fold of the accepted tag of `m` with the fold of the accepted tag of `head` by the rules of the commit changes tool.

For each node that the comparison lists as `changed` or `removed`, the tool SHALL walk reverse edges in the fold of `m` by the default kinds of `impact`, up to `depth`. `affected` SHALL hold each reached node with its smallest depth, without the changed and removed nodes. With `shape` `files`, `affected` SHALL group the nodes by file as `{file, depth, count}`. With `shape` `names`, it SHALL give `{id, name, kind, file, depth}`.

The result SHALL carry `base`, `head`, `merge_base`, `changes` (file entries as in `commit_changes`), and `affected`. It SHALL NOT carry a `view` block and SHALL NOT read the working delta. A missing accepted tag for `m` or `head` SHALL be a tool error that names `giraph backfill`.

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
