## ADDED Requirements

### Requirement: Uninstall command
`giraph uninstall [--delete-graph] [--delete-notes] [--force]` SHALL stop the watcher of each worktree of the source repository, SHALL remove the line that calls `giraph hook <name>` from the `post-commit`, `post-merge`, `post-rewrite`, and `post-checkout` hook files of the hook directory of each worktree, and SHALL unset the git config key `giraph.graphRepo`, in this order. The command SHALL use the hook directory rule of `giraph install`, and SHALL refuse a `global` or `system` `core.hooksPath` without `--force`. The command SHALL check every step before the first change, and a refusal SHALL change nothing. The command SHALL NOT change any other line of a hook file. `giraph install` SHALL record each hook file that it creates in `<common git dir>/giraph/installed-hooks`. A hook file that holds only a shebang line after the removal SHALL be deleted only when that record names it. A second run SHALL change nothing and SHALL exit with status 0.

With `--delete-graph`, the command SHALL delete the graph repository directory and its graph worktrees only when the graph marker check passes, every ref in it matches `refs/tags/src/<sha>` or `refs/giraph/remotes/<remote>/src/<sha>`, its `HEAD` tree holds only the directory `deltas`, and no graph worktree has a file other than `deltas/WORKING.jsonl` or `deltas/WORKING.jsonl.tmp` outside git. Otherwise the command SHALL refuse and SHALL delete nothing. With `--delete-notes`, the command SHALL delete `refs/notes/codegraph` and each `refs/notes/remotes/<remote>/codegraph` of the source repository. The flag steps SHALL run after the hook step and before the unset of the key; the delete of the graph repository directory SHALL finish after the unset. The command SHALL hold the graph lock from the hook step to the unset of the key. Before the unset, it SHALL record the paths that it deletes in `<common git dir>/giraph/uninstall-pending`. A later run that finds this record SHALL finish that delete with no graph check, also without `--delete-graph`. Without these flags, the command SHALL NOT delete the graph repository or the notes, and SHALL print the path of the graph repository that it keeps.

#### Scenario: Failed graph delete
- **WHEN** `giraph uninstall --delete-graph` fails while it deletes the graph repository directory, and the user runs `giraph uninstall` again
- **THEN** the second run deletes the rest of the graph repository directory and the record

#### Scenario: Hook worker in flight
- **WHEN** a hook worker waits for the graph lock while `giraph uninstall --delete-notes` runs
- **THEN** after both end, `refs/notes/codegraph` does not exist

#### Scenario: Hook file with user lines
- **WHEN** `post-commit` has a user line and the giraph line, and a user runs `giraph uninstall`
- **THEN** `post-commit` keeps the user line and has no giraph line

#### Scenario: Created hook file
- **WHEN** `install` created `post-merge`, and a user runs `giraph uninstall`
- **THEN** `post-merge` no longer exists

#### Scenario: Wrong directory
- **WHEN** `giraph.graphRepo` points to a directory with other content, and a user runs `giraph uninstall --delete-graph`
- **THEN** the command refuses and the directory stays

#### Scenario: Second run
- **WHEN** a user runs `giraph uninstall` twice
- **THEN** the second run reports that nothing is left and exits with status 0

### Requirement: Hook worker key check
A hook worker SHALL read `giraph.graphRepo` again after it takes the graph lock and before its first write. When the key is not set or names another path, the worker SHALL write nothing and SHALL exit with status 0. The worker SHALL NOT append to the embed queue and SHALL NOT start `git gc --auto`. Every other writer of the graph repository after `init` SHALL also read the key again under the graph lock, and SHALL write nothing when the key is not set or names another path. These writers are a watcher cycle, the watcher stop, `backfill`, and `fetch`.

#### Scenario: Key unset while the worker waits
- **WHEN** a hook worker waits for the graph lock, and `giraph uninstall` unsets `giraph.graphRepo` before it releases the lock
- **THEN** the worker writes no tag, no graph commit, and no note

#### Scenario: Key unset while the worker waits, with --delete-graph
- **WHEN** a hook worker waits for the graph lock, and `giraph uninstall --delete-graph` holds the lock
- **THEN** the worker writes no file into the graph repository or its tombstone, and starts no `git gc --auto`
