## Why

The project moves from GitHub to the self-hosted GitLab. The release pipeline drafts its release on GitHub. It needs a GitHub token from Infisical and a GitHub repository. Both go away. Release 1.0.0 needs a publication step that uses GitLab only.

## What Changes

- The publish job creates a GitLab release for the tag. It uploads the archives and their checksum files to the generic package registry of the project. It links the files from the release.
- The release notes come from the section of `CHANGELOG.md` for the version. The first line of the notes names the commit.
- The publish job runs on the Linux runner and uses the job token. It reads no secret. The Infisical include, the GitHub token, and the Infisical identity go away.
- **BREAKING**: The GitHub workflows `ci.yml` and `release.yml`, the GitHub publication script, its fake server, and the pin check go away.
- The release scripts move from `.github/scripts` to `ci/scripts`.
- Version 1.0.0 ships through this path. `docs/release.md` describes the new procedure.

## Impact

- Capability: `release-packaging`. The requirements for the release publication, the workflow supply chain, the continuous integration gate, the grammar checkout, and the self-hosted pipeline change.
- Code: `.gitlab-ci.yml`, `ci/scripts/publish.sh`, `ci/scripts/test-publish.sh`, `ci/scripts/fake_gitlab.py`, `docs/release.md`.
