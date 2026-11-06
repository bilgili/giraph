## Why

The GitHub release workflow of `v0.12.0` passed every test and build, but its `publish` job did not start. GitHub reports that recent account payments failed or that the spending limit is reached. GitHub-hosted runners are a paid service for this private repository. The owner has a self-hosted GitLab (GitLab Community Edition 19.5) with a Linux runner, and a Mac on Apple silicon. The release scripts `package.sh`, `smoke.sh`, and `publish.sh` are plain `bash`, `curl`, and `jq`, so a GitLab pipeline can run them without change.

## What Changes

- A GitLab project `root/giraph` and a GitLab project `root/giraph-grammars` on `gitlab.example.com` hold copies of the two GitHub repositories. GitLab Community Edition has no pull mirror, so the local clone gets a second remote `gitlab`, and a release pushes its tag to GitHub first and then to GitLab.
- A new `.gitlab-ci.yml` runs the release pipeline for a push of a version tag: the version check, the gate (format, `clippy`, tests on Linux and macOS, the script tests), the two builds with their smoke tests, and `publish.sh`.
- The Linux jobs run on the instance runner `linux-runner` in a container from `ubuntu:24.04`, pinned by digest. The macOS jobs and the publish job run on a new project runner on the Mac with the `shell` executor, under the owner's account. That runner takes only jobs with the tag `macos-arm64` on protected refs.
- The publish job reads a GitHub token with `Contents: write` on `bilgili/gitgraph` from Infisical through OpenID Connect (OIDC), with a machine identity for giraph only. No GitLab variable holds the token.
- The GitHub release workflow starts only by hand, as a dry run. The tag push starts no GitHub run, so one release has one publisher.
- **BREAKING (process)**: a release tag must reach GitHub and then GitLab. `docs/release.md` describes the new steps.
- The first release of the pipeline is 0.13.0. The tag `v0.12.0` stays unpublished, because its commit has no `.gitlab-ci.yml`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `release-packaging`: "Version gate" (the GitLab pipeline starts for a tag, the GitHub release workflow only by hand), "Release publication" (the GitLab publish job), and a new requirement "Self-hosted release pipeline".

## Impact

- `.gitlab-ci.yml`: new.
- `.github/workflows/release.yml`: the `push` trigger goes; `workflow_dispatch` stays.
- `.github/scripts/package.sh`, `smoke.sh`, `publish.sh`: no change.
- `docs/release.md`: the GitLab setup and the new release steps.
- Infrastructure outside the repository: the two GitLab projects, protected tags `v*`, the job token allowlist of `root/giraph-grammars`, the pipeline variable setting, the Mac runner, the `gitlab` remotes, a GitHub token in Infisical, and an Infisical machine identity for giraph.
