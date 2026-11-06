## ADDED Requirements

### Requirement: History tool
The server SHALL list the tool `history` with the optional arguments `name`, `path`, `change`, `order`, `rev`, and `limit`. A call without `name` and without `path` SHALL be a tool error. The source repository SHALL resolve `rev`, default `HEAD`, to a commit. The tool SHALL read the tags once and SHALL walk every commit that this commit reaches, parents before children. For each walked commit `s` that has an accepted tag, is not a merge commit, and has a base whose tag names another graph commit, the tool SHALL compare the fold of the base of `s` by the base rule of `commit_changes` with the fold of `s`, by the comparison rule of `commit_changes`, with `path` as its path prefix. A root commit SHALL compare against the empty graph. A non-merge commit with no accepted tag, or with a git parent and no tagged first-parent ancestor, SHALL count in `untagged` and give no items. When the base of `s` is not its first parent, each item of `s` SHALL carry `base`. The tool SHALL use a fold cache of its own for the walk, and SHALL stop the walk when its call ends by deadline or cancel. The tool SHALL NOT read the index store or the working delta, and its result SHALL NOT carry a `view` block.

With `name`, each node with that `name` in the `added`, `changed`, or `removed` list of a file entry SHALL give one item with `commit`, `change`, `file`, `kind`, and `qn` by the `qn` rule of `commit_changes`. A node that only moved its span SHALL NOT give an item. Inside one commit, a `removed` item and an `added` item with the same `kind` and `qn` in two files, each the only one with that key among the removed and the added items of that commit, SHALL be one item with `change` `moved`, `file` (the new file), and `from` (the old file). Without `name`, each file entry SHALL give one item with `commit`, `change`, and `file`, where `change` is `added` or `removed` from the file status, else `changed`. An added file whose `File` node is the source of a `RENAMED_FROM` edge of this commit to a `File` node of the base fold that is not in the fold of the commit SHALL be one item with `change` `renamed`, `file` (the new path), and `from` (the old path), when the new or the old path starts with `path`. The old file SHALL then give no `removed` item. `sig` SHALL be present when two items of one commit have the same `file`, `name`, and `qn`. Each item of a commit whose two folds have different engine fingerprints SHALL carry `engine_changed` true. `commit` SHALL be the full sha.

`change`, a list of `added`, `changed`, `removed`, `moved`, and `renamed`, SHALL keep only the items with one of those values; absent or empty SHALL keep all. `order` SHALL be `newest` (the default) or `oldest`. The result SHALL carry `changes`, a page of at most `limit` items (default 50, at most 500) in that order, and `untagged`. `truncated` SHALL be true when the walk found more items.

#### Scenario: Symbol history
- **WHEN** commit 1 adds `f` and `g` in `a.py`, commit 2 changes the body of `f` and adds two lines above `g`, commit 3 runs `git mv a.py b.py`, commit 4 removes `f`, and a client calls `history` with `name` `f` and `order` `oldest`
- **THEN** the items are exactly `added` in commit 1 in `a.py`, `changed` in commit 2 in `a.py`, `moved` in commit 3 to `b.py` from `a.py`, and `removed` in commit 4 in `b.py`, in that order
- **AND** the same call without `order` gives the same items, newest first
- **AND** a call with `name` `g` holds no item of commit 2

#### Scenario: Removed only
- **WHEN** a client calls `history` with `name` `f` and `change` `["removed"]`
- **THEN** the result holds exactly one item, the removal in commit 4

#### Scenario: Renamed file
- **WHEN** a client calls `history` with `path` `b.py` and `change` `["renamed"]`
- **THEN** the result holds exactly one item, of commit 3, with `file` `b.py` and `from` `a.py`
- **AND** the same call with `path` `a.py` holds the same item

#### Scenario: Side branch and merge
- **WHEN** a side branch adds `h` in `c.py` and a merge commit merges it, and a client calls `history` with `name` `h`
- **THEN** the result holds one `added` item, of the side-branch commit, and no item of the merge commit

#### Scenario: Untagged commit
- **WHEN** a commit with no tag changes the body of `g`, the next commit has a tag and changes `g` again, and a client calls `history` with `name` `g`
- **THEN** `untagged` is 1, and the item of the next commit carries `base`, the commit before the untagged one

#### Scenario: Same answer as commit_changes
- **WHEN** a client calls `history` with `path` `""`, after `giraph init` on a commit that is not the root and after `giraph backfill --all` made a tag below an alias tag
- **THEN** for each commit that `commit_changes` answers, the files and their status equal those of `commit_changes`, with a `renamed` item as the addition of `file` and the removal of `from`

#### Scenario: History limit
- **WHEN** a client calls `history` with `name` `f` and `limit` 1
- **THEN** the result holds one item and `changes.truncated` is true

#### Scenario: Bad history arguments
- **WHEN** a client calls `history` without `name` and `path`, or with `change` `["nope"]`
- **THEN** each call is a tool error

## MODIFIED Requirements

### Requirement: View resolution
At the start of each tool call other than `commit_changes` and `history`, the server SHALL read the source `HEAD` `h`. When `refs/tags/src/<h>` exists and passes the tag acceptance rule of `graph-repo-sync`, the server SHALL answer from the fold of that tag with `exact` true. Otherwise it SHALL answer from the fold of the accepted tag of the nearest first-parent ancestor of `h` with `exact` false. When no such ancestor exists, the tool SHALL fail with a message that names `giraph init` and `giraph backfill`. The server SHALL NOT use the `HEAD` of the graph worktree to select the fold. The server SHALL answer only from a read transaction whose slot revision is the graph commit of the view. When the slot holds another revision, the server SHALL advance the slot once more and then SHALL fail the tool with `index busy; retry` if the revision still differs. The result of `graph_status` SHALL hold a `view` object with `source_head`, `graph_rev`, `graph_source`, `exact`, `working`, `engine_match`, `store`, and `slot`. The result of every other tool except `commit_changes` and `history` SHALL hold a `view` object with `source_head`, `exact`, `working`, and `engine_match`, and with `graph_source` when `exact` is false.

#### Scenario: Reset without a hook
- **WHEN** a user runs `git update-ref HEAD <sha>`, where `<sha>` has a tag, and calls `graph_status` before any giraph command runs
- **THEN** `view.graph_rev` is the tag target of `<sha>` and `view.exact` is true

#### Scenario: Untagged HEAD
- **WHEN** the source `HEAD` has no tag and its parent has a tag
- **THEN** each result has `view.exact` false, `view.source_head` equal to the source `HEAD`, and `view.graph_source` equal to the parent
- **AND** the result of `graph_status` has `view.graph_rev` equal to the tag target of the parent

#### Scenario: Compact view
- **WHEN** the source `HEAD` has a tag, and a client calls `search_nodes` and `graph_status`
- **THEN** the `view` of `search_nodes` has exactly the keys `source_head`, `exact`, `working`, and `engine_match`
- **AND** the `view` of `graph_status` has the eight keys

#### Scenario: Compact view on an alias tag
- **WHEN** the source `HEAD` is a commit that changes no graph content, so its tag names the graph commit of its parent, and a client calls `search_nodes`
- **THEN** the `view` has `exact` true and `source_head` equal to the source `HEAD`, and has no `graph_source`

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
The server SHALL provide these tools: `graph_status` (the view, counts, and engine fingerprints); `search_nodes` (match on `qn` or `name` by `substring`, `prefix`, or `exact`, with optional `kinds` and `file_prefix`); `get_node` (by `id`, or by `qn` with optional `file` and `kind`, with edge counts per kind that the server computes without reading edge rows); `callers` (`CALLS` edges to a node, and with `include_unproven` the `USAGE` edges whose `to_name` equals the node name or ends with `.` and the node name); `callees` (`CALLS` and `USAGE` edges from a node); `impact` (the nodes that reach a node through reverse edges of the given kinds, each with its smallest depth; with `include_unproven` also through `USAGE`, `INHERITS`, `IMPLEMENTS`, and `TYPE_REF` edges whose `to_name` matches the node name by the `callers` rule, for each of these kinds that the request names, for `USAGE` also when the request names `CALLS`, and for all four when `kinds` is empty; an absent `kinds` SHALL mean `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS`); and `file_graph` (the nodes of a file partition, their outgoing edges, the incoming edges from other partitions, and the deps of the file). Each edge in a `full` result SHALL carry `strength` `proven` for `CALLS` and `unproven` for `USAGE`. Results SHALL be in a deterministic order that does not depend on the store backend. The server SHALL also provide `commit_changes` and `history`, which the requirements "Commit changes tool" and "History tool" describe. The server SHALL compute every other tool of this requirement from the primitive reads of `GraphRead`.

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
- **THEN** both results are byte-identical apart from `view.store` of `graph_status`

#### Scenario: Functions that take a type
- **WHEN** `open`, `run`, and the Field `Holder.repo` have `TYPE_REF` edges with `to_name` `GraphRepo`, and a client calls `impact` of the node `GraphRepo` with `kinds` `["TYPE_REF"]`, `include_unproven` true, and `depth` 1
- **THEN** the result holds `open`, `run`, and `Holder.repo` at depth 1
- **AND** the same call with `include_unproven` false holds no node
- **AND** a function with only a `USAGE` edge with `to_name` `GraphRepo` is not in the result
