## ADDED Requirements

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
