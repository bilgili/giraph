# working-tree-watcher Specification

## Purpose
TBD - created by archiving change add-giraph-v1. Update Purpose after archive.
## Requirements
### Requirement: Working-tree delta
While the watcher of a source worktree runs, it SHALL keep `deltas/WORKING.jsonl` in the graph worktree of that source worktree equal to the delta of the working tree against the graph revision of the source `HEAD`. The watcher SHALL read changed working files from disk and all other content from the `HEAD` tree. It SHALL list changed files with `git --no-optional-locks status --porcelain=v2 -z --untracked-files=all`. It SHALL skip symbolic links on disk. A reader SHALL accept `WORKING.jsonl` only when its base is the source `HEAD` and a live watcher holds the instance lock. It SHALL compute the delta outside the graph repository lock. Under the lock, it SHALL read the source `HEAD` again and SHALL discard the result if `HEAD` changed. It SHALL write the file through a temporary file in the same directory and a rename. The file SHALL stay untracked in the graph worktree. Each cycle SHALL run in a worker process under the hook deadline; a cycle past the deadline SHALL be killed with its children, so the graph lock is freed. If the working tree equals `HEAD` for all supported files, it SHALL delete the file.

#### Scenario: Edit (AC-9)
- **WHEN** the watcher runs and a user saves a change to a tracked Python file
- **THEN** within 2 seconds `deltas/WORKING.jsonl` holds the delta of the working tree against `HEAD`
- **AND** `git -C <graph-repo> status --porcelain` shows the file as untracked

#### Scenario: Commit removes WORKING (AC-9)
- **WHEN** the user commits all changes
- **THEN** `deltas/WORKING.jsonl` does not exist after the `post-commit` hook ends

#### Scenario: Stale result
- **WHEN** the watcher finishes a computation after the user made a new commit
- **THEN** the watcher discards the result and does not write `WORKING.jsonl`

### Requirement: Manual watcher lifecycle
`giraph watch` SHALL run in the foreground. Each source worktree SHALL keep its watcher state in its state directory `<git dir>/giraph` (the path of `git rev-parse --git-path giraph`). On Unix, giraph SHALL create the state directory with mode 0700 and SHALL refuse it when it is a symbolic link, belongs to another user, or others can open it. On Windows, giraph SHALL create the state directory with a protected DACL that grants access only to the current user, `SYSTEM`, and `BUILTIN\Administrators`, and SHALL refuse it when it is a reparse point, belongs to another user, or has any other DACL. giraph SHALL open every file in the state directory without following a link: with `O_NOFOLLOW` on Unix, and with `FILE_FLAG_OPEN_REPARSE_POINT` and a refusal of a reparse point on Windows. The watcher SHALL hold an exclusive lock on `watch.lock` in the state directory while it runs. No process SHALL delete `watch.lock`. The watcher SHALL write its pid to `watch.pid` in the state directory after it takes the lock. The pid in `watch.pid` SHALL be for messages only, and no process SHALL send a signal to it. The watcher SHALL create its stop channel after its signal or console control handlers are installed. The stop channel SHALL be the Unix domain socket `watch.sock` in the state directory on Unix, and a local named pipe whose name holds the blake3 hash of the canonical state directory path on Windows. The Windows stop channel SHALL reject remote clients, and the watcher SHALL fail to start when another process holds its name. `giraph watch -d` SHALL start a detached child, wait up to 5 seconds until the child reports that its stop channel exists, print the child pid, and exit 0. `giraph watch --stop` SHALL first test the lock. If no process holds the lock, it SHALL remove a stale socket file on Unix and delete `WORKING.jsonl`. Otherwise it SHALL connect to the stop channel, check that the peer runs as the same user, send `stop`, read the reply, and wait up to 5 seconds for the lock to become free. The watcher SHALL check that each peer of the stop channel runs as the same user. The watcher overlay SHALL apply the clean line-ending conversion of `git add` to each file that it reads from the disk, by the `text` and `eol` attributes and `core.autocrlf`. On stop, the watcher SHALL cancel a running cycle and delete its `WORKING.jsonl` under the graph lock. If that delete fails, `--stop` SHALL retry it after the watcher exits and SHALL exit with a non-zero status when the retry fails. No hook SHALL start the watcher.

#### Scenario: Start and stop (AC-14)
- **WHEN** a user runs `giraph watch -d` and then `giraph watch --stop`
- **THEN** the first command returns while the watcher holds the lock on `<git dir>/giraph/watch.lock`, and the second command ends the watcher, deletes `WORKING.jsonl`, and leaves `watch.lock` in place

#### Scenario: Stale lock file
- **WHEN** `watch.pid` names the pid of a live unrelated process and no process holds the lock of `watch.lock`
- **THEN** `giraph watch --stop` sends no signal and exits 0

#### Scenario: Failed cleanup without a watcher
- **WHEN** no watcher runs and `giraph watch --stop` cannot delete `WORKING.jsonl`
- **THEN** the command exits with a non-zero status and names `WORKING.jsonl`

#### Scenario: Symbolic link in the state directory
- **WHEN** `watch.log` in the state directory is a symbolic link
- **THEN** `giraph watch -d` fails and the link target is not changed

#### Scenario: Second start (AC-14)
- **WHEN** a user runs `giraph watch -d` while a live watcher holds the lock
- **THEN** the command exits with a non-zero status and prints a message that names the running pid

#### Scenario: Squatted pipe name (Windows)
- **WHEN** another process holds the named pipe name of the stop channel before the watcher starts
- **THEN** `giraph watch -d` exits with a non-zero status and the watcher does not run

#### Scenario: Line endings of the working tree
- **WHEN** `core.autocrlf` is `true`, the watcher runs, and a user saves a text file with CRLF line endings
- **THEN** the records in `WORKING.jsonl` for that file equal the records of the next commit of the same content

#### Scenario: Binary-like content with autocrlf
- **WHEN** `core.autocrlf` is `false`, the file has no `text` attribute, and a user saves it with CRLF line endings
- **THEN** the overlay parses the file with its CRLF line endings unchanged

### Requirement: Embed drain supervision
When the binary has the cargo feature `embed`, the watcher daemon SHALL run a drain loop on a thread apart from its cycle loop. The daemon SHALL NOT embed, load a model, resolve a vector URL, or open a vector store in its own process. Every 5 seconds, the drain loop SHALL call `embed::queue::pending` for the state directory. When it is true, the loop SHALL run `giraph embed --queue` as a child under `supervise::run`, with standard input closed, the worktree top as the working directory, the deadline `GIRAPH_EMBED_DEADLINE_SECS` (1800 seconds by default), and the stop flag of the daemon as the cancel flag. The child SHALL call `supervise::worker_init` before any other work. The loop SHALL run at most one drain child at a time. After an exit status other than 0 or a timeout, it SHALL wait before the next run: 1 second first, doubled after each failure, at most 5 minutes, and back to 1 second after a success. Each wait of the loop SHALL check the stop flag at least every 100 milliseconds. On stop, the daemon SHALL end a running drain child through the supervisor and SHALL join the drain thread before it replies to `watch --stop`. The drain child SHALL NOT take the graph repository lock. The cycle loop SHALL keep its deadline and its 2-second update of `WORKING.jsonl` while a drain child runs.

#### Scenario: Watcher drains after commits
- **WHEN** the watcher runs with `giraph.vectorUrl` set and a user makes two commits
- **THEN** within 10 seconds of the second commit a drain child starts, and after it ends both graph commits have coverage rows

#### Scenario: URL set after the watcher started
- **WHEN** the watcher runs, the user then sets `giraph.vectorUrl`, and makes a commit
- **THEN** a drain child embeds the commit with no restart of the watcher

#### Scenario: Store down
- **WHEN** the vector store is unreachable and the queue holds a line
- **THEN** the drain loop runs the child again with waits that grow to 5 minutes, and the queue line stays

#### Scenario: Stop during a drain or a wait
- **WHEN** a user runs `giraph watch --stop` while a drain child runs or while the drain loop waits
- **THEN** the drain child and its children end, the watcher exits, and `watch --stop` exits with status 0 within its 5-second limit

#### Scenario: Daemon killed
- **WHEN** the watcher daemon gets SIGKILL while a drain child runs
- **THEN** the drain child group ends and `embed.lock` becomes free

#### Scenario: Long drain
- **WHEN** a drain child embeds a large fold for longer than 2 seconds and the user saves a file
- **THEN** `deltas/WORKING.jsonl` holds the new delta within 2 seconds

### Requirement: Working exclude file
The watcher SHALL read `.giraphignore` from the working tree when `git status` lists it, and from the `HEAD` tree otherwise. An uncommitted edit of `.giraphignore` SHALL change `deltas/WORKING.jsonl` by the domain rule of the engine.

#### Scenario: Uncommitted exclude
- **WHEN** the watcher runs and a user adds `scripts/` to `.giraphignore` without a commit
- **THEN** `WORKING.jsonl` removes the nodes of the files under `scripts/`

#### Scenario: Reverted exclude
- **WHEN** the user then removes the line `scripts/` again and no other file differs from `HEAD`
- **THEN** the next watcher cycle deletes `WORKING.jsonl`

### Requirement: Document drain supervision
The watcher daemon SHALL run a document drain loop on a thread of its own in every build. The loop SHALL follow the rules of the embed drain loop with these changes: it SHALL poll the document queue files, it SHALL run `giraph docs --queue` as the child, and the deadline SHALL be `GIRAPH_DOCS_DEADLINE_SECS` (1800 seconds by default). The daemon SHALL NOT run the extractor in its own process. The document drain child and the embed drain child SHALL be able to run at the same time. When a watcher cycle creates graph commits and `giraph.docExtractor` is set, the cycle SHALL append one trigger line to the document queue. When the watcher kills a document drain child, no extractor process of that child SHALL stay.

#### Scenario: Watcher drains after a commit
- **WHEN** the watcher runs with `giraph.docExtractor` set and a user commits a new Markdown file
- **THEN** within 10 seconds of the commit a document drain child starts, and after it ends the document store has an entry for the file

#### Scenario: Drain killed at the deadline
- **WHEN** the deadline kills a document drain child after it wrote some entries
- **THEN** the entries stay, the queue line stays, no extractor process stays, and the next drain child extracts only the documents with no entry and no fresh failure marker

#### Scenario: Head moved with no commit hook
- **WHEN** `giraph.docExtractor` is set and a user runs `git reset --hard` to a commit that has no graph commit
- **THEN** the next watcher cycle appends a trigger line to the document queue

