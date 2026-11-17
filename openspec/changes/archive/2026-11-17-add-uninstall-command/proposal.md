## Why

The README section "Remove giraph" lists five manual steps: stop the watcher, delete the giraph lines from four hook files, unset a git config key, delete the graph repository, and delete the notes ref. A wrong edit of a hook file can break the hooks of the user. graphify has `graphify uninstall [--purge]` and `graphify hook uninstall`.

## Order

Order 17 of 17 (simplest). The command reverses `giraph install` and `giraph init` with rules that already exist. It removes only the lines that `install` wrote. The only destructive steps are behind flags. No state machine, so the design review can record "no TLA+ model".

## What Changes

- A new command `giraph uninstall [--delete-graph] [--delete-notes]`.
- Default steps, in this order:
  1. Stop the watcher of each worktree, as `giraph watch --stop` does.
  2. Remove the line that calls `giraph hook <name>` from the four hook files, in the hook directory that `install` used. A hook file that then holds only its shebang line is deleted only when `install` created it.
  3. Unset the git config key `giraph.graphRepo`.
- `--delete-graph` also deletes the graph repository directory. The command first checks that the directory is a graph repository: it has tags `src/<sha>` and no other content. Else the command refuses.
- `--delete-notes` also deletes `refs/notes/codegraph`.
- The command prints each step and its result. A second run reports that nothing is left and exits with status 0.
- The README section "Remove giraph" names the command and keeps the manual steps as a fallback.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-repo-sync`: the command `giraph uninstall`.

## Impact

- `crates/giraph/src/install.rs`: the reverse of the hook line write, and a record of the hook files that `install` created.
- `crates/giraph/src/main.rs`: the command.
- `README.md`, `docs/cli.md`.

## Open questions

- How does `install` record that it created a hook file? This proposal keeps the list in `<git dir>/giraph/installed-hooks`. Hooks from an older version have no record, so `uninstall` keeps those files.
