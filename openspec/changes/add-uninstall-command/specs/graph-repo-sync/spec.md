## ADDED Requirements

### Requirement: Uninstall command
`giraph uninstall [--delete-graph] [--delete-notes]` SHALL stop the watcher of each worktree of the source repository, SHALL remove the line that calls `giraph hook <name>` from the `post-commit`, `post-merge`, `post-rewrite`, and `post-checkout` hook files, and SHALL unset the git config key `giraph.graphRepo`, in this order. The command SHALL NOT change any other line of a hook file. A hook file that holds only a shebang line after the removal SHALL be deleted only when `<git dir>/giraph/installed-hooks` names it. A second run SHALL change nothing and SHALL exit with status 0.

With `--delete-graph`, the command SHALL delete the graph repository directory only when every tag in it matches `src/<sha>` and its tree holds only the directory `deltas`. Otherwise the command SHALL refuse and SHALL delete nothing. With `--delete-notes`, the command SHALL delete `refs/notes/codegraph`. Without these flags, the command SHALL NOT delete the graph repository or the notes.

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
