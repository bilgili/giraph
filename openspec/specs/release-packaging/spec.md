# release-packaging Specification

## Purpose
This specification defines how the release pipeline on the self-hosted GitLab builds, tests, and publishes the giraph packages. The pipeline makes one package for each release target and publishes them as a GitLab release. It also makes one Python wheel for each of the three targets, and publishes the wheels to the PyPI registry of the project.
## Requirements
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

### Requirement: Version gate
The release pipeline SHALL start for a push of a tag that matches `v<major>.<minor>.<patch>` with an optional suffix `-<identifier>`, for a push to the default branch, and for a pipeline that a person starts by hand. A tag push SHALL NOT start any pipeline outside GitLab. A job SHALL validate the tag against the full semantic version expression, without build metadata. For a tag push, it SHALL fail before any build when the tag without its leading `v` differs from the version of the `giraph` package. It SHALL read that version from `cargo metadata --locked`. It SHALL check the tag whenever the pipeline has a tag, also for a manual run on a tag ref. For a push to the default branch and for a manual run on a branch, it SHALL check and compare no tag. It SHALL mark a release as a pre-release when the tag has a suffix.

#### Scenario: Matching tag
- **WHEN** the version is `0.1.0` and a person pushes the tag `v0.1.0`
- **THEN** the version check passes and the gate and the builds start

#### Scenario: Mismatched tag
- **WHEN** the version is `0.1.0` and a person pushes the tag `v0.2.0`
- **THEN** the pipeline fails at the version check and no build starts

#### Scenario: Malformed tag
- **WHEN** a person pushes the tag `v1.2.3-rc.1+meta`
- **THEN** the pipeline fails at the version check

#### Scenario: Pre-release tag
- **WHEN** the version is `0.2.0-rc.1` and a person pushes the tag `v0.2.0-rc.1`
- **THEN** the release carries the name `v0.2.0-rc.1 (pre-release)`

#### Scenario: Manual run
- **WHEN** a person starts the release pipeline by hand
- **THEN** the version check runs and passes without a tag check, and the later jobs run, except the publish job

#### Scenario: Push to the default branch
- **WHEN** a person pushes a commit to the default branch
- **THEN** the version check runs and passes without a tag check
- **AND** the later jobs run, except the publish job

### Requirement: Continuous integration gate
The GitLab pipeline in `.gitlab-ci.yml` SHALL be the continuous integration gate. It SHALL run for each push to the default branch, for each tag push, and for each pipeline that a person starts by hand. It SHALL check formatting with `cargo fmt --check`, run `cargo clippy` over all targets with warnings denied for the host target and for `x86_64-pc-windows-msvc`, run `cargo test --workspace --no-fail-fast` on Linux and on macOS, run the unit tests of the `giraph` library for `x86_64-pc-windows-msvc` under Wine, and lint and test the release scripts. The release jobs SHALL run this same gate, from one definition, before any build. Every job SHALL set a timeout. The pipeline SHALL NOT retry a failed test automatically. The gate SHALL run after the merge and not before it: a push to another branch and a merge request SHALL NOT start a pipeline, because the macOS jobs need a protected ref. The GitHub workflows, the `ubuntu-24.04` and `macos-26` runner names, and the disk-space and toolset-deletion steps no longer exist and are outside this requirement.

#### Scenario: Clippy warning
- **WHEN** a push to the default branch adds a `clippy` warning
- **THEN** the clippy job fails

#### Scenario: Formatting
- **WHEN** a push to the default branch adds an unformatted file
- **THEN** the format job fails

#### Scenario: Release needs the gate
- **WHEN** the test job fails on one runner during a tag pipeline
- **THEN** no package is built and no release is created

#### Scenario: Gate without publication
- **WHEN** a person pushes a commit to the default branch
- **THEN** the gate and the three builds run
- **AND** no release is created

#### Scenario: Unix-only call
- **WHEN** a commit adds a call to `libc` outside the module `platform`
- **THEN** the Windows clippy job fails and no build starts

#### Scenario: Windows library test fails
- **WHEN** a unit test of the `giraph` library fails under Wine
- **THEN** the Wine test job fails and no build starts

### Requirement: Grammar submodule checkout
Every job that compiles the workspace SHALL check out the submodule `third_party/grammars`. The checkout SHALL use the job token of the pipeline. The job token allowlist of `root/giraph-grammars` SHALL list `root/giraph`. A job SHALL fail with a message that names the submodule and the job token allowlist when `third_party/grammars/MANIFEST.md` is absent after the checkout. The project SHALL NOT store a token for the grammar checkout.

#### Scenario: Submodule missing
- **WHEN** the job token cannot read the grammar project
- **THEN** the job fails at the check step with a message that names the submodule and the allowlist

#### Scenario: Allowlist set
- **WHEN** the allowlist of `root/giraph-grammars` lists `root/giraph`
- **THEN** the checkout of the submodule succeeds with the job token and without any stored secret

### Requirement: Package smoke test
Before a package can enter a release, a job SHALL extract the archive into a new directory and SHALL test the extracted executable. For the Linux and macOS packages, the test SHALL run the executable on a throw-away git repository. The git configuration of that run SHALL NOT read the user or system configuration. The repository SHALL hold one Python, one C++, and one Ruby file, each with one free function. `giraph index` SHALL print exactly one node of the label `Function` for each file, and a header line that names the engine `giraph <version>` with the version of the package. The extracted executable SHALL print `giraph <version>` for `--version`, with the version in the name of the archive. The test SHALL also check that the license files are not empty, that the Linux binary needs only the system libraries `libc`, `libm`, `libgcc_s`, `libstdc++`, `libdl`, `libpthread`, `librt`, and the dynamic loader, and that the macOS binary needs only libraries under `/usr/lib/` and `/System/`. For the Windows package, the test SHALL check that `giraph.exe` is a PE32+ x86-64 file, and SHALL read its import table and fail when the table names a DLL of `WINDOWS_FORBIDDEN_IMPORTS` in `floors.sh`. It SHALL run `giraph.exe --version` under Wine. It SHALL NOT run `giraph index`, because Wine has no Git for Windows. The job SHALL upload the archive only after this test passes.

#### Scenario: Plugin missing from the binary
- **WHEN** a build leaves the C++ plugin out of the registry and `giraph index` prints no `Function` node for the C++ file
- **THEN** the smoke test fails and the publish job does not run

#### Scenario: Wrong version in the archive name
- **WHEN** the engine in the header differs from the version in the archive name
- **THEN** the smoke test fails

#### Scenario: Wrong version from the flag
- **WHEN** `giraph --version` of the extracted binary prints another version than the one in the archive name
- **THEN** the smoke test fails

#### Scenario: Windows package checked under Wine
- **WHEN** the smoke test runs on the Windows archive
- **THEN** it checks the PE32+ x86-64 header and the import table of `giraph.exe`
- **AND** it runs `giraph.exe --version` under Wine and compares the output with the version in the archive name
- **AND** it runs no `giraph index`

#### Scenario: Forbidden import
- **WHEN** the import table of `giraph.exe` names `vcruntime140.dll`
- **THEN** the smoke test fails and the publish job does not run

### Requirement: Release publication
The publish job SHALL run only when the pipeline source is `push`, the variable `CI_COMMIT_TAG` is set, and the variable `CI_COMMIT_REF_PROTECTED` is `true`, and only after the version check and all three builds succeeded. It SHALL run on the Linux image of the other Linux jobs, in the resource group `release`, so that the publish jobs of all tags run one at a time and none cancels another. The job SHALL only call `ci/scripts/publish.sh`, and that script SHALL be the only code that writes to GitLab. The script SHALL take the distribution directory and the path of `CHANGELOG.md` as arguments. It SHALL read `CI_API_V4_URL`, `CI_PROJECT_ID`, `CI_JOB_TOKEN`, `CI_COMMIT_TAG`, `VERSION`, and `PRERELEASE`. It SHALL take the run commit from `git rev-parse HEAD` and SHALL NOT take it from `CI_COMMIT_SHA`. It SHALL read no secret other than the job token, SHALL have no variable that replaces the token header, and SHALL pass the token to `curl` on standard input and never in the arguments.

The script SHALL run these steps in this order and SHALL stop at the first failure.
1. Check the inputs without a network call. The tag name SHALL equal `v` plus `VERSION`. The script SHALL take the list of the targets from `ci/scripts/wheel.py triples` and SHALL keep no list of its own. The directory SHALL hold exactly the three archives, their checksum files, and the three wheels whose names `ci/scripts/wheel.py name` gives for `VERSION` and each target of that list. The three wheels are the wheel of `x86_64-unknown-linux-gnu`, the wheel of `aarch64-apple-darwin`, and the wheel of `x86_64-pc-windows-msvc`. Every checksum SHALL verify and SHALL name its own archive. `CHANGELOG.md` SHALL hold a section whose heading starts with `## [VERSION]` and that holds at least one line before the next line that starts with `## `. A tag with a suffix SHALL need its own section. The script SHALL build `SHA256SUMS` in a temporary directory and SHALL NOT change the input directory.
2. Read the tag. The commit of the tag SHALL equal the run commit.
3. Read the release of the tag. The status 404 SHALL mean that no release exists. The status 200 SHALL mean that a release exists: when the commit of the release equals the run commit and the first line of its notes names the run commit, the script SHALL read the simple index, and SHALL end with success and write nothing only when the index holds all three wheels with the SHA-256 digests of the run and the wheel check passes; otherwise it SHALL fail and SHALL write nothing. Any other status SHALL fail without a write.
3b. Read the simple index of the PyPI package `giraph` in the PyPI registry of the project and apply the wheel check. When the check fails, the script SHALL fail before any write, with a message that names the file and tells the person to delete that version of the PyPI package.
4. Upload the seven files to the generic package registry of the project.
4b. Upload each of the three wheels that the index of step 3b does not hold, with the fields `name`, `version`, `filetype`, `pyversion`, `metadata_version`, `sha256_digest`, and `md5_digest`. Only the status 201 SHALL pass.
4c. Read the simple index again. The script SHALL fail before step 5 unless the index holds all three wheels with the digests of the run and the wheel check passes.
5. Read the tag again. The commit of the tag SHALL equal the run commit.
6. Create the release, with the notes `built from <commit>`, an empty line, and the section of `CHANGELOG.md`. The request SHALL NOT hold a `ref`. It SHALL hold seven links of the type `package`, one for each file. The script SHALL build the request body with `jq --arg`. A tag with a suffix SHALL get the release name `<tag> (pre-release)`.
7. Compare the commit in the answer with the run commit. When they differ, the script SHALL fail and SHALL tell the person to delete the release, to delete the tag, and to push the tag again. On the status 409 the script SHALL run the read of step 3 once more and SHALL apply the same rule.

A read of the simple index SHALL give an empty list for the status 404 and for the status 302, and the script SHALL NOT follow a redirect. The status 200 SHALL give the file names and digests of the links. Any other status SHALL fail. The wheel check SHALL pass when no link whose name starts with `giraph-<pep440>-` or `giraph-<pep440>.` names a file other than the three wheels, and every link to a wheel has the digest of the run. The script SHALL NOT read the other links. The reads of step 3, step 3b, and step 4c and the uploads of step 4b SHALL authenticate with the user `gitlab-ci-token` and the job token, and the script SHALL pass both to `curl` on standard input. The re-read after the status 409 SHALL apply the rule of step 3, with the wheel check. When the wheel check fails at step 3, the message SHALL say that the release is unchanged, and SHALL NOT tell the person to delete only the PyPI version.

The script SHALL NOT update a release and SHALL NOT delete a release. The release is the last write, so a failed upload leaves files and no release, and a re-run uploads the files again. A green job means that the registry held all three wheels of its run, with their digests, at the end of the job. A manual run of the pipeline, also on a tag, SHALL build and test every package and SHALL NOT create or change a release. The documentation SHALL tell the person that a release of GitLab is not immutable.

#### Scenario: First publication
- **WHEN** a protected tag pipeline reaches the publish job and no release exists for the tag
- **THEN** the script reads the simple index, uploads seven files, uploads three wheels, and then creates one release
- **AND** the request holds seven links of the type `package` and no `ref`
- **AND** the notes hold the text of the changelog section for the version, also when it holds quotes

#### Scenario: One build fails
- **WHEN** the build for `aarch64-apple-darwin` or for `x86_64-pc-windows-msvc` fails
- **THEN** the publish job does not run

#### Scenario: Dry run
- **WHEN** a person starts the release pipeline by hand
- **THEN** the packages upload as job artifacts and no release exists afterwards

#### Scenario: Dry run on a tag ref
- **WHEN** a person starts the release pipeline by hand and selects a tag as the ref
- **THEN** the publish job does not run

#### Scenario: Unprotected tag
- **WHEN** a person pushes a tag that no protected-tag rule covers
- **THEN** the publish job does not run

#### Scenario: Re-run on the same commit
- **WHEN** a release for the tag exists, its commit equals the run commit, and the first line of its notes names the run commit
- **THEN** the script ends with success and makes no write request

#### Scenario: Same commit and other first line
- **WHEN** a release for the tag exists, its commit equals the run commit, and the first line of its notes names another commit
- **THEN** the script fails and makes no write request

#### Scenario: Release with another commit
- **WHEN** a release for the tag exists and its commit differs from the run commit
- **THEN** the script fails and makes no write request

#### Scenario: Moved tag before the uploads
- **WHEN** a person moves the tag to another commit before the script reads it
- **THEN** the script fails before any write

#### Scenario: Moved tag after the uploads
- **WHEN** a person moves the tag to another commit between the uploads and the create request
- **THEN** the script fails and does not create a release

#### Scenario: Create answer with another commit
- **WHEN** the answer of the create request holds another commit than the run commit
- **THEN** the script fails with a message that tells the person to delete the release and the tag, and to push the tag again

#### Scenario: Annotated tag
- **WHEN** the tag is an annotated tag, so the tag object differs from the commit
- **THEN** the script compares the commit of the tag with the run commit and succeeds

#### Scenario: Read of the release fails
- **WHEN** the read of the release answers 403 or 500
- **THEN** the script fails and makes no write request
- **AND** the script does not treat the error as "no release"

#### Scenario: Create answers 409
- **WHEN** the create request answers 409
- **THEN** the script reads the release once more and applies the rule of step 3

#### Scenario: Re-run after a partial upload
- **WHEN** an earlier run uploaded some files and failed before the create request, and the job runs again
- **THEN** the script uploads all seven files again and creates the release

#### Scenario: Duplicate upload refused
- **WHEN** an upload answers 400 because the registry does not allow duplicate package files
- **THEN** the script fails and reports the status

#### Scenario: Wrong tag name
- **WHEN** the tag name differs from `v` plus `VERSION`
- **THEN** the script fails before any request to the API

#### Scenario: Unexpected file
- **WHEN** the distribution directory holds a file other than the three archives, their checksum files, and the three wheels, or a wheel is missing
- **THEN** the script fails before any request to the API

#### Scenario: Checksum mismatch
- **WHEN** an archive does not match its checksum file, or a checksum file names another archive
- **THEN** the script fails before any request to the API

#### Scenario: Missing changelog section
- **WHEN** `CHANGELOG.md` holds no section for the version
- **THEN** the script fails before any request to the API

#### Scenario: Input directory unchanged
- **WHEN** the script ends, with success or with failure
- **THEN** the distribution directory holds the same files as before
- **AND** the token does not appear in the arguments of `curl`

#### Scenario: Pre-release name
- **WHEN** the tag is `v0.2.0-rc.1` and its changelog section exists
- **THEN** the release gets the name `v0.2.0-rc.1 (pre-release)`

#### Scenario: Missing Windows wheel
- **WHEN** the distribution directory holds the two wheels of `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin` and no wheel of `x86_64-pc-windows-msvc`
- **THEN** the script fails before any request to the API

#### Scenario: Windows wheel missing from the registry
- **WHEN** the registry holds the wheels of `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin` with the digests of the run, and holds no Windows wheel
- **THEN** the script uploads the Windows wheel
- **AND** the script reads the index again and creates a release only when the index holds all three wheels

#### Scenario: Wheels already uploaded
- **WHEN** the registry holds all three wheels with the digests of the run, and no release exists
- **THEN** the script uploads no wheel and creates the release

#### Scenario: Wheel with another digest
- **WHEN** the registry holds a wheel of the same file name with another digest
- **THEN** the script fails before any write
- **AND** the message tells the person to delete that version of the PyPI package `giraph`

#### Scenario: Request forwarding
- **WHEN** the simple index answers 302 to public PyPI
- **THEN** the script does not follow the redirect and uploads the wheel

#### Scenario: Index read fails
- **WHEN** the read of the simple index answers 500
- **THEN** the script fails before any write

#### Scenario: Foreign file of the version
- **WHEN** the registry holds a file of the version of the run that is not one of the three wheels
- **THEN** the script fails before any write

#### Scenario: Wheel deleted during the run
- **WHEN** a person deletes the PyPI version after the wheel uploads and before step 5
- **THEN** the script fails at step 4c and does not create a release

#### Scenario: Release without wheels
- **WHEN** a release exists for the run commit with the right first line, and the registry does not hold all three wheels of the run
- **THEN** the script fails and makes no write request

### Requirement: Self-hosted release pipeline
The file `.gitlab-ci.yml` SHALL define the release pipeline on the self-hosted GitLab. It SHALL run the version check, a gate, one build for each target with its smoke test, and the publish job, in this order. The pipeline SHALL run for a tag push, for a push to the default branch, and for a pipeline that a person starts by hand. The publish job SHALL NOT run for a push to the default branch or for a pipeline that a person starts. The gate is the gate of the requirement "Continuous integration gate". No build SHALL start before the gate succeeds. The jobs SHALL call `ci/scripts/package.sh`, `ci/scripts/smoke.sh`, `ci/scripts/wheel.py`, `ci/scripts/smoke-wheel.sh`, and `ci/scripts/publish.sh` and SHALL NOT copy their logic. The Linux build job, the macOS build job, and the Windows build job SHALL each call `wheel.py build` and `smoke-wheel.sh`. The Windows build job SHALL use the pinned `uv` of the Linux jobs. The `scripts` job SHALL also use that pinned `uv`. The version job SHALL run `ci/scripts/wheel.py pep440` on the version and SHALL fail when the version has no PEP 440 form. The Linux jobs SHALL run in an `ubuntu:24.04` image that the file pins by digest. The Windows jobs SHALL run in a `messense/cargo-xwin` image that the file pins by digest. The macOS jobs SHALL run only on a runner that takes jobs with its tag on protected refs of this project. Each build SHALL start from a fresh clone and an empty target directory. Every job that compiles the workspace SHALL check out `third_party/grammars`, and SHALL fail with a message that names the submodule and the job token allowlist when `third_party/grammars/MANIFEST.md` is absent. Every job SHALL set a timeout, and no job SHALL retry a failed script automatically.

The pipeline SHALL use no external secret store and no GitHub token. The file SHALL NOT include any file from another project. The job token is the only credential of the publish job. The file SHALL pin each download of `uv` to a version and SHALL check its SHA-256 digest, and `ci/scripts/check-pins.sh` SHALL fail when it does not. The job token of every job in a pipeline acts as the person who pushed the tag, and it can call the releases API and the package API of this project. The project accepts this risk, because a person who can push a protected tag already owns the build scripts and the tests. The project setting "Minimum role to use pipeline variables" SHALL be "No one allowed", so that a pipeline variable cannot replace `CI_API_V4_URL` and send the job token to another host. The publish job SHALL derive the run commit from its checkout.

#### Scenario: Gate fails
- **WHEN** `cargo test` fails on the macOS runner in a tag pipeline
- **THEN** no build starts and the publish job does not run

#### Scenario: Linux floor
- **WHEN** the Linux build finishes
- **THEN** the smoke test passes the glibc floor of `floors.sh`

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

#### Scenario: Pipeline variables closed
- **WHEN** a person with the role Developer starts a pipeline and sets the variable `CI_API_V4_URL`
- **THEN** the project refuses the variable

#### Scenario: Windows build job writes the wheel
- **WHEN** the Windows build job finishes with success
- **THEN** the job has called `wheel.py build` and `smoke-wheel.sh` on its archive
- **AND** the artifacts of the job hold the Windows wheel

#### Scenario: Version without a PEP 440 form
- **WHEN** the version of the `giraph` package is `1.1.0-dev.1`
- **THEN** the version job fails and no build starts

### Requirement: Python wheels
The Linux build job, the macOS build job, and the Windows build job SHALL each write one Python wheel from the archive with `ci/scripts/wheel.py build`, after the smoke test of the archive passes. `wheel.py` SHALL be the only owner of the wheel targets, of their platform tags, and of the binary path in the wheel. `wheel.py triples` SHALL print the wheel targets, one for each line. `wheel.py` SHALL fail for every target other than `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin`, and `x86_64-pc-windows-msvc`. The wheel SHALL hold the binary of the archive byte for byte at `giraph-<pep440>.data/scripts/<binary>` with the mode 0755, where `<binary>` is `giraph.exe` for `x86_64-pc-windows-msvc` and `giraph` for the other targets, the files `METADATA`, `WHEEL`, and `RECORD`, and the license files of the archive under `giraph-<pep440>.dist-info/licenses/`. `METADATA` SHALL use the metadata version 2.4, the name `giraph`, the PEP 440 version, `License-Expression: MIT`, and one `License-File` line for each license file. The wheel SHALL hold no Python code. The wheel name SHALL be `giraph-<pep440>-py3-none-<platform>.whl`. The platform SHALL be `manylinux_<GLIBC_MAX>_x86_64` for `x86_64-unknown-linux-gnu` and `macosx_<MACOS_MIN>_arm64` for `aarch64-apple-darwin`, with the values of `floors.sh` and `_` in place of `.`. The platform SHALL be `win_amd64` for `x86_64-pc-windows-msvc`. `wheel.py` SHALL take the version from the archive name and SHALL take neither the version nor the platform as an argument of `build`. The PEP 440 version SHALL be `X.Y.Z` for the version `X.Y.Z`, and `X.Y.ZaN`, `X.Y.ZbN`, or `X.Y.ZrcN` for the suffix `-alpha.N`, `-beta.N`, or `-rc.N`. Any other version SHALL fail. Two builds from one archive SHALL give the same bytes. `wheel.py` SHALL use the Python standard library only.

#### Scenario: Wheel names
- **WHEN** the version is `1.2.0` and the floors are `GLIBC_MAX=2.39` and `MACOS_MIN=14.0`
- **THEN** the Linux wheel is `giraph-1.2.0-py3-none-manylinux_2_39_x86_64.whl` and the macOS wheel is `giraph-1.2.0-py3-none-macosx_14_0_arm64.whl`
- **AND** the Windows wheel is `giraph-1.2.0-py3-none-win_amd64.whl`

#### Scenario: Release candidate
- **WHEN** the version is `1.2.0-rc.1`
- **THEN** the wheel version is `1.2.0rc1`

#### Scenario: Same binary
- **WHEN** a person extracts the binary from the wheel and from the archive of one build
- **THEN** both files have the same bytes

#### Scenario: Unexpected archive entry
- **WHEN** the archive holds an entry other than the binary and the license files
- **THEN** `wheel.py build` fails and writes no wheel

#### Scenario: Windows wheel name
- **WHEN** the version is `1.2.0` and a person runs `wheel.py name` for the target `x86_64-pc-windows-msvc`
- **THEN** `wheel.py` prints `giraph-1.2.0-py3-none-win_amd64.whl`

#### Scenario: Windows wheel content
- **WHEN** `wheel.py build` reads the Windows archive of the version `1.2.0`
- **THEN** the wheel holds `giraph-1.2.0.data/scripts/giraph.exe` with the same bytes as `giraph.exe` of the archive
- **AND** the wheel holds no Python code

#### Scenario: Wheel targets
- **WHEN** a person runs `wheel.py triples`
- **THEN** `wheel.py` prints `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin`, and `x86_64-pc-windows-msvc`, one for each line

#### Scenario: Unknown target
- **WHEN** a person runs `wheel.py name` or `wheel.py build` for the target `aarch64-pc-windows-msvc`
- **THEN** `wheel.py` fails and writes no wheel

### Requirement: Wheel smoke test
Before a wheel can enter the registry, the Linux build job, the macOS build job, and the Windows build job SHALL run `ci/scripts/smoke-wheel.sh` on the wheel and its archive. For every wheel, the script SHALL install the wheel with `uv tool install --offline --no-index --find-links <directory of the wheel> giraph==<pep440>`, into empty directories for the tools, the binaries, the cache, and `HOME`, with `UV_NO_CONFIG=1` and no other `UV_` variable. For the Windows wheel, the command SHALL also hold `--python-platform x86_64-pc-windows-msvc`. The script SHALL check that the bin directory of the tools holds the binary of the target, and that the real file of that entry has the same bytes as the binary of the archive. For the Linux wheel and the macOS wheel, the script SHALL check that the real file is executable, and that the installed `giraph --version` prints `giraph <version>` with the version of the archive name. For the Windows wheel, the script SHALL check that the receipt of the tool holds the entry point `giraph.exe`, and SHALL NOT run the installed `giraph.exe`. The archive smoke test runs the same bytes under Wine. The job SHALL upload the wheel as an artifact only after this test passes. The `scripts` job SHALL run `ci/scripts/test_wheel.py`.

#### Scenario: Wrong platform tag
- **WHEN** a wheel has a platform tag that the runner does not support
- **THEN** the install fails and the build job fails

#### Scenario: Windows wheel smoke test
- **WHEN** the Windows build job runs `smoke-wheel.sh` on the Windows wheel and the Windows archive
- **THEN** uv installs the wheel as a tool for the platform `x86_64-pc-windows-msvc`
- **AND** the bin directory of the tools holds `giraph.exe`, whose real file has the same bytes as `giraph.exe` of the archive
- **AND** the receipt of the tool holds the entry point `giraph.exe`

#### Scenario: Wheel refused for another platform
- **WHEN** `test_wheel.py` runs with `uv` on `PATH`, and installs the Windows wheel with `--python-platform x86_64-unknown-linux-gnu`
- **THEN** uv refuses the wheel, and the bin directory of the tools holds no file

#### Scenario: Wrong Windows platform tag
- **WHEN** the Windows wheel has a platform tag that `x86_64-pc-windows-msvc` does not support, for example `win32` or `win_arm64`
- **THEN** uv refuses the wheel for the platform `x86_64-pc-windows-msvc` and the build job fails

#### Scenario: Binary not executable
- **WHEN** the installed Linux or macOS `giraph` cannot run
- **THEN** the wheel smoke test fails

### Requirement: Install documentation
The documentation SHALL give the install command `uv tool install giraph --default-index giraph=<simple index URL of root/giraph>`, with the credentials in `UV_INDEX_GIRAPH_USERNAME` and `UV_INDEX_GIRAPH_PASSWORD`. It SHALL NOT give a command that uses `--index` for this registry, and SHALL NOT give a bare `uvx giraph`. It SHALL tell the person to run `giraph install`, `giraph init`, and `giraph watch` only from a `uv tool install`, because the hooks keep the path of the binary. It SHALL name a deploy token with the scope `read_package_registry` as the preferred credential. It SHALL show the same `uv tool install` command for Windows, from the wheel `win_amd64`. It SHALL keep the install from the Windows archive as a second way, and SHALL NOT say that Windows has no wheel. For Windows, the documentation SHALL also give these items:
- The PowerShell form of the two credential variables, for example `$env:UV_INDEX_GIRAPH_USERNAME = "<user>"`.
- The command `uv tool update-shell`, which puts the bin directory of the tools on `PATH`.
- The first version with a Windows wheel. uv on Windows finds no wheel for an older version.
- A note for Windows on ARM64: a person with an ARM64 Python gets no wheel, and must use an x86_64 Python or the archive.
- A note that `uv tool upgrade giraph` fails while `giraph watch` or the query server runs, because Windows locks a running exe. The person stops both before the upgrade.

The setup documentation SHALL require that PyPI request forwarding is off for the instance and for the namespace of the project.

#### Scenario: Default index only
- **WHEN** a person follows the install documentation without credentials
- **THEN** uv fails with 401 and reads no other index

#### Scenario: Windows install
- **WHEN** a person reads the install documentation for Windows
- **THEN** the documentation shows the command `uv tool install giraph --default-index giraph=<simple index URL of root/giraph>`
- **AND** the documentation shows the credential variables in PowerShell form, `uv tool update-shell`, the first version with a Windows wheel, and the ARM64 note
- **AND** the documentation tells the person to stop `giraph watch` and the query server before `uv tool upgrade giraph`
- **AND** the documentation does not say that Windows has no wheel

