# graph-repo-sync Specification

## Purpose
TBD - created by archiving change add-giraph-v1. Update Purpose after archive.
## Requirements
### Requirement: Graph repository location and layout
At `init`, the graph repository SHALL be the path of `--graph-repo <path>` when given, else the path in `.giraph.toml` key `graph_repo`, or the sibling directory `<repo>-graph` of the main worktree when the key is absent. `init` SHALL print the graph path and its source. Without `--graph-repo`, `init` SHALL refuse a `.giraph.toml` value that is absolute or that resolves outside the parent directory of the source top. `init` SHALL store the absolute path in the source common config key `giraph.graphRepo`, and later commands SHALL read that key. `init` SHALL write the marker `giraph.role=graph` and `giraph.sourceRoot=<root commit>` into the graph repository config. Every command SHALL refuse a graph path without the marker, a graph path inside the source repository, and a `sourceRoot` that is not a commit of the source repository. Each graph commit SHALL add one file `deltas/<source-sha>.jsonl` to the tree of its parent graph commit. The graph repository SHALL set `core.hooksPath` to an empty directory. The hooks SHALL NOT commit `deltas/WORKING.jsonl`, and the file SHALL stay untracked. giraph SHALL run every git child with `GIT_NO_REPLACE_OBJECTS=1`.

#### Scenario: Default location
- **WHEN** a user runs `giraph init` in `~/p/app` with no `.giraph.toml`
- **THEN** the graph repository is `~/p/app-graph`

#### Scenario: Wrong graph path
- **WHEN** `giraph.graphRepo` names a directory without the marker
- **THEN** every giraph command except `hook` refuses to run and names the path
- **AND** `giraph hook` exits 0 and changes nothing

### Requirement: Deterministic graph commits
A graph commit SHALL use the author and committer `giraph <giraph@invalid>`, the committer date and offset of the source commit for both dates, the message `src <sha>`, and no signature. The same source sha, engine fingerprint, and parent graph commit SHALL give the same graph commit id on every machine.

#### Scenario: Two clones
- **WHEN** two clones on two machines tag the same source commit from the same parent graph commit with the same engine
- **THEN** both tags name the same graph commit id

### Requirement: Tag is truth, note is a self-checking mirror
The ref `refs/tags/src/<sha>` in the graph repository SHALL be the link from source commit `<sha>` to its graph commit. A giraph process SHALL create this ref with a create-only update and SHALL NOT move it. The note under `refs/notes/codegraph` on `<sha>` SHALL be exactly the bytes `<graph commit id>\nsource <sha>\n`. A reader SHALL ignore a note whose line 2 names a different commit. A hook run SHALL repair the note of each commit that it handles, and SHALL skip the write when the bytes are equal.

#### Scenario: Commit (AC-4)
- **WHEN** a user runs `git commit` in a hooked repository
- **THEN** the graph repository has a new commit, `refs/tags/src/<sha>` points at it, and line 1 of `git notes --ref codegraph show <sha>` is that commit id

#### Scenario: Copied note after amend
- **WHEN** the user config sets `notes.rewriteRef` to include `refs/notes/codegraph` and the user runs `git commit --amend`
- **THEN** after the hook run, the note on the new commit names the new commit and equals its tag

### Requirement: Hooks never block git
Each hook SHALL call `giraph hook <name>` through a line that ends with `|| true`. The handler SHALL exit with status 0 in all cases. It SHALL write errors to `hook.log` in the state directory `<git dir>/giraph` of the worktree and one line to stderr. It SHALL do nothing when the source repository has no `giraph.graphRepo` key or the graph repository has no marker. It SHALL remove all `GIT_*` environment variables before it runs git. It SHALL hold the graph repository lock while it changes the graph repository. If it cannot get the lock in 5 seconds, it SHALL log and exit 0. The hook process SHALL run the sync work in a worker process in its own worker tree under a hard deadline, 20 seconds by default and set by `GIRAPH_DEADLINE_SECS`. The worker tree SHALL be a process group on Unix and a Job Object with the kill-on-close limit on Windows, and every process that the worker starts SHALL be in it. At the deadline it SHALL kill the worker and all its children, release the lock, log one line, and exit 0, except while the worker runs a git command that takes a git lock file; such a command SHALL run until it ends or until the write deadline, three times the deadline. `SIGINT`, `SIGTERM`, and `SIGHUP` on Unix, and the console control events on Windows, SHALL cancel the run and end the worker tree before the hook process exits. On Windows, a console close, a logoff, or a shutdown ends the hook process and its worker tree also inside a write section, and can leave a git lock file, as `SIGKILL` of the hook process does on Unix. giraph SHALL NOT delete a git lock file. A git write that meets an existing git lock file SHALL fail, and the log line SHALL name the file and the command that removes it. A rerun for the same commit SHALL be a no-op except for the note and graph `HEAD` repair.

#### Scenario: Engine error
- **WHEN** the extractor fails on a file during `post-checkout`
- **THEN** `git checkout` exits with status 0 and `hook.log` in the state directory holds the error

#### Scenario: Stalled git child
- **WHEN** a git child of a hook run never exits
- **THEN** the hook exits 0 at the deadline, no child of the run is left, and the next run gets the graph lock

#### Scenario: Rerun
- **WHEN** `giraph hook post-commit` runs twice for the same `HEAD`
- **THEN** the graph repository has the same refs and objects after both runs

#### Scenario: Ctrl+Break in a write section (Windows)
- **WHEN** a user presses Ctrl+Break in the terminal while the worker runs a granted git write
- **THEN** the git write runs to its end and the hook process then ends the worker tree

#### Scenario: Killed supervisor (Windows)
- **WHEN** a process ends the hook process with `TerminateProcess` while its worker runs
- **THEN** Windows ends the worker and all its children

### Requirement: Sync on every invocation
Every giraph hook run and every watcher cycle SHALL first delete a `WORKING.jsonl` whose base is not the source `HEAD`. Then it SHALL ensure a tag for each target commit and repair each target note. As its last step under the lock, it SHALL read the source `HEAD` again, delete a stale `WORKING.jsonl` again, and move the graph `HEAD` of the current worktree to the commit that `refs/tags/src/<HEAD>` names. A `HEAD` move that ran no hook SHALL be repaired by the next invocation.

#### Scenario: HEAD moves during a hook run
- **WHEN** the user runs `git reset --hard` in the same worktree while a hook run holds the lock
- **THEN** after the run ends, no `WORKING.jsonl` with a base other than the source `HEAD` exists

#### Scenario: Reset without a hook
- **WHEN** a user runs `git reset --hard <sha>` and then any giraph command runs
- **THEN** the graph `HEAD` equals the tag target of `<sha>`

#### Scenario: Crash recovery
- **WHEN** a hook run stops after the tag write and before the graph `HEAD` move, and the next giraph invocation runs
- **THEN** the graph `HEAD` equals the tag target of the source `HEAD`

### Requirement: Commit and merge deltas
`post-commit` and `post-merge` SHALL compute one delta for `HEAD` against the graph revision of its first parent. A merge SHALL use the first parent only. A squash merge SHALL only run the sync step. A commit that changes no affected partition SHALL get a tag that points at the graph commit of its parent and SHALL NOT get a delta file.

#### Scenario: Merge (AC-7)
- **WHEN** a user runs `git merge --no-ff topic`
- **THEN** the graph repository has one delta for the merge commit with `parent_graph_rev` equal to the tag target of the first parent

#### Scenario: Empty change (AC-11)
- **WHEN** a commit changes only `README.md`
- **THEN** `refs/tags/src/<sha>` points at the graph commit of the parent and no new graph commit exists

### Requirement: Rewrite handling
`post-rewrite` SHALL process the new commit ids in input order. Each new commit SHALL get its own tag and a delta against the graph revision of its new first parent. Tags of the old commits SHALL stay.

#### Scenario: Rebase (AC-6)
- **WHEN** a user rebases three commits onto a new base
- **THEN** each of the three new commits has its own `src/<sha>` tag and each old tag still exists

### Requirement: Checkout with fallback
`post-checkout` with branch flag 1 SHALL move the graph `HEAD` to the tag target of the new `HEAD`. If the tag is missing, the handler SHALL compute one delta from the nearest tagged first-parent ancestor and create the tag. If no ancestor has a tag, the handler SHALL write a root delta for the commit. While the worktree is in a bisect (`BISECT_LOG` exists) or a rebase (`rebase-merge` or `rebase-apply` exists in its git directory), the handler and the `HEAD` repair SHALL move the graph `HEAD` only if the tag exists, and SHALL compute nothing.

#### Scenario: Tagged commit (AC-8)
- **WHEN** a user runs `git checkout <sha>` and `src/<sha>` exists
- **THEN** the graph repository `HEAD` equals the commit that `src/<sha>` names

#### Scenario: Missing tag (AC-8)
- **WHEN** a user checks out a commit whose tag is missing and whose grandparent has a tag
- **THEN** the handler writes one delta with `parent_graph_rev` equal to the grandparent graph commit and tags the commit

#### Scenario: Bisect step (AC-8, decision E3)
- **WHEN** `git bisect` checks out a commit whose tag is missing
- **THEN** the handler writes no delta and creates no tag, and `git bisect` continues

### Requirement: Hook installation
`giraph install` SHALL write the hooks in `core.hooksPath` if set, else in the hooks directory of the common directory. It SHALL refuse a `core.hooksPath` from global or system scope without `--force`. It SHALL append its line only to an existing hook whose first line names `sh`, `bash`, `dash`, or `zsh`, and SHALL refuse any other existing hook. It SHALL never replace an existing file. The hook line SHALL use the absolute path of the binary with a `PATH` fallback. On Unix, a new hook SHALL have mode 0755. On Windows, the hook line SHALL write the binary path with `/` separators, and giraph SHALL set no file mode.

#### Scenario: Python hook
- **WHEN** `.git/hooks/post-commit` exists with the first line `#!/usr/bin/env python3`
- **THEN** `giraph install` leaves the file unchanged and prints the reason

#### Scenario: Windows binary path
- **WHEN** `giraph install` runs on Windows from `C:\Users\a\bin\giraph.exe`
- **THEN** each new hook line holds `GG='C:/Users/a/bin/giraph.exe'`

### Requirement: Linked worktrees
The graph repository SHALL serve all worktrees of one source repository. Each source worktree SHALL map to its own graph worktree with its own `HEAD` and `WORKING.jsonl`. Tags, notes, objects, and the graph lock SHALL be shared. A giraph invocation SHALL create a missing graph worktree for its source worktree, and SHALL remove each graph worktree whose source worktree no longer exists.

#### Scenario: New worktree
- **WHEN** a user runs `git worktree add ../app-wt topic`
- **THEN** a graph worktree exists for it and its graph `HEAD` equals the tag target of `topic`

#### Scenario: Isolation
- **WHEN** a user commits in worktree W2 while the watcher of worktree W1 keeps a `WORKING.jsonl`
- **THEN** the `WORKING.jsonl` and the graph `HEAD` of W1 do not change

#### Scenario: Removed worktree
- **WHEN** a user runs `git worktree remove ../app-wt` and then any giraph command runs
- **THEN** the graph worktree of `../app-wt` no longer exists

### Requirement: Push and fetch
`giraph fetch [<remote>]` SHALL fetch remote graph tags into a tracking namespace and SHALL adopt each one with a create-only update. Before it adopts a remote tag for source sha `S`, it SHALL check the chain (each link adds exactly its own delta file to its parent tree, headers name the link and its parent, and every edge starts at a node of the graph), the engine fingerprint, and that the fold equals a full index of `S`. It SHALL reject a tag that fails a check and print one line. When a local tag for the same sha exists and differs, the local tag SHALL win, the remote tag SHALL stay in the tracking namespace, and the command SHALL report the conflict. When the remote has a notes ref, the command SHALL merge it so that local notes win. The command SHALL then reconcile the notes over the union of local tags and notes: it SHALL write the note of each local tag whose note is missing or differs, and SHALL remove each note that has no local tag. A crash between an adoption and its note SHALL be repaired by the next `fetch`. Each locked section of `fetch` SHALL write at most 64 tags or notes. `giraph push [<remote>]` SHALL run `fetch`, then push the graph tags without force, then push to `refs/notes/codegraph` of the source remote, without force, a notes commit that holds only notes that name the remote tag of their commit. No hook SHALL push or fetch.

#### Scenario: Tag conflict
- **WHEN** a fetched tag `src/<sha>` names a different graph commit than the local tag
- **THEN** the local tag does not change and `giraph fetch` prints one line for the conflict

#### Scenario: Push sends only notes of remote graph commits
- **WHEN** `giraph push` skips a conflicting tag
- **THEN** the remote note of that commit, if any, names the remote tag, and no remote note names a graph commit that the graph remote lacks

#### Scenario: Forged chain
- **WHEN** a remote tag passes the chain checks but its fold differs from a full index of its source sha
- **THEN** `giraph fetch` does not adopt it and prints one line

#### Scenario: Notes after fetch
- **WHEN** `giraph fetch` ends
- **THEN** every note under `refs/notes/codegraph` names the local tag target of its commit

### Requirement: Init and backfill
`giraph init` SHALL create the graph repository, write one root delta for `HEAD` with `parent_graph_rev` null, tag `src/<HEAD>`, and install the hooks. `giraph backfill [--since <rev>]` SHALL walk the first-parent chain from `<rev>` (default: the root commit) toward `HEAD` and stop before the first tagged commit. It SHALL write a root delta for `<rev>` and one delta per later commit, each tagged. `giraph backfill --all` SHALL tag every commit reachable from `HEAD` that has no tag, in an order where every first parent comes before its children. Each delta that `--all` writes SHALL be computed against the graph revision of the tag of the nearest first-parent ancestor of its commit that has an accepted tag. When no such ancestor exists, the commit SHALL get a root delta. When the first parent has an accepted tag, that ancestor is the first parent. For each tag that fails the acceptance rule and is the first parent of a commit that `--all` tags, `--all` SHALL print one line to standard error that names the tag. `--all` SHALL run the `HEAD` repair of the sync step after its last commit, also when a commit fails, and SHALL then exit with the first error. `--all` with `--since` SHALL be a usage error. Both forms SHALL release the graph lock between commits and SHALL print the count of the tags that they created.

#### Scenario: Init (AC-12)
- **WHEN** a user runs `giraph init` on a repository with 100 commits
- **THEN** the graph repository has exactly one delta file with `parent_graph_rev` null and exactly one tag, `src/<HEAD>`

#### Scenario: Backfill (AC-13)
- **WHEN** a user runs `giraph backfill --since <rev>` after init
- **THEN** each commit from `<rev>` to `HEAD~1` has a tag and one delta file
- **AND** the fold at `HEAD~1` plus the delta from `HEAD~1` to `HEAD`, computed in memory, equals the root delta of `HEAD` as sorted sets

#### Scenario: Backfill of a merged branch
- **WHEN** `HEAD` is a commit after a merge of a branch with two commits, and a user runs `giraph backfill --all` after init
- **THEN** every commit reachable from `HEAD` has a tag
- **AND** each commit of the merged branch has a delta with `base_source_sha` equal to its first parent, or an alias tag that points at the graph commit of its first parent
- **AND** the delta of the merge commit has `base_source_sha` equal to its first parent
- **AND** a second `giraph backfill --all` tags no commit

#### Scenario: Backfill past a rejected tag
- **WHEN** the tag of the first parent of an untagged commit `c` fails the acceptance rule, and a user runs `giraph backfill --all`
- **THEN** standard error has exactly one line that names that tag
- **AND** the delta of `c` has `base_source_sha` equal to the nearest first-parent ancestor of `c` with an accepted tag

#### Scenario: Backfill with a failed commit
- **WHEN** the tag of one commit cannot be written, and a user runs `giraph backfill --all`
- **THEN** the command exits with a non-zero status and names that commit
- **AND** the `HEAD` repair has run: `HEAD` has a tag, and the graph `HEAD` is the graph commit of that tag

### Requirement: Embed queue hand-off
`sync::run` SHALL return the graph commits of the tags that it created, in creation order, and SHALL NOT run `git gc --auto`; each caller SHALL run `gc --auto` after its append. When the binary has the cargo feature `embed` and a vector URL is configured (`GIRAPH_VECTOR_URL` is set or the git config key `giraph.vectorUrl` exists), the hook worker and the watcher cycle SHALL append one line for each returned graph commit before `gc --auto`. The line SHALL be the 40-character graph commit id and a newline. The file SHALL be `embed.queue` in the state directory `<git dir>/giraph` of the source worktree. The caller SHALL open the file with `O_WRONLY`, `O_APPEND`, `O_CREAT`, `O_NOFOLLOW`, and `O_CLOEXEC`, and mode 0600. It SHALL take an exclusive `flock` on it, with a wait of at most 1 second. Under the lock, it SHALL check that the device and inode of the open file equal those of the path, SHALL treat any `lstat` error as a mismatch, and SHALL open the path again on a mismatch, at most 3 times. When the file does not end with a newline, it SHALL write a newline first. It SHALL write the line with one `write` call and SHALL treat a short write as an error. It SHALL skip the append and write one line to its log when the file is 1 MiB or larger, when the wait ends, when the check fails 3 times, or on an error. The caller SHALL NOT parse or open the vector URL, open a database, or load a model. `giraph init` and `giraph backfill` SHALL NOT append. The hook exit status SHALL stay 0 in all cases.

#### Scenario: Hook stays fast and offline
- **WHEN** `giraph.vectorUrl` names an unreachable Postgres server and a user runs `git commit` in a hooked repository
- **THEN** the hook creates the tag, appends the graph commit id to `<git dir>/giraph/embed.queue`, and exits with status 0

#### Scenario: No vector store configured
- **WHEN** neither `GIRAPH_VECTOR_URL` nor `giraph.vectorUrl` is set and a user commits
- **THEN** no `embed.queue` file exists afterwards

#### Scenario: Rebase
- **WHEN** a user rebases three commits with a vector URL configured
- **THEN** `embed.queue` gets three lines, in the order of the new commits

#### Scenario: Rerun appends nothing
- **WHEN** `giraph hook post-commit` runs twice for the same `HEAD`
- **THEN** only the first run appends a line

#### Scenario: Repair by the watcher
- **WHEN** a user runs `git reset --hard` to a commit with no tag while the watcher runs, and the watcher cycle creates the tag
- **THEN** `embed.queue` gets the graph commit of that tag

#### Scenario: Append before gc
- **WHEN** `git gc --auto` runs past the hook deadline
- **THEN** the queue line of the commit was written before `gc --auto` started

#### Scenario: Symbolic link queue
- **WHEN** `<git dir>/giraph/embed.queue` is a symbolic link
- **THEN** the hook does not write through it, writes one line to `hook.log`, and exits with status 0

#### Scenario: Seal while the queue file is absent
- **WHEN** a drain renames `embed.queue` after an appender opened it and before the appender checks the path, and no new `embed.queue` exists yet
- **THEN** the appender opens the path again, creates a new `embed.queue`, and writes the line there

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

### Requirement: Document queue hand-off
When the git config key `giraph.docExtractor` exists in the common config of the source repository, the `post-commit`, `post-merge`, and `post-rewrite` hooks, and the `post-checkout` hook of a branch checkout, SHALL append one trigger line per hook run to the file `docs.queue` in the state directory `<git dir>/giraph`. The line SHALL be the 40-character source commit id of `HEAD` and a newline. A hook SHALL NOT append when `HEAD` has no commit. The append SHALL follow the open, lock, inode check, size limit, and write rules of the embed queue. The hook worker SHALL append before `gc --auto`, also when the sync of the hook fails. The hooks SHALL NOT run the extractor. A hook SHALL NOT fail when the append fails. A file checkout, `giraph init`, and `giraph backfill` SHALL NOT append.

#### Scenario: Commit with an extractor
- **WHEN** `giraph.docExtractor` is set and a user makes a commit
- **THEN** the document queue holds a line for that commit, and the hook ends within its deadline

#### Scenario: No extractor
- **WHEN** `giraph.docExtractor` is not set and a user makes a commit
- **THEN** no `docs.queue` file exists afterwards

#### Scenario: Rebase
- **WHEN** `giraph.docExtractor` is set and a rebase rewrites three commits
- **THEN** the `post-rewrite` hook appends one line

#### Scenario: Branch checkout
- **WHEN** `giraph.docExtractor` is set and a user checks out another branch
- **THEN** the document queue holds a line for the new `HEAD`

