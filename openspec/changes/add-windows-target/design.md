## Context

giraph builds for `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`. A type-check for `x86_64-pc-windows-msvc` fails in seven modules of the crate `giraph`. The crates `gg-extract` and `gg-simplecpp` have no Unix-only code, and every C grammar compiles with `clang-cl`. The graph lock (`repo/lock.rs`) and the queue locks use `std::fs::File::try_lock`, which works on Windows (`LockFileEx`).

The supervisor protocol is in `supervise.rs` and its TLA+ (Temporal Logic of Actions) model is `openspec/changes/archive/2026-10-23-add-giraph-v1/supervise.tla`. The model has these safety properties: a lock-taking git command runs only inside a granted write section; the supervisor kills no group inside a section before the write deadline; after a refusal, the supervisor grants no later request; no member of a worker group outlives `run`.

The self-hosted GitLab has two runners: `linux-runner` (Linux, Docker) and `mac-runner` (macOS, shell). There is no Windows runner. The owner chose the image `messense/cargo-xwin` for the Windows build. That image has `rustup`, `cargo-xwin`, `clang`, `llvm`, and `winehq-staging`.

A reference "F-NN" in this document names a finding of the design review in `review.md`. The review models are `design.tla` (the write handshake), `tree.tla` (the worker tree), and `stop.tla` (the stop channel). `design.tlc.log` holds every TLC run.

## Goals / Non-Goals

**Goals:**
- One Windows package, `x86_64-pc-windows-msvc`, with the same commands and the same graph output as the Unix packages.
- The supervisor, the watcher lifecycle, and the state directory keep their safety properties on Windows, with the exceptions that this document names.
- The same source commit and the same giraph version give the same delta bytes on all three targets.
- One module owns every platform difference. The callers have no `cfg` branches.
- The Unix behaviour does not change, except the pid file (D9), the fail-closed link (D4), and the lock before the drain read (D9).

**Non-Goals:**
- `aarch64-pc-windows-msvc` and `x86_64-pc-windows-gnu`.
- The cargo feature `embed` on Windows (F-18). The release packages have default features only, so the Windows package has the same features as the Unix packages. A build of `embed` for Windows fails with a `compile_error!`. A later change can add it after a check that the prebuilt ONNX Runtime links with the static C runtime.
- A native Windows runner and integration tests on Windows (a later change).
- Code signing of `giraph.exe`.
- Hooks that do not run through `sh`. Git for Windows runs every hook through its own `sh`, so the hook script stays a `#!/bin/sh` script.
- An installer (MSI or `winget`). The package is an archive.

## Decisions

### D1. One owner: the module `platform`

The new module `crates/giraph/src/platform/` has `mod.rs`, `unix.rs`, and `windows.rs`. `mod.rs` selects one file with `#[cfg]` and re-exports its items. Each file gives the same API, with the same behaviour on both systems (F-08):

| item | Unix | Windows |
|---|---|---|
| `WorkerTree` | process group (`process_group(0)`, `kill(-pgid)`, `waitid(WNOWAIT)`) | Job Object (D2) |
| `cancel_on_signals()` | `SIGINT`, `SIGTERM`, `SIGHUP` | console control events (D3) |
| `Link::create() -> (env, Link)`, `Link::accept(child) -> (Reader, GrantWriter)` | two pipes, inherited descriptors | two one-way named pipes, opened by name (D4) |
| `link_from_env()` (worker side) | `GIRAPH_PHASE_FD`, `GIRAPH_GRANT_FD` | `GIRAPH_LINK` |
| `StopServer::bind(state_dir)`, `accept() -> VerifiedPeer` | Unix domain socket `watch.sock`, `chdir`, peer uid | named pipe, client impersonation (D5) |
| `StopClient::connect(state_dir) -> Live(conn) \| NotLive \| Error` | socket connect, peer uid | pipe open, owner SID of the pipe (D5) |
| `stop_channel_name(state_dir)` | not used | blake3 of `canonical(state_dir)` (F-16) |
| `detach(cmd)` | `setsid` | hidden console, new group, breakaway (D6) |
| `private_dir(d)`, `open_private(p, opts)` | mode 0700, owner uid, `O_NOFOLLOW` | protected DACL, owner SID, name-surrogate check (D7) |
| `check_owned_file(p)` | regular file, owner uid | regular file, no name surrogate, owner user or `Administrators` (D7) |
| `file_id(&File)`, `file_id_nofollow(&Path)` | `(dev, ino)` | `(volume serial, 128-bit file id)` from `FileIdInfo` (F-11) |
| `rename_noreplace(a, b)` | `renameat2`, `renamex_np` | `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING` |
| `unlink(p)` | `fs::remove_file` | POSIX delete disposition, fallback `DeleteFileW` (F-20) |
| `peak_rss()` | `getrusage`, `proc_pid_rusage` | `GetProcessMemoryInfo` (`PeakWorkingSetSize`) |
| `set_executable(p)` | mode 0755 | no-op |
| `canonical(p)` | `fs::canonicalize` | `dunce::canonicalize` (D8) |

The callers (`supervise`, `watch::daemon`, `watch::probe`, `state`, `store::sqlite`, `install`, `embed`) use only this API. The peer check is inside `StopServer` and `StopClient`, so no caller can skip it. `libc` becomes a `cfg(unix)` dependency, and `windows-sys` 0.61 becomes a `cfg(windows)` dependency, so a stray platform call in a caller fails to compile on the other platform. `read_exact_at` in `embed/queue.rs` becomes `seek` and `read_exact`, which work on both systems.

Discarded alternative: `#[cfg]` branches in each caller. Seven modules would each own a part of the platform rule, and a review must read all of them to check one property.

`now_ms()` goes. `std::time::Instant` is monotonic on all targets and gives the same comparisons.

### D2. The worker tree on Windows: a Job Object

`WorkerTree::spawn(cmd)` on Windows does these steps:

1. Create an unnamed Job Object with a non-inheritable handle. Set the limit `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
2. Spawn the child with `CREATE_SUSPENDED | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW` (F-03).
3. Call `AssignProcessToJobObject`. On failure, terminate the child and return the error.
4. Resume every thread of the child. A `CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD)` scan finds the threads of the child pid. The spawn fails when the scan finds no thread.

The child runs no instruction before step 3, so every process that it starts is in the job (`tree.cfg`; the mutant `m-tree-plainspawn.cfg` shows that the suspended spawn is necessary). Windows 8 and later allow nested jobs, so a supervisor that is in the job of a terminal or an IDE (integrated development environment) can still create its own job.

`CREATE_NO_WINDOW` gives the worker a hidden console of its own, and its git children inherit it. No Ctrl+C, Ctrl+Break, or close event of the terminal of the user reaches the tree (F-03, `m-sharedconsole.cfg`). The standard library passes the stdio handles of the child with `STARTF_USESTDHANDLES`, so the stderr lines of the worker still reach the stderr of the supervisor. Task 7.4 checks this on Windows.

Step 4 uses the scan because `ChildExt::main_thread_handle` is stable only since Rust 1.100.0, and `rust-toolchain.toml` pins 1.99.1 (F-10). The code marks this with a `ponytail:` comment: after a raise of the toolchain, `ResumeThread(child.main_thread_handle())` replaces the scan.

The other operations:

- `leader_exited()`: `Child::try_wait()`. On Windows, `try_wait` does not close the process handle, and the open handle keeps the pid from reuse. This is the `WNOWAIT` rule of Unix.
- `alive()`: `QueryInformationJobObject(JobObjectBasicAccountingInformation).ActiveProcesses > 0`. An exited leader does not count.
- `terminate(grace)`: `TerminateJobObject`, then wait for the leader handle. There is no first event and no grace period on Windows (F-03): `GenerateConsoleCtrlEvent` cannot reach another console. The grace carries no safety property. Outside a section only git commands that take no lock run, and a section is never killed before the write deadline (D10 of `add-giraph-v1`).
- `release()` (a started daemon, D6): clear the kill-on-close limit with `SetInformationJobObject`, then close the job handle. The daemon keeps running (`tree-detach.cfg`; `m-tree-release.cfg` shows that the clear is necessary).
- `Drop`: `terminate`, as on Unix.

The kill-on-close limit replaces the parent poll of `worker_init` on Windows. When the supervisor dies for any reason, the kernel closes its handles, and the close of the last job handle kills every member. The job handle is not inheritable, so no member holds a copy that keeps the job open (`m-tree-inherit.cfg`, `m-tree-nokill.cfg`). `worker_init` on Windows starts no watchdog thread.

Discarded alternatives:
- Assign after a plain spawn: the child can start a process before the assignment.
- `PROC_THREAD_ATTRIBUTE_JOB_LIST`: it needs `CommandExt::raw_attribute`, which is not stable (tracking issue 114854).
- The worker assigns itself in `worker_init`: a command that is not giraph (the tests use `sh`) does not do it.
- `NtResumeProcess`: an undocumented function of `ntdll`.

### D3. Cancel on Windows: console control events

`cancel_on_signals()` on Windows installs one handler with `SetConsoleCtrlHandler`. The handler sets `CANCEL` for `CTRL_C_EVENT`, `CTRL_BREAK_EVENT`, and `CTRL_CLOSE_EVENT`, and returns `TRUE`. Windows sends `CTRL_LOGOFF_EVENT` and `CTRL_SHUTDOWN_EVENT` to services only, so the handler does not claim them (F-04).

For `CTRL_CLOSE_EVENT`, Windows ends the process when the handler returns, or at the hang timeout (`SPI_GETHUNGAPPTIMEOUT`, 5 seconds by default). The handler waits until `run` returns and the log line is written, at most the hang timeout less 1 second.

Exception (F-04, `m-close.cfg`): a console close, a logoff, or a shutdown ends the supervisor, and the kill-on-close limit then ends the tree, also inside an open write section. This can leave a git lock file before the write deadline. It is the same case as a `SIGKILL` of the supervisor on Unix. The spec requirement "Hooks never block git" names it.

Discarded alternative: clear the kill-on-close limit on a close event while a section is open. The orphaned worker would then run with no supervisor, which breaks `NoOrphan`.

### D4. The supervisor link: a reader thread and two one-way pipes

The protocol stays: the worker sends `w`, blocks for `g` or `n`, and sends `c` at the end of a section. The supervisor decides at one point, per request. A refusal writes `n` and closes the grant pipe, so the worker reads end-of-file at its next read.

The transport changes in three ways:

1. **Platform-neutral reader.** The supervisor starts one thread that reads the inbound stream (`w`, `c`) and sends each byte into an `mpsc` channel. The thread ends at end-of-file or at an error, and that drops the sender. The loop of `run` reads with `try_recv` and treats `Disconnected` as end-of-file. This removes `O_NONBLOCK` and `poll`. The readiness line of `watch -d` uses the same `Link` with only the inbound pipe and `recv_timeout` (F-08).
2. **Windows transport: two one-way named pipes (F-01).** `Link::create()` makes `\\.\pipe\giraph-<pid>-<128-bit random hex>-in` (`PIPE_ACCESS_INBOUND`) and `…-out` (`PIPE_ACCESS_OUTBOUND`), in byte mode, with `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS`, one instance, a non-inheritable handle, and the DACL of D7. The environment variable `GIRAPH_LINK` gives the base name to the worker. The worker opens both by name in `worker_init`. The reader thread owns the inbound pipe, and the main thread owns the outbound pipe. `Link::accept` checks with `GetNamedPipeClientProcessId` that the client of each pipe is the child pid. The child handle pins the pid, so the check is sound.
3. **Fail closed (F-02).** When `GIRAPH_LINK` is set (or `GIRAPH_PHASE_FD` on Unix), the worker is a supervised worker. If its link does not open (an impostor, a pid mismatch, an open error, or a descriptor that is not a pipe), every `begin_write` fails and starts nothing. Only a process with no such variable treats `begin_write` as a no-op. This rule applies on Unix too (`m-failopen.cfg`, `m-failopen-lock.cfg`).

No pipe handle crosses the spawn on Windows. `std::process::Command` spawns with `bInheritHandles = TRUE`, and its lock protects only its own stdio handles. An inheritable pipe handle could leak into a second child that another thread spawns at the same time (the watcher spawns cycle children and drain children from two threads). A leaked write end keeps the end-of-file away, and a leaked grant end lets a second process read a grant.

One duplex pipe on a synchronous handle deadlocks (F-01, `m-syncio.cfg`): Windows serializes all I/O on a handle without `FILE_FLAG_OVERLAPPED`, so the `WriteFile` of `g` waits behind the blocked `ReadFile` of the reader thread. Two one-way pipes avoid this and keep the Unix end-of-file semantics, so `supervise.rs` has no transport case and no closed flag. The models show that no grant follows a refusal in either transport, and that a closed flag is not necessary (`m-noclosed.cfg`): the refusal causes never reset.

The reader thread waits for the connection of the worker. If the worker never connects (it exits first, or `Link::accept` rejects an impostor), `run` calls `CancelSynchronousIo` on the reader thread before it returns, so the watcher leaks no thread and no pipe handle (F-21).

Discarded alternative: one duplex pipe with `FILE_FLAG_OVERLAPPED` (`design-duplex.cfg` passes). It needs hand-written overlapped I/O, because `std::fs::File` does not support overlapped handles.

### D5. The stop channel

The requirement names a "stop channel" with these properties: only the holder of `watch.lock` creates it; a connection proves a live watcher; both sides check that the peer runs as the same user; `stop` gets one reply line.

- Unix: no change. `watch.sock` in the state directory. The `chdir` into the state directory, a workaround for the 104-byte socket path, moves into the Unix `StopServer` (F-08). On Windows the watcher does not change its directory, so `git worktree remove` works while a watcher runs.
- Windows: a named pipe `\\.\pipe\giraph-watch-<32 hex>`, where `stop_channel_name(state_dir)` gives the hex from the blake3 hash of `canonical(state_dir)` (F-16). The daemon, `--stop`, and the probe call only this function.

The Windows server (F-12, F-13):
- Every instance has `PIPE_REJECT_REMOTE_CLIENTS`, an explicit owner (the user SID), the DACL of D7, a non-inheritable handle, and unlimited instances. Only the first instance has `FILE_FLAG_FIRST_PIPE_INSTANCE`, so the daemon fails to start when another process holds the name. The default DACL of a named pipe grants read access to Everyone, so the explicit DACL is mandatory.
- The daemon creates the next instance right after `ConnectNamedPipe` returns and before it reads from the connected instance. One instance then always listens while the daemon runs, so a slow client cannot make a probe report `NotLive`, and the name cannot lapse to another user (`stop.cfg`; `m-stop-lapse.cfg`, `m-stop-lapse-squat.cfg`). `ERROR_PIPE_CONNECTED` from `ConnectNamedPipe` counts as a connection.
- `accept()` checks the client with `ImpersonateNamedPipeClient`, `OpenThreadToken`, `GetTokenInformation(TokenUser)`, and `RevertToSelf`, and compares the SID with its own. This needs no pid and no process token, so it works across elevation.

The Windows client (F-13):
- `StopClient::connect` opens the pipe with `security_qos_flags(SECURITY_IDENTIFICATION)`, so a squatting server cannot impersonate the client.
- It reads the owner SID of the pipe object with `GetSecurityInfo` on its handle and compares it with its own user SID. The pipe namespace is global, so this check is the only guard against a squatter of another user (`m-stop-nosid.cfg`).
- `ERROR_FILE_NOT_FOUND` means `NotLive`. `ERROR_PIPE_BUSY` means that all instances are connected, so the client waits with `WaitNamedPipeW` for at most 100 milliseconds. A wait that ends with no free instance is `NotLive`.

A named pipe has no file, so the stale socket file and its removal do not exist on Windows. `StopServer` owns the removal on Unix.

Discarded alternatives:
- `AF_UNIX` on Windows 10: the Rust standard library has no Windows `UnixStream`, Wine does not support it, and Windows gives no peer credentials for it.
- A TCP (Transmission Control Protocol) socket on the loopback: any local user can connect, and Windows gives no peer user for it.
- A peer check through the pid and `OpenProcessToken`: a non-elevated client cannot open the token of an elevated server.

### D6. Detach on Windows

`detach` spawns `watch --child` with `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB` and the D2 steps. It does not use `DETACHED_PROCESS` (F-05): Windows ignores `CREATE_NO_WINDOW` together with `DETACHED_PROCESS`, and a daemon with no console would open a visible console window for each console program that it starts. With a hidden console of its own, the daemon is not attached to the terminal of the user. This is the Windows equivalent of `setsid`.

When the spawn fails with `ERROR_ACCESS_DENIED`, the job of the caller does not allow breakaway (`JOB_OBJECT_LIMIT_BREAKAWAY_OK` is not set). `detach` then spawns again without `CREATE_BREAKAWAY_FROM_JOB`, and prints a warning: the watcher ends when the job of the caller ends (for example, when the terminal closes). On a `ready` line, `detach` calls `release()` (D2). On a start timeout, `Drop` ends the tree, as on Unix. The readiness line comes over a `Link` with only the inbound pipe (D4).

### D7. The state directory and the index store directory on Windows

`private_dir(d)` on Windows (F-14):

1. Create `d` with a security descriptor whose owner is the current user and whose DACL is protected (no inherited entries) and has three entries with `OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE`: full access for the current user, `SYSTEM`, and `BUILTIN\Administrators`. New files and directories in `d` inherit these entries.
2. For an existing `d`, refuse it when it is a name-surrogate reparse point (a symbolic link or a junction), when its owner is not the current user, when its DACL is null or not protected, or when an allow entry (also an inherit-only entry) grants access to a SID outside these three. Deny entries do not cause a refusal.

`SYSTEM` and `Administrators` can take any file on Windows, as `root` can on Unix, so their entries add no access. The refuse rule matches the Unix rule: giraph does not repair a directory that others could open, because files can already be in it. A reparse point that is not a name surrogate, for example a OneDrive placeholder, is not a link, and giraph accepts it. The standard library uses the same rule for `is_symlink`.

`open_private(p, opts)` on Windows opens with `FILE_FLAG_OPEN_REPARSE_POINT` and with no truncation, reads the attributes and the reparse tag of the handle, and fails when the file is a name surrogate. It then truncates with `set_len(0)` when `opts` asked for a truncation. With this flag, Windows opens a symbolic link or a junction itself, not its target, so giraph never writes through a link.

`check_owned_file` (SQLite, N10) on Windows refuses a file that is a name surrogate. It accepts the owner user, and also `BUILTIN\Administrators`, because an elevated run creates its objects with that owner. The file is inside a checked directory, so no other user could create it.

### D8. Canonical paths

`fs::canonicalize` on Windows returns a verbatim path (`\\?\C:\…`). Git for Windows does not accept a verbatim path as an argument, and a verbatim path is not equal as text to the path that git prints. `platform::canonical` uses `dunce::canonicalize`, which removes the prefix only when the path stays valid without it (no reserved name, no component longer than the limit, not too long). Every one of the eight `canonicalize()` calls in the crate goes through it. Text that becomes a hash input (the stop channel name, the slot file name of the index store) uses this form.

Discarded alternative: ten lines of code that strip `\\?\`. The edge cases (UNC paths, reserved device names, paths longer than 260 characters) are the hard part, and `dunce` handles them. Its license is `CC0-1.0 OR MIT-0 OR Apache-2.0`, which `about.toml` accepts.

A graph node path comes from git output, which uses `/` on all platforms. The implementation must not build a node path from a `Path`. Two parsers accept only a path that starts with `/`: `StoreUrl::parse` (`store/url.rs`) and the vector URL parse (`embed/config.rs`). They change to `Path::is_absolute` (F-17). Task 5.7 audits the crate for `starts_with('/')`, a `split(':')` of `PATH`, `/dev/null`, and a node path from a `Path`.

### D9. Files that one process locks and another reads

A Windows lock from `LockFileEx` is mandatory, and the standard library locks the whole file. While one handle holds the lock, a read through another handle fails with `ERROR_LOCK_VIOLATION`. Two places read such a file:

- **`watch.lock`.** `--stop` and the second start read the pid for their messages. The watcher therefore writes its pid to `watch.pid` after it takes the lock. The rule is the same on all platforms. `watch.pid` is for messages only, like the old content of `watch.lock`. No process deletes `watch.lock`, and a stale `watch.pid` is harmless, because no code path signals it.
- **`embed.queue.draining` (F-15).** An appender that opened `embed.queue` before a seal can hold the lock of the sealed file while it checks the inode. The drain therefore takes `lock()` on the sealed file before it reads, on all platforms. An appender holds the lock only for its inode check.

The other lock files (`giraph.lock`, `embed.lock`, `<slot>.sqlite.lock`) have no readers.

### D10. Line endings of the working tree

giraph reads committed content from git objects (`cat-file --batch`), so a commit gives the same bytes on every platform, and the checkout conversion of the graph worktree cannot change the bytes of the fold (F-07). giraph sets no line-ending option on the graph repository.

The watcher overlay reads files from the disk. With `core.autocrlf=true` or an `eol=crlf` attribute, a changed file has CRLF on the disk and LF in the next commit. The overlay applies the clean conversion of `git add` (F-06):

1. Once per cycle, the overlay runs `git check-attr -z --stdin text eol` for the paths that `git status` reports (tracked and untracked), and reads `core.autocrlf` once.
2. For a path with the attribute `text` or `eol=lf`/`eol=crlf`, the overlay replaces each CRLF with LF.
3. For a path with `text=auto`, or with no `text` attribute while `core.autocrlf` is `true` or `input`, the overlay replaces each CRLF with LF only when the content has no NUL byte and no CR that is not followed by LF, and the index blob of the path (if it has one) has no CRLF.
4. In every other case, the overlay does not change the content.

Git applies this conversion the same way on all platforms, so the Linux and macOS test jobs test it with `core.autocrlf=true`. The test oracle is `git hash-object --path=<p> <file>`: the blob of the converted content must have the same id.

### D11. Hooks

Git for Windows runs each hook through its own `sh`, whatever the extension, so the hook stays the `#!/bin/sh` script of today. `install` does not set a mode on Windows (`set_executable` is a no-op). `hook_line` writes the binary path with `/` in place of `\` (`C:/Users/a/bin/giraph.exe`), because the `sh` of Git for Windows reads `/` paths reliably in `[ -x ]`. The fallback `GG=giraph` finds `giraph.exe` on `PATH`.

### D12. The package

- Target `x86_64-pc-windows-msvc`. The floor is Windows 10, the floor of the Rust target.
- The build sets `RUSTFLAGS=-C target-feature=+crt-static` for this target only, in the CI job. The crate `cc` reads the feature and compiles every C object with `/MT`, so the binary imports no `vcruntime140.dll` and no `api-ms-win-crt-*.dll`. A user needs no Visual C++ redistributable.
- The archive is `giraph-<version>-x86_64-pc-windows-msvc.tar.gz` with `giraph.exe`. Windows 10 (version 1803 and later) has `tar.exe`, which reads it. One archive format keeps one code path in `package.sh` and `publish.sh`.
- `package.sh` reads the target from `CARGO_BUILD_TARGET` when it is set, else from `rustc -vV`. The cross-build job sets `CARGO_BUILD_TARGET`. The spec rule "takes neither as an argument" stays.
- `about.toml` adds the target, so `cargo about` lists the Windows-only crates.
- `floors.sh` adds `WINDOWS_FORBIDDEN_IMPORTS="vcruntime140.dll msvcp140.dll api-ms-win-crt-"`. `smoke.sh` checks the import table with `llvm-readobj --coff-imports` and runs `giraph.exe --version` under Wine. `giraph index` runs git, and Wine has no Git for Windows, so the smoke test runs no index.
- `cargo-xwin` downloads the MSVC (Microsoft Visual C++) C runtime and the Windows SDK (software development kit) from Microsoft and accepts their license. The job pins `XWIN_VERSION`, `XWIN_SDK_VERSION`, and `XWIN_CRT_VERSION`.

### D13. CI

A new job template `.windows` uses `messense/cargo-xwin` pinned by digest. Its `before_script` runs `rustup toolchain install --no-self-update` (the image has `rustup`, and `rust-toolchain.toml` selects 1.99.1) and `rustup target add x86_64-pc-windows-msvc`. Jobs:

- `clippy-windows` (gate): `cargo xwin clippy --target x86_64-pc-windows-msvc --workspace --all-targets --locked -- -D warnings`. This job catches a Unix-only call in a new commit.
- `test-windows` (gate): `cargo xwin test --target x86_64-pc-windows-msvc -p giraph --lib --locked` under Wine. Tests that need `git` or `sh` are `#[cfg(unix)]`. The platform tests of D2 to D7 run the test binary itself as the worker, so they need no `sh`.
- `build-windows` (build): `package.sh dist-out`, then `smoke.sh`.
- `publish` needs `build-windows` and checks three archives.

Wine has no Git for Windows, so CI runs no integration test on Windows. Wine also cannot test DACL enforcement, console events, elevation, ReFS file ids, cloud placeholders, or the rename and delete of an open file (F-19). A test that fails only under Wine because of a Wine defect is marked `#[cfg_attr(wine, ignore)]` with the reason; the job sets `--cfg wine`. Task 7.4 is the manual check on Windows. A native runner is the follow-up that closes this gap.

### D14. Delete of an open file

On Windows, `DeleteFileW` leaves the name in place while another handle is open, unless the file system uses POSIX delete semantics, and SQLite opens its files without `FILE_SHARE_DELETE` (F-20). `platform::unlink(p)` on Windows opens the path with `DELETE` and `FILE_FLAG_OPEN_REPARSE_POINT` and sets `FileDispositionInfoEx` with `FILE_DISPOSITION_FLAG_POSIX_SEMANTICS`, with `DeleteFileW` as the fallback. `store/sqlite.rs` (`remove_files`), `Working::remove`, and the embed queue use it. A sharing violation on a slot file gives the error "the slot is open in another process".

## Risks / Trade-offs

- [Wine is not Windows] → The Windows-only code has no CI test on real Windows. Mitigation: unit tests under Wine, the manual checklist of task 7.4 before the first release with this target, and a later native runner.
- [Console close] → A console close ends an open write section and can leave a git lock file (D3). This is the `SIGKILL` case of Unix.
- [Death between spawn and assign] → A supervisor that dies between the suspended spawn and the assign leaves a suspended child outside the job (F-09, `m-tree-leak.cfg`). It never runs, but it holds its inherited handles. No atomic spawn into a job exists in stable Rust. The window is two calls.
- [No grace on Windows] → `TerminateJobObject` gives no git child time to clean up. A git child outside a write section can leave a temporary file but no lock file.
- [Breakaway denied] → `watch -d` from a job without breakaway ends with that job. `detach` prints a warning.
- [Static CRT] → The binary is larger. Microsoft allows the static C runtime in redistributed programs.
- [Rename of an open file] → The standard library opens files with `FILE_SHARE_DELETE`, and `fs::rename` falls back to POSIX semantics where the file system has them. Task 5.8 tests the replace of `WORKING.jsonl` while the MCP server reads it, and task 7.4 checks it on NTFS.

## Migration Plan

`watch.pid` (D9) is new on Unix too. A watcher of the old version writes its pid to `watch.lock`; a `--stop` of the new version finds no `watch.pid` and prints `pid unknown`. The lock and the stop channel do not change on Unix, so the stop still works. No other on-disk change.

## Open Questions

None. The owner chose full parity, the `messense/cargo-xwin` cross-build, and `x86_64-pc-windows-msvc` only.
