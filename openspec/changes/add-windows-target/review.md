# Design review: add-windows-target

Scope: `design.md` D1 to D13, the spec deltas, and the Unix code that the design replaces. The review uses TLA+ (Temporal Logic of Actions) models, checked with TLC (the TLA+ model checker), and checks the Windows API claims against the Microsoft documentation and the Rust standard library source.

## Models

| Module | What it models |
|---|---|
| `design.tla` | The write handshake of `supervise.tla` with the D4 reader thread, the D4 transport (duplex or two one-way pipes, synchronous or overlapped I/O), the link open by name, the D2 kill-on-close at a supervisor death, and the D3 console events. |
| `tree.tla` | The D2 spawn order (job, suspended spawn, assign, resume), a supervisor death at every step, the hook flow, and the D6 detach flow with `release()`. |
| `stop.tla` | The D5 stop channel: a predictable pipe name, a squatter of another user, a slow client, the probe with the 100 ms busy wait, and (pre-merge review M3) `watch.lock` with two watchers that run one after the other. |

D9 (`watch.pid`) has no TLA+ model. Reason: `watch.pid` is for messages only, and no code path acts on its content.

## TLC results

All runs are in `design.tlc.log`. "Distinct" is the number of distinct states. A violation run stops at the first counter-example, so its count is partial. A row marked "M3" is a run of `stop.tla` after the pre-merge review added `watch.lock`. The four `stop` rows above them are the runs of the earlier model.

| Config | Module | Result | Distinct |
|---|---|---|---|
| `design.cfg` (recommended design, crash and console events) | design | pass | 6758 |
| `design-nodeath.cfg` (strict `NoEarlyLock`, no supervisor death) | design | pass | 1657 |
| `design-duplex.cfg` (D4 duplex pipe, overlapped I/O) | design | pass | 6814 |
| `m-noclosed.cfg` (duplex, no closed flag) | design | pass | 6786 |
| `m-syncio.cfg` (D4 as written: one synchronous duplex handle) | design | `Ends` violated | 1462 |
| `m-syncio-answered.cfg` | design | `Answered` violated | 1462 |
| `m-failopen.cfg` (link open fails, `begin_write` is a no-op) | design | `GitInsideSection` violated | 142 |
| `m-failopen-lock.cfg` | design | `NoEarlyLockUnlessKilled` violated | 370 |
| `m-nokill.cfg` (no kill-on-close) | design | `NoOrphan` violated | 8 |
| `m-sharedconsole.cfg` (D2/D3 as written: shared console) | design | `NoEarlyLockUnlessKilled` violated | 995 |
| `m-close.cfg` (console close, own console) | design | strict `NoEarlyLock` violated | 1327 |
| `tree.cfg` (D2 hook flow) | tree | pass | 22 |
| `tree-detach.cfg` (D6 detach flow) | tree | pass | 60 |
| `m-tree-plainspawn.cfg` (assign after a plain spawn) | tree | `NoOrphan` violated | 65 |
| `m-tree-inherit.cfg` (inheritable job handle) | tree | `NoOrphan` violated | 26 |
| `m-tree-nokill.cfg` (no kill-on-close) | tree | `NoOrphan` violated | 26 |
| `m-tree-release.cfg` (release without the clear) | tree | `DaemonKept` violated | 45 |
| `m-tree-leak.cfg` (death between spawn and assign) | tree | `NoSuspendedLeak` violated | 22 |
| `stop.cfg` (SID check, next instance before serve) | stop | pass | 6 |
| `m-stop-nosid.cfg` (no SID check by the client) | stop | `NoFalseLive` violated | 8 |
| `m-stop-lapse.cfg` (next instance after serve) | stop | `NoFalseNotLive` violated | 16 |
| `m-stop-lapse-squat.cfg` | stop | `StopChannelKept` violated | 23 |
| `stop.cfg` (M3: with `watch.lock`, close before unlock, bind retry) | stop | pass | 74 |
| `m-stop-nosid.cfg` (M3 model) | stop | `NoFalseLive` violated | 5 |
| `m-stop-lapse.cfg` (M3 model) | stop | `NoFalseNotLive` violated | 29 |
| `m-stop-lapse-squat.cfg` (M3 model) | stop | `StopChannelKept` violated | 28 |
| `m-stop-unlock-first.cfg` (M3: unlock before close) | stop | `NoFalseLive` violated | 18 |
| `m-stop-noretry.cfg` (M3: no bind retry) | stop | `NoSpuriousRefusal` violated | 41 |

Guards that the mutants show to be necessary:

- Overlapped I/O or two one-way pipes for the link (`m-syncio`).
- A fail-closed worker when the link does not open (`m-failopen`).
- Kill-on-close, or another parent-death guard (`m-nokill`, `m-tree-nokill`).
- A console of its own for the worker tree (`m-sharedconsole`).
- `CREATE_SUSPENDED` before the assign (`m-tree-plainspawn`).
- A non-inheritable job handle (`m-tree-inherit`).
- The clear of kill-on-close before `release()` closes the handle (`m-tree-release`).
- The client SID check of the stop channel (`m-stop-nosid`).
- The next pipe instance before the daemon serves a connection (`m-stop-lapse`, `m-stop-lapse-squat`).
- The close of the stop channel before the release of `watch.lock` (`m-stop-unlock-first`, pre-merge review M3).
- The retry of the bind while an instance of a watcher that exits is still open (`m-stop-noretry`, pre-merge review M3).

Guard that is not necessary: the D4 closed flag (`m-noclosed` passes). The refusal causes (cancel, the deadline, the leader exit) never reset, so a later request is refused again without the flag.

Results that hold: no grant follows a refusal in either transport. No lock-taking git runs outside a granted section. The supervisor kills no section before the write deadline unless the supervisor dies. No tree member runs after `run` returns or after its supervisor dies. The reader thread is safe, also when `EndRead` sees an empty channel while bytes are still in the pipe.

## Findings

### F-01 BLOCK, D4: the duplex handle deadlocks the grant

- Problem: the reader thread blocks in `ReadFile` on the duplex pipe handle. The main thread writes `g` or `n` with `WriteFile` on the same handle. A handle without `FILE_FLAG_OVERLAPPED` serializes all I/O on its file object. The write therefore waits until the worker sends the next byte, and the worker waits for the answer. The main thread is inside `WriteFile`, so it cannot act on the deadline or a cancel. Every first request hangs the hook, and git waits forever.
- Evidence: `m-syncio.cfg` and `m-syncio-answered.cfg`. In the trace, the reader enters `ReadFile` again after it forwards `w`, and the supervisor then stays in `spc = "wn"` with no enabled step. CreateFileW documentation: "If this flag is not specified, then I/O operations are serialized, even if the calls to the read and write functions specify an OVERLAPPED structure."
- Fix: use two one-way named pipes. The reader thread owns the inbound pipe (`w`, `c`). The main thread owns the outbound pipe (`g`). A refusal closes the outbound pipe, and the worker then reads end-of-file (`ERROR_BROKEN_PIPE`, which the standard library returns as 0 bytes). This is the Unix semantics, so `supervise.rs` needs no transport case and no closed flag (see F-21). `design.cfg` checks this design. Discarded alternative: one duplex pipe with `FILE_FLAG_OVERLAPPED`. It works (`design-duplex.cfg`), but it needs hand-written overlapped I/O, because `std::fs::File` does not support overlapped handles.

### F-02 MAJOR, D4: a worker with no link runs git writes with no section

- Problem: `worker_init` stores no link when the link does not open, and `begin_write` then returns `Writing(None)` and starts the git write (`supervise.rs:343`, `supervise.rs:370`). On Unix the inherited descriptors always exist in a supervised worker. On Windows the open by name can fail: an impostor took the one instance, the pid check failed, or an open error occurred. D4 then treats "the worker as a worker with no link". A deadline kill can then hit a git write and leave a git lock file before the write deadline.
- Evidence: `m-failopen.cfg` (`GitInsideSection`) and `m-failopen-lock.cfg` (the kill at the deadline sets `glock` while `wexp` is false).
- Fix: when `GIRAPH_LINK` (or `GIRAPH_PHASE_FD` on Unix) is set, the worker is supervised. If the link does not open, every `begin_write` fails and starts nothing. Apply the same rule on Unix when the variable is set but the descriptor is not a pipe. `design.cfg` checks the fail-closed rule with `LinkCanFail = TRUE`.

### F-03 MAJOR, D2 and D3: the worker tree shares the console of the supervisor

- Problem: the console delivers Ctrl+Break and the close event to every process that is attached to it. `CREATE_NEW_PROCESS_GROUP` disables only Ctrl+C. A git child inside a granted section therefore receives Ctrl+Break or the close event directly and can end before the write deadline, while the supervisor stays alive. On Unix, terminal signals go to the foreground process group only, and the worker group is not in it. D2 and D3 thus lose the D10 property on Windows.
- Evidence: `m-sharedconsole.cfg`. In the trace, the worker gets `g`, git runs, and a Ctrl+Break kills git with `glock` true, `wexp` false, and `salive` true. HandlerRoutine documentation: `CTRL_CLOSE_EVENT` is "a signal that the system sends to all processes attached to a console when the user closes the console". Process creation flags documentation: with `CREATE_NEW_PROCESS_GROUP`, "CTRL+C signals will be disabled for all processes within the new process group".
- Fix: spawn every worker tree with `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP`. The worker then has a hidden console of its own, its git children inherit that console, and no terminal event reaches them. Keep `CREATE_NEW_PROCESS_GROUP`, because it makes the tree ignore a Ctrl+C that arrives by another path. `terminate` becomes `TerminateJobObject` with no `CTRL_BREAK_EVENT` step, because `GenerateConsoleCtrlEvent` cannot reach another console. The grace period carries no safety property: outside a section only git commands that take no lock run (`status` already uses `--no-optional-locks`). Verify on Windows that the stderr lines of the worker still reach the terminal of the user through the inherited handle. If they do not, the supervisor must relay the stderr of the worker through a pipe.

### F-04 MAJOR, D3: a console close ends an open section before the write deadline

- Problem: after `CTRL_CLOSE_EVENT` the system ends the supervisor when the handler returns, or after `SPI_GETHUNGAPPTIMEOUT` (5000 ms by default, and a setting can make it lower). Kill-on-close then kills an open section. D3 says that the handler waits "until the main thread reports that the worker tree is ended". During an open section, `run` does not end the tree before the write deadline (60 s), so the wait always times out. The spec text "such a command SHALL run until it ends or until the write deadline" does not hold on Windows for a console close. On Unix the same terminal close sends `SIGHUP` to the supervisor only, and the section runs to its end. Also, `CTRL_LOGOFF_EVENT` and `CTRL_SHUTDOWN_EVENT` reach services only: "Interactive applications are terminated at logoff". The handler code for these two events never runs for an interactive giraph.
- Evidence: `m-close.cfg` (with F-03 fixed): git runs in a section, the close event comes, the forced end kills the tree, and `glock` is true while `wexp` is false. HandlerRoutine documentation, sections "Parameters" and "Timeouts".
- Fix: state the exception in `design.md` and in "Hooks never block git": a console close, a logoff, or a shutdown on Windows ends the tree, and it can leave a git lock file, like `SIGKILL` of the supervisor on Unix. The handler waits until `run` returns and the log line is written, at most the hang timeout less 1 s. Remove the logoff and shutdown cases from the claims. Discarded alternative: clear kill-on-close on a close event while a section is open. The orphaned worker would then run on with no supervisor, which breaks `NoOrphan`.

### F-05 MAJOR, D6: `CREATE_NO_WINDOW` has no effect with `DETACHED_PROCESS`

- Problem: D6 spawns the daemon with `DETACHED_PROCESS | CREATE_NO_WINDOW`. The documentation says that `CREATE_NO_WINDOW` "is ignored if ... it is used with either CREATE_NEW_CONSOLE or DETACHED_PROCESS". The daemon thus has no console. Each console program that it starts (the cycle worker, the drain child, and through them git) gets a new visible console window. The user sees a window for each watcher cycle.
- Evidence: Process Creation Flags documentation, row `CREATE_NO_WINDOW`.
- Fix: spawn the daemon with `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB` and without `DETACHED_PROCESS`. The daemon then owns a hidden console, which its children inherit, and it is not attached to the terminal of the user. This is the Windows equivalent of `setsid`. Keep the breakaway fallback of D6.

### F-06 MAJOR, D10: the CRLF rule of the overlay does not match the clean conversion of git

- Problem: the rule "convert CRLF to LF for `i/lf w/crlf`" does not follow the conversion of `git add`. Git converts on add only when the path is text. A path is text when it has the `text` or `eol` attribute, or `text=auto` with non-binary content, or no attribute while `core.autocrlf` is `true` or `input`. For the auto cases git also skips a file whose index blob already holds CRLF. As a result the rule:
  - converts when git does not (`core.autocrlf=false` with no attribute, or `-text`), so the working graph differs from the next commit;
  - does not convert a new untracked file, because `git ls-files --eol` lists only index entries;
  - does not convert `w/mixed` content, which git converts.
- Evidence: the git attributes documentation for `text`, `text=auto`, and `core.autocrlf`, and the safer-autocrlf rule of git 2.10. The overlay code reads disk bytes for every path that `git status` reports (`watch/overlay.rs`).
- Fix: decide per path with `git check-attr -z --stdin text eol` (it covers untracked paths) and one read of `core.autocrlf`. Convert when the attribute is `text` or `eol=*`. When the attribute is `text=auto`, or absent with `core.autocrlf` `true` or `input`, convert only when the content has no NUL and no lone CR and the index blob has no CR LF. Do not convert in every other case. Git does this conversion the same way on all platforms, so the Linux and macOS jobs can test it with `core.autocrlf=true`. Use `git hash-object --path=<p> <file>` as the test oracle.

### F-07 MINOR, D10: `-c core.autocrlf=false` on the graph repository has no effect on the fold

- Problem: the fold reads delta blobs from git objects with `cat-file --batch` (`repo/read.rs:72`, `repo/read.rs:312`), not from files in the graph worktree. The checkout conversion thus cannot change the bytes that the fold reads. The option also does not stop a conversion that `core.eol=crlf` or a `text` attribute in `core.attributesFile` causes.
- Evidence: `repo/read.rs`; `repo/working.rs` reads only `WORKING.jsonl`, which giraph writes itself.
- Fix: remove the option and the new SHALL from "Hooks never block git". If a clean graph worktree is a goal, give the reason in D10 and also pass `-c core.eol=lf`.

### F-08 MINOR, D1: the API of `platform` is not complete, and three items are at the wrong level

- Problem: the module is the right single owner. But:
  - The readiness channel of `watch -d` has no Windows transport in D4 or D6. An inherited handle needs a step in the child that clears `HANDLE_FLAG_INHERIT`, which is the `FD_CLOEXEC` step of `inherited_pipe`.
  - `enter()` in `watch/daemon.rs:68` changes the current directory into the state directory. This is a workaround for the 104-byte socket path of Unix. On Windows the current directory handle stops the delete of the state directory, so `git worktree remove` fails while a watcher runs.
  - `same_user(peer)` as a separate item leaves the peer check to each caller.
  - Path-based no-follow file identity has no item: `ino(path)` in `store/sqlite.rs:659` and `same_inode` in `embed/queue.rs:38` need it.
  - `read_exact_at` in `embed/queue.rs:85` is a Unix `FileExt` call that D1 does not list.
- Evidence: the source lines above; the type-check list in the proposal.
- Fix: give `platform` semantic items with the same behaviour on both systems:
  - `Link::create() -> (env, Link)` and `Link::accept(child) -> (Reader, GrantWriter)`, also for the readiness line;
  - `StopServer::bind(state_dir)` and `accept()`, which returns a verified peer;
  - `StopClient::connect(state_dir) -> Live | NotLive | Error`, used by `--stop` and the probe;
  - `file_id(&File)` and `file_id_nofollow(&Path)`.
  Move the directory change into the Unix `StopServer`. Replace `read_exact_at` with `seek` and `read_exact`, which works on both systems.

### F-09 MINOR, D2: a death between spawn and assign leaves a suspended process

- Problem: when the supervisor dies after `CreateProcess` with `CREATE_SUSPENDED` and before `AssignProcessToJobObject`, the child stays suspended and outside the job. It never runs. But it holds its inherited handles and its current directory. For example, a GUI client that reads the stderr pipe of git until end-of-file can wait forever.
- Evidence: `m-tree-leak.cfg` (`NoSuspendedLeak`). An atomic spawn into a job needs `PROC_THREAD_ATTRIBUTE_JOB_LIST`, and `ProcThreadAttributeList` with `raw_attribute` is still unstable (tracking issue 114854).
- Fix: accept it and record it in Risks. Keep the window to the two calls. The other orders are safe: `tree.cfg` passes with a death at every other step.

### F-10 MINOR, D2: the Toolhelp thread scan is not necessary

- Problem: the standard library keeps the primary thread handle of the child (`main_thread_handle: Handle::from_raw_handle(pi.hThread)` in `library/std/src/sys/process/windows.rs`). `ChildExt::main_thread_handle` is stable since Rust 1.100.0. The scan of D2 step 4 resumes "the one thread", but the code must resume every thread of the pid and must fail when it finds none.
- Evidence: the docs page of `std::os::windows::process::ChildExt` ("1.100.0"); the standard library source.
- Fix: raise `rust-toolchain.toml` to 1.100.x and call `ResumeThread(child.main_thread_handle())`. If the toolchain stays at 1.99.1, the scan resumes every thread of the child pid.

### F-11 MINOR, D1: the 64-bit file index is not unique on ReFS

- Problem: `file_id` uses `GetFileInformationByHandle`. Microsoft documents that its 64-bit file index is not unique on ReFS. A Dev Drive on Windows 11 is ReFS. The seal check of the embed queue and the corrupt mark of SQLite can then match a different file.
- Evidence: the documentation of `BY_HANDLE_FILE_INFORMATION` and `FILE_ID_INFO`.
- Fix: use `GetFileInformationByHandleEx(FileIdInfo)`, which gives the volume serial number and the 128-bit file id. The path variant opens with `FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS` and no data access.

### F-12 MINOR, D5: the next pipe instance must exist before the daemon serves a connection

- Problem: D5 says that the daemon "makes a new instance after each connection". The accept loop serves one client at a time and reads with a 1 s timeout (`watch/daemon.rs:196`, `watch/daemon.rs:200`). If the daemon creates the next instance only after the served one closes, a slow client holds the only instance. A probe then gets `ERROR_PIPE_BUSY`, waits 100 ms, and reports NotLive while the watcher runs. When the served instance closes, no instance exists and the name lapses. A process of another user can then create the name, and `--stop` cannot reach the watcher.
- Evidence: `m-stop-lapse.cfg` (`NoFalseNotLive`) and `m-stop-lapse-squat.cfg` (`StopChannelKept`). `stop.cfg` passes with the fix.
- Fix: create the next instance right after `ConnectNamedPipe` returns and before the daemon reads from the connected one. One instance then always listens while the daemon runs. Use unlimited instances, and use `FILE_FLAG_FIRST_PIPE_INSTANCE` only on the first one. Treat `ERROR_PIPE_CONNECTED` from `ConnectNamedPipe` as a connection.

### F-13 MINOR, D5: the peer check through the pid fails across elevation

- Problem: the check uses the pid, then `OpenProcess`, `OpenProcessToken`, and `GetTokenInformation`. A non-elevated client usually cannot open the token of an elevated server. The probe then reports `probe_error`, and `--stop` refuses a watcher that the same user started from an elevated terminal. The pid can also be reused between the connect and the open. That race fails safe, because the pipe DACL admits only the user, `SYSTEM`, and `Administrators`. On Unix the 0700 directory stops a squatter. On Windows the pipe namespace is global, so the client SID check is the only guard (`m-stop-nosid.cfg`). Also, `std::fs::OpenOptions` sets no security quality of service by default. A squatting server with `SeImpersonatePrivilege` can thus impersonate an elevated `giraph watch --stop`.
- Evidence: `m-stop-nosid.cfg`; `library/std/src/sys/fs/windows.rs` (`security_qos_flags` starts at 0).
- Fix: the server checks the client with `ImpersonateNamedPipeClient`, `OpenThreadToken`, and `RevertToSelf`. The daemon creates each instance with an explicit owner (the user SID). The client then compares the owner SID of the pipe object (`GetSecurityInfo` on its handle) with its own user SID. This needs no pid and no process token. Clients open with `security_qos_flags(SECURITY_IDENTIFICATION)`. Create every pipe with `bInheritHandle = FALSE` in its `SECURITY_ATTRIBUTES`. Note that the default DACL of a named pipe grants read access to Everyone, so the D7 DACL is mandatory.

### F-14 MINOR, D7: the DACL and reparse rules need four corrections

- Problem:
  - "New files inherit the DACL of the directory" is true only if the three ACEs (access control entries) have `OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE`. D7 does not say so.
  - An elevated administrator creates objects with the owner `BUILTIN\Administrators`, not the user. D7 sets the owner of the directory explicitly, so the directory passes the check. But `check_owned_file` refuses the SQLite files that an elevated run created, in every later run.
  - "Refuse a reparse point" also refuses cloud-file and deduplication placeholders, for example in a OneDrive folder. The standard library tests the name-surrogate bit (`0x20000000`) for `is_symlink`.
  - A truncating open acts before the reparse check.
- Evidence: the UAC documentation on the token owner of administrators; `library/std/src/sys/fs/windows.rs` (`is_reparse_tag_name_surrogate`).
- Fix:
  - Create the ACEs with OI and CI.
  - The check refuses a null DACL, an unprotected DACL, and an allow ACE (inherit-only ACEs included) for any other SID, and it ignores deny ACEs.
  - `check_owned_file` accepts the owner user or `BUILTIN\Administrators` inside a checked directory.
  - Refuse only name-surrogate reparse tags.
  - `open_private` opens without truncation, checks the handle, and then truncates with `set_len(0)`.

### F-15 MINOR, D9: another locked file is read by a second process

- Problem: D9 covers `watch.lock`. A second case exists. An appender opens `embed.queue` before a seal and waits for its lock. The seal renames the file to `embed.queue.draining` and unlocks it. The appender then gets the lock on the sealed file and only then finds that the path changed. During that time the drain reads the sealed file. The lock of `LockFileEx` covers the whole file (the standard library locks offset 0, length `u32::MAX`/`u32::MAX`), and other handles get `ERROR_LOCK_VIOLATION` on read. The drain then fails, and it retries after a backoff. The other lock files (`giraph.lock`, `embed.lock`, `<slot>.sqlite.lock`) have no readers.
- Evidence: `embed/queue.rs:172` (seal), `embed/queue.rs:223` (drain read); `library/std/src/sys/fs/windows.rs` (`acquire_lock`).
- Fix: the drain takes `f.lock()` on the sealed file before it reads, on all platforms. An appender holds the lock only for its inode check.

### F-16 MINOR, D5 and D8: one function must derive the pipe name

- Problem: `state::dir` builds the path from the `gitdir:` line without canonicalization, and Git for Windows writes that line with `/`. The daemon and the probe both call `state::dir(&worktree_top(..))` (`watch/daemon.rs:69`, `view.rs:145`), so today they agree. But D5 says "the canonical state directory path", and a second caller with another path form would get another name.
- Fix: add `platform::stop_channel_name(state_dir)`, which calls `platform::canonical` and hashes the result. The daemon, `--stop`, and the probe call only this function.

### F-17 MINOR, D1: Unix path rules that compile on Windows

- Problem: the type-check finds only calls that do not compile. `StoreUrl::parse` (`store/url.rs:126`) and the vector URL parse (`embed/config.rs:32`) accept only paths that start with `/`. Thus `sqlite:C:\idx` fails as "must be absolute".
- Fix: use `Path::is_absolute`. Add task 5.7 to the audit of these rules: `starts_with('/')`, `split(':')` on `PATH`, and `/dev/null`.

### F-18 MINOR, D12 and D13: the `embed` feature is not built for Windows

- Problem: D1 adds `peak_rss`, `file_id`, and `rename_noreplace` for `embed`. But `clippy-windows`, `test-windows`, and `build-windows` all use the default features, so no job compiles this code for Windows. It is also not verified that the prebuilt ONNX Runtime of `ort` links with `+crt-static`.
- Evidence: `crates/giraph/Cargo.toml` (`default = ["store-sqlite"]`); D13 job commands. Verified claims: `blake3` 1.8.7 uses the GNU assembly through `clang-cl` when it cross-builds for MSVC (`use_msvc_asm` in its `build.rs`), and `cc` uses `/MT` when the target feature `crt-static` is set.
- Fix: declare `embed` unsupported on Windows in this change, and add a `compile_error!` for `all(windows, feature = "embed")`. Alternatively, add `--features embed` to `clippy-windows`.

### F-19 MINOR, D13: Wine cannot test several claims

- Problem: under Wine these items have no real test:
  - DACL enforcement: Wine maps file access to the Unix permissions.
  - Console events and the hang timeout in a headless container.
  - Elevation and integrity levels.
  - ReFS file ids and cloud placeholders.
  - Git for Windows and its `sh`.
  - The rename and the delete of a file that another process holds open. The standard library tries `MoveFileExW` first, and on `ERROR_ACCESS_DENIED` it uses `FileRenameInfoEx` with POSIX semantics. The result depends on the file system.

  Wine implements `GetNamedPipeClientProcessId` since 2018, and its error tests are marked `todo_wine`.
- Fix: extend task 7.4 with a checklist:
  - Ctrl+C, Ctrl+Break, and close in conhost, in Windows Terminal, and in Git Bash (mintty, where the MSYS2 runtime delivers Ctrl+C to native programs by its own path) during a hook in a write section.
  - Elevated and non-elevated runs on one worktree.
  - A worktree on a Dev Drive.
  - A worktree in a OneDrive folder.
  - The stderr output of the worker with its own console (F-03).
  - `git worktree remove` with a running watcher.
  - The replace of `WORKING.jsonl` while a reader holds it open.
  - The rebuild of a corrupt SQLite slot (F-20).

  Run the CRLF tests (F-06) on Linux and macOS.

### F-20 MINOR, risks: the delete of an open file on Windows

- Problem: `open_pools` keeps the pin of a corrupt mark open past `open_slot` (`store/sqlite.rs:792`), and `open_slot` then calls `remove_files` (`store/sqlite.rs:707`). The standard library deletes with `DeleteFileW` first. If the file system does not use POSIX delete semantics, the name stays in place while the pin is open, and the create of the rebuilt file fails. Also, SQLite opens its files without `FILE_SHARE_DELETE`. A second process with the slot open therefore makes `remove_files` fail with a sharing violation. On Unix, the unlink always succeeds.
- Fix: add `platform::unlink(path)`. On Windows it opens with `DELETE` and `FILE_FLAG_OPEN_REPARSE_POINT` and sets `FileDispositionInfoEx` with `FILE_DISPOSITION_FLAG_POSIX_SEMANTICS`, and it falls back to `DeleteFileW`. Use it in `remove_files`, `Working::remove`, and the queue. Report a sharing violation as "the slot is open in another process". Extend task 5.8 to the slot rebuild.

### F-21 MINOR, D4: the reader thread can block in `ConnectNamedPipe` forever

- Problem: the reader thread waits for the connection with a blocking `ConnectNamedPipe`. If the worker never connects (it exits first, or an impostor is rejected), the thread never ends. The watcher is a long-running process, so it then leaks one thread and the pipe handles for each failed cycle. D4 also says that "the model of the design review must show that no grant follows a refusal in either transport". The models show this (`design.cfg`, `design-duplex.cfg`), and they also show that the closed flag is not needed for it (`m-noclosed.cfg`).
- Fix: the reader thread waits on an overlapped connect together with the process handle of the child, or `run` calls `CancelSynchronousIo` on the reader thread before it returns. With F-01 (two one-way pipes), remove the closed-state paragraph of D4: a refusal closes the grant pipe, as on Unix.

### Verified claims (no finding)

- `Child::try_wait` on Windows calls `WaitForSingleObject` with timeout 0 and `GetExitCodeProcess`, and it does not close the handle. The open handle keeps the pid from reuse (D2).
- `std::process::Command` calls `CreateProcessW` with `bInheritHandles = TRUE`. The standard library protects only its own inheritable stdio handles with `CREATE_PROCESS_LOCK`. A handle that giraph makes inheritable can therefore leak into a spawn on another thread (D4).
- `CommandExt::raw_attribute` and `spawn_with_attributes` are unstable (tracking issue 114854), also in the current docs (D2).
- `CREATE_SUSPENDED`, assign, and resume put every descendant in the job (`tree.cfg`, `m-tree-plainspawn.cfg`). Nested jobs exist since Windows 8. `TerminateJobObject` and kill-on-close act on the child jobs of the hierarchy too.
- `std::fs::File::lock` on Windows locks the whole file, and other handles cannot read or write it (D9).
- `PIPE_REJECT_REMOTE_CLIENTS` and `FILE_FLAG_FIRST_PIPE_INSTANCE` behave as D4 and D5 say. The pid check of D4 is sound, because the child handle pins the pid.
- `dunce::canonicalize` removes `\\?\` only when the path stays valid without it (D8).
- `CREATE_BREAKAWAY_FROM_JOB` needs `JOB_OBJECT_LIMIT_BREAKAWAY_OK` in the job of the caller (D6).
- `tar.exe` exists since Windows 10 version 1803 (D12).
