## MODIFIED Requirements

### Requirement: Version gate
The GitLab release pipeline SHALL start for a push of a tag that matches `v<major>.<minor>.<patch>` with an optional suffix `-<identifier>`, and for a pipeline that a person starts by hand. The GitHub release workflow SHALL start only by hand, and a tag push SHALL NOT start it. A job SHALL validate the tag against the full semantic version expression, without build metadata. For a push, it SHALL fail before any build when the tag without its leading `v` differs from the version of the `giraph` package. It SHALL read that version from `cargo metadata --locked`. It SHALL run for a manual run too, and then it SHALL compare nothing. It SHALL mark a release as a pre-release when the tag has a suffix.

#### Scenario: Matching tag
- **WHEN** the version is `0.1.0` and a person pushes the tag `v0.1.0`
- **THEN** the version check passes and the gate and the builds start

#### Scenario: Mismatched tag
- **WHEN** the version is `0.1.0` and a person pushes the tag `v0.2.0`
- **THEN** the workflow fails at the version check and no build starts

#### Scenario: Malformed tag
- **WHEN** a person pushes the tag `v1.2.3-rc.1+meta`
- **THEN** the workflow fails at the version check

#### Scenario: Pre-release tag
- **WHEN** the version is `0.2.0-rc.1` and a person pushes the tag `v0.2.0-rc.1`
- **THEN** the draft release is marked as a pre-release

#### Scenario: Manual run
- **WHEN** a person starts the release workflow or the release pipeline by hand
- **THEN** the version check runs and passes, and the later jobs run, except the publish job

#### Scenario: Tag push on GitHub
- **WHEN** a person pushes the tag `v0.1.0` to GitHub
- **THEN** no run of the GitHub release workflow starts

### Requirement: Release publication
The publish job of the GitLab release pipeline SHALL run only for a push of a tag, and only after the version check and both builds succeeded. It SHALL be the only job that reads the GitHub token, and it SHALL read the token from Infisical for the run of `publish.sh` only. The publish jobs of all tags SHALL run one at a time, and none SHALL cancel another. Before any request to the GitHub API, the publication script SHALL check that the archive set is exactly the two expected archives and their checksum files, and that every checksum verifies. The script SHALL fail unless the commit of the tag on GitHub equals the commit of the run. It SHALL list the releases and SHALL select those that belong to the tag: a published release by its tag name, and a draft by its tag name or its release name, because GitHub reports the tag name of a draft as `untagged-<hash>`. It SHALL create a draft when none exists, SHALL replace the assets of a draft when exactly one draft exists, and SHALL fail without any write when a published release exists, also when a draft of the same name exists next to it, or when more than one release exists. The reset of an existing draft SHALL set its tag name and its release name to the tag, so that the release a person publishes has the tag that the script checked. After the selection it SHALL address the release by its identifier and not by the tag name. It SHALL set the notes of the draft to `upload in progress` before it uploads the first file, and SHALL set them to `built from <commit>` in its last call, after every upload succeeded. It SHALL keep any text that a person wrote below the first line of the notes of an existing draft. A manual run of the GitHub release workflow or of the GitLab release pipeline SHALL build and test every package and SHALL NOT create or change a release, also when started on a tag. The documentation SHALL tell the person who publishes a draft to publish it only when its notes name the commit of the tag on GitHub, and SHALL name the repository setting for immutable releases as a step of the setup.

#### Scenario: One build fails
- **WHEN** the build for `aarch64-apple-darwin` fails
- **THEN** the publish job does not run

#### Scenario: Dry run
- **WHEN** a person starts the release workflow or the release pipeline by hand
- **THEN** the packages upload as artifacts and no release exists afterwards

#### Scenario: Dry run on a tag ref
- **WHEN** a person starts the release workflow by hand and selects a tag as the ref
- **THEN** the publish job does not run

#### Scenario: Moved tag
- **WHEN** a person deletes the tag during a run and pushes it again at another commit, and the first run reaches the publish job
- **THEN** the publish job fails before any write and attaches nothing

#### Scenario: Re-run of the publish job
- **WHEN** a person re-runs the publish job and a draft for the tag exists, and GitHub reports the tag name of that draft as `untagged-<hash>`
- **THEN** the draft keeps one set of assets and no second release appears
- **AND** the notes of the draft read `built from <commit>` when the job ends

#### Scenario: Published release exists
- **WHEN** a release for the tag is already published and a run reaches the publish job
- **THEN** the publish job fails and makes no write request

#### Scenario: Two releases for one tag
- **WHEN** the release list holds two releases with the tag name
- **THEN** the publish job fails and makes no write request

#### Scenario: Notes of the person
- **WHEN** the existing draft has the notes `built from OLD`, an empty line, and `my notes`, and the publish job runs again
- **THEN** the notes end as `built from <commit>`, an empty line, and `my notes`

#### Scenario: Upload fails
- **WHEN** the second upload fails
- **THEN** the notes of the draft still read `upload in progress`

#### Scenario: Unexpected file
- **WHEN** the download directory holds a file other than the two archives and their checksum files
- **THEN** the script fails before any request to the API

#### Scenario: Many releases
- **WHEN** the repository has more than 100 releases and none has the tag name
- **THEN** the script creates a draft

#### Scenario: Published release next to a draft
- **WHEN** a published release for the tag exists and a draft with the same release name exists next to it
- **THEN** the script fails with the message that the release is already published, and it makes no write request

#### Scenario: Draft with another tag name
- **WHEN** a draft has the release name of the tag but holds another tag name, and the job runs
- **THEN** the reset of the draft sets its tag name and its release name to the tag

#### Scenario: GitLab dry run on a tag ref
- **WHEN** a person starts the release pipeline by hand on a tag
- **THEN** the publish job does not run

#### Scenario: Tag only on GitLab
- **WHEN** a person pushes the tag `v0.1.0` to GitLab and not to GitHub, and the pipeline reaches the publish job
- **THEN** the publish job fails before any write and attaches nothing

## ADDED Requirements

### Requirement: Self-hosted release pipeline
The file `.gitlab-ci.yml` SHALL define the release pipeline on the self-hosted GitLab. It SHALL run the version check, a gate, one build for each target with its smoke test, and the publish job, in this order. The gate SHALL check formatting with `cargo fmt --check`, run `cargo clippy` over all targets with warnings denied, run `cargo test --workspace --no-fail-fast` on Linux and on macOS, and lint and test the release scripts. No build SHALL start before the gate succeeds. The jobs SHALL call `package.sh`, `smoke.sh`, and `publish.sh` and SHALL NOT copy their logic. The Linux jobs SHALL run in an `ubuntu:24.04` image that the file pins by digest. The macOS jobs SHALL run only on a runner that takes jobs with its tag on protected refs of this project. Each build SHALL start from a fresh clone and an empty target directory. Every job that compiles the workspace SHALL check out `third_party/grammars`, and SHALL fail with a message that names the submodule and the job token allowlist when `third_party/grammars/MANIFEST.md` is absent. Every job SHALL set a timeout, and no job SHALL retry a failed script automatically. No GitLab variable and no file of the repository SHALL hold the GitHub token. The publish job SHALL derive the commit for the check of the publication script from its checkout, and the project SHALL NOT let a pipeline variable override it. Only an Infisical identity that accepts protected tag pipelines of this project SHALL read the token.

#### Scenario: Gate fails
- **WHEN** `cargo test` fails on the macOS runner in a tag pipeline
- **THEN** no build starts and the publish job does not run

#### Scenario: Linux floor
- **WHEN** the Linux build finishes
- **THEN** the smoke test passes the glibc floor of `floors.sh`

#### Scenario: Unprotected ref
- **WHEN** a person starts a pipeline by hand on an unprotected branch
- **THEN** the macOS jobs stay pending and no job on the Mac runs

#### Scenario: Submodule not readable
- **WHEN** the job token of `root/giraph` cannot read `root/giraph-grammars`
- **THEN** the job fails at the check of the submodule with a message that names the allowlist

