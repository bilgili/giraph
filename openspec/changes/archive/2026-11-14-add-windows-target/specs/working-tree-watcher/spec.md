## MODIFIED Requirements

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
