## Context

`history.rs` owns `resolve` and `compare` of `commit_changes`. `resolve` finds the accepted tag of a revision with `sync::accepted_tag`. `compare` folds two graph commits through the fold cache of the server (`graph::cache::FoldCache`, behind `Server::folds`) and compares them with `graph::changes::between`. `Server::call` runs `commit_changes` and `history` "apart": no view, no index store, no working overlay, and no `view` block.

`graph::changes::between` lists `changed` nodes from the second graph. A removed node and an added node with the same kind, file, and QN (qualified name) pair into one `changed` node with the id of the second graph. That id is not in the first graph.

`query::impact` is the reverse walk of the `impact` tool. It takes one node id, expands a `File` or `Module` start to its partition, and walks reverse edges of `kinds` breadth first, to `depth` steps and at most `IMPACT_MAX` (1,000) nodes. It is generic over `GraphRead`. `&Graph` implements `GraphRead`, and its reads never wait.

`tools::changes_json` writes the file entries of `commit_changes`. `tools::impact_json` writes the shapes `full`, `names`, `files`, and `brief` of `impact`.

`repo::read` runs git in the source repository. It has no merge-base read.

## Goals / Non-Goals

**Goals:**
- One call answers "what does this branch change, and what else can break".
- The answer uses only local data: the source repository and the graph repository.
- The rules of `commit_changes` and `impact` stay the only rules. This tool composes them.

**Non-Goals:**
- A forge API (application programming interface), a list of merge requests, CI (continuous integration) state, or review state.
- Uncommitted edits. The tool compares two commits.
- Unproven dependents (`include_unproven`). A later change can add the argument.
- Communities. `add-community-detection` can add them later.

## Decisions

### D1. Ownership and seams

| Behaviour | Owner | Seam |
|---|---|---|
| Merge base of two commits | `repo/read.rs` | `merge_base(source, a, b) -> Result<Option<String>>` |
| Resolution of `base`, `head`, and `m`, the three tags | `history.rs` | `branch_resolve(repo, base, head) -> Result<Branch>`, no fold cache |
| The folds, the comparison, the start set, the walk | `history.rs` | `branch_impact(repo, cache, b: Branch, depth, stop: &AtomicBool) -> Result<BranchImpact>`, apart cache locked |
| The fold cache of the apart tools, the stop guard | `serve/mod.rs` | `Server::apart: Arc<Mutex<FoldCache>>`, the `Stop` guard of `history` (D3) |
| The multi-start reverse walk | `query/mod.rs` | `impact_from(r, starts: Vec<Node>, kinds, include_unproven, cross_language, depth) -> Result<Impact>` |
| Arguments and JSON shape | `serve/tools.rs` | `branch_args`, `branch_json` |
| "Run apart" dispatch | `serve/mod.rs` | `Server::call` sends `branch_impact` to `Server::branch_impact`, as it sends `commit_changes` |

`query::impact` becomes a thin wrapper: it reads the start node, expands a `File` or `Module` start, and calls `impact_from`. Thus the walk has one owner, and `impact` keeps its behaviour.

Discarded: one `impact` call per changed node. Each call scans the edges of the fold again, and the smallest depth over all starts needs a merge. A multi-start walk gives the smallest depth directly.

### D2. Resolution and the merge base

`branch_resolve` runs without the fold cache lock, as `history::resolve` does:

1. Resolve `base` (default `main`) and `head` (default `HEAD`) with `repo::resolve_commit` in the source repository. An unknown revision is the tool error `unknown revision <rev>: <cause>`.
2. Compute `m` with `merge_base(source, base_sha, head_sha)`. It runs `git merge-base --all <a> <b>` and takes the byte-smallest sha of the output. Thus a criss-cross history gives one deterministic `m`. Exit status 1 with no output gives `None`. Another failure is an error with the git text. `None` is the tool error `no merge base of <base> and <head>`. When `git rev-parse --is-shallow-repository` gives `true`, the error adds `; a shallow clone can have no merge base; fetch more history`.
3. Read the tags once. Take `accepted_tag` of `m`, of `base_sha`, and of `head_sha`. A missing tag is the tool error `no graph commit for <sha>; run giraph backfill`, the text of `commit_changes`.

Discarded: `git merge-base` without `--all`. Git then picks one best base by its own rule, and the rule is not part of the contract.

### D3. The folds, the comparison, and the lock

`Server` gets a second fold cache, `apart: Arc<Mutex<FoldCache>>`. `commit_changes` and `branch_impact` use it. The slot advance (`advance::fold_of`) keeps `Server::folds` for itself. Thus a long apart call never makes the advance path wait.

The design review modelled the first layout in TLA+ (`design.tla`). With one shared cache, a `branch_impact` call holds `Server::folds` while a branch switch needs a reset fold of the view. The advance then waits under the tokio advance mutex, and every later call of every tool times out (`design_as_written.cfg`: `ServedInTime` violated). A stop flag alone bounds the stall but does not remove it (`design_stop_only.cfg`). The own cache with a stop flag holds both invariants (`design.cfg`).

Trade-off: the apart cache holds one more resident fold per server, next to the fold of the view. Thus a server holds at most 2 folds at rest, and 3 folds at the peak of an apart call (the fold of the view and 2 folds of the call). Discarded: the stop flag alone, because TLC shows the stall.

`Server::branch_impact` creates the `Stop` guard of `history`. The guard sets the flag when the future drops: at the deadline, at a cancel, or at the end. The closure runs on the blocking pool and locks `apart` for the whole call. It checks the flag before each fold and before the walk (see "Implementation deviations"). A set flag ends the closure with the tool error `stopped`, which no client sees.

1. When the tags of `m` and `head` point to the same graph commit, `changes` and `affected` are empty. Stop.
2. Fold `m` with `sync::fold_at`. Fold `head`.
3. Compute the file entries with `history::diff(Some(m), head, None)`. It also gives `engine_changed`.
4. Compute the start set (D4) in the fold of `m`. Call `keep_only(m)`, which drops the fold of `head`.
5. When `base` and `m` have the same tag, the walk fold is the fold of `m`. Otherwise, fold `base`. Its chain normally passes `m`, so the fold applies only the deltas after `m`.
6. Map the starts to the walk fold (D4), and run the walk (D5) in that fold.
7. Call `keep_only(m)`. A next call with the same base folds `head` and `base` from `m`.

At most two folds of the call are in memory at one time, as in `commit_changes`.

### D3a. Why the walk uses the fold of `base`

The merge result is `base` plus the branch. Thus a caller that `base` added after `m` can break. The fold of `m` does not hold that caller. The walk runs in the fold of `base`, and `changes` stays the comparison of `m` and `head`. Discarded: the walk in the fold of `m`. It answers "what could break at the fork point", which is not the question of the tool. The cost is one more fold when `base` is not `m`.

### D4. The start set

The start set first holds the ids of the fold of `m` that the branch changes or removes:

- Each node of a `removed` list. Its id is an id of `m`.
- Each node of a `changed` list whose id is in `m`.
- For a `changed` node whose id is not in `m` (a paired change), the one node of `m` with the same kind, file, and QN. The pairing rule of `between` makes it unique.

Added nodes have no dependents in `m`, so they are not starts. A node whose only change is its span is not a start. `File`, `Module`, and `Folder` nodes are never in a list, so they are never starts.

The tool then maps each start of `m` to the walk fold (D3 step 6). A start whose id is in the walk fold stays. For another start, the walk starts at each node of the walk fold with the same kind, file, and QN. A start with no such node has no dependents in `base`, and the tool drops it. When the walk fold is the fold of `m`, the map changes nothing.

A later change that adds a node kind (for example `Section`, `Note`, or `Table`) can add starts of that kind, because `changes::listed` excludes only `File`, `Module`, and `Folder`. That change names `branch_impact` in its Impact section.

### D5. The walk

`impact_from` walks reverse edges of `query::IMPACT_KINDS` (`CALLS`, `INHERITS`, `IMPLEMENTS`, `IMPORTS`) and `READS` in the walk fold, to `depth` steps, with `include_unproven` false. `READS` edges are proven and point only to `Variable` nodes, so a changed module-level variable gets its readers, and the walk does not grow elsewhere. `depth` defaults to `query::DEPTH_DEFAULT` (3), as for `impact`, and is clamped to `1..=DEPTH_MAX`. The start nodes are in the seen set from the start, so `affected` never holds a start. Each reached node gets its smallest depth over all starts. `IMPACT_MAX` applies to the whole walk. A cut sets `truncated`.

The closure on the blocking pool polls the walk future once with `std::task::Waker::noop()`. The reads of `&Graph` never wait, so the first poll gives `Ready`. A `Pending` poll is a bug, and the closure panics with the text `&Graph read waited`. The doc comment of `impl GraphRead for &Graph` states the rule "never returns `Pending`". Discarded: `Handle::current().block_on`. On the blocking pool of a current-thread runtime, that handle drives no IO and no timer, and nothing checks the rule.

### D6. Arguments

| Argument | Default | Rule |
|---|---|---|
| `base` | `main` | any revision |
| `head` | `HEAD` | any revision |
| `depth` | 3 (`DEPTH_DEFAULT`) | `1..=8` |
| `shape` | `files` | `files` or `names` |
| `limit` | 50 | `1..=500`; the size of each page |

### D7. Result shape

```json
{
  "base": "<full sha of base>",
  "head": "<full sha of head>",
  "merge_base": "<full sha of m>",
  "changes": {"items": [{"file": "a.py", "changed": [{"name": "parse", "kind": "Function"}]}], "truncated": false},
  "affected": {"items": [{"file": "b.py", "depth": 1, "count": 1}], "truncated": false}
}
```

- `changes.items` are the file entries of `commit_changes`, by the same function. `tools::changes_json` splits into `files_json(&[FileChanges]) -> Vec<Value>`, which both tools call.
- `affected.items` use the `files` or `names` projection of `impact`. `tools::impact_json` splits its two projections that read nothing into a synchronous `impact_items(&Impact, ImpactShape) -> Vec<Value>`. Both tools call it.
- Each page holds at most `limit` items. `truncated` is true when the limit or `IMPACT_MAX` cut the list.
- `engine_changed` is true, and present only, when the folds of `m` and `head` come from different engine fingerprints. Then `changes` and `affected` also hold the extraction differences. The tool text says: "with engine_changed true, affected is not a branch impact only".
- `base_moved` is true, and present only, when `base` and `m` have different tags. Then the walk used the fold of `base` (D3a).
- The result has no `view` block. `tools::cap` cuts the longer page first when the result is over `MAX_RESULT`.

The spec said "the result names `base` and `head`". The design gives the full shas, so a client can repeat the call on the same commits.

### D8. Determinism

`between` sorts the file entries by path and each list by QN, signature, and kind. `impact_from` reads the frontier as a set and keeps the reached ids in a `BTreeSet`. The `files` projection sorts by depth, then file. The merge base is the byte-smallest sha. Thus the same `base`, `head`, and graph repository give byte-identical results.

### D9. Errors

| Case | Result |
|---|---|
| unknown `base` or `head` | tool error `unknown revision <rev>: <cause>` |
| no common ancestor | tool error `no merge base of <base> and <head>`, with the shallow-clone text when the clone is shallow |
| `git merge-base` fails | tool error with the git text |
| no accepted tag for `m`, `base`, or `head` | tool error that names `giraph backfill` |
| the future drops (deadline, cancel) | the closure stops at its next check (D3) |
| `shape` not `files` or `names` | tool error `shape must be files or names: <v>` |
| `head` equals `m` (nothing on the branch) | empty `changes` and `affected`, no error |

### D10. Fingerprint and persisted formats

The change reads the graph repository only. It changes no extraction output, no delta format, and no store schema. The engine fingerprint does not change. The tool does not read the index store.

### D11. Test plan

- `repo::read::merge_base`: a linear branch, a merge with two bases (criss-cross) gives the smaller sha, and two unrelated roots give `None`.
- `history::branch_impact` over a fixture repository: the scenarios "Changed function with callers" and "Added function only", a removed function, and a paired signature change whose start is the id of `m`.
- A caller that `base` adds after `m`: it is in `affected`, and `base_moved` is true.
- A changed module-level variable: its readers are in `affected`.
- A set stop flag before the first fold ends the closure with no fold.
- `commit_changes` and `branch_impact` do not lock `Server::folds`: a test holds the apart lock and a `get_node` call at a new view still returns.
- `query::impact_from`: two starts give the smallest depth; a start is never a hit; `impact` gives the same result as before for one start.
- `tests/serve.rs`: the scenario "Untagged head", the `names` shape, and a result with no `view` block.

## Composition

`branch_impact` adds `impact_from` to `query/mod.rs` and the split helpers `files_json` and `impact_items` to `tools.rs`. It adds `Server::apart` to `serve/mod.rs` and moves `commit_changes` to it. No other change of the group uses them now. `giraph q branch_impact` works with no extra code, because `giraph q` runs `Session::call` (`add-cli-queries`).

## Implementation deviations

- The multi-start walk has the name `query::impact_seeded`, not `impact_from`. Other changes of the group (add-multi-repo-graph) use the name `impact_seeded` for the same helper. The signature is the signature of D1.
- The stop flag is checked before each fold and before the walk, not between two walk levels. `impact_seeded` stays free of a stop argument, so its signature is the shared signature. The walk reads one in-memory fold, at most `DEPTH_MAX` (8) levels and `IMPACT_MAX` (1,000) nodes, so it is short.
- When the start set is empty (for example, a branch that only adds nodes), the tool does not fold `base`.
- The `Stop` guard moves from `Server::history` to the module `serve`, so `history` and `branch_impact` share one owner. `lock_apart` is the one lock of `Server::apart`.
- The test seam `GIRAPH_MCP_APART_PAUSE_MS` (feature `test-seams`) holds the apart lock. `tests/mcp.rs` uses it to show that a call at a new view does not wait (D11).
- `assets/tools.md` does not exist in the base of this change, so task 3.1 adds no line there.

## TLA+ model

`design.tla` models the lock of the fold cache beside the slot advance. `design.cfg` is the design of D3. `design_as_written.cfg` and `design_stop_only.cfg` are the discarded layouts. The section "Review outcome" records the TLC results.

## Risks / Trade-offs

- [A second apart call waits for the apart lock while a first call folds] → The stop flag ends the first call at its next check after its deadline. `commit_changes` and `branch_impact` both check it. A fold itself does not check the flag, so one fold can run past the deadline. The advance path does not wait.
- [The apart cache adds one resident fold per server] → D3 states the ceiling. add-http-mcp-transport must state it for its sessions.
- [The default `main` does not exist in a repository with `master`] → The error names the revision. The client passes `base`.
- [Without `include_unproven`, dependents through `USAGE` are absent] → The non-goal says so. `impact` with `include_unproven` stays available per node.

## Review outcome

TLA+: `openspec/changes/add-branch-impact-tool/design.tla`. SANY: no errors.

- `design.cfg` (own fold cache for the apart tools, stop flag): no error. 469 states generated, 349 distinct. `NoStall` and `ServedInTime` hold. A rerun gave the same result.
- `design_as_written.cfg` (`Server::folds` locked for the whole call, no stop): `ServedInTime` violated. B takes `Server::folds` at t0 for 6 ticks. A arrives at t1 while the slot needs a reset fold, waits, and times out at t4.
- `design_stop_only.cfg` (shared lock, stop flag): `ServedInTime` violated. The stop bounds the stall, but does not remove it.
- The as-written layout with `NoStall` only: no error (433 distinct states). Thus there is no lock cycle, only a deadline stall.

| Finding | Severity | Outcome |
|---|---|---|
| The shared fold cache stalls the slot advance (TLC counterexample) | major | Fixed. D3 adds `Server::apart` for `commit_changes` and `branch_impact`, and the `Stop` guard of `history`. |
| `affected` comes from the fold of `m`, so callers that `base` added are absent | major | Fixed. D3 and D3a walk in the fold of `base`, D4 maps the starts, D7 adds `base_moved`. The spec delta follows. |
| `keep_only(m)` evicts the fold of the view | minor | Fixed by the own apart cache. `keep_only` no longer touches `Server::folds`. |
| `git merge-base` exit 1 and shallow clones | minor | Fixed. D2 maps exit 1 with no output to `None`, other failures to an error, and adds the shallow-clone text. |
| `IMPACT_KINDS` has no `READS` | minor | Fixed. D5 adds `READS` to the walk kinds. The spec delta follows. |
| `Handle::current().block_on` on the blocking pool | minor | Fixed. D5 polls once with `Waker::noop()` and panics on `Pending`. The doc comment states the rule. |
| `depth` defaults to 2, `impact` to 3 | minor | Fixed. D6 uses `DEPTH_DEFAULT`. |

Cross-change outcomes:

- add-http-mcp-transport: its memory ceiling must count up to 3 folds per project (D3). This design states the ceiling. That change records it.
- add-multi-repo-graph: `branch_impact` and `commit_changes` run apart, so with `repo` they need their own resolution of the repository. The change that lands second does the merge and records it in both designs. Merged by add-multi-repo-graph: `serve::multi` routes both tools by `repo` to the `Server` of that repository, which resolves its own repository; `impact_seeded` takes seeds with depths and the bucketed rule.
- Engine fingerprint bumps (add-index-exclude-file, add-schema-and-package-nodes, add-rationale-and-section-nodes): D7 states that `affected` is not a branch impact only when `engine_changed` is true.
- New node kinds: D4 names the later change as the owner of the rule for its kinds.
- add-http-mcp-transport `assets/tools.md`: if that change lands first, task 3.1 adds the `branch_impact` line there.
- Merge order: no change must merge before this change. add-cli-queries benefits from the stop flag, but does not depend on it.

## Pre-merge review

A Claude review of `git diff main...gf/add-branch-impact-tool` gave six findings. The table records the outcome of each finding.

| Finding | Severity | Outcome |
|---|---|---|
| The spec delta says that the tool stops at the next walk level, but the code checks only before each fold and before the walk | major | Fixed. The spec sentence now says "before its next fold, or before the walk". `impact_seeded` keeps its shared signature. |
| `proposal.md` is out of date: `depth` 2, the walk in the fold of `m`, "no TLA+ model", and an incomplete Impact list | minor | Fixed. The proposal gives `depth` 3, the walk in the fold of `base` with `base_moved`, `READS`, `Server::apart`, and the full Impact list. |
| `commit_changes` shares `Server::apart` but has no stop flag, so a call past its deadline holds the lock for two folds | minor | Fixed. `history::compare` takes `stop` and checks it before each fold. `Server::commit_changes` creates the `Stop` guard. A test shows that a set flag ends `compare` with no fold. |
| The D4 fallback (map a start to `base` by kind, file, and QN) has no test; nor have the `changes` page and `engine_changed` | minor | Fixed. A new case: `main` changes the parameters of `parse` after `m`, and the callers stay in `affected` at depth 1. Without the fallback, the case fails. A unit test of `branch_json` covers the `changes` page and `engine_changed`. `cap_drops_whole_items_and_marks_truncated` covers the cap rule. |
| `apart_call_does_not_block_the_slot_advance` sends call 31 after a fixed 300 ms sleep, and `head` `HEAD~1` runs no fold under the lock | minor | Fixed. The test seam writes `giraph mcp: apart pause <ms> ms` to standard error when it holds the lock. The test sends call 31 only after that line. The call uses `base` `HEAD~1` and `head` `HEAD`, so it folds under the lock. |
| A failure of `git rev-parse --is-shallow-repository` replaces the D9 error `no merge base of <base> and <head>` | minor | Fixed. `branch_resolve` reads a failed shallow check as `false`. |
