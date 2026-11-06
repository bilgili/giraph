## ADDED Requirements

### Requirement: Commit changes tool
The server SHALL list the tool `commit_changes` with the required argument `rev` and the optional arguments `path` and `limit`. The source repository SHALL resolve `rev` to a commit `sha`. The base `b` SHALL be the nearest first-parent ancestor of `sha` whose tag passes the tag acceptance rule now, the base rule of the hook. The tool SHALL compare the fold of the accepted tag of `b` with the fold of the accepted tag of `sha`, through the fold cache of the server. When `sha` has no git parent, the first fold SHALL be the empty graph. The tool SHALL NOT read the index store or the working delta, and its result SHALL NOT carry a `view` block.

The result SHALL carry `commit` (the full sha), `parents` (the git parents of `sha`), `base` (`b`, or null when `sha` has no git parent), and `files`. `files` SHALL be a page of file entries, sorted by file path, with at most `limit` entries. When `path` is present, only files whose path starts with `path` SHALL count. Each entry SHALL carry `file` and, when not empty, `added`, `changed`, and `removed` lists of `{name, kind, qn?, sig?}`, a `moved` count, and `status` (`added` or `removed`, when the commit added or removed the file).

Nodes of kind `File`, `Module`, and `Folder` SHALL NOT appear in a list. A node with the same id in both folds SHALL count in `moved` when only its span differs, and SHALL be `changed` when any other field differs. A removed node and an added node with the same kind, file, and qualified name SHALL count as one `changed` node when each is the only node with that key in its graph. A file entry SHALL exist only when the `File` node of the file or a node of a list kind differs between the two folds. `qn` SHALL be the qualified name without the qualified name of its file module and its `.`, and SHALL be present only when it differs from `name`. `sig` SHALL be present only when two entries of one list have the same `name` and `qn`.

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

## MODIFIED Requirements

### Requirement: View resolution
At the start of each tool call other than `commit_changes`, the server SHALL read the source `HEAD` `h`. When `refs/tags/src/<h>` exists and passes the tag acceptance rule of `graph-repo-sync`, the server SHALL answer from the fold of that tag with `exact` true. Otherwise it SHALL answer from the fold of the accepted tag of the nearest first-parent ancestor of `h` with `exact` false. When no such ancestor exists, the tool SHALL fail with a message that names `giraph init` and `giraph backfill`. The server SHALL NOT use the `HEAD` of the graph worktree to select the fold. The server SHALL answer only from a read transaction whose slot revision is the graph commit of the view. When the slot holds another revision, the server SHALL advance the slot once more and then SHALL fail the tool with `index busy; retry` if the revision still differs. Each tool result other than a `commit_changes` result SHALL hold a `view` object with `source_head`, `graph_rev`, `graph_source`, `exact`, `working`, `engine_match`, `store`, and `slot`.

#### Scenario: Reset without a hook
- **WHEN** a user runs `git update-ref HEAD <sha>`, where `<sha>` has a tag, and calls `graph_status` before any giraph command runs
- **THEN** `view.graph_rev` is the tag target of `<sha>` and `view.exact` is true

#### Scenario: Untagged HEAD
- **WHEN** the source `HEAD` has no tag and its parent has a tag
- **THEN** each result has `view.exact` false and `view.graph_rev` equal to the tag target of the parent

#### Scenario: Slot moved by another request
- **WHEN** a request advances the slot to `G`, and another request moves the slot to another graph commit before the first request opens its read transaction
- **THEN** the first request does not answer from that other graph commit

#### Scenario: Same size, same inode
- **WHEN** the watcher replaces `WORKING.jsonl` with new bytes of the same size, on a reused inode, within one modification-time tick
- **THEN** the next tool call applies the new working delta

#### Scenario: No graph
- **WHEN** no commit on the first-parent chain of the source `HEAD` has a tag
- **THEN** each tool fails with a message that names `giraph init` and `giraph backfill`

### Requirement: Query tools
The server SHALL provide these tools: `graph_status` (the view, counts, and engine fingerprints); `search_nodes` (match on `qn` or `name` by `substring`, `prefix`, or `exact`, with optional `kinds` and `file_prefix`); `get_node` (by `id`, or by `qn` with optional `file` and `kind`, with edge counts per kind that the server computes without reading edge rows); `callers` (`CALLS` edges to a node, and with `include_unproven` the `USAGE` edges whose `to_name` equals the node name or ends with `.` and the node name); `callees` (`CALLS` and `USAGE` edges from a node); `impact` (the nodes that reach a node through reverse edges of the given kinds, each with its smallest depth; with `include_unproven` also through `USAGE`, `INHERITS`, `IMPLEMENTS`, and `TYPE_REF` edges whose `to_name` matches the node name by the `callers` rule, for each of these kinds that the request names, for `USAGE` also when the request names `CALLS`, and for all four when `kinds` is empty; an absent `kinds` SHALL mean `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS`); and `file_graph` (the nodes of a file partition, their outgoing edges, the incoming edges from other partitions, and the deps of the file). Each edge in a result SHALL carry `strength` `proven` for `CALLS` and `unproven` for `USAGE`. Results SHALL be in a deterministic order that does not depend on the store backend. The server SHALL also provide `commit_changes`, which the requirement "Commit changes tool" describes. The server SHALL compute every other tool of this requirement from the primitive reads of `GraphRead`.

#### Scenario: Proven and unproven callers
- **WHEN** `a.py` calls `b.f` through an import and `c.py` calls `f` with no import
- **THEN** `callers` of `b.f` returns the caller in `a.py` with `strength` `proven`
- **AND** with `include_unproven` true it also returns the caller in `c.py` with `strength` `unproven`

#### Scenario: Impact depth
- **WHEN** `x` calls `y` and `y` calls `z`, and a client calls `impact` of `z` with `depth` 2
- **THEN** the result holds `y` at depth 1 and `x` at depth 2

#### Scenario: Implementors by name
- **WHEN** `SqliteStore` has an IMPLEMENTS edge with `to_name` `IndexStore`, and a client calls `impact` of the node `IndexStore` with `kinds` `["IMPLEMENTS"]` and `include_unproven` true
- **THEN** the result holds `SqliteStore` at depth 1
- **AND** the same call with `include_unproven` false, or with `kinds` `["CALLS"]`, holds no node

#### Scenario: Same answer on each backend
- **WHEN** a client calls each tool with the same arguments against the `memory` and the `sqlite` backends at the same view
- **THEN** both results are byte-identical apart from `view.store`

#### Scenario: Functions that take a type
- **WHEN** `open`, `run`, and the Field `Holder.repo` have `TYPE_REF` edges with `to_name` `GraphRepo`, and a client calls `impact` of the node `GraphRepo` with `kinds` `["TYPE_REF"]`, `include_unproven` true, and `depth` 1
- **THEN** the result holds `open`, `run`, and `Holder.repo` at depth 1
- **AND** the same call with `include_unproven` false holds no node
- **AND** a function with only a `USAGE` edge with `to_name` `GraphRepo` is not in the result
