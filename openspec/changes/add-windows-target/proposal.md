## Why

giraph runs on Linux and macOS only. Windows users must run the Linux package in WSL2 (Windows Subsystem for Linux). The owner wants a native Windows package with the same features as the Unix packages: hooks, the hook supervisor, the watcher daemon, the MCP (Model Context Protocol) server, and the index.

The code uses Unix-only interfaces in seven modules: `supervise.rs` (process groups, signals, `waitid`, inherited pipe descriptors), `watch/daemon.rs` (a Unix domain socket, `setsid`, the peer user id), `watch/probe.rs` (the socket probe), `state.rs` (mode 0700, the owner uid, `O_NOFOLLOW`), `store/sqlite.rs` (the owner uid, `O_NOFOLLOW`, the inode), `install.rs` (mode 0755), and the `embed` modules (inode identity, rename without replace, `getrusage`). The release spec forbids a Windows package "until the code compiles for Windows and a change adds the target".

The self-hosted GitLab has no Windows runner. The owner chose a cross-build on Linux in the container image `messense/cargo-xwin`, which has `cargo-xwin`, `clang-cl`, `lld-link`, and Wine.

## What Changes

- A new module `platform` owns every interface that differs between Unix and Windows. It has one file for Unix and one file for Windows. No other module contains `cfg(unix)` or `cfg(windows)`, except tests. The callers use one API.
- The supervisor keeps its protocol (design D10, `supervise.tla`). On Windows, a Job Object replaces the process group, console control events replace the signals, and the kill-on-close limit of the job replaces the parent-death poll of the worker.
- The write-section handshake and the readiness line of `watch -d` move to a platform-neutral reader thread. On Windows, they use a named pipe that the worker opens by name, so no pipe handle is inherited.
- The watcher stop channel `watch.sock` becomes a "stop channel". On Unix it stays the Unix domain socket. On Windows it is a local named pipe whose name is a hash of the state directory path. Both sides check that the peer process runs as the same user.
- The state directory on Windows has a protected DACL (discretionary access control list) that grants access to the current user, `SYSTEM`, and `Administrators` only. giraph refuses a state directory that is a reparse point, that another user owns, or that has a different DACL. Every file in it opens with `FILE_FLAG_OPEN_REPARSE_POINT`, and giraph refuses a file that is a reparse point.
- **BREAKING (layout)**: the watcher writes its pid to `watch.pid`, not to `watch.lock`. A Windows file lock is mandatory, so another process cannot read a locked `watch.lock`. The change applies to all platforms, so one rule holds.
- Path canonicalization goes through one function, which removes the Windows verbatim prefix `\\?\` when the path stays valid without it.
- The working-tree overlay converts CRLF to LF for a file whose index blob has LF line endings, so the working-tree graph equals the graph of the next commit.
- Every git command on the graph repository runs with `core.autocrlf=false`.
- The hook installer sets no file mode on Windows, and writes the binary path with `/` separators for the `sh` of Git for Windows.
- The release adds a third package, `x86_64-pc-windows-msvc`. It holds `giraph.exe`, links the C runtime statically, and is a gzip tar archive like the other packages.
- A new CI (continuous integration) job builds the Windows package in `messense/cargo-xwin`, pinned by digest, and runs its smoke test and the unit tests of the `giraph` library under Wine.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `release-packaging`: "Release targets" (three targets), "Package contents and names" (`giraph.exe`), "Reproducible build inputs" (the target of a cross-build, the static C runtime), and "Platform floors" (no C runtime DLL import on Windows).
- `working-tree-watcher`: "Manual watcher lifecycle" (the stop channel, the state directory rule for Windows, `watch.pid`).
- `graph-repo-sync`: "Hooks never block git" (the worker tree and the cancel events on Windows) and "Hook installation" (no file mode on Windows).
- `graph-query-server`: the probe requirement names the stop channel, not `watch.sock`.

## Impact

- `crates/giraph/src/platform/{mod,unix,windows}.rs`: new.
- `supervise.rs`, `watch/daemon.rs`, `watch/probe.rs`, `state.rs`, `store/sqlite.rs`, `install.rs`, `watch/overlay.rs`, `embed/queue.rs`, `embed/model.rs`, `repo/mod.rs`: changed to call `platform`.
- `crates/giraph/Cargo.toml`: `libc` moves to `cfg(unix)`. `windows-sys` 0.61 (already in `Cargo.lock`) and `dunce` are new `cfg(windows)` dependencies.
- `.gitlab-ci.yml`, `ci/scripts/package.sh`, `ci/scripts/smoke.sh`, `ci/scripts/publish.sh`: the Windows build job and a third archive.
- `README.md`, `docs/release.md`, `docs/cli.md`: Windows install steps.
- Known gap: CI runs no integration test on Windows, because Wine has no Git for Windows. Only the unit tests and the smoke test run under Wine. A native Windows runner is a later change.
