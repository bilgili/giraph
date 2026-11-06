## Context

`.github/workflows/release.yml` runs four steps for a tag push: the version check, the `ci` gate, one build per target with its smoke test, and `publish`. The `build` and `publish` jobs call `.github/scripts/package.sh`, `smoke.sh`, and `publish.sh`. These scripts read only environment variables and files. `publish.sh` needs `GH_TOKEN`, `GITHUB_REPOSITORY`, `GITHUB_SHA`, `TAG`, `VERSION`, and `PRERELEASE`. Its guards G2, G3, and G5 come from the TLA+ (Temporal Logic of Actions) model of `add-release-packaging`, which also models concurrent runs and a person between the calls.

The selfhost has GitLab Community Edition 19.5 at `gitlab.example.com`, one instance runner `linux-runner` (Docker executor, privileged, 4 CPUs and 6 GB per job, x86_64), and Infisical at `infisical.example.com`. The repository `selfhost` holds a CI include `/gitlab-runner/ci/infisical-oidc.gitlab-ci.yml` that logs a job in to Infisical with its GitLab `id_token`. The Mac (macOS 27, arm64) has `gitlab-runner` 19.4.1 installed, with no runner registered.

The GitHub repository `bilgili/gitgraph` is private, and its submodule URL `../giraph-grammars` is relative.

## Goals / Non-Goals

**Goals:**
- A tag push builds, tests, and drafts a GitHub release with no GitHub-hosted runner.
- The packages are the same as today: same targets, floors, smoke test, and file names.
- `publish.sh` stays the one owner of the release protocol. The pipeline only calls it.
- No secret is stored in GitLab or in the repository.
- A tag reaches GitHub before GitLab, so the GitHub tag is the one that the person checks.

**Non-Goals:**
- The `ci` workflow for pull requests on GitHub. It stays as it is.
- Signing or notarizing the macOS binary.
- A pull mirror. GitLab Community Edition does not have one.
- An automatic publication. A person still publishes the draft.

## Decisions

A reference "finding N" in this document names a finding of the design review of this change. The review extended the TLA+ model of `add-release-packaging` in `design.tla`, with the results in `design.tlc.log`.

### D1. The source: a second remote, pushed after GitHub

The local clone gets a second remote `gitlab` for `root/giraph`, and the grammar repository gets one for `root/giraph-grammars`. The relative submodule URL then resolves to `root/giraph-grammars` on GitLab. A release pushes in this order: `git push origin <tag>`, then `git push gitlab <tag>`, then `git ls-remote` on both remotes. The design does not use two push URLs on one remote (finding 7): when the first URL fails to connect, git skips the second, and when the first rejects the ref, git still pushes to the second. Each GitLab project protects the tags `v*`, so only maintainers create them. GitLab refuses to delete a protected tag through `git push`, so a moved tag needs a delete in the GitLab UI first.

Discarded alternatives:
- A pull mirror: GitLab Premium only.
- A GitLab job that fetches from GitHub on a schedule: it needs a GitHub read token in the pipeline and adds a delay.
- A GitHub Action that pushes to GitLab: it needs the GitHub runners that this change avoids.

### D2. One publisher

The `push` trigger of `.github/workflows/release.yml` goes, and `workflow_dispatch` stays as the dry run. A tag push then starts only the GitLab pipeline. The GitLab publish job sets `resource_group: release`, so the publish jobs of all tags run one at a time and none is cancelled. TLC shows that both parts are necessary: with two publishers (`m-both`) or without the resource group (`m-noRG`), two releases for one tag can exist. The commit of `v0.12.0` still has the old trigger, so the first release of this pipeline is a new version, 0.13.0 (finding 6). The unpublished tag `v0.12.0` stays as it is.

### D3. Pipeline shape

A `workflow: rules` entry starts the pipeline for a tag that starts with `v` and a digit, and for a pipeline that a person starts in the web UI or through the API (`$CI_PIPELINE_SOURCE` `web` or `api`), which is the dry run. The `version` job applies the full semantic version expression, so a malformed tag fails there (finding 9).

| stage | job | runner | does |
|---|---|---|---|
| check | `version` | Linux | the version check of `release.yml` and the pre-release flag; writes `version.env` as a dotenv report |
| gate | `fmt`, `clippy`, `test-linux`, `scripts` | Linux | as the `ci` workflow |
| gate | `test-macos` | Mac | `cargo test --workspace --no-fail-fast` |
| build | `build-linux` | Linux | `package.sh dist-out`, then `smoke.sh` |
| build | `build-macos` | Mac | the same |
| publish | `publish` | Mac | `publish.sh dist-out` |

The `publish` job runs only when `$CI_PIPELINE_SOURCE == "push"` and `$CI_COMMIT_TAG` is set, because a web pipeline on a tag also sets `CI_COMMIT_TAG` (finding 9). It uses `needs` on the version job and the two builds. Every job has a `timeout`, and no job sets `retry` for a script failure. The artifacts expire after 14 days, as in `release.yml`. The check of the action pins (`check-pins.sh`) names GitHub actions, so it stays in the GitHub `ci` workflow.

### D4. The Linux image

The Linux jobs run in `ubuntu:24.04`, pinned by digest, so the glibc floor of `floors.sh` (2.39) stays true. A `before_script` installs `build-essential`, `git`, `curl`, `jq`, `file`, `shellcheck`, `python3`, `ca-certificates`, and `pkg-config` with `apt-get` (finding 11). It installs `rustup` with a pinned `rustup-init` binary whose SHA-256 the file names, and then the toolchain of `rust-toolchain.toml`. The jobs set `CARGO_INCREMENTAL=0` and `CARGO_PROFILE_DEV_DEBUG=line-tables-only`, as `ci.yml` does. The build job installs `cargo-about` 0.9.3 as `release.yml` does. The design does not bake an image: the selfhost registry has no TLS, and a baked image is one more thing to keep current.

### D5. The Mac runner

The Mac gets a project runner for `root/giraph` with the `shell` executor, the tag `macos-arm64`, `run_untagged = false`, `access_level = ref_protected`, and `concurrent = 1`. It takes only jobs of this project, only with its tag, and only on protected refs: the tags `v*` and `main`. It runs as a launch agent of the owner's account.

The owner chose the owner's account over a dedicated macOS user (finding 1). A job runs the build scripts, procedural macros, and tests of about 240 crates, plus `cargo install cargo-about`. All of these can read the files of that account, which include the GitLab admin token in `~/projects/selfhost/gitlab-runner/gitlab.env` and `~/.ssh`. The owner accepts this risk. The same code already runs in the owner's own builds on this machine.

Each job gets a fresh clone (`GIT_STRATEGY: clone`) and a `CARGO_TARGET_DIR` inside the build directory, so a package comes from a clean build. `CARGO_HOME` and `RUSTUP_HOME` stay the owner's. The `before_script` of the Mac jobs starts `caffeinate -i -w $$`, so the Mac does not sleep while a job runs. It also puts the rustup proxies first in `PATH` and checks that `rustc` is the proxy: the login shell of the shell executor runs `path_helper`, which puts a Homebrew Rust ahead of the runner `PATH` (pre-merge review finding 1). GitLab drops a pending job after one hour when no runner of its tag is online (finding 10), so a release needs the Mac awake and the runner up.

### D6. Secrets

- **Submodule**: the job token of `root/giraph` reads `root/giraph-grammars` when the job token allowlist of `root/giraph-grammars` names `root/giraph`. `GIT_SUBMODULE_STRATEGY: recursive` uses that token. The check of `MANIFEST.md` names both causes of an empty submodule: the allowlist, and a grammar commit that has not reached GitLab.
- **GitHub token**: a fine-grained personal access token with `Contents: read and write` on `bilgili/gitgraph` only, and an expiry date. It lives in Infisical, in the folder `/gitgraph` of the selfhost project, env `prod`, as `GITHUB_RELEASE_TOKEN`.
- **Infisical identity**: a machine identity for giraph only (finding 2), with OIDC auth bound on `project_path` `root/giraph`, `ref_protected` `true`, and `ref_type` `tag`, and read access to `/gitgraph` only. The boundary is then in Infisical, not in the YAML. `root/` is a user namespace, so `INFISICAL_MACHINE_IDENTITY_ID` and `INFISICAL_PROJECT_ID` are project variables. They are identifiers, not secrets.
- **The publish job**: it extends `.with_infisical` from the selfhost include, pinned with `ref: <commit>`. The include skips its `apt-get` step when the `infisical` CLI exists, which it does on the Mac. The job maps the secret only for the script: `infisical run ... -- sh -c 'GH_TOKEN="$GITHUB_RELEASE_TOKEN" exec .github/scripts/publish.sh dist-out'` (finding 8). `publish.sh` passes the token to `curl` only through its standard input. The job does not set `CI_DEBUG_TRACE`.
- The owner creates the token, writes it into Infisical, and creates the identity. No agent sees the token.

### D7. The inputs of the commit check

`publish.sh` guard G2 fails unless the commit of the tag on GitHub equals `GITHUB_SHA`. The job sets `GITHUB_SHA=$(git rev-parse HEAD)` and `GITHUB_REPOSITORY=bilgili/gitgraph` inside its script, and the project sets "Minimum role to use pipeline variables" to "no one allowed", so no pipeline variable can override them (finding 4, `m-varoverride`). G2 is a filter, not a proof (finding 5): TLC shows that a tag moved on GitHub alone after G2 passed can leave a stale draft (`m-split-stale`). The safety property holds because of the person's check against the tag **on GitHub** and the immutable releases (`m-noD7` passes; `m-humangl-tagged` fails when the person checks the GitLab tag). `infisical run` lets a secret override a job variable, so the folder `/gitgraph` holds only `GITHUB_RELEASE_TOKEN` and is part of this trust boundary.

### D8. Documentation

`docs/release.md` gets the one-time GitLab setup (projects, protected tags, allowlist, pipeline variable setting, Mac runner, remotes, token, identity) and new release steps:
1. Push the tag to `origin`, then to `gitlab`.
2. Check both remotes with `git ls-remote`.
3. Wait for the GitLab pipeline.
4. Check the draft against the tag on GitHub, as today.
5. Publish.

The check "no run is running or queued" points at the GitLab pipeline list and at the jobs that wait for the resource group.

### D9. TLA+ model

`design.tla` extends the archived model with the two remotes of D1, a push that reaches one remote or both, the single publisher of D2, the resource group, and the inputs of D7. `design.cfg` checks the design: `PublishedFromTag` and `OneReleasePerTag` hold over 2,355,356 states, and over 17,282,983 states with a larger bound (`m-main-big`). The counterfactual configurations show which part of the design each property needs. The liveness check with split pushes (`m-split-live`) did not finish within its time bound; it had found no error at 408,960 states.

## Risks / Trade-offs

- [The runner uses the owner's account] → A compromised crate can read the owner's files and tokens. The owner accepts this (D5).
- [The publish job shares the account of the build jobs] → A compromised build could change the tools of that account before `publish` runs. The owner accepts this with D5. A separate release runner can come later.
- [The Mac sleeps, or the runner is down, for more than one hour] → GitLab drops the pending jobs. Retry them in the pipeline of the tag: a retried job keeps the source `push`, and a new pipeline from the web UI never publishes.
- [A push reaches only one remote] → The GitLab pipeline does not start, or G2 fails the publish job. Push again, in the order of D1.
- [The Linux jobs install packages in each job] → A few minutes more for each job.
- [The GitHub token expires] → The publish job fails at the first API call. Renew the token in Infisical.
- [GitHub Actions comes back] → The `ci` workflow runs again for pull requests. The release stays on GitLab.
