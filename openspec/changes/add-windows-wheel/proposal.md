## Why

Linux and macOS users install giraph with one command: `uv tool install giraph --default-index giraph=<registry URL>`. Windows users must download the archive, check it, extract it, and copy `giraph.exe` to `PATH`. The change `add-windows-target` shipped the Windows package as an archive only and named a Windows wheel as a follow-up.

## What Changes

- `wheel.py` builds a third wheel, `giraph-<version>-py3-none-win_amd64.whl`, from the Windows archive. The wheel holds the same bytes as `giraph.exe` in the archive, as `giraph-<version>.data/scripts/giraph.exe`. It holds no Python code.
- The Windows build job writes the wheel and checks it. The wheel smoke test for Windows runs on the Linux runner: the pinned Linux uv installs the wheel for the Windows platform into an empty target directory, offline. The test then compares the installed `giraph.exe` with the archive binary and runs it under Wine.
- The publish job uploads three wheels to the PyPI registry of the project. The protocol of `publish.sh` does not change.
- The documentation shows the uv install command for Windows too.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `release-packaging`: "Python wheels", "Wheel smoke test", "Release publication", "Self-hosted release pipeline", and "Install documentation" (three wheels, the Windows platform tag, the cross-platform smoke test).

## Impact

- `ci/scripts/wheel.py`, `ci/scripts/test_wheel.py`, `ci/scripts/smoke-wheel.sh`, `ci/scripts/publish.sh`, `ci/scripts/test-publish.sh`, `.gitlab-ci.yml`.
- `README.md`, `docs/release.md`, `CHANGELOG.md`.
- No Rust code changes.
