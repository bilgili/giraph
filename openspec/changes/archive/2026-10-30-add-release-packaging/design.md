## Revision

Revision 3. Revision 2 folded the findings of the design review (Opus, xhigh effort): the macOS deployment target (R1), the model of the protocol across runs (R2), the secret path into the reused gate (R3), the stability of the test gate (R4), the toolchain pin (R5), the owner of the build command (R6), disk and cache (R7), dependency licenses (R8), and the smoke test, tag, publish, and archive details (R9 to R15). Revision 3 folds the result of the TLA+ model: the marker that is written last (G5), the setting for immutable releases (G6), the concurrency key with the event name (G4), the filter wording of G2, the lookup by release id (G3), and the re-run rule (Rule 2).

## Context

The workspace has four crates. Only `giraph` produces a binary that users run. The crate `gg-extract` compiles about 100 tree-sitter grammars. About 40 of them come from the submodule `third_party/grammars`, which `.gitmodules` names with the relative URL `../giraph-grammars`. The binary needs `git` 2.31 or newer on `PATH` at run time (the code uses `rev-parse --path-format=absolute`).

The repository has no `.github` directory, no `LICENSE` file, no `rust-toolchain` file, and no remote. `Cargo.lock` is committed. The test suite takes minutes and includes timing tests (`tests/lifecycle.rs`, `tests/liveness.rs`).

## Design decisions

### D1. Targets: Linux x86_64 and macOS Apple silicon, two packages

| Target triple | Runner | Build |
|---|---|---|
| `x86_64-unknown-linux-gnu` | `ubuntu-24.04` | native |
| `aarch64-apple-darwin` | `macos-26` | native |

Windows has no package. The code uses `std::os::unix`, `libc::kill(-pgid)`, `UnixListener`, user ID and file mode checks, and `renameat2`, with no `cfg(unix)` guard. A port needs a new supervisor (Job Objects), a new watcher channel (named pipes), and a new state-security model (ACLs). That is a design of its own, with its own model check. The follow-up change is `port-windows`. Until it lands, the spec forbids a Windows archive, and `docs/release.md` points Windows users to WSL2 and the Linux package.

Platform floors. The binary runs only on systems at or above two floors. One file, `.github/scripts/floors.sh`, owns both values. `package.sh` and `smoke.sh` read it.

- **macOS floor: 14.0.** `package.sh` sets `MACOSX_DEPLOYMENT_TARGET=14.0` on Darwin. Both `rustc` and the `cc` crate read the variable. The `minos` of the final binary comes from the linker and follows `rustc`, so it cannot show whether `cc` obeyed the variable. `package.sh` therefore reads the `minos` of one C object of the grammars and one of SQLite in the build output and fails when it differs from the floor. Without it, `rustc` links with its own default (11.0), but `cc` 1.9 falls back to the SDK version of the runner (26.x) and compiles all C objects (the grammars and the bundled SQLite) for macOS 26. The binary would then claim macOS 11 while its C code needs macOS 26 (review finding R1). Apple supports macOS 26, 15, and 14, so 14.0 is the oldest supported release.
- **glibc floor: 2.39.** The Linux binary links the `glibc` of the build runner dynamically. The floor is the highest `GLIBC_x.y` symbol version that the binary references. Ubuntu 24.04 has 2.39, so Ubuntu 24.04 and newer, and Debian 13, qualify. Ubuntu 22.04 and Debian 12 do not. This is a prediction until task 5.2 measures it. `smoke.sh` fails when the binary references a symbol version above the floor, so a runner change cannot raise the floor in silence.

Discarded alternatives:
- Static `musl` builds. The code calls `libc` functions (`renameat2`, `SO_PEERCRED`) that nobody has tested on `musl`.
- A Linux `aarch64` package. The user wants Linux on x86_64 only. Adding it later is one matrix entry on the runner `ubuntu-24.04-arm`, which costs money for a private repository.
- A macOS Intel package. The user wants Apple silicon only. Adding it later needs the runner `macos-26-intel`, or a cross-compile on `macos-26` plus an architecture check in place of a run.
- The runner `macos-14`. GitHub marks it deprecated and retires it on 2026-11-02.
- The runners `ubuntu-22.04` (more distributions, `glibc` 2.35) and `ubuntu-26.04` (fewer). The user chose 24.04.

### D2. One owner per concern

- The workflows own orchestration only: triggers, matrix, permissions, ordering, concurrency, and secrets.
- `.github/scripts/package.sh <output-dir>` owns the build and the archive. It runs `cargo build`, reads the target directory from `cargo metadata` (a developer may set `CARGO_TARGET_DIR`), takes the target triple from `rustc -vV` (the `host:` line) and the version from `cargo metadata`, sets the macOS floor, generates the dependency license file (D9), and writes the archive and its checksum. A developer runs the same command on a laptop. The command takes no triple and no version, so a wrong argument cannot mislabel an archive.
- `.github/scripts/smoke.sh <archive>` owns the check of a packaged binary.
- `.github/scripts/publish.sh <dist-dir>` owns the content of a release and the protocol that writes it (D7). It talks to the GitHub API with `curl` and `jq`. `.github/scripts/test-publish.sh` runs it against a fake API server, because the repository has no remote to test against.
- `.github/scripts/floors.sh` owns the platform floors.
- `Cargo.toml` owns the build profile. `rust-toolchain.toml` owns the compiler version.

The seam between a workflow and a script is the command line. No script reads a workflow variable except `GITHUB_*` names that `package.sh` does not use.

Discarded alternative: `cargo-dist`. It generates the workflow and owns it. The submodule with a relative URL, the private-repository token, the version gate, and the smoke test all need custom steps, so the generated file would need hand edits that the next `cargo dist` run overwrites.

### D3. Build profile: plain `release`

`package.sh` builds with `cargo build --release --locked -p giraph`. Each runner builds for its own architecture, so the command has no `--target` flag and the binary lands in `target/release/giraph`.

- `--locked` fails when `Cargo.lock` is out of date, so a release uses the reviewed dependency versions.
- `panic = "abort"` is discarded. The hook worker catches panics with `catch_unwind` (`hook::worker`) and must keep doing so.
- Link-time optimization is discarded. The size and speed live in the C grammars, which it does not reach.
- A profile with `strip = "symbols"` is discarded. The first design had one (`dist`). The measurement on macOS (task 5.3) showed that the binary shrinks from 173.6 MB to 170.6 MB, which is 1.7%, and the archive from 18.8 MB to 18.4 MB. The parse tables of the grammars hold the size, not the symbol names. The symbol names also make the backtraces of the panics that the hook worker logs readable. The workspace therefore adds no profile.

### D4. Feature set: default only

Packages build with the default features. The features `embed`, `vector-postgres`, and `all-languages` stay out. `embed` downloads ONNX Runtime at build time and a model at run time, and the ONNX binaries do not exist for every target. `all-languages` adds eight grammars of 30 MB to 105 MB each. A user who needs them builds from source (`cargo install --features`). A later change can add a `variant` axis to the matrix.

### D5. Grammar submodule checkout and the token

Every job that compiles the workspace (`clippy`, `test`, `build`) checks out with `submodules: recursive`. The job `fmt` does not need the submodule. The URL `../giraph-grammars` resolves against the URL of the parent repository, so the grammar repository must be a sibling under the same GitHub owner.

`actions/checkout` uses one token for the parent repository and for the submodule. The default `GITHUB_TOKEN` cannot read another private repository. The checkout therefore uses `secrets.GRAMMARS_TOKEN` when it is set, and `github.token` otherwise. The token must read both repositories. `docs/release.md` asks for a fine-grained personal access token with the permission `Contents: read` on both repositories and an expiry date.

A called workflow receives no secret unless the caller passes it. `ci.yml` declares the optional secret `GRAMMARS_TOKEN` under `workflow_call`, and `release.yml` passes it by name. It does not use `secrets: inherit`, so the called workflow gets one secret and no other. Pull requests from forks and from Dependabot get no repository secrets, so their jobs stop at the next step.

A step after the checkout fails with a message that names the submodule and the secret when `third_party/grammars/MANIFEST.md` is absent. The build script of `gg-extract` also panics with a message when a vendored grammar is missing, but it does so after other crates compile, and its message does not name the secret.

### D6. Version gate

The release workflow starts for a push of a tag that matches `v[0-9]+.[0-9]+.[0-9]+` or `v[0-9]+.[0-9]+.[0-9]+-*`. These filters are wider than semantic versions in one place: the suffix. The job `check-version` closes the gap. It validates the tag against the expression `^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z.-]+)?$`, which rejects build metadata (`+build`). It reads the version with `cargo metadata --format-version 1 --locked` and `jq` (`.packages[] | select(.name == "giraph") | .version`), because `cargo metadata` has no field for `workspace.package`. The flag `--locked` also fails when a version bump did not reach `Cargo.lock`.

`check-version` runs for both events. For a `workflow_dispatch` run it only reads the version and compares nothing. For a tag push it fails when the tag without its leading `v` differs from the version. It writes the outputs `version` and `prerelease` (true when the tag has a suffix) for the later jobs.

`docs/release.md` tells the person to push a release tag on its own, because GitHub starts no run when a push creates more than three tags at once.

### D7. Release ordering, permissions, and the publish protocol

```
check-version ──> ci (reused ci.yml) ──> build x2 ──> publish
                                         (package + smoke)   (push of a tag only)
```

Within one run, `needs` and the implicit `success()` condition order the jobs. A job whose needed job did not succeed does not run.

Permissions and supply chain:
- The workflows start with `permissions: contents: read`. Only `publish` gets `contents: write`.
- Every checkout sets `persist-credentials: false`.
- Every action is pinned to a full commit SHA, with the tag in a comment, `actions/*` included. A check in `ci.yml` fails on any `uses:` line whose reference is not 40 hexadecimal characters. The workflows use only `actions/checkout`, `actions/upload-artifact`, `actions/download-artifact`, and `Swatinem/rust-cache`. Rust comes from the `rustup` of the runner image.
- Every job sets `timeout-minutes`. The default is 360, and the tests start daemons and `sleep` children.

The protocol across runs. The tag ref and the release for that tag are shared state, and "re-run failed jobs" is a retry that keeps the original commit. The model `design.tla` (D10) explores the interleavings of runs, re-runs, tag moves, and human actions, and it shows that each of the following guards is necessary. The script `publish.sh` owns G2, G3, and G5. The workflow owns G1, G4, and the setting in G6.

- **G1. Only a push of a tag publishes.** `publish` carries the condition `github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')`, and no status function, so GitHub keeps the implicit `success()`. A manual run never publishes, also when someone starts it on a tag ref.
- **G2. Tag filter.** `publish.sh` asks the API which commit the tag points to and fails unless it equals `GITHUB_SHA`. This is a filter and not a guarantee, because the tag can move after the check. Safety comes from G4 and from the human check of G5.
- **G3. Upsert by release id.** `publish.sh` lists the releases and selects those that belong to the tag. A published release belongs to the tag when its `tag_name` equals the tag. A draft belongs to the tag when its `name` equals the tag, because GitHub reports the `tag_name` of a draft as `untagged-<hash>` (first seen in the real run for `v0.1.0`). The script gives the draft that name when it creates the draft. If a person renames the draft, the script does not find it. With none, it creates a draft. With one draft, it replaces the assets of that draft. With one published release, or with more than one release, it fails and writes nothing. Every later call uses the release id from the list. It never uses the tag name, because two drafts can share a tag name and a lookup by tag name can miss a draft.
- **G4. Serialization.** `release.yml` sets `concurrency: { group: release-${{ github.event_name }}-${{ github.ref }}, cancel-in-progress: false }`. GitHub keeps one pending run for each group, and a newer pending run cancels the older one. So the group is a one-place queue and not a full queue. A dry run on a tag ref cannot cancel a pending push run, because the event name is in the key. The reused gate keeps its own `concurrency` setting, and a called workflow takes its group from the caller's context. A group that two runs share would put the gate of a manual run and the gate of a push run into one queue, and a newer pending gate would cancel the older one (review finding 1). So `ci.yml` uses the group `ci-<ref>` for pull requests only, and `ci-<run id>` for every other run, which is unique. It cancels in-progress runs only for pull requests. The model assumes that the gate never queues.
- **G5. Marker last.** A person must be able to tell a finished draft from a draft in progress. `publish.sh` creates or edits the draft with the notes `upload in progress` on the first line and the target `GITHUB_SHA`. It uploads every file. Its last call sets the first line to `built from <GITHUB_SHA>`. The page of a draft shows the current commit of the tag, which proves nothing, so the marker is the only proof. Text below the first line belongs to the person: the script keeps it. The person publishes the draft only when the marker equals the commit of the tag (`git ls-remote origin "refs/tags/<tag>^{}"`, which needs an annotated tag), and only when no release run for the tag is running or queued. The web form of GitHub is not atomic, so a run that starts between the check and the click can still leave a published release with missing assets. The documentation therefore tells the person to verify the published files with `SHA256SUMS` after publication.
- **G6. Immutable releases.** The repository setting "Enable release immutability" is turned on before the first release. GitHub then rejects changes to the assets of a published release and locks its tag. Without it, two sequences break the invariants: a run that finds a draft that a person published a moment later and then writes to it, and a tag that is deleted and pushed again at another commit after the release is published. The check-then-act in G3 cannot close the first one, because the GitHub API has no compare-and-set on the state of a draft. The cost is that a published release cannot be repaired. A bad release needs a new version. The workflow cannot enforce a repository setting, so `docs/release.md` states it as a step of the setup.
- **Rule 1.** `check-version` runs for both events (D6).
- **Rule 3. Tag ruleset.** A tag ruleset for `v*` lets only the owners of the repository create and delete release tags. Without it, anyone with write access can start a release from any commit. The person who publishes also checks that the commit is on `main`.
- **Rule 2. Re-run only a current run.** A person re-runs a push run only while the tag still points at the commit of that run. If the newest push run for the tag shows "cancelled", the person re-runs that run. The model shows that a cancelled pending run can leave a tag without a release.

The `publish` job runs no cargo and no third-party action. It downloads the artifacts of the build jobs and calls `publish.sh`. The script checks that the directory holds exactly the two expected archives and their two checksum files, checks every checksum, and writes `SHA256SUMS`. This makes the rules "two packages" and "no Windows package" mechanical. `.github/scripts/test-publish.sh` tests the script against a fake API server in nine scenarios, and `ci.yml` runs it.

The build matrix sets `fail-fast: false`. A build job uploads its artifact only after the smoke test passes, with `if-no-files-found: error`.

`publish` creates a draft. A person reads it and presses publish. The first releases of a new tool deserve a human check. A manual run (`workflow_dispatch`) runs every job except `publish`. It is the dry run. Before the first tag, the person runs the dry run on GitHub, because `actionlint` checks only syntax.

The test gate reuses `ci.yml` through `workflow_call`, so one definition serves pull requests and tags. The cost is that the suite runs again on a tag, and a timing flake blocks a release until someone re-runs the job. The alternative, no test gate on tags, lets a release ship from a commit that never passed. D12 sets the entry condition for this gate.

### D8. Package smoke test

After `package.sh` writes the archive, `smoke.sh` extracts it into a new directory and runs the extracted binary. It tests the package, not the build directory.

1. The script creates a throw-away git repository with one Python file, one C++ file, and one Ruby file. Each file defines one free function. A class member gets the label `Method`, not `Function`. Python and Ruby come from grammar crates. C++ comes from the submodule.
2. The script isolates git as `tests/common/mod.rs` does: `GIT_CONFIG_GLOBAL=/dev/null`, `GIT_CONFIG_NOSYSTEM=1`, author and committer set by environment variables, and `-c commit.gpgsign=false`. Runners have no git identity, and a laptop can sign commits.
3. `giraph index <path>` must print exactly one node of the label `Function` for each file, and the header line must name the engine `giraph <version>`.
4. The script checks the architecture of the binary with `file`, the highest `GLIBC_x.y` symbol version (Linux), and the `minos` field (macOS) against `floors.sh`. It checks that the license files are not empty. It allows only system libraries as dynamic dependencies: `libc`, `libm`, `libgcc_s`, `libstdc++`, `libdl`, `libpthread`, `librt`, and the loader on Linux, and the paths `/usr/lib/` and `/System/` on macOS. A library from Homebrew or another non-base package would pass on the runner and fail on the machine of a user.

What the run-time check proves. A missing vendored grammar breaks the build: a link error, or the panic at `build.rs`. The run-time check catches a different failure: a grammar plugin that is missing from the registry (the `linkme` slice). `tree.rs` then drops the file without an error, and no `Function` node appears. A non-empty output proves nothing, because the codec writes a header line always.

Both packages build on a runner of their own architecture, so the smoke test runs every package.

### D9. Package contents

The archive `giraph-<version>-<triple>.tar.gz` holds one directory `giraph-<version>-<triple>/` with these files:
- `giraph`, the binary;
- `THIRD_PARTY_NOTICES`, the file of the repository;
- `THIRD_PARTY_LICENSES.md`, generated at package time by `cargo about generate` for the exact dependency graph of the build;
- `LICENSE`, only when the repository has that file.

`THIRD_PARTY_NOTICES` covers the ported code and the grammars. It names none of the 240 crates in the dependency graph. The MIT, BSD, and Apache-2.0 licenses of those crates require their notices in a binary distribution. `cargo about` fails when a crate has a license that `about.toml` does not accept, so a new copyleft dependency stops the build. Tools: `cargo-about` at a pinned version, installed with `cargo install --locked` in the build jobs only. The repository has no `LICENSE` file, although `Cargo.toml` declares MIT. `package.sh` adds `LICENSE` when the file exists and does not invent it.

Portable archive rules (`package.sh` runs on both macOS and Linux):
- `shasum -a 256` writes the checksum, with the base name only. The macOS image has no `sha256sum`. Both tools print the same line format.
- `COPYFILE_DISABLE=1` and `--no-mac-metadata` keep `._*` entries and extended attributes out of the macOS archive.
- The archive sets owner and group to 0, numeric, and modes to 0755 (binary) and 0644 (text). "Same result on a laptop" means the same layout, not the same bytes.

A file `<archive>.sha256` sits next to each archive. The `publish` job also attaches one `SHA256SUMS` file that lists all archives. A user who downloads one archive runs `sha256sum -c --ignore-missing SHA256SUMS`.

### D10. Model check

The job graph inside one run is a static DAG with no shared state, so it needs no model. The protocol across runs does (D7). `design.tla` models one tag name, two commits, push runs and dry runs, re-runs that keep the original commit, a one-place pending queue per concurrency group (as GitHub has it), the release slot with its notes marker, and the human actions (push, delete, publish). It splits the publish job into the API calls that it makes, so other actions can come between two calls. TLC checked the main configuration `design.cfg` (637,415 distinct states, no error).

The main configuration passes these properties:
- no release without a passing check, ci, and build;
- at most one release object for the tag;
- when the marker is set, both archives exist and come from the commit in the marker;
- a published release has a complete set of archives, has the commit of the tag, and never changes;
- a dry run never writes the release;
- liveness: a push on a stable tag leaves a complete release (unless a gate job fails or the tag moves), and a dry run reaches `build` (unless a gate job fails).

Each guard has a configuration `m-*.cfg` that removes it. TLC reports a violation for each of them:

| Configuration | Guard removed | Violated property |
|---|---|---|
| `m-noG1` | G1 | a dry run on a tag ref publishes |
| `m-noG2` | G2 | an old run writes a draft for a moved tag, and nothing replaces it |
| `m-noG3` | G3 | a second draft appears |
| `m-noG4` | G4 | two runs create two drafts |
| `m-nomarker`, `m-nomarker-pub` | G5 | a person publishes an empty release |
| `m-noimmutable`, `m-noimmutable-tag` | G6 | a run writes to a published release, or the tag moves after publication |
| `m-nohumancheck` | the human check | a person publishes a draft without the marker |
| `m-checkskipsdispatch` | Rule 1 | the dry run does nothing |
| `m-ghpending`, `m-ghpending-safety`, `m-ghpending-owngroup` | one-place queue | a pending push run is cancelled and no release appears |

The configurations `m-ghpending-fix` and `m-ghpending-fix-safety` add G4 (the event in the key) and Rule 2. TLC finds no error in them. The log is `design.tlc.log`.

What the model does not cover: whether the release list returns drafts (task 5.6 reads it from the GitHub documentation), the exact shape of `upload_url`, and whether the plan of the repository offers immutable releases.

### D11. Toolchain pin

The repository adds `rust-toolchain.toml` with an exact `channel` (`1.99.1`) and the components `rustfmt` and `clippy`, and sets `rust-version` in `[workspace.package]`. The runner images carry different Rust versions today (1.99.1 on Ubuntu, 1.99.0 on macOS), and an image update brings new `clippy` lints. With `-D warnings`, an unpinned compiler breaks CI on unchanged code, and a patch tag on an old commit can fail its own gate. The `rustup` of each image installs the pinned version on demand. Someone must raise the pin by hand. The file also applies to every developer who uses `rustup`, so the final report names it.

### D12. Runner resources and the stability gate

- **Disk.** Both runners have 14 GB of disk. The workspace has 43 integration-test binaries, and each links all grammars. Debug binaries on a developer machine are 175 MB to 197 MB each. `ci.yml` sets `CARGO_PROFILE_DEV_DEBUG=line-tables-only` and `CARGO_INCREMENTAL=0`. Task 5.4 records `du -sh target`.
- **Cache.** `Swatinem/rust-cache` is used in `ci.yml` only, with `cache-workspace-crates: true` (the build script of `gg-extract` recompiles the vendored grammars otherwise) and `save-if` set to the `main` branch. In a called workflow `github.ref` is the tag, so a tag run would save a cache that nothing reads. The release build jobs use no cache: shipped binaries come from clean builds, and no cache can poison them.
- **Stability gate.** One full-suite run in four failed on a developer machine (`cf0a9df`). With a failure chance of 0.25 on each of two runners, both pass in 56% of the runs. The gate goes live only when the full suite passes ten times in a row in a Linux container limited to two CPUs (task 5.4). If it does not, the timing tests get a process-wide lock, as `tests/budgets.rs` has, or wider deadlines. The workflows have no automatic retry.

## Risks

- **Flaky timing tests on shared runners.** See D12. Mitigation: the entry condition of task 5.4, and a manual re-run.
- **No code signing.** An archive that a browser downloads on macOS gets the quarantine flag, and Gatekeeper blocks the unsigned binary until the user removes the flag. `curl` downloads do not set the flag. Notarization needs an Apple developer account and is out of scope.
- **Package size.** An old unstripped release build is 166 MB. Task 5.3 measures the stripped binary and the archive.
- **The first real run happens on GitHub.** `actionlint` checks syntax only, and the repository has no remote. The dry run (D7) is the first integration test. Expect fixes after it.

- **Immutable releases are a repository setting.** The workflow cannot turn them on or check them. A repository without the setting keeps two race windows (G6). The plan of the repository must offer the setting.
- **No full queue.** GitHub keeps one pending run for each concurrency group (G4). A burst of tag pushes can cancel pending runs. Rule 2 tells the person how to recover.

## Open questions

- Q1. Does the user want draft releases (default: yes) or direct publication?
- Q2. What is the GitHub owner, and is `giraph-grammars` private? The answer fixes the `GRAMMARS_TOKEN` need.
- Q3. Which license text goes in the repository as `LICENSE`?
- Q4. Is the macOS floor 14.0 right (default: yes)?
