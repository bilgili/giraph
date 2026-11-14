## MODIFIED Requirements

### Requirement: Release targets
A release SHALL contain one package for each of these targets: `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin`, and `x86_64-pc-windows-msvc`. The Linux package SHALL build on Ubuntu 24.04. The macOS package SHALL build on macOS 26. The Linux and macOS packages SHALL build on a runner of their own architecture. The Windows package SHALL build on the Linux runner with `cargo-xwin` in an image that `.gitlab-ci.yml` pins by digest. A release SHALL NOT contain a Linux `aarch64` package, a macOS `x86_64` package, or a Windows `aarch64` package.

#### Scenario: Three packages
- **WHEN** a release finishes
- **THEN** it holds exactly three archives, one for each target of this requirement

#### Scenario: Missing Windows package
- **WHEN** the Windows build job produces no archive
- **THEN** the archive set check of the publish job fails and no release is created

### Requirement: Package contents and names
Each package SHALL be a gzip tar archive named `giraph-<version>-<target>.tar.gz`. It SHALL hold one top-level directory `giraph-<version>-<target>/` with the executable, the file `THIRD_PARTY_NOTICES`, and the file `THIRD_PARTY_LICENSES.md`. The executable SHALL be `giraph` for the Linux and macOS targets and `giraph.exe` for the Windows target. The second file SHALL list the license of every crate in the dependency graph of the build. It SHALL also hold `LICENSE` when the repository has that file. The archive SHALL NOT hold macOS metadata entries. Each archive SHALL have a checksum file `<archive>.sha256` in the format of `sha256sum`. The release SHALL also hold one file `SHA256SUMS` that lists every archive.

#### Scenario: Archive layout
- **WHEN** a person extracts `giraph-0.1.0-aarch64-apple-darwin.tar.gz`
- **THEN** the directory `giraph-0.1.0-aarch64-apple-darwin/` holds `giraph`, `THIRD_PARTY_NOTICES`, and `THIRD_PARTY_LICENSES.md`
- **AND** the archive holds no entry whose name starts with `._`

#### Scenario: Windows archive layout
- **WHEN** a person runs `tar -xzf giraph-0.1.0-x86_64-pc-windows-msvc.tar.gz` on Windows 10
- **THEN** the directory `giraph-0.1.0-x86_64-pc-windows-msvc\` holds `giraph.exe`, `THIRD_PARTY_NOTICES`, and `THIRD_PARTY_LICENSES.md`

#### Scenario: Checksum verifies
- **WHEN** a person runs `sha256sum -c --ignore-missing SHA256SUMS` in a directory with the downloaded archives
- **THEN** every downloaded archive passes

#### Scenario: Unaccepted license
- **WHEN** a dependency has a license that `about.toml` does not accept
- **THEN** the package build fails

### Requirement: Reproducible build inputs
The package build SHALL run `cargo build` with `--locked`, with the profile `release`, and with the default features of the `giraph` package. It SHALL NOT change the panic strategy and SHALL NOT strip symbol names. The compiler version SHALL come from `rust-toolchain.toml`, which names an exact version. The script `package.sh` SHALL derive the target triple from `CARGO_BUILD_TARGET` when the job sets it, else from `rustc`, and the version from `cargo metadata`, and SHALL take neither as an argument. The Windows build SHALL link the C runtime statically (`-C target-feature=+crt-static`), and SHALL pin the versions of the MSVC C runtime and the Windows SDK that `cargo-xwin` downloads.

#### Scenario: Stale lock file
- **WHEN** `Cargo.lock` does not match the manifests
- **THEN** the package build fails

#### Scenario: Panic strategy
- **WHEN** the package build finishes
- **THEN** the binary uses the panic strategy `unwind`, so the hook worker still catches panics

#### Scenario: Image update
- **WHEN** a runner image ships a newer Rust version
- **THEN** the jobs still use the version in `rust-toolchain.toml`

#### Scenario: Cross-build target
- **WHEN** the Windows job runs `package.sh` with `CARGO_BUILD_TARGET=x86_64-pc-windows-msvc` on a Linux host
- **THEN** the archive name holds `x86_64-pc-windows-msvc`

### Requirement: Platform floors
The macOS package SHALL set the deployment target `MACOSX_DEPLOYMENT_TARGET` to the macOS floor for both `rustc` and the C compiler, so the binary and every C object name the same minimum version. The Linux package SHALL NOT reference a `GLIBC` symbol version above the Linux floor. The Windows package SHALL NOT import a DLL of the Visual C++ runtime or of the universal C runtime (`vcruntime140.dll`, `msvcp140.dll`, `api-ms-win-crt-*`). One file in the repository SHALL hold all floors. The package script SHALL check, after the build, that a C object of the grammars and a C object of SQLite have the macOS floor in their `minos` field, and SHALL fail otherwise. The package smoke test SHALL check every floor.

#### Scenario: C objects follow the floor
- **WHEN** the macOS job builds the package on a runner whose SDK is newer than the floor
- **THEN** the field `minos` of the binary and of a C object in the build output both equal the floor

#### Scenario: Newer glibc
- **WHEN** a runner change makes the Linux binary reference a `GLIBC` symbol above the floor
- **THEN** the smoke test fails

#### Scenario: Dynamic C runtime
- **WHEN** a build change makes `giraph.exe` import `vcruntime140.dll`
- **THEN** the smoke test fails

### Requirement: Self-hosted release pipeline
The file `.gitlab-ci.yml` SHALL define the release pipeline on the self-hosted GitLab. It SHALL run the version check, a gate, one build for each target with its smoke test, and the publish job, in this order. The pipeline SHALL run for a tag push, for a push to the default branch, and for a pipeline that a person starts by hand. The publish job SHALL NOT run for a push to the default branch or for a pipeline that a person starts. The gate SHALL check formatting with `cargo fmt --check`, run `cargo clippy` over all targets with warnings denied for the host target and for `x86_64-pc-windows-msvc`, run `cargo test --workspace --no-fail-fast` on Linux and on macOS, run the unit tests of the `giraph` library for `x86_64-pc-windows-msvc` under Wine, and lint and test the release scripts. No build SHALL start before the gate succeeds. The jobs SHALL call `ci/scripts/package.sh`, `ci/scripts/smoke.sh`, and `ci/scripts/publish.sh` and SHALL NOT copy their logic. The Linux jobs SHALL run in an `ubuntu:24.04` image that the file pins by digest. The Windows jobs SHALL run in a `messense/cargo-xwin` image that the file pins by digest. The macOS jobs SHALL run only on a runner that takes jobs with its tag on protected refs of this project. Each build SHALL start from a fresh clone and an empty target directory. Every job that compiles the workspace SHALL check out `third_party/grammars`, and SHALL fail with a message that names the submodule and the job token allowlist when `third_party/grammars/MANIFEST.md` is absent. Every job SHALL set a timeout, and no job SHALL retry a failed script automatically.

The pipeline SHALL use no external secret store and no GitHub token. The file SHALL NOT include any file from another project. The job token is the only credential of the publish job. The job token of every job in a pipeline acts as the person who pushed the tag, and it can call the releases API and the package API of this project. The project accepts this risk, because a person who can push a protected tag already owns the build scripts and the tests. The project setting "Minimum role to use pipeline variables" SHALL be "No one allowed", so that a pipeline variable cannot replace `CI_API_V4_URL` and send the job token to another host. The publish job SHALL derive the run commit from its checkout.

#### Scenario: Gate fails
- **WHEN** `cargo test` fails on the macOS runner in a tag pipeline
- **THEN** no build starts and the publish job does not run

#### Scenario: Linux floor
- **WHEN** the Linux build finishes
- **THEN** the smoke test passes the glibc floor of `floors.sh`

#### Scenario: Unix-only call
- **WHEN** a commit adds a call to `libc` outside the module `platform`
- **THEN** the Windows clippy job fails and no build starts

#### Scenario: Unprotected ref
- **WHEN** a person starts a pipeline by hand on an unprotected branch
- **THEN** the macOS jobs stay pending and no job on the Mac runner runs

#### Scenario: Submodule not readable
- **WHEN** the job token of `root/giraph` cannot read `root/giraph-grammars`
- **THEN** the job fails at the check of the submodule with a message that names the allowlist

#### Scenario: Push to the default branch
- **WHEN** a person pushes a commit to the default branch
- **THEN** a pipeline starts with the same jobs as the dry run
- **AND** the publish job does not run

#### Scenario: No external credential
- **WHEN** a person reads `.gitlab-ci.yml`
- **THEN** the file holds no `include`, no GitHub token, and no variable for a token of the publish job
