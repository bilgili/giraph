## 1. Design

- [x] 1.1 Extend `supervise.tla` with the Windows transport, the Job Object kill-on-close, and the console control cancel. Check it with TLC (`design.tla`, `tree.tla`).
- [x] 1.2 Model the stop channel name squat and the probe on a busy pipe (`stop.tla`).
- [x] 1.3 Fold the review findings F-01 to F-21 into `design.md` and the spec deltas.

## 2. Platform module

- [x] 2.1 Add `platform/{mod,unix,windows}.rs`. Move every `libc` call of the crate into `platform/unix.rs` without a change of behaviour (D1).
- [x] 2.2 Move `libc` to `cfg(unix)`. Add `windows-sys` 0.61 and `dunce` as `cfg(windows)` dependencies. Add the Windows target to `about.toml`. Add `compile_error!` for `all(windows, feature = "embed")`.
- [x] 2.3 Replace `now_ms` with `Instant` in `supervise.rs`.
- [x] 2.4 Replace `read_exact_at` with `seek` and `read_exact` in `embed/queue.rs` (F-08).

## 3. Supervisor

- [x] 3.1 Platform-neutral reader thread for the worker link and the readiness line (D4). Unix tests stay green.
- [x] 3.2 Fail-closed link: a supervised worker with no link refuses every `begin_write`, on all platforms (D4, F-02).
- [x] 3.3 Windows `WorkerTree`: Job Object, suspended spawn with `CREATE_NO_WINDOW`, assign, resume every thread, `try_wait`, `ActiveProcesses`, `TerminateJobObject`, release (D2).
- [x] 3.4 Windows `Link`: two one-way named pipes, client pid check, `CancelSynchronousIo` on the reader thread (D4, F-21).
- [x] 3.5 Windows `cancel_on_signals` with `SetConsoleCtrlHandler`, and the close wait (D3).
- [x] 3.6 Port the supervisor tests to a self-exec worker (the test binary runs itself as the worker), so they run on all platforms.

## 4. Watcher and state

- [x] 4.1 Windows `private_dir`, `open_private`, `check_owned_file`: DACL with OI and CI, name-surrogate check, truncate after the check (D7).
- [x] 4.2 `StopServer`, `StopClient`, `stop_channel_name`: Unix socket with the `chdir` inside the Unix server; Windows pipe with next-instance-first, impersonation, owner SID, `SECURITY_IDENTIFICATION` (D5).
- [x] 4.3 Windows `detach`: hidden console, new group, breakaway fallback (D6).
- [x] 4.4 `watch.pid` on all platforms (D9).
- [x] 4.5 The drain locks `embed.queue.draining` before it reads, on all platforms (D9, F-15).
- [x] 4.6 `file_id`, `file_id_nofollow` with `FileIdInfo`, `rename_noreplace`, `unlink`, `peak_rss` (D1, D14).

## 5. Paths, line endings, hooks

- [x] 5.1 `platform::canonical` for every `canonicalize()` call (D8).
- [x] 5.2 Overlay line endings by `check-attr` and `core.autocrlf`, tested on Linux and macOS with `git hash-object --path` as the oracle (D10).
- [x] 5.3 `install`: `set_executable`, `/` in the hook line (D11).
- [x] 5.4 `Path::is_absolute` in `store/url.rs` and `embed/config.rs` (D8, F-17).
- [x] 5.5 Mark the tests that need `git` or `sh` with `#[cfg(unix)]`.
- [x] 5.6 `cargo xwin clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings` passes.
- [x] 5.7 Audit: no node path from a `Path`, no `starts_with('/')` path rule, no `split(':')` of `PATH`, no `/dev/null`.
- [x] 5.8 Test the replace of `WORKING.jsonl` while a reader holds it open, and the slot rebuild with `unlink`.

## 6. Package and CI

- [x] 6.1 `package.sh`: the target from `CARGO_BUILD_TARGET`, the `.exe` name (D12).
- [x] 6.2 `floors.sh` and `smoke.sh`: the import check and the Wine run (D12).
- [x] 6.3 `publish.sh` and `test-publish.sh`: three archives.
- [x] 6.4 `.gitlab-ci.yml`: the `.windows` template and the jobs `clippy-windows`, `test-windows`, `build-windows` (D13).

## 6b. Pre-merge review fixes

- [x] 6b.1 M1: `platform::spawn_housekeeping` for `git gc --auto` (D15).
- [x] 6b.2 M3: the drop of `StopServer` closes the stop channel before the release of `watch.lock`; `bind` retries `ERROR_ACCESS_DENIED` for 2 s; `stop.tla` models the lock (D5).
- [x] 6b.3 MINOR 1 to 12: the fail-closed rule in `worker_init` only, the link variables removed from git children, the connect wait bound, `GRACE` in `platform`, the D1 notes, `OtherUser`, the `release()` error, the terminate poll, `wide_path`, the `unlink` fallback, the accept backoff, `GIT_ARGS`, and the reader comment.

## 7. Docs and verification

- [x] 7.1 `README.md`, `docs/release.md`, `docs/cli.md`: Windows install and limits.
- [x] 7.2 `CHANGELOG.md`: the Windows target, `watch.pid`, and the fail-closed link.
- [x] 7.3 Full Unix test suite passes on macOS. A dry-run pipeline passes on GitLab.
- [x] 7.4 The owner checks on a Windows machine, before the first release with this target:
  - Ctrl+C, Ctrl+Break, and a close in conhost, Windows Terminal, and Git Bash (mintty) during a hook in a write section.
  - Elevated and non-elevated runs on one worktree.
  - A worktree on a Dev Drive (ReFS) and a worktree in a OneDrive folder.
  - The stderr lines of the worker reach the terminal.
  - `git worktree remove` while a watcher runs.
  - The replace of `WORKING.jsonl` while the MCP server reads it, and the rebuild of a corrupt SQLite slot.
  - No visible console window per watcher cycle.
  - A second `giraph watch -d` while another user holds the pipe name fails (Wine ignores `FILE_FLAG_FIRST_PIPE_INSTANCE`).
  - `watch --stop` works: the server impersonates the client right after the connect.
  - A console close during a hook: the hook log line is written before the process ends.
  - `watch -d` from a job without breakaway prints the warning.
  - The cycle workers of a released daemon run in their own nested jobs.
  - A hook with `git gc --auto` due returns at once, and the gc runs on outside the job of the hook (D15).
  - A second watcher starts within 2 s after `watch --stop` (D5, bind retry).
- [x] 7.5 `openspec validate add-windows-target`.
