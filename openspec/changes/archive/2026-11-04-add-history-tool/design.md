## Context

OpenSpec change `add-commit-changes-tool` added `commit_changes`. Its owners:
- `sync::accepted_tag` and `sync::tagged_base` own the tag rule and the base rule of the hook.
- `graph::changes::between(pre, post, path)` owns the comparison rule: added, changed, removed, and moved nodes per file, with the pairing of a signature change.
- `history::resolve` and `history::compare` resolve one revision and compare its two folds through the fold cache of the server.
- `serve::tools::changes_json` writes the result; `change_json` cuts the module prefix from `qn`.

`graph::cache::FoldCache` is a pure memo of folds by graph commit. `fold(tip)` walks the graph chain back from `tip` to the first cached commit and applies the deltas above it. A fold of the graph commit of `s` on top of the cached fold of the base of `s` applies one delta. The content of the cache changes the cost of a fold, never its result.

The fold of a graph commit (`graph::fold::Folded`) holds the graph, `lineage` (the `RENAMED_FROM` edges of the whole chain, in chain order), and the engine fingerprint. A `RENAMED_FROM` edge goes from a node of a commit to a node of its base (`graph::lineage::pair`). A renamed file gives one edge from its new `File` node to its old `File` node.

The benchmark answers the history questions with shell `git grep` calls over every graph tree. This change adds one MCP (Model Context Protocol) tool for them.

## Goals / Non-Goals

**Goals:**
- One tool call answers "which commits changed, added, moved, or removed X" and "which path did file F have before".
- `history` and `commit_changes` run the same comparison code, so they never disagree on one commit.
- The walk does not block other tool calls, and a timeout or a cancel stops it.
- A call ends in a few seconds on the benchmark repository.

**Non-Goals:**
- A change to `between` or to the base rule.
- Commit subjects or dates in the result. `git log` gives them.
- An index of history. The tool walks the commits on each call (D7).

## Decisions

A reference "finding N" in this document names a finding of the design review of this change. A reference "pre-merge review finding N" names a finding of its pre-merge review.

### D1. Owners and data flow

- `history::diff(pre, post, path)` (new) owns one comparison: `between` of the two graphs, and `engine_changed` from the two fingerprints. `history::compare` calls it and keeps its own cache policy, so the two tools share one code path for the rule (finding 7).
- `history::walk(repo, rev, filter, stop)` (new) owns the walk, the base recurrence, the cache policy of the walk, the item rules, and the order. It returns an owned `History`.
- `repo::read::walk_order(source, rev)` (new) returns `git rev-list --date-order --reverse --parents <rev> --`: every reachable commit with all its parents, parents before children (findings 2, 12). It keeps the merges, because a merge can be the base of a later commit.
- `GraphRepo::commit_subjects` and `GraphRepo::delta_blobs` (new) read the subjects of many graph commits in one `git log`, and many delta blobs in one `cat-file --batch`. `sync::accepted_tags` (new) applies the tag rule of `accepted_tag` to many commits with one subject read; both call one private rule, `source_mismatch`.
- `serve::tools` owns the schema, the argument parse, and the JSON.
- `serve::Server::call` sends `commit_changes` and `history` to their own methods in one `match`, before the view and before the `CORRUPT` retry (finding 7). `history` runs on the blocking pool. It skips the view, the index store, the slot advance, and the working overlay.

Data flow: `rev` → `resolve_commit` → `walk_order` → `tags()` once → `accepted_tags` → the bases → `delta_blobs` of the commits with a delta of their own → the relevant commits (D7) → for each relevant commit `s`: `fold_at(c(b))`, `fold_at(c(s))` in a private cache → `diff(pre, post, path)` → items → order and `limit` → JSON → `cap`.

### D2. The walk

The walk reads the tags once. For each commit `s` in `walk_order`, it computes `accepted(s)`, the accepted tag of `s` or none, and remembers it. The base follows the recurrence `b(s) = p` when the first parent `p` of `s` has an accepted tag, else `b(s) = b(p)`; a root commit has no base. This equals `sync::tagged_base`, which walks the first-parent chain to the nearest accepted tag, and costs no git call per commit (finding 2).

The walk visits every commit, merges included, so the recurrence sees the whole graph. It reports items only for a commit `s` that:
- has an accepted tag;
- is not a merge commit (a merge compares against its first parent, so it repeats the changes of the merged branch);
- has a base whose tag names another graph commit than the tag of `s` (else `s` changed no graph content).

A non-merge commit with no accepted tag, or with a git parent and no base, counts in `untagged` and gives no items. A root commit compares against the empty graph.

When `b(s)` is not the first parent of `s`, the comparison spans untagged commits. Each item of `s` then carries `base`, the base commit (finding 5).

### D3. A private fold cache

`walk` makes its own `FoldCache` and drops it at the end. With the cache of the server, it would hold the cache lock for the whole walk, and every other tool call that advances its slot would wait.

For each relevant commit `s` (D7), the walk folds the tag of `b(s)` and then the tag of `s`, and then keeps only the fold of `s` (`keep_only`). The next relevant commit on the same line of history folds on top of it. A relevant commit on another line folds from the root. The cache is a pure memo, so this policy changes only the cost, never an answer.

The design review asked for a count of open bases, to fold one delta per step over every commit (finding 2). The prefilter of D7 makes that count unneeded: the walk folds only the few commits that can give items, and the cost per fold is the git processes of `GraphRepo::chain`, not the number of deltas.

### D4. Cancel and deadline

`Server::history` gives the walk an `Arc<AtomicBool>`. A guard in the async call sets it when the call future drops: at the 60-second deadline of `serve::protocol`, at a cancel, or at the end. The walk checks the flag before the blob read and before each commit, and returns the error `cancelled` when it is set (finding 3). Without it, a dropped call would keep its blocking task, and retries would pile up walks.

### D5. Items

`filter` holds `name`, `path`, `change`, and `order`. `name` or `path` must be present, else the tool error is `give name or path`. `path` keeps only files whose path starts with it, as `path` of `commit_changes` does (finding 10).

With `name`: each node with that `name` in `added`, `changed`, or `removed` of an entry of `diff(pre, post, path)` gives one item `{commit, change, file, kind, qn?}`. Then, inside one commit, a `removed` item and an `added` item with the same kind and the same `qn` (the qualified name without the module prefix, by the rule of `commit_changes` D5), in two different files, each the only one with that key among the removed and the added items of that commit, become one item `{commit, change: "moved", file, from, kind, qn?}`: `file` is the new file, `from` the old one (finding 1). A rename of a file moves its nodes, so it gives `moved` items, not a removal and an addition.

Without `name`: each entry of `diff(pre, post, path)` gives one item `{commit, change, file}`. `change` is `added` or `removed` from the file status, else `changed`. An `added` file whose `File` node is the source of a `RENAMED_FROM` edge of this commit becomes `{commit, change: "renamed", file, from}`, and the `removed` item of `from` in the same commit goes away. A rename counts when its new or its old path starts with `path`, so a file renamed out of `path` still shows where it went (pre-merge review finding 3). An edge of this commit is an edge of `post.lineage` after the first `pre.lineage.len()` edges, when `pre.lineage` is a prefix of `post.lineage`. The target of the edge must be a `File` node of `pre` that is not in `post` (finding 4). When the prefix test fails, the walk sets no `renamed_from` for that commit.

`qn` follows the rule of `commit_changes` D5. `sig` is present when two items of one commit have the same `file`, `name`, and `qn`, the overload rule of `changes_list` (finding 11). Each item of a commit whose two folds have different engine fingerprints carries `engine_changed: true` (finding 6). `commit` is the full sha.

`change` (a list of `added`, `changed`, `removed`, `moved`, `renamed`; absent or empty: all) keeps only those items. A bad value is the tool error `bad change item <value>`.

### D6. Order, limit, and result

`order` is `newest` (the default, as `git log`) or `oldest`. Inside one commit, the items keep the order of `diff`: by file, then `added`, `changed`, `removed`. The walk always runs oldest first, because the folds need it. For `oldest`, the walk stops when it has `limit + 1` items. For `newest`, it walks to the end and keeps the last `limit` items, newest first. `limit` is 50 by default and 500 at most.

The result is `{"changes": {"items": [...], "truncated": bool}, "untagged": n}`, with the page under a key as in `commit_changes` (finding 11). `truncated` is true when the walk found more items than `limit`. `untagged` counts every walked non-merge commit with no accepted tag or with no tagged first-parent ancestor; the walk counts it before the folds, so an early stop does not change it. The 1 MiB cap of `tools::cap` cuts whole items from the end of `changes.items`. The result has no `view` block.

A question "which commit added X" asks `order: oldest` and `change: ["added"]`. A question "which commit removed X" asks the default `newest` and `change: ["removed"]`, so a symbol that came back and went again gives its last removal first.

### D7. Cost and the prefilter

A fold through `GraphRepo::chain` starts four git processes. The first version folded every commit: about 14 seconds per call on the benchmark repository (195 commits), and 2.2 seconds of it in `accepted_tag`, one git process per commit.

The walk now:
- reads the subjects of all tag targets in one `git log` (`accepted_tags`), and runs `is_ancestor` only for an alias tag; a target that the batch misses, such as an annotated tag object, goes through `graph_commit_source` alone, and one parse function, `subject_source`, reads every subject (pre-merge review finding 4);
- reads the delta blob of every commit with a graph commit of its own in one `cat-file --batch`, and checks the header of each (see below);
- collects the ids of the `add_node` records whose `name` equals `name`, or, without `name`, whose `file` starts with `path`;
- marks as relevant each non-merge commit whose delta has an `add_node` or `remove_node` record with one of those ids;
- folds and compares only the relevant commits.

The prefilter trusts a delta only when the delta is the step that the walk compares (pre-merge review findings 1 and 2). The walk reads the blob `deltas/<src>.jsonl` of the graph commit `c(s)`, where `src` is the source sha that its subject names. The delta is trusted when its header names `s` as `source_sha` and the tag of `b(s)` as `parent_graph_rev`. Two real cases fail that test: `giraph init` on a commit that is not the root writes a root delta, and `giraph backfill` can tag a commit below a commit whose alias tag names an older graph commit. A commit whose delta is not trusted, or whose blob is missing, is relevant without the id test, so the walk compares it.

For a trusted delta the prefilter is sound. Each item names a node that `between` reports as added, changed, or removed. In a trusted step, an added node has an `add_node` record in the delta, a removed node has a `remove_node` record, and a changed node has both with one id. Each such node has the name or a file of the filter in some `add_node` record of a read blob, so its id is in the set. The walk reads the blobs of all commits with a graph commit of their own, merges and gap commits included, for the ids. A rename needs the `add_node` record of a `File` node under `path`, of the new or the old path.

The test `same_as_commit_changes` compares `history` with `commit_changes` for every commit, on the repository of D8 and on a repository with a late `init` and a `backfill` below an alias tag.

On the benchmark repository a call takes 0.5 to 2.5 seconds, by machine load. The 60-second deadline and D4 bound a call. An index of history is the next step if a large repository needs it.

### D8. Tests

- `crates/giraph/tests/serve.rs`, on a repository with these commits:
  1. `a.py` defines `f` and `g`.
  2. A change of the body of `f`, and two new lines above `g`.
  3. `git mv a.py b.py`.
  4. A removal of `f` from `b.py`.
  5. On a side branch from 4, `c.py` defines `h`; a merge of that branch into the main line.
- `name` `f`, `order` `oldest`: exactly `added` (1, `a.py`), `changed` (2, `a.py`), `moved` (3, `b.py` from `a.py`), `removed` (4, `b.py`), in that order. Default order: the same items, newest first.
- `name` `g`: no item of commit 2 (a span move).
- `name` `f`, `change` `["removed"]`: one item, commit 4.
- `path` `b.py`, `change` `["renamed"]`: one item of commit 3 with `from` `a.py`. `path` `a.py`, `change` `["renamed"]`: no item.
- `name` `h`: one `added` item at the side-branch commit, none at the merge.
- A commit made with no hook: `untagged` is 1, and the next commit's items carry `base`.
- `limit` 1: one item and `truncated` true.
- Neither `name` nor `path`, and `change` `["nope"]`, are tool errors. The result has no `view` key.
- `crates/giraph/src/history.rs` unit test: the base recurrence on a hand-built order with a merge and an untagged commit.
- `crates/giraph/tests/serve.rs` `tools_change_nothing_in_the_graph_repository` calls `history` too.

## No TLA+ model

No TLA+ model: the walk is a sequential, read-only loop over immutable graph objects and one snapshot of the tags. It is a pure function of the commit graph, that snapshot, and the objects. It shares no state with other calls: its fold cache is private, and the only shared datum is the cancel flag, which it only reads to stop early. The cache is a pure memo, so its policy cannot change an answer, and the prefilter only skips commits that cannot give an item (D7). The base rule and the tag rule are the ones that `add-commit-changes-tool` checked with TLC in `design.tla`; D2 computes the same base by recurrence, and the D8 unit test checks the recurrence on a hand-built order. The test `same_as_commit_changes` checks the walk against `commit_changes`, which calls `tagged_base`. The design review of this change accepted the waiver under these conditions (finding 13).

## Risks / Trade-offs

- [The walk reads every delta blob once per call] → D7. The deadline and the cancel flag bound it; `order: oldest` with `limit` ends it early.
- [The tag subjects go to `git log` as arguments] → `ARG_MAX` caps them near 25,000 commits; `--stdin` is the next step.
- [`history` leaves out span-only moves, and `git log -L` does not] → Two benchmark keys held such commits (q34 `4f487ca`, q35 `fec7dbe`, where the function did not exist yet). An audit of the function text at each key commit removed them, and the corpus header states the rule.
- [A merge whose side branch has an untagged commit loses the changes of that commit] → The merge is not walked (D2). `untagged` counts the gap, and `giraph backfill --all` tags every commit. The benchmark repository has a tag for every commit.
- [A move pairs only one node per key and commit] → Two removed or two added nodes with one key stay `removed` and `added`.
- [The archive order of two changes] → This change modifies requirements that `compact-answers` modifies. Archive `compact-answers` first (tasks 7.1).
