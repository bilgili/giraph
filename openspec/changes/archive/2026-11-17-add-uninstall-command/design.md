## Context

`giraph init` writes the key `giraph.graphRepo` into the source common config, creates the graph repository, writes the notes ref `refs/notes/codegraph`, and calls `giraph install`. `giraph install` writes one hook line into each of four hook files. The README section "Remove giraph" lists five manual steps to reverse this.

Facts from the source that this design uses:

- `install.rs` owns the hook files. `hooks_dir` picks `core.hooksPath` or `<common dir>/hooks`, and refuses a `global` or `system` `core.hooksPath` without `--force`. `hook_line(bin, name)` is the one owner of the hook line text. `Plan::Create` writes `#!/bin/sh\n<line>\n`.
- The hook files are shared by every worktree. The state directory `<git dir>/giraph/` exists once for each worktree. For the main worktree, the git dir is the common dir.
- `watch::daemon::stop(&GraphRepo)` stops the watcher of one worktree. It needs a checked `GraphRepo`, because it deletes `WORKING.jsonl` under the graph lock.
- `refs/notes/codegraph` and `refs/notes/remotes/<remote>/codegraph` are refs of the source repository (`repo/write.rs`, `repo/remote.rs`).
- A graph repository holds only the refs `refs/tags/src/<sha>` and `refs/giraph/remotes/<remote>/src/<sha>`, a detached `HEAD`, the tree `deltas/`, and the untracked `deltas/WORKING.jsonl`. Its linked graph worktrees are in `<graph>.worktrees/<id>/`.
- `repo::marker::check` applies the graph marker rules (`giraph.role=graph`, `giraph.sourceRoot`, top directory).
- git waits for the four hooks. A commit, merge, rebase, or checkout that started before the hook step thus runs a hook worker (`sync::run`) during the uninstall. The worker reads the key once (`marker::open`), then writes tags, the graph `HEAD`, the graph worktrees, and `refs/notes/codegraph` under the graph lock.
- The graph lock file is `<graph common dir>/giraph.lock`, inside `<graph>`. `GraphLock::acquire` opens it with `create(true)`.
- `install::hooks_dir` resolves a relative `core.hooksPath` against the worktree top that it gets.

## Goals / Non-Goals

**Goals:**

- One command reverses `init` and `install`, and removes only what giraph wrote.
- A refusal changes nothing. A second run changes nothing and exits with status 0.
- The destructive steps run only behind their flags.

**Non-Goals:**

- The agent files of `add-agent-install`. `giraph agent uninstall` owns them.
- Refs and notes on a remote. The command changes only local refs.
- The state directories `<git dir>/giraph/`. git ignores them. The docs name them as a manual step, with their files: logs, locks, the embed queue, `docs.queue`, `docs.queue.draining`, and `docs.lock` (add-document-ingest), `findings.jsonl` (add-work-memory), and `nudge` (add-agent-install). The record files of D4 and D5 are the exception: this command owns them.
- Config keys that the user sets, such as `giraph.indexUrl` and `giraph.docExtractor`. They stay.

## Decisions

### D1. Module layout and seams

```
main.rs::uninstall ─flags─▶ uninstall::run(cwd, exe, Flags) ─▶ lines for standard output
  resume: uninstall-pending record exists → finish its delete (D5), then plan
  plan:  key, repo, watchers, hooks, graph check     (reads only; a refusal ends here)
  act:   1 watchers   watch::daemon::stop            per worktree
         2 lock       GraphLock::acquire             when the graph repository opened
         3 hooks      install::remove_hooks(plan)    per hook directory
         4 notes      git update-ref -d              only with --delete-notes
         5 check      graph check again, record      only with --delete-graph
         6 key        git config --unset giraph.graphRepo
         7 release    drop the GraphLock
         8 graph      rename to tombstones, remove_dir_all, delete the record   only with --delete-graph
```

| Module | Owns | Change |
|---|---|---|
| `uninstall.rs` (new) | The plan, the order of the steps, the graph lock span, the graph check, the notes step, the key step, the pending record, the output lines. | New. |
| `install.rs` | The hook files: the hook line shape, the hook directory, the record of created files, the line removal. | Adds `is_hook_line`, `plan_removal`, `remove_hooks`, the record. `hooks_dir` becomes `pub(crate)`. |
| `watch::daemon` | The watcher stop. | Adds `running(top) -> Result<bool>`: a check of the instance lock that creates no file. |
| `repo::marker` | The graph checks. | No change. |
| `sync` | The hook worker. | `sync::run` reads `giraph.graphRepo` again under the graph lock (D5). |

The hook-line removal lives in `install.rs`, because that module owns the hook line text. Then one module writes the line and removes it. Discarded: the removal in `uninstall.rs`. It would copy the line shape, and the two copies could differ.

### D2. Plan, then act

The plan reads and decides. It writes nothing:

1. Read `giraph.graphRepo` from the common config.
2. When the key is set, run `marker::open`. Keep the `GraphRepo`, or the error.
3. List the worktrees with `git worktree list --porcelain -z`. Skip a worktree whose directory is gone. For each worktree, find `<git dir>/giraph/watch.lock` with `git rev-parse --path-format=absolute --git-path giraph/watch.lock`. A worktree without the lock file had no watcher. For a worktree with the lock file, run `marker::open(<worktree top>)`, because `daemon::stop` stops the watcher of the top of `repo.source`:
   - The repository opened: plan a stop with that `GraphRepo`.
   - The key is not set, or the repository did not open, and `daemon::running(top)` is true: refuse. The text names the worktree and the pid of `watch.lock`.
   - Else: no stop.
4. For each listed worktree, get the hook directory with `install::hooks_dir(<worktree top>, force)`. A relative `core.hooksPath` thus gives a directory for each worktree. Remove the duplicates by canonical path. A `global` or `system` scope without `--force` is a refusal, as for `install`. Then compute the new content of each hook file of each directory (D3, D4).
5. With `--delete-graph` and a set key: run the graph check (D5). A failure is a refusal.

A refusal ends the command with status 1 before the first change.

The act order follows from three rules:

1. The hooks go only after the watchers stop, so a running watcher never meets a half-removed setup.
2. The command holds the graph lock from the hook step to the unset of the key. A hook worker in flight then writes either before the lock (and the notes step and the graph check see its writes), or after the unset (and it finds no key, D5).
3. The pending record (D5) is written before the unset of the key. A failed delete can then run again with no key: the record names the paths.

The order of the spec ("stop, hooks, unset") stays true, and the two flag steps go between the hooks and the unset. The rename and the delete of the graph repository go after the unset; the record makes them safe to finish later.

An error in an act step ends the command with status 1. The later steps do not run. Each step is idempotent, and the record covers the graph delete, so a second run continues.

Discarded: the act steps in the order of the proposal, with the unset before the graph delete and no record. After a failed delete, the path is gone from the config, and the user must find the directory by hand. Discarded: the first version of this design (graph delete before the unset, no lock over the steps). The TLA+ model (D11) shows three failures.

### D3. The hook line match

`install::is_hook_line(line, name)` is true when the line, after the removal of a trailing `\r`, has the shape of `hook_line` for any binary path:

- It starts with `GG='`.
- It ends with the tail of `hook_line(Path::new(""), name)` after its first 4 bytes, that is `'; [ -x "$GG" ] || GG=giraph; command -v "$GG" >/dev/null 2>&1 && "$GG" hook <name> "$@" || true`.

The tail comes from `hook_line` itself, so the two functions cannot drift. The match ignores the path, because the giraph binary can move after the install.

A line that names `giraph` and ` hook <name>` but does not have the shape stays in the file. The command prints a warning: `<path>:<line>: kept a line that names giraph hook; remove it by hand`. This is the line that a user wrote by hand, for example in a hook that is not a shell script.

`install` keeps its own test for a present line. That test is looser and is not part of this change.

### D4. Hook files and the record of created files

The record is the file `<common dir>/giraph/installed-hooks`. Each line is the absolute path of one hook file that `install` created. The lines are sorted and unique, and end with `\n`. The directory comes from `platform::private_dir`, and the file opens with `platform::open_private`, as every state file does.

The record is in the common dir, not in `<git dir>`: the hook files serve every worktree, and an install from a linked worktree must give the same record. For the main worktree, both paths are the same directory. The spec delta names the common dir.

`install` changes:

- In the check phase, when one hook file needs `Plan::Create`, create the record directory. A refusal of the directory then stops the install before the first hook write.
- After each `Plan::Create` write, add the path to the record. The write comes first: a crash between the two steps leaves a created file without a record. `uninstall` then keeps that file, which is the safe result.

`install::plan_removal` takes the union of the four files in the current hook directory and the paths in the record. The union covers a hook directory that the user moved after the install. For each file:

| After the removal of the matching lines | In the record | Result |
|---|---|---|
| No line matched | Any | No change. |
| The content is exactly `#!/bin/sh\n` | Yes | Delete the file. |
| The content is exactly `#!/bin/sh\n` | No | Write the content. Print `kept <path>: no record that giraph created it`. |
| Other content | Any | Write the content. |

A write goes through `platform::write_atomic` (add-agent-install D6). It resolves a symbolic link, keeps the permission bits, and renames a temporary file over the hook file. A crash then leaves the old content or the new content, never a part of the user lines. The first change that lands of `add-agent-install`, `add-graph-exports`, and this change adds the helper. After the step, the record loses the paths of the deleted files. An empty record is deleted.

**Open question resolved.** `install` records each hook file that it creates in `<common dir>/giraph/installed-hooks`. A hook file from an older version has no record, so `uninstall` keeps it with only its shebang line.

### D5. The graph check

`--delete-graph` deletes the graph repository only when every check passes. The check runs in the plan, and again under the graph lock in act step 5:

1. `marker::check(source, graph)` passes: the path is the top of a git repository with `giraph.role=graph` and a valid `giraph.sourceRoot`, outside the source worktree.
2. Each ref of `git for-each-ref` matches `refs/tags/src/<40 hex>` or `refs/giraph/remotes/<remote>/src/<40 hex>`. A branch or another tag is a refusal.
3. When `HEAD` resolves, `git ls-tree HEAD` lists only the tree `deltas`.
4. In each graph worktree, `git status --porcelain=v1 -z --untracked-files=all --ignored` lists only `deltas/WORKING.jsonl` and `deltas/WORKING.jsonl.tmp`.
5. Each linked graph worktree of `git worktree list --porcelain` is inside `<graph>.worktrees/`. Each entry of `<graph>.worktrees/` is a graph worktree of that list.

The act steps of `--delete-graph`, with the graph lock held from act step 2:

1. Act step 5: run the check again, under the lock. Then write the record `<common dir>/giraph/uninstall-pending`. It names two pairs: `<graph>` and its tombstone `<graph>.giraph-deleting`, and `<graph>.worktrees` and its tombstone `<graph>.worktrees.giraph-deleting`. A tombstone is a sibling in the same parent directory, so the rename does not cross a file system. The file opens with `platform::open_private`.
2. Act step 6: unset the key (D6).
3. Act step 7: release the lock.
4. Act step 8: for each pair of the record, rename the path to its tombstone when the path exists. Then remove each tombstone with `fs::remove_dir_all`. Then delete the record.

A run that finds the record does act step 8 first, with no graph check, and then makes its plan. The record exists only after a passed check under the lock. Thus `giraph uninstall` after a failed delete finishes the delete, with or without `--delete-graph`.

`sync::run` reads `giraph.graphRepo` again as its first step under the graph lock. When the key is gone or names another path, it returns with no change. The owner is `sync`, and the cost is one `git config` read for each hook run. The rule covers every hook-time writer that takes the graph lock, also a writer that a later change adds to `hook.rs`. A worker that waits for the lock during act steps 2 to 6 thus writes nothing after the unset. A worker that opens the lock file after the rename gets an error, because `<graph>` no longer exists, and the hook exits with status 0 as today.

The rename runs after the release, not under the lock, because the lock file is inside `<graph>`. Windows does not rename a directory that holds an open file, so a rename under the held lock always fails there. After the unset, the lock protects nothing: no worker writes. On Windows, a worker or `giraph mcp` that holds a file open in `<graph>` makes the rename fail with status 1, before anything is deleted. The text says to stop `giraph mcp` and run the command again. A rename of a whole directory leaves no half-deleted directory at the key path. A failed `remove_dir_all` leaves a partial tombstone, and the next run removes it.

`--delete-graph` deletes the graph common directory, so it also deletes the document store `<graph common dir>/giraph/docs/` (add-document-ingest) and the default SQLite index directory `<graph common dir>/giraph/index/`. The command help says this.

Without `--delete-graph`, the command prints `graph repository <path>: kept (delete it with --delete-graph)`. The path is in the output, because the key is gone after the run.

### D6. Notes and the key

`--delete-notes` deletes `refs/notes/codegraph` and each `refs/notes/remotes/<remote>/codegraph` of the source repository, with `git update-ref -d`, under the graph lock (act step 4). The remote refs come from `fetch` and are giraph refs too. Absent refs give `notes: none`. A hook worker that writes the note waits for the lock, finds no key after the unset (D5), and does not write the note again.

The key step runs `git config --file <common dir>/config --unset giraph.graphRepo`. Exit status 5 of git means "no key" and gives `giraph.graphRepo: not set`.

When the key is not set, the plan has no graph repository. `--delete-graph` then prints `graph repository: unknown (giraph.graphRepo is not set)` and exits with status 0. Thus `giraph uninstall --delete-graph` twice is a valid second run. The output of the first plain run names the kept path (D5), so the user can delete it by hand.

### D7. The output

One line for each item:

```
watcher <worktree>: stopped (pid <n>)
<hook path>: removed the giraph line | deleted | kept ...
notes: deleted <n> refs | none
graph repository <path>: deleted (with its document store and index) | kept (delete it with --delete-graph)
giraph.graphRepo: unset | not set
```

A run that changes nothing prints the line `nothing left to uninstall` and exits with status 0. The command prints no line for a worktree without a watcher, or for a hook file without a giraph line.

### D8. The command line and errors

```
giraph uninstall [--delete-graph] [--delete-notes] [--force]
```

`--force` has the meaning of `install --force`: it allows an edit of a `global` or `system` `core.hooksPath`. Such a directory serves other repositories, and their giraph lines use the same text. Discarded: a silent skip of a shared hook directory. The command then reports success, and the hooks still call giraph.

| Case | Result |
|---|---|
| Unknown option | Status 2. The text starts with `usage: `. |
| Not in a git repository | Status 1. |
| `global` or `system` `core.hooksPath` without `--force` | Status 1 before any change. |
| A watcher runs, and its graph repository does not open | Status 1 before any change. |
| The graph check fails | Status 1 before any change. The text names the failed check. |
| A watcher does not stop, the graph lock times out, a hook write fails, a rename or a delete fails | Status 1. The earlier lines name the done steps. A pending record makes the next run finish the delete. |

### D9. Composition with the other changes

- `add-agent-install` writes agent files in the worktree and the home directory. `giraph uninstall` does not touch them. The README section "Remove giraph" starts with `giraph agent uninstall`, then `giraph uninstall`.
- `add-graph-exports` D6 adds the `usage: ` rule for status 2 to `main.rs`. This change uses it. The first change that lands adds the rule.
- The command never runs while `giraph mcp` holds the graph open on Windows (D5). It does not need the MCP server to cooperate otherwise, because the server never writes the graph repository.
- `add-document-ingest` adds the state files `docs.queue`, `docs.queue.draining`, and `docs.lock`, and the document store in the graph common directory. The Non-Goals list the state files, and D5 deletes the store with `--delete-graph`. `giraph.docExtractor` is a user key and stays. Its hook-time document worker must follow the key rule of D5.
- `add-work-memory` adds `findings.jsonl`, and `add-agent-install` adds `nudge`, in `<git dir>/giraph/`. The Non-Goals list them.

### D10. Determinism, formats, and fingerprint

The change does not touch extraction or the graph format. The engine fingerprint does not change. The new persisted files are `<common dir>/giraph/installed-hooks` (D4) and `<common dir>/giraph/uninstall-pending` (D5), which exists only after a failed delete. `docs/cli.md` lists both in the table "In the source repository".

### D11. TLA+ model

The command is not alone: hook workers in flight run `sync::run` (Context). `design.tla` (TLA+, Temporal Logic of Actions) models the uninstall run, the hook workers, a `remove_dir_all` that is not atomic and can fail, and the reruns of the user. The invariants: `NotesStayDeleted`, `NoWriteIntoDelete`, `GraphGoneWhenDone`, and `Recovered`. TLC also checks for deadlock.

| Constants | Design |
|---|---|
| `Fix = FALSE` | The first version of this design. |
| `Fix = TRUE`, `Late = FALSE` | The fix of the review: the rename under the held lock. |
| `Fix = TRUE`, `Late = TRUE` | This design: the record and the unset under the lock, the rename after the release, and a rename that can fail. |

The results are in the section "Review outcome".

### D12. Test plan

- Unit (`install::is_hook_line`): the line of `hook_line` for two paths matches; a line for another hook name does not match; `giraph hook post-commit` written by hand does not match; a trailing `\r` matches.
- Unit (`install::plan_removal`): a file with a user line and the giraph line keeps the user line; a created file in the record is deleted; a created file not in the record is kept with a note; a file without a giraph line does not change.
- Unit (install record): `install` in an empty hook directory records the four paths; a second `install` does not change the record; an existing hook file is not recorded.
- Integration (`tests/uninstall.rs`, temporary source and graph repositories):
  - The four spec scenarios.
  - A full run after `init`: no hook line, no key, the graph repository stays, and the output names its path.
  - `--delete-graph` deletes the graph repository and `<graph>.worktrees/`.
  - `--delete-graph` refuses a graph repository with a branch, an extra file in `HEAD`, or an untracked file, and nothing changes: the hooks and the key stay.
  - `--delete-notes` deletes `refs/notes/codegraph`.
  - A running watcher (`watch -d`) is stopped before the hooks change. The watcher of a linked worktree is stopped too.
  - A relative `core.hooksPath`: the giraph lines of the hook directory of each worktree go.
  - A hook worker that waits for the graph lock during the run writes no tag and no note after the run (the worker pauses before the lock with a test variable).
  - A `remove_dir_all` that fails (Unix: a read-only subdirectory of the tombstone) gives status 1 and a record; a second plain `giraph uninstall` removes the tombstone and the record.
  - `core.hooksPath` with `global` scope refuses without `--force`.
- Unit (`main.rs`): an unknown option gives status 2.
- Unit (`sync::run`): with the key unset after `marker::open`, the worker writes nothing.

## Risks / Trade-offs

- [A user edits the giraph line by hand] → The line no longer has the shape, so it stays. The warning names it.
- [git object files are read-only, and a delete on Windows can fail on them] → The delete runs on the tombstone. A failure is status 1, and the record makes a second run continue. The Windows CI job runs the `--delete-graph` test and decides if the command must clear the attribute first.
- [A hook run reads one more git config key] → One `git config` process for each hook run.
- [The state directories stay] → They hold logs only, and git ignores them. The docs name them.

## Migration Plan

No migration. A hook file that an older version created has no record and stays with its shebang line (D4). Rollback: remove the command. The record file is harmless without it.

## Open Questions

None. The record question is resolved in D4.

## Review outcome

The Opus design review (task 1.2) ran on 2026-11-17. It wrote `design.tla`.

TLA+ result. SANY parses `design.tla` with no error. TLC 2.19, 4 workers, on 2026-11-17:

| Config | Result | States | Depth |
|---|---|---|---|
| `design_late.cfg` (this design; `--delete-graph`, `--delete-notes`, 2 workers, 2 runs, 1 failure) | No error, no deadlock. | 1,581 generated, 744 distinct | 28 |
| `design.cfg` (the fix of the review: rename under the lock) | No error, no deadlock. | 969 generated, 480 distinct | 26 |
| `design_notes_only.cfg` (the fix, `--delete-notes` only; `Late` has no effect without `--delete-graph`) | No error, no deadlock. | 767 generated, 376 distinct | 22 |
| `design_as_written_notes.cfg` | `NotesStayDeleted` is violated. | 59 generated, 37 distinct | 11 |
| `design_as_written_dirty.cfg` | `NoWriteIntoDelete` is violated. | 86 generated, 56 distinct | 14 |
| `design_as_written_recover.cfg` (no worker) | `Recovered` is violated. | 21 generated, 20 distinct | 17 |

This folding added the constant `Late` and the action `URename2` to `design.tla`, and the config `design_late.cfg`. The other configs set `Late = FALSE` and give the results of the review. The result is evidence about this finite abstraction. It is not a proof of the Rust code.

| Finding | Severity | Outcome |
|---|---|---|
| Hook workers in flight write into the half-deleted graph directory and write the note again | major | Fixed. The graph lock spans the hook step to the unset (D2), and `sync::run` reads the key again under the lock (D5). D11 records the model. Changed part: the rename runs after the release, not under the lock. The lock file is inside `<graph>`, and Windows does not rename a directory that holds an open file. `design_late.cfg` checks this order with a rename that can fail. |
| A failed `remove_dir_all` leaves a half-deleted directory that every later run refuses | major | Fixed. D5 writes the pending record before the unset, renames to tombstones, and a later run resumes the delete with no graph check. |
| D2 stops only the watcher of the working directory | minor | Fixed. D2 step 3 runs `marker::open` for each worktree with a watcher. |
| A relative `core.hooksPath` gives a hook directory for each worktree | minor | Fixed. D2 step 4 plans the hook step for each worktree, without duplicates by canonical path. |
| The state of other changes is not listed: document-ingest files and store, `findings.jsonl`, `nudge`, `giraph.docExtractor` | minor | Fixed. The Non-Goals list the state files and the user keys. D5 and D7 name the document store of `--delete-graph`. D9 records the composition. |

Cross-change findings:

| Finding | Outcome |
|---|---|
| Later hook-time writers inherit the in-flight worker race | D5 states the key rule for every hook-time writer under the graph lock. The document worker of `add-document-ingest` is outside this change directory. That change must read the key again under the lock. |
| The status-2 rule needs one owner | D8 uses the `usage: ` rule of `add-graph-exports` D6. |
| Atomic file writes | Fixed. D4 rewrites a hook file through `platform::write_atomic`, shared with `add-agent-install` D6 and `add-graph-exports` D6. The record files use `platform::open_private`. |

## Implementation notes

The implementation follows D1 to D12. This section records the small deviations and the reason for each.

| Item | Design | Implementation | Reason |
|---|---|---|---|
| Watcher probe | `daemon::running(top) -> Result<bool>` | `daemon::running(state dir) -> Result<Option<pid>>` | The plan already has the path of `watch.lock` from `git rev-parse --git-path`. The refusal text needs the pid. The probe creates no file. |
| Key unset | `git config --unset` | `git config --unset-all` | `--unset` fails on a key with more than one value. Exit status 5 still means "no key". |
| Key re-read | `sync::run` reads the key | `repo::marker::still_named(repo)`, called by `sync::run` under the lock | `marker` owns the key read. `marker::graph_repo_key` is the one reader; `marker::open` uses it too. |
| Hook rewrite | The plan computes the content | `install::remove_hooks` reads each file again and stops when the bytes changed after the plan | A user edit between the plan and the write is never lost. This is the rule of add-agent-install D6 step 3. |
| Warning line | `<path>:<line>` | The line number counts the lines of the new content | The user edits the file after the run. |
| Kept shebang file | `kept <path>: no record that giraph created it` | The run prints `<path>: removed the giraph line` and the `kept` line | The first line tells that the file changed. |
| Pending record | Two pairs | One `<path>\t<tombstone>` line for each pair | A read refuses a line whose tombstone is not the path with the suffix `.giraph-deleting`. A write refuses a path with a tab or a line break. A damaged record thus never names another path to delete. |
| Key without a graph repository | Not stated | `graph repository <path>: does not open (<error>)` | The key is gone after the run, so the line keeps the path. |
| Worktree list | `git worktree list --porcelain -z` | `git worktree list --porcelain`, one line for each attribute | git 2.31, the oldest version that giraph supports, has no `-z` for this command. A worktree path with a line break is not supported. |
| README | Starts with `giraph agent uninstall` (D9) | No such line | The command `giraph agent uninstall` does not exist in this base. `add-agent-install` adds the line when it lands. |
| Test seam | "a test variable" (D12) | `GIRAPH_SYNC_PAUSE_BEFORE_LOCK_MS` in `sync::run`, feature `test-seams` only | `docs/cli.md` lists it with the other test-only variables. |

Shared helpers. This change adds `platform::write_atomic` (add-agent-install D6 steps 1 and 4) and the `usage: ` rule for status 2 in `main.rs` (add-graph-exports D6). The later changes reuse them.

No TLA+ model change. The code follows the order of `design_late.cfg`: lock from the hook step to the unset, the record before the unset, and the rename after the release.

## Pre-merge review

A Claude review ran over `git diff main...gf/add-uninstall-command`. This table records each finding and its outcome.

| # | Finding | Outcome |
|---|---|---|
| 1 | The key re-check guards only the first lock section of `sync::run`. `gc --auto` in the hook worker, the second lock of a watcher cycle, the backfill loop, and the fetch sections skip it. | Fixed. The lock boundary owns the check now. `GraphRepo::lock_named` takes the lock, then calls `marker::still_named`, and gives `Error::KeyGone` when the key is gone. Every writer after `init` uses it: `sync::run`, the second lock of a watcher cycle, `watch::delete_working`, the backfill loop, and the three fetch sections. `init` and `uninstall` keep the plain `lock`. `sync::run` returns `Synced::KeyGone`. The hook worker and the watcher cycle then skip the queue append, `gc --auto`, and the rest of the cycle. `backfill` and `fetch` turn `KeyGone` into an error with `Synced::done`. The CHANGELOG line names what the code does. New test: `a_hook_worker_waiting_on_the_lock_writes_nothing_with_delete_graph`. |
| 2 | `remove_hooks` measures the record length after the edit loop removed entries, so a record with a kept entry is not written. | Fixed, test first. `remove_hooks` compares the final record with the record that the plan read. New test: `a_kept_created_hook_stays_in_the_record`. It failed before the fix. |
| 3 | `finish_delete` deletes a `<path>` made again after the first rename. | Fixed, test first. A pair whose tombstone exists is renamed already. The run removes only the tombstone and prints a `kept <path>` line. New test: `a_path_made_again_after_the_rename_is_kept`. It failed before the fix. |
| 4 | `write_pending` refuses a bad path after the hooks changed, writes a non-UTF-8 path wrongly, and writes the record in place. | Fixed. The plan builds the record text with `pending_text`. A path that is not UTF-8, or that has a tab, a carriage return, or a line break, is a refusal before any change. The plan also refuses an existing tombstone that no record names. `write_pending` writes through `platform::write_atomic`. Unit test: `the_record_refuses_a_path_it_cannot_hold`. |
| 5 | `write_atomic` follows a stale temporary link, creates the file with the default mode, replaces a dangling link with a file, and does not sync the parent directory. | Fixed. The temporary file is removed first and opened with `create_new`. On Unix it gets the mode of the old file at creation. A dangling link resolves through `read_link` (one level). On Unix the parent directory is synced after the rename. Unit tests: `a_stale_tmp_link_is_not_followed_and_a_private_file_stays_private`, `a_dangling_link_stays_a_link`. |
| 6 | Tests are missing for several branches, and the in-flight test does not make the worker wait on the held lock. | Fixed. An uninstall-side seam (`GIRAPH_UNINSTALL_LOCKED_FILE`, feature `test-seams`) pauses under the graph lock. The new in-flight test uses it with `--delete-graph`. New tests cover a graph worktree outside `<graph>.worktrees/`, an extra entry there, `refs/giraph/remotes/<r>/src/<sha>` refs end to end, a running watcher whose graph repository does not open, a damaged or truncated `uninstall-pending` record, and `lock_named` on a gone key. The "hook file changed after the plan" branch has no test: it needs a write between two steps of one process, and no seam exists there. |
| 7 | The `HEAD` tree check matches on substrings, and the spec omits `deltas/WORKING.jsonl.tmp`. | Fixed. `is_deltas_tree` splits the entry at the tab and checks the type and the name. Unit test: `only_the_tree_deltas_passes`. The `graph-repo-sync` delta names `deltas/WORKING.jsonl.tmp`. |
| 8 | `docs/cli.md` does not tell that `installed-hooks` can stay. The status-2 rule changes `giraph search` with no text. | Fixed. "Not removed" names the kept record entry. A CHANGELOG line records the status change. The change is intended under `add-graph-exports` D6. |

No TLA+ model change. Finding 1 moves the existing check to the lock boundary, so every writer has the guarded action that the model gives the hook worker. The model stays valid for each writer.
