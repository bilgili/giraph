## Context

giraph builds for `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`. A type-check for `x86_64-pc-windows-msvc` fails in seven modules of the crate `giraph`. The crates `gg-extract` and `gg-simplecpp` have no Unix-only code. The graph lock (`repo/lock.rs`) and the queue locks use `std::fs::File::try_lock`, which works on Windows (`LockFileEx`).

The supervisor protocol is in `supervise.rs` and its TLA+ (Temporal Logic of Actions) model is `openspec/changes/archive/2026-10-23-add-giraph-v1/supervise.tla`. The model has these safety properties: a lock-taking git command runs only inside a granted write section; the supervisor kills no group inside a section before the write deadline; after a refusal, the supervisor grants no later request; no member of a worker group outlives `run`.

The self-hosted GitLab has two runners: `linux-runner` (Linux, Docker) and `mac-runner` (macOS, shell). There is no Windows runner. The owner chose the image `messense/cargo-xwin` for the Windows build. That image has Rust 1.89, `rustup`, `cargo-xwin`, `clang`, `llvm`, and `winehq-staging`.

## Goals / Non-Goals

**Goals:**
- One Windows package, `x86_64-pc-windows-msvc`, with the same commands and the same graph output as the Unix packages.
- The supervisor, the watcher lifecycle, and the state directory keep their safety properties on Windows.
- The same source commit and the same giraph version give the same delta bytes on all three targets.
- One module owns every platform difference. The callers have no `cfg` branches.
- The Unix behaviour does not change, except the pid file (D9).

**Non-Goals:**
- `aarch64-pc-windows-msvc` and `x86_64-pc-windows-gnu`.
- A native Windows runner and integration tests on Windows (a later change).
- Code signing of `giraph.exe`.
- Hooks that do not run through `sh`. Git for Windows runs every hook through its own `sh`, so the hook script stays a `#!/bin/sh` script.
- An installer (MSI or `winget`). The package is an archive.

## Decisions

### D1. One owner: the module `platform`

The new module `crates/giraph/src/platform/` has `mod.rs`, `unix.rs`, and `windows.rs`. `mod.rs` selects one file with `#[cfg]` and re-exports its items. Each file gives the same API:

| item | Unix | Windows |
|---|---|---|
| `WorkerTree` | process group (`process_group(0)`, `kill(-pgid)`, `waitid(WNOWAIT)`) | Job Object (D2) |
| `cancel_on_signals()` | `SIGINT`, `SIGTERM`, `SIGHUP` | console control events (D3) |
| `Link` (supervisor to worker) | two pipes, inherited descriptors | one named pipe, opened by name (D4) |
| `StopServer`, `StopClient` | Unix domain socket `watch.sock` | named pipe (D5) |
| `same_user(peer)` | `SO_PEERCRED`, `getpeereid` | token user SID (security identifier) of the peer process (D5) |
| `detach(cmd)` | `setsid` | `DETACHED_PROCESS`, `CREATE_NEW_PROCESS_GROUP`, breakaway (D6) |
| `private_dir(d)`, `open_private(p)` | mode 0700, owner uid, `O_NOFOLLOW` | protected DACL, owner SID, reparse check (D7) |
| `check_owned_file(p)` | regular file, owner uid | regular file, not a reparse point, owner SID |
| `file_id(&File)` | `(dev, ino)` | `(volume serial, file index)` from `GetFileInformationByHandle` |
| `rename_noreplace(a, b)` | `renameat2`, `renamex_np` | `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING` |
| `peak_rss()` | `getrusage`, `proc_pid_rusage` | `GetProcessMemoryInfo` (`PeakWorkingSetSize`) |
| `set_executable(p)` | mode 0755 | no-op |
| `canonical(p)` | `fs::canonicalize` | `dunce::canonicalize` (D8) |

The callers (`supervise`, `watch::daemon`, `watch::probe`, `state`, `store::sqlite`, `install`, `embed`) use only this API. `libc` becomes a `cfg(unix)` dependency, and `windows-sys` 0.61 becomes a `cfg(windows)` dependency, so a stray platform call in a caller fails to compile on the other platform.

Discarded alternative: `#[cfg]` branches in each caller. Seven modules would each own a part of the platform rule, and a review must read all of them to check one property.

`now_ms()` goes. `std::time::Instant` is monotonic on all targets and gives the same comparisons.

### D2. The worker tree on Windows: a Job Object

`WorkerTree::spawn(cmd)` on Windows does these steps:

1. Create an unnamed Job Object with a non-inheritable handle. Set the limit `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
2. Spawn the child with `CREATE_SUSPENDED | CREATE_NEW_PROCESS_GROUP`.
3. Call `AssignProcessToJobObject`. On failure, terminate the child and return the error.
4. Resume the one thread of the child. The thread id comes from a `CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD)` scan for the child pid.

The child runs no instruction before step 3, so every process that it starts is in the job. Windows 8 and later allow nested jobs, so a supervisor that is in the job of a terminal or an IDE (integrated development environment) can still create its own job.

The other operations:

- `leader_exited()`: `Child::try_wait()`. On Windows, `try_wait` does not release the process handle, and the open handle keeps the pid from reuse. This is the `WNOWAIT` rule of Unix.
- `alive()`: `QueryInformationJobObject(JobObjectBasicAccountingInformation).ActiveProcesses > 0`. An exited leader does not count.
- `terminate(grace)`: send `CTRL_BREAK_EVENT` to the process group of the leader (`GenerateConsoleCtrlEvent`), wait up to `grace` until `ActiveProcesses` is 0, then `TerminateJobObject`, then wait for the leader handle. The control event is best effort: it reaches only processes that share a console with the supervisor. A hook that a GUI (graphical user interface) client starts has no console, so its group gets `TerminateJobObject` after the grace with no first event. The write sections (D10 of `add-giraph-v1`) already keep the kill out of a git write before the write deadline, so the lost grace adds no new lock-file case inside a section.
- `release()` (a started daemon, D6): clear the kill-on-close limit with `SetInformationJobObject`, then close the job handle. The daemon keeps running.
- `Drop`: `terminate(GRACE)`, as on Unix.

The kill-on-close limit replaces the parent poll of `worker_init` on Windows. When the supervisor dies for any reason, the kernel closes its handles, and the close of the last job handle kills every member. The job handle is not inheritable, so no member holds a copy that keeps the job open. `worker_init` on Windows starts no watchdog thread.

Discarded alternatives:
- Assign after a plain spawn: the child can start a process before the assignment.
- `PROC_THREAD_ATTRIBUTE_JOB_LIST`: it needs `CommandExt::raw_attribute`, which is not stable in Rust 1.99.
- The worker assigns itself in `worker_init`: a command that is not giraph (the tests use `sh`) does not do it.
- `NtResumeProcess`: an undocumented function of `ntdll`.

### D3. Cancel on Windows: console control events

`cancel_on_signals()` on Windows installs one handler with `SetConsoleCtrlHandler`. The handler sets `CANCEL` for `CTRL_C_EVENT`, `CTRL_BREAK_EVENT`, `CTRL_CLOSE_EVENT`, `CTRL_LOGOFF_EVENT`, and `CTRL_SHUTDOWN_EVENT`, and returns `TRUE`. For `CTRL_CLOSE_EVENT`, `CTRL_LOGOFF_EVENT`, and `CTRL_SHUTDOWN_EVENT`, Windows ends the process when the handler returns, so the handler then waits until the main thread reports that the worker tree is ended, at most 4 seconds. Windows allows 5 seconds. If the wait ends first, the kill-on-close limit (D2) still ends the tree.

A worker that the supervisor ends with `CTRL_BREAK_EVENT` has no handler, so it ends at once. That is the `SIGTERM` behaviour of the worker on Unix.

### D4. The supervisor link: a reader thread and, on Windows, a named pipe

The protocol stays: the worker sends `w`, blocks for `g` or `n`, and sends `c` at the end of a section. The supervisor decides at one point, per request.

The transport changes in two ways:

1. **Platform-neutral reader.** The supervisor starts one thread that reads the worker-to-supervisor stream and sends each byte into an `mpsc` channel. The thread ends at end-of-file or at an error, and that drops the sender. The loop of `run` reads with `try_recv` and treats `Disconnected` as end-of-file. This removes `O_NONBLOCK` and `poll`. The readiness line of `watch -d` uses the same reader with `recv_timeout`.
2. **Windows transport.** `Link::create()` makes a named pipe `\\.\pipe\giraph-<pid>-<128-bit random hex>` in duplex byte mode, with `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS`, one instance, and the DACL of D7. The environment variable `GIRAPH_LINK` gives the name to the worker. The worker opens it by name in `worker_init`. The supervisor waits for the connection in the reader thread, and checks with `GetNamedPipeClientProcessId` that the client pid is the child pid. Any other client gets a disconnect, and the supervisor treats the worker as a worker with no link.

No pipe handle crosses the spawn on Windows. `std::process::Command` spawns with `bInheritHandles = TRUE`, so an inheritable pipe handle can leak into a second child that another thread spawns at the same time (the watcher spawns cycle children and drain children from two threads). A leaked write end keeps the end-of-file away, and a leaked grant end lets a second process read a grant.

A refusal on Unix closes the grant pipe, so a later `w` reads end-of-file. The Windows pipe is duplex and cannot close one direction. The supervisor therefore writes `n`, records the closed state, and writes nothing more. Every refusal path of `run` ends the tree in the same loop step (deadline, cancel, or leader exit), so a worker that sends a second `w` blocks until the tree ends. The model of the design review must show that no grant follows a refusal in either transport.

The random part of the name prevents a guess. `FILE_FLAG_FIRST_PIPE_INSTANCE` makes the create fail when another process made the name first. The client pid check rejects a process that connects first.

### D5. The stop channel

The requirement names a "stop channel" with these properties: only the holder of `watch.lock` creates it; a connection proves a live watcher; both sides check that the peer runs as the same user; `stop` gets one reply line.

- Unix: no change. `watch.sock` in the state directory.
- Windows: a named pipe `\\.\pipe\giraph-watch-<blake3 of the canonical state directory path, 32 hex>`. The daemon creates each instance with `PIPE_REJECT_REMOTE_CLIENTS` and the DACL of D7. The first instance has `FILE_FLAG_FIRST_PIPE_INSTANCE`, so the daemon fails to start when another process holds the name. The daemon makes a new instance after each connection, so several `--stop` calls and probes can connect. The daemon checks the client with `GetNamedPipeClientProcessId`, `OpenProcess`, `OpenProcessToken`, and `GetTokenInformation(TokenUser)`, and compares the SID with its own. The client checks the server the same way with `GetNamedPipeServerProcessId`.

A named pipe has no file, so the stale socket file and its removal do not exist on Windows. `StopServer` owns the removal on Unix.

The probe of the MCP server (`watch/probe.rs`) on Windows opens the pipe name with `CreateFileW`. `ERROR_FILE_NOT_FOUND` means `NotLive`. `ERROR_PIPE_BUSY` means a live watcher between two instances, so the probe waits with `WaitNamedPipeW` for at most 100 milliseconds. A wait that ends with no instance is `NotLive`. The 104-byte limit of a socket path does not exist on Windows.

Discarded alternatives:
- `AF_UNIX` on Windows 10: the Rust standard library has no Windows `UnixStream`, Wine does not support it, and Windows gives no peer credentials for it.
- A TCP (Transmission Control Protocol) socket on the loopback: any local user can connect, and Windows gives no peer user for it.

### D6. Detach on Windows

`detach` spawns `watch --child` with `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB` and the D2 steps. When the spawn fails with `ERROR_ACCESS_DENIED`, the job of the caller does not allow breakaway, and `detach` spawns again without `CREATE_BREAKAWAY_FROM_JOB`. The watcher then ends when the job of the caller ends (for example, when the terminal closes). `detach` prints a warning for this case. On success, `detach` calls `release()` (D2). On a start timeout, `Drop` ends the tree, as on Unix.

### D7. The state directory and the index store directory on Windows

`private_dir(d)` on Windows:

1. Create `d` with a security descriptor whose owner is the current user and whose DACL is protected (no inherited entries) and has three entries: full access for the current user, `SYSTEM`, and `BUILTIN\Administrators`.
2. For an existing `d`, refuse it when it is a reparse point (`FILE_ATTRIBUTE_REPARSE_POINT`), when its owner is not the current user, or when its DACL is not protected or grants any access to a SID outside these three.

`SYSTEM` and `Administrators` can take any file on Windows, as `root` can on Unix, so their entries add no access. The refuse rule matches the Unix rule: giraph does not repair a directory that others could open, because files can already be in it.

`open_private(p, opts)` on Windows opens with `FILE_FLAG_OPEN_REPARSE_POINT`, then reads the attributes of the handle and fails with an error when the file is a reparse point. With this flag, Windows opens a symbolic link or a junction itself, not its target, so giraph never writes through a link. New files inherit the DACL of the directory.

`check_owned_file` (SQLite, N10) on Windows refuses a file that is a reparse point or that another user owns.

### D8. Canonical paths

`fs::canonicalize` on Windows returns a verbatim path (`\\?\C:\…`). Git for Windows does not accept a verbatim path as an argument, and a verbatim path is not equal as text to the path that git prints. `platform::canonical` uses `dunce::canonicalize`, which removes the prefix when the path stays valid without it (no reserved name, no component longer than the limit, not too long). Every one of the eight `canonicalize()` calls in the crate goes through it. Text that becomes a hash input (the stop channel name, the slot file name of the index store) uses this form.

Discarded alternative: ten lines of code that strip `\\?\`. The edge cases (UNC paths, reserved device names, paths longer than 260 characters) are the hard part, and `dunce` handles them. Its license is `CC0-1.0 OR MIT-0 OR Apache-2.0`, which `about.toml` accepts.

A graph node path comes from git output, which uses `/` on all platforms. The implementation must not build a node path from a `Path`. Task 5.7 checks this.

### D9. The pid file

A Windows lock from `LockFileEx` is mandatory: while the watcher holds `watch.lock`, a read of it by another process fails. `--stop` and the second start read the pid for their messages. The watcher therefore writes its pid to `watch.pid` after it takes the lock. The rule is the same on all platforms. `watch.pid` is for messages only, like the old content of `watch.lock`. No process deletes `watch.lock`, and a stale `watch.pid` is harmless, because no code path signals it.

### D10. Line endings

- **Graph repository.** `GraphRepo` runs every git command with `-c core.autocrlf=false`. A user setting `core.autocrlf=true` (the Git for Windows default) would otherwise convert the deltas when git checks them out in the graph worktree, and the fold would read other bytes. The setting is a command option, not a config entry, so the graph repository content stays the same.
- **Source repository.** giraph reads committed content from git objects, so a commit gives the same bytes on every platform. The watcher overlay reads files from the disk. With `core.autocrlf=true` or `eol=crlf`, a changed file has CRLF on the disk and LF in the next commit. The overlay runs `git ls-files --eol -z -- <paths>` once per cycle for the paths that `git status` reports. For a path with `i/lf` and `w/crlf`, the overlay replaces each CRLF with LF before it parses the file. Then the working-tree graph equals the graph of the next commit.

### D11. Hooks

Git for Windows runs each hook through its own `sh`, whatever the extension, so the hook stays the `#!/bin/sh` script of today. `install` does not set a mode on Windows (`set_executable` is a no-op). `hook_line` writes the binary path with `/` in place of `\`, because the `sh` of Git for Windows reads a backslash in a quoted string literally but its `[ -x ]` test is more reliable with `/` (`C:/Users/a/bin/giraph.exe`). The fallback `GG=giraph` finds `giraph.exe` on `PATH`.

### D12. The package

- Target `x86_64-pc-windows-msvc`. The floor is Windows 10, the floor of the Rust target.
- The build sets `RUSTFLAGS=-C target-feature=+crt-static` for this target only, in the CI job. The crate `cc` reads the feature and compiles every C object with `/MT`, so the binary imports no `vcruntime140.dll` and no `api-ms-win-crt-*.dll`. A user needs no Visual C++ redistributable.
- The archive is `giraph-<version>-x86_64-pc-windows-msvc.tar.gz` with `giraph.exe`. Windows 10 (version 1803 and later) has `tar.exe`, which reads it. One archive format keeps one code path in `package.sh` and `publish.sh`.
- `package.sh` reads the target from `CARGO_BUILD_TARGET` when it is set, else from `rustc -vV`. The cross-build job sets `CARGO_BUILD_TARGET`. The spec rule "takes neither as an argument" stays.
- `about.toml` adds the target, so `cargo about` lists the Windows-only crates.
- `floors.sh` adds `WINDOWS_FORBIDDEN_IMPORTS="vcruntime140.dll msvcp140.dll api-ms-win-crt-"`. `smoke.sh` checks the import table with `llvm-readobj --coff-imports` and runs `giraph.exe --version` and `giraph.exe index` on a fixture tree under Wine.
- `cargo-xwin` downloads the MSVC (Microsoft Visual C++) C runtime and the Windows SDK (software development kit) from Microsoft and accepts their license. The job pins `XWIN_VERSION`, `XWIN_SDK_VERSION`, and `XWIN_CRT_VERSION`.

### D13. CI

A new job template `.windows` uses `messense/cargo-xwin` pinned by digest. Its `before_script` runs `rustup toolchain install --no-self-update` (the image has `rustup`, and `rust-toolchain.toml` selects 1.99.1) and `rustup target add x86_64-pc-windows-msvc`. Jobs:

- `clippy-windows` (gate): `cargo xwin clippy --target x86_64-pc-windows-msvc --workspace --all-targets --locked -- -D warnings`. This job catches a Unix-only call in a new commit.
- `test-windows` (gate): `cargo xwin test --target x86_64-pc-windows-msvc -p giraph --lib --locked` under Wine. Tests that need `git` or `sh` are `#[cfg(unix)]`. The platform tests of D2 to D7 run the test binary itself as the worker, so they need no `sh`.
- `build-windows` (build): `package.sh dist-out`, then `smoke.sh`.
- `publish` needs `build-windows` and checks three archives.

Wine has no Git for Windows, so CI runs no integration test on Windows. The Windows code of `platform` has unit tests under Wine. Wine implements Job Objects, named pipes, and token queries, but not with every detail of Windows. A test that fails only under Wine because of a Wine defect is marked `#[cfg_attr(wine, ignore)]` with the reason; the job sets `--cfg wine`. A native runner is the follow-up that closes this gap.

## Risks / Trade-offs

- [Wine is not Windows] → The Windows-only code has no CI test on real Windows. Mitigation: unit tests under Wine, a manual check on a Windows machine before the first release with this target (task 7.4), and a later native runner.
- [No grace without a console] → A hook from a GUI client gets `TerminateJobObject` with no first event. A git child outside a write section can leave a temporary file but no lock file (D10 of `add-giraph-v1`).
- [Breakaway denied] → `watch -d` from a job without breakaway ends with that job. `detach` prints a warning.
- [Static CRT] → The binary is larger. Microsoft allows the static C runtime in redistributed programs.
- [Windows sharing rules] → Windows refuses to delete or replace a file that another process has open without `FILE_SHARE_DELETE`. The standard library opens files with `FILE_SHARE_DELETE`, and `fs::rename` uses POSIX semantics where Windows has them. SQLite and git open files themselves. The implementation must test the replace of `WORKING.jsonl` while the MCP server reads it (task 5.8).

## Migration Plan

`watch.pid` (D9) is new on Unix too. A watcher of the old version writes its pid to `watch.lock`; a `--stop` of the new version finds no `watch.pid` and prints `pid unknown`. The lock and the stop channel do not change on Unix, so the stop still works. No other on-disk change.

## Open Questions

None. The owner chose full parity, the `messense/cargo-xwin` cross-build, and `x86_64-pc-windows-msvc` only.
