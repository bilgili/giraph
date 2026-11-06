## MODIFIED Requirements

### Requirement: Commit changes tool
The server SHALL list the tool `commit_changes` with the required argument `rev` and the optional arguments `path` and `limit`. The source repository SHALL resolve `rev` to a commit `sha`. The base `b` SHALL be the nearest first-parent ancestor of `sha` whose tag passes the tag acceptance rule now, the base rule of the hook. The tool SHALL compare the fold of the accepted tag of `b` with the fold of the accepted tag of `sha`, through the fold cache of the server. When `sha` has no git parent, the first fold SHALL be the empty graph. The tool SHALL NOT read the index store or the working delta, and its result SHALL NOT carry a `view` block.

The result SHALL carry `commit` (the full sha), `parents` (the git parents of `sha`), `base` (`b`, or null when `sha` has no git parent), and `files`. `files` SHALL be a page of file entries, sorted by file path, with at most `limit` entries. When `path` is present, only files whose path starts with `path` SHALL count. Each entry SHALL carry `file` and, when not empty, `added`, `changed`, and `removed` lists of `{name, kind, qn?, sig?}`, a `moved` count, and `status` (`added` or `removed`, when the commit added or removed the file).

Nodes of kind `File`, `Module`, and `Folder` SHALL NOT appear in a list. A node with the same id in both folds SHALL count in `moved` when only its span differs, and SHALL be `changed` when any other field differs. A removed node and an added node with the same kind, file, and qualified name SHALL count as one `changed` node when each is the only node with that key in its graph. A file entry SHALL exist only when the `File` node of the file or a node of a list kind differs between the two folds. `qn` SHALL be the name inside the file: the qualified name without the definition scope of the file and its `.`. The file module SHALL be the `Module` node whose `name` is the path of the file. The definition scope SHALL be as in `code-graph-engine`, "Definition scope", for the path of the file and the qualified name of its file module. A qualified name that does not start with the definition scope and its `.` SHALL stay whole. `qn` SHALL be present only when it differs from `name`. `sig` SHALL be present only when two entries of one list have the same `name` and `qn`.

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

#### Scenario: Member of a type named index
- **WHEN** a commit adds the class `index` with the method `m` to `src/index.ts`, whose file module qn is `src.index`, and a client calls `commit_changes` for that commit
- **THEN** the added entry of `m` has `name` `m` and `qn` `index.m`
- **AND** the added entry of the class has `name` `index` and no `qn`

#### Scenario: Go folder named index
- **WHEN** a commit adds the function `F` to `pkg/index/index.go`, whose file module qn is `pkg.index` and whose `F` has the qn `pkg.index.F`, and a client calls `commit_changes` for that commit
- **THEN** the added entry of `F` has `name` `F` and no `qn`
