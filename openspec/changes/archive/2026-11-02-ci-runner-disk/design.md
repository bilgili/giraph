## Context

`ci.yml` sets `CARGO_PROFILE_DEV_DEBUG=line-tables-only` and `CARGO_INCREMENTAL=0` to keep the test binaries small (design D12 of `add-release-packaging`). The parse tables of the grammars take most of the size of each binary, so debug settings cannot make the binaries much smaller. The image `ubuntu-24.04` carries large toolsets that this workflow does not use: the Android SDK, .NET, GHC and the CodeQL bundle.

## Goals / Non-Goals

**Goals:**
- The Linux test job has enough free disk to link all test binaries.
- The log of each test job shows the free disk and the size of `target`, so the next disk problem has data.

**Non-Goals:**
- Fewer test binaries. That is a larger change to the test layout of `gg-extract`.
- A change to the release build jobs. Each one links one release binary.

## Decisions

### D1. Delete unused toolsets before the checkout

A first step of the `test` job runs only when `runner.os == 'Linux'`. It runs `sudo rm -rf` on `/usr/local/lib/android`, `/usr/share/dotnet`, `/opt/ghc`, `/usr/local/.ghcup` and `/opt/hostedtoolcache/CodeQL`, and prints `df -h /` before and after. A path that does not exist is not an error for `rm -rf`, so a change of the image does not break the step. The step comes before the checkout and the cache restore, so these steps also get the free disk space. The new steps are plain `run:` steps and add no `uses:` line, so `check-pins.sh` is not affected.

Discarded: a third-party action for this cleanup. It adds a pinned dependency to the supply chain for five paths. Discarded: `CARGO_PROFILE_DEV_DEBUG=0`. The grammar tables take most of the size, not the debug data. Discarded: one test binary for `gg-extract`. It is the better long-term fix, but it changes the test layout and is out of scope for a broken gate.

### D2. Report disk use after the cache restore and after the tests

A step right after the cache restore prints `df -h / /mnt` and `du -sh target`. It shows how much of the disk the restored cache takes, separately from the build. The version change to 0.3.0 changes the hash of each workspace crate, so the restored cache can hold old build output next to the new output. On Linux, `/mnt` is a second disk; its free disk space shows if a later change can move `target` there. A last step of the `test` job runs with `if: always()` on both runners. It prints `df -h .` and `du -sh target`. `if: always()` also runs the step after a timeout. `--no-fail-fast` keeps the build going after a link failure, so the state at the end is near the peak. `df` and `du` can fail on a missing path, so each report ends with `|| true`. The reports print data only and never changes the result of the job.

## No TLA+ model

No TLA+ model: this change adds two independent steps to one job. It has no state machine, no concurrency and no ordering beyond the step order.

## Risks / Trade-offs

- [The disk is not the cause] → D2 prints the data in the next run. A memory limit kills with signal 9, and a damaged cached object gives a parse error, so neither matches signal 7. If the free disk is large when `rust-lld` fails, the cause is elsewhere and this change stays as a diagnostic.
- [The deletion does not free enough disk space] → Move `target` to `/mnt`. That needs a change to the `workspaces` setting of the cache action.
- [A future image moves a toolset] → The step frees less disk, and `df -h /` in its log shows it.
