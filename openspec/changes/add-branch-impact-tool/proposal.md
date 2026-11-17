## Why

A reviewer of a merge request asks two questions: "what does this branch change" and "what else can break". giraph answers the first question per commit (`commit_changes`) and the second per node (`impact`). An agent needs many calls to answer them for a whole branch. graphify has `get_pr_impact` and `triage_prs`, but these call the GitHub `gh` command. giraph is on GitLab, and a forge API (application programming interface) is not needed: the two revisions are local.

## Order

Order 9 of 17. This change composes two existing parts: the comparison of two folds (`graph::changes`) and the reverse walk (`impact`). It adds a merge-base rule, a result shape, and a fold cache for the apart tools. The design review modelled that cache beside the slot advance in TLA+ (`design.tla`).

## What Changes

- A new MCP (Model Context Protocol) tool `branch_impact` with `base` (default `main`), `head` (default `HEAD`), `depth` (default 3, `DEPTH_DEFAULT` of `impact`), `shape` (`files` or `names`), and `limit`.
- The tool resolves the merge base `m` of `base` and `head` in the source repository. It compares the fold of the accepted tag of `m` with the fold of the accepted tag of `head`, by the rule of `commit_changes`.
- The changed and removed nodes of `m` are the start set. The tool maps the start set to the fold of `base` and runs one reverse walk there, by the kinds of `impact` and `READS`. Added nodes have no dependents in `m`, so they are not starts.
- The result carries `base_moved` true when `base` and `m` have different accepted tags, and `engine_changed` true when the folds of `m` and `head` have different engine fingerprints.
- `Server` gets a second fold cache, `Server::apart`. `commit_changes` and `branch_impact` use it, so the slot advance never waits for them. A stop flag ends each apart call before its next fold after its deadline.
- The result has two parts: `changes` (as in `commit_changes`, grouped by file) and `affected` (the nodes or files that reach a changed node, with their smallest depth, without the changed nodes themselves).
- The result names `base`, `head`, and `merge_base`. It has no `view` block and ignores uncommitted edits.
- When `add-community-detection` lands, a later change can add the communities that the branch touches.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: the tool `branch_impact`.

## Impact

- `crates/giraph/src/history.rs`: the resolution, the folds, the start set, and the walk; a stop flag for `compare`.
- `crates/giraph/src/repo/read.rs`: a read of the merge base.
- `crates/giraph/src/query/mod.rs`: the multi-start reverse walk `impact_seeded`.
- `crates/giraph/src/serve/tools.rs`: the arguments and the result shape.
- `crates/giraph/src/serve/mod.rs`: the tool, the cache `Server::apart`, and the `Stop` guard. `commit_changes` moves onto `Server::apart`.
- `crates/giraph/tests/serve.rs`, `crates/giraph/tests/mcp.rs`: the tests.
- `README.md`, `docs/mcp-server.md`.

## Non-goals

- A list of open merge requests, CI (continuous integration) state, or review state. These need the GitLab API.
