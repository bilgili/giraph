## 1. Implementation

- [x] 1.1 Add the `--version` and `-V` arm to the dispatch in `main.rs`. It prints `graph::build::engine()`. Add the flag to the usage text.
- [x] 1.2 Add an integration test: the output, the status 0, the short flag, the use outside a git repository, and the usage error for extra arguments. File: `crates/giraph/tests/version.rs`.
- [x] 1.3 Make `smoke.sh` compare `giraph --version` with `giraph <version>`.
- [x] 1.4 Add the flag to the commands table in `README.md`.

## 2. Release

- [x] 2.1 Raise the workspace version to `0.2.0` and update `Cargo.lock`.
- [x] 2.2 Merge into `main` and wait for a green gate. The gate needed two re-runs: a flaky macOS test, and a stale Linux cache that I deleted. Codex did not review the merge (unavailable until 2026-11-05).
- [x] 2.3 Push the tag `v0.2.0`, check the draft, and publish it. Run 41052510463. The published release is immutable.
- [x] 2.4 Archive this change.
