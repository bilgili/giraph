## Why

A reviewer of a merge request asks two questions: "what does this branch change" and "what else can break". giraph answers the first question per commit (`commit_changes`) and the second per node (`impact`). An agent needs many calls to answer them for a whole branch. graphify has `get_pr_impact` and `triage_prs`, but these call the GitHub `gh` command. giraph is on GitLab, and a forge API (application programming interface) is not needed: the two revisions are local.

## Order

Order 9 of 17. This change composes two existing parts: the comparison of two folds (`graph::changes`) and the reverse walk (`impact`). It adds a merge-base rule and a result shape. No state machine, so the design review can record "no TLA+ model".

## What Changes

- A new MCP (Model Context Protocol) tool `branch_impact` with `base` (default `main`), `head` (default `HEAD`), `depth` (default 2), `shape` (`files` or `names`), and `limit`.
- The tool resolves the merge base `m` of `base` and `head` in the source repository. It compares the fold of the accepted tag of `m` with the fold of the accepted tag of `head`, by the rule of `commit_changes`.
- For each changed or removed node, the tool runs the reverse walk of `impact` in the fold of `m`. Added nodes have no dependents in `m`, so they get no walk.
- The result has two parts: `changes` (as in `commit_changes`, grouped by file) and `affected` (the nodes or files that reach a changed node, with their smallest depth, without the changed nodes themselves).
- The result names `base`, `head`, and `merge_base`. It has no `view` block and ignores uncommitted edits.
- When `add-community-detection` lands, a later change can add the communities that the branch touches.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: the tool `branch_impact`.

## Impact

- `crates/giraph/src/history.rs`: the merge base and the two folds.
- `crates/giraph/src/repo/read.rs`: a read of the merge base.
- `crates/giraph/src/serve/tools.rs`, `crates/giraph/src/serve/mod.rs`: the tool.
- `README.md`, `docs/mcp-server.md`.

## Non-goals

- A list of open merge requests, CI (continuous integration) state, or review state. These need the GitLab API.
