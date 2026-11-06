# Add `giraph backfill --all`

## Why

`giraph backfill [--since <rev>]` tags only the first-parent chain of `HEAD`. On the giraph repository that is 19 of 196 commits. Every commit on a merged branch has no tag and no delta, so a history query over the delta files misses it. The benchmark harness works around this with one checkout per untagged commit, so that the `post-checkout` hook tags it: about 177 checkouts.

## What Changes

- `giraph backfill --all` tags every commit reachable from `HEAD` that has no tag, in topological order, parents before children. Each delta is computed against the first parent of its commit, as the hooks do for a merge.
- `giraph backfill [--since <rev>]` does not change. `--all` and `--since` together are a usage error.
- The README command table, the usage line, and the spec describe `--all`.
- An integration test on a history with a merged branch counts the tags and checks the base of each delta.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-repo-sync`: the requirement "Init and backfill" gains `--all`.

## Impact

- `crates/giraph/src/repo/read.rs`: one read, the topological order of the commits reachable from `HEAD`.
- `crates/giraph/src/backfill.rs`: target selection by scope.
- `crates/giraph/src/main.rs`: the flag and the usage line.
- `crates/giraph/tests/backfill.rs`: one test.
- `README.md`: the command table and the setup step.
