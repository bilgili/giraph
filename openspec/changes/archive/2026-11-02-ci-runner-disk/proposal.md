## Why

The `test (ubuntu-24.04)` job of `ci` fails on `main` at `7f66703`, in two attempts of run 41161608885. `rust-lld` stops with signal 7 (bus error) when it links the test binaries `linked_rows` and `parity_b1` of `gg-extract`. `rust-lld` writes its output file through a memory map, and a full disk causes a bus error on that write. The design of `add-release-packaging` (D12) records the risk: the runner has 14 GB of disk, the workspace has 43 test binaries, and each binary links all grammars (175 MB to 197 MB on a developer machine). The change `add-rustai-language` adds one more grammar to each binary. The log does not show the free disk, so the cause is likely, not proven.

## What Changes

- The `test` job deletes preinstalled toolsets that no step uses on the Linux runner, before the checkout. It prints the free disk space before and after the deletion.
- The `test` job prints the free disk space and the size of `target` after the cache restore, and again after the tests, also when the tests fail.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `release-packaging`: the requirement "Continuous integration gate" makes the Linux test job free disk before the build and report disk use after it.

## Impact

- `.github/workflows/ci.yml` only. `release.yml` calls `ci.yml` as its gate, so a release run gets the same steps.
- The deletion adds 1 to 3 minutes to the Linux test job. This time counts against its `timeout-minutes: 60`.
