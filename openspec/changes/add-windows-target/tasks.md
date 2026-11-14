## 1. Design

- [ ] 1.1 Extend `supervise.tla` with the Windows transport (duplex link, no half-close), the Job Object kill-on-close, and the console control cancel. Check it with TLC (design D2, D3, D4).
- [ ] 1.2 Model the stop channel name squat and the probe on a busy pipe, or record why no model is needed (design D5).
- [ ] 1.3 Fold the review findings into `design.md`.

## 2. Platform module

- [ ] 2.1 Add `platform/{mod,unix,windows}.rs`. Move every `libc` call of the crate into `platform/unix.rs` without a change of behaviour (design D1).
- [ ] 2.2 Move `libc` to `cfg(unix)`. Add `windows-sys` 0.61 and `dunce` as `cfg(windows)` dependencies. Add the Windows target to `about.toml`.
- [ ] 2.3 Replace `now_ms` with `Instant` in `supervise.rs`.

## 3. Supervisor on Windows

- [ ] 3.1 Platform-neutral reader thread for the worker link and the readiness line (design D4). Unix tests stay green.
- [ ] 3.2 `WorkerTree` with a Job Object: suspended spawn, assign, resume, `try_wait`, `ActiveProcesses`, terminate, release (design D2).
- [ ] 3.3 `Link` with a named pipe, opened by name, client pid check (design D4).
- [ ] 3.4 `cancel_on_signals` with `SetConsoleCtrlHandler` (design D3).
- [ ] 3.5 Port the supervisor tests to a self-exec worker (the test binary runs itself as the worker), so they run on all platforms.

## 4. Watcher and state on Windows

- [ ] 4.1 `private_dir`, `open_private`, and `check_owned_file` with DACL and reparse checks (design D7).
- [ ] 4.2 Stop channel and probe with a named pipe and the SID check (design D5).
- [ ] 4.3 `detach` with the detach flags and the breakaway fallback (design D6).
- [ ] 4.4 `watch.pid` on all platforms (design D9).
- [ ] 4.5 `file_id`, `rename_noreplace`, and `peak_rss` for the `embed` feature.

## 5. Paths, line endings, hooks

- [ ] 5.1 `platform::canonical` for every `canonicalize()` call (design D8).
- [ ] 5.2 `GraphRepo` git commands with `-c core.autocrlf=false` (design D10).
- [ ] 5.3 Overlay CRLF to LF for `i/lf w/crlf` paths (design D10).
- [ ] 5.4 `install`: no mode on Windows, `/` in the hook line (design D11).
- [ ] 5.5 Mark the tests that need `git` or `sh` with `#[cfg(unix)]`.
- [ ] 5.6 `cargo xwin clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings` passes.
- [ ] 5.7 Audit: no graph node path comes from a `Path`; every node path comes from git output.
- [ ] 5.8 Test the replace of `WORKING.jsonl` while a reader holds it open.

## 6. Package and CI

- [ ] 6.1 `package.sh`: the target from `CARGO_BUILD_TARGET`, the `.exe` name (design D12).
- [ ] 6.2 `floors.sh` and `smoke.sh`: the import check and the Wine run (design D12).
- [ ] 6.3 `publish.sh` and `test-publish.sh`: three archives.
- [ ] 6.4 `.gitlab-ci.yml`: the `.windows` template and the jobs `clippy-windows`, `test-windows`, `build-windows` (design D13).

## 7. Docs and verification

- [ ] 7.1 `README.md`, `docs/release.md`, `docs/cli.md`: Windows install and limits.
- [ ] 7.2 `CHANGELOG.md`: the Windows target and `watch.pid`.
- [ ] 7.3 Full Unix test suite passes on macOS. A dry-run pipeline passes on GitLab.
- [ ] 7.4 The owner runs the smoke steps and one hook and watcher cycle on a Windows machine before the first release with this target.
- [ ] 7.5 `openspec validate add-windows-target`.
