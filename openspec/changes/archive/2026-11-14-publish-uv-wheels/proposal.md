## Why

A person can install giraph only from a release archive or from source. The archive needs a download, a checksum check, an extraction, and a manual copy to `PATH`. Tools such as graphify install with one command: `uv tool install <name>`. The uv tool manager also gives `uv tool upgrade`. Giraph needs the same install path.

## What Changes

- Each build job wraps the binary of its archive in a Python wheel. The wheel holds the same bytes as the binary in the archive. It holds no Python code.
- The wheel tags come from `floors.sh`: `py3-none-manylinux_2_39_x86_64` and `py3-none-macosx_14_0_arm64`.
- A new smoke test installs each wheel with a pinned uv in an empty tool directory, without network access, and runs the installed binary.
- The publish job uploads both wheels to the PyPI registry of the GitLab project `root/giraph`, after the generic package files and before the release. It reads the index before any write. A re-run skips a wheel that the registry already holds with the same SHA-256 digest. A green job, also an early green exit for an existing release, means that the registry holds both wheels of the run.
- The version job maps the version to its PEP 440 form. It fails for a version that has no PEP 440 form.
- The documentation shows the install command `uv tool install giraph --default-index giraph=<registry URL>`. It names the setup steps that stop a dependency confusion attack. PyPI request forwarding on the GitLab instance is off since 2026-11-14.
- The design keeps public PyPI as a later second target. This change does not upload to public PyPI.

## Impact

- Capability: `release-packaging`. The requirements for the release publication and the self-hosted release pipeline change. New requirements cover the wheels and the wheel smoke test.
- Code: `ci/scripts/wheel.py` (new), `ci/scripts/smoke-wheel.sh` (new), `ci/scripts/test_wheel.py` (new), `ci/scripts/publish.sh`, `ci/scripts/fake_gitlab.py`, `ci/scripts/test-publish.sh`, `ci/scripts/check-pins.sh`, `.gitlab-ci.yml`.
- Documents: `README.md`, `docs/release.md`, `CHANGELOG.md`.
- Release 1.0.0 gets no wheels. A retry of its publish job runs the `publish.sh` of the 1.0.0 commit, which has no wheel step. The first release with wheels is the next final release.
