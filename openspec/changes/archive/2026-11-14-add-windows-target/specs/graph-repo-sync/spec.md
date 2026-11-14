## MODIFIED Requirements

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

### Requirement: Hook installation
`giraph install` SHALL write the hooks in `core.hooksPath` if set, else in the hooks directory of the common directory. It SHALL refuse a `core.hooksPath` from global or system scope without `--force`. It SHALL append its line only to an existing hook whose first line names `sh`, `bash`, `dash`, or `zsh`, and SHALL refuse any other existing hook. It SHALL never replace an existing file. The hook line SHALL use the absolute path of the binary with a `PATH` fallback. On Unix, a new hook SHALL have mode 0755. On Windows, the hook line SHALL write the binary path with `/` separators, and giraph SHALL set no file mode.

#### Scenario: Python hook
- **WHEN** `.git/hooks/post-commit` exists with the first line `#!/usr/bin/env python3`
- **THEN** `giraph install` leaves the file unchanged and prints the reason

#### Scenario: Windows binary path
- **WHEN** `giraph install` runs on Windows from `C:\Users\a\bin\giraph.exe`
- **THEN** each new hook line holds `GG='C:/Users/a/bin/giraph.exe'`
