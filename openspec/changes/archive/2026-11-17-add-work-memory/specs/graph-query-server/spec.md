## ADDED Requirements

### Requirement: Local findings
The server SHALL list the tool `findings`. It SHALL list and accept the tool `record_finding` only on standard input and output and in `giraph q`, and SHALL NOT list or accept it on another transport. `record_finding` SHALL take `question`, `node_ids` (1 to 20 distinct node ids of the view), `outcome` (`useful`, `dead_end`, or `corrected`), and an optional `note`. An id that names no node of the view SHALL be a tool error. The tool SHALL append one JSON line with these fields, the version `v` 1, the time `at`, and the source commit of the view to `findings.jsonl` in the state directory of the source worktree (`<git dir>/giraph/`), with one write call per line. Each write SHALL start and end with a newline. A line SHALL be at most 4,096 bytes, both newlines included. The server SHALL append a finding at most once per tool call, after any retry of the call. After a timeout or an error, the finding MAY still be in the file. The tool SHALL refuse the append when the file is 8 MiB or larger. The server SHALL NOT write to the graph repository or the index store for a finding. `giraph push` SHALL NOT send the file.

`findings` SHALL take an optional `node` and `limit`. It SHALL return the findings that name `node`, or all findings, newest first, as a page of at most `limit` items. A finding with a node id that the view does not have SHALL carry `stale: true`. A line that does not parse SHALL be skipped. A missing file or state directory SHALL give an empty list. `get_node` SHALL add to each item a `findings` field with the count per outcome when the node has one or more findings.

#### Scenario: Record and read
- **WHEN** a client calls `record_finding` with `node_ids` `[X]` and `outcome` `dead_end`, and then calls `findings` with `node` `X`
- **THEN** the result holds that finding with `outcome` `dead_end`

#### Scenario: Stale finding
- **WHEN** a later commit removes the node `X`, and a client calls `findings`
- **THEN** the finding of `X` carries `stale: true`

#### Scenario: Deleted file
- **WHEN** a user deletes `findings.jsonl`, and a client calls `findings`
- **THEN** the result is an empty list and not an error

#### Scenario: Two servers append
- **WHEN** two servers on one source worktree each call `record_finding` 200 times at the same time
- **THEN** `findings` gives 400 findings, and each non-empty line of the file parses

#### Scenario: Unknown node
- **WHEN** a client calls `record_finding` with an id that names no node of the view
- **THEN** the result has `isError` true, and the file has no new line

#### Scenario: Torn write
- **WHEN** a short write leaves part of a record with no newline at the end of the file, and a server then appends a finding
- **THEN** `findings` gives the new finding

#### Scenario: Retry after a corrupt store
- **WHEN** the first try of a `record_finding` call fails with a corrupt store, and the retry succeeds
- **THEN** the file has one new line

## MODIFIED Requirements

### Requirement: Read-only access to the graph repository
The server SHALL NOT take the graph lock. It SHALL NOT create, move, or delete a ref, an object, a note, the graph `HEAD`, a graph worktree, or `WORKING.jsonl`. It SHALL NOT run the hook policy of `sync`. It SHALL write only to its index store and, for the tool `record_finding` on standard input and output or in `giraph q`, to the file `findings.jsonl` of the state directory of its source worktree.

#### Scenario: Hook during a long fold
- **WHEN** the server folds a long chain and a user runs `git commit` at the same time
- **THEN** the `post-commit` hook gets the graph lock without a wait for the server

#### Scenario: Slot moved by another request
- **WHEN** a request advances the slot to `G`, and another request moves the slot to another graph commit before the first request opens its read transaction
- **THEN** the first request does not answer from that other graph commit

#### Scenario: Same size, same inode
- **WHEN** the watcher replaces `WORKING.jsonl` with new bytes of the same size, on a reused inode, within one modification-time tick
- **THEN** the next tool call applies the new working delta

#### Scenario: No graph writes
- **WHEN** a client calls every tool once
- **THEN** the refs, the objects, the notes, and the graph worktree files of the graph repository are unchanged
