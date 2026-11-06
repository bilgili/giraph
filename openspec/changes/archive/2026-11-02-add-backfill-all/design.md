# Design: `giraph backfill --all`

Design state: **REVIEWED**, revision 2. The archived design of `add-giraph-v1` is cited as "v1 Dn". Revision 2 folds the design review (findings E1 to E9, see "Design review").

## Context

`backfill::backfill` (v1 D13, D14) owns target selection and the lock cadence. `sync::ensure_tag` owns every computation: for a commit `s` without a tag, it walks the first-parent chain of `s`, takes the first ancestor with an accepted tag as the base (F7: a tag that fails the D8 rule is never a base), computes the delta from the base to `s`, writes the graph commit, and creates the tag. With no tagged ancestor it writes a root delta. A commit that changes no affected partition gets an alias tag that points at the graph commit of its base, and no delta file (v1 G3). The hooks call the same function, so a merge commit gets its delta against its first parent (spec "Commit and merge deltas").

Today the targets are the first-parent chain of `HEAD`, oldest first, from `<rev>` or the root up to the first tagged commit. A commit on a merged branch is never a target.

## Goals / Non-Goals

**Goals:**
- One command tags every commit reachable from `HEAD`.
- Each delta that the command writes has the first parent of its commit as its base, the same as the hook would compute.
- `--since` keeps its behaviour and its tests.

**Non-Goals:**
- Commits that `HEAD` does not reach (other branches, reflog). `--all` means "all commits reachable from `HEAD`", not "all refs".
- A progress line per commit.
- A faster fold for branch switches.

## Decisions

### D1. Targets of `--all`: topological order, parents before children

The targets are `git rev-list --topo-order --reverse HEAD`, minus the commits that have a tag. `--topo-order` prints no parent before all of its children; `--reverse` turns that into no child before all of its parents. So when the loop reaches a commit, its first parent has a tag: either from before the run, or from an earlier step of this run. `ensure_tag` then takes the first parent as the base when its tag is accepted (I1). A root commit (no parent) gets a root delta. An untagged root of a second line of history gets its own root delta.

The requirement is only "every first parent before its child", because `ensure_tag` reads the first-parent chain alone. `--topo-order` gives that and keeps each line of history contiguous, which bounds the cache misses of D3. The default order of `rev-list --reverse` sorts by commit date and reaches a branch before its fork point when the branch has older dates (TLC `design_skew.cfg`). Without `--reverse` the first target has no tagged parent (TLC `design_noreverse.cfg`).

A reachable commit whose tag fails the D8 rule stays a tagged commit: the loop never computes it, because `ensure_tag` on such a tag returns the conflict error. Its children get a farther base or a root delta. The command prints one line per such tag that is the first parent of a target, so the user sees why; a run with no targets checks nothing.

Why not every untagged commit in any order: `ensure_tag` would take a farther ancestor as the base when the parent is not tagged yet, and the parent would later get its own delta from a different base. The tags would still be correct, but the deltas would not be the ones the hooks compute.

### D2. One function, one scope; the HEAD repair runs last for `--all`

`backfill(repo, scope)` takes `Scope::FirstParent { since }` or `Scope::All`. Target selection branches on the scope; the loop (lock, `ensure_tag`, note, unlock) and `gc --auto` are shared. The command line maps `[]` and `["--since", rev]` to `FirstParent` and `["--all"]` to `All`; any other form is a usage error. The `All` arm filters out every tagged commit; the `FirstParent` arm keeps its `take_while` up to the first tagged commit.

The F4 repair step (`sync::run` with no targets) runs first for `--since`, as today: the task of this change keeps `--since` unchanged, and an untagged `HEAD` is reached there only after a missed hook. For `--all` it runs after the loop. If it ran first and `HEAD` had no tag, it would tag `HEAD` against the nearest tagged first-parent ancestor, and the loop could not give `HEAD` its first-parent delta (TLC `design_f4first.cfg`). `HEAD` is the last target of the topological list, so the loop tags it against its first parent; F4 then moves the graph `HEAD` only (TLC `design_f4last.cfg`). Trade-off: the graph `HEAD` is repaired at the end of a long run; any hook run repairs it earlier.

When a loop step fails, `--all` still runs the F4 step and then returns the first error (review F6). Without this, a commit that always fails stops each rerun before the repair of the graph `HEAD`. In the model, this is the `F4Post` transition from `phase = "loop"` with `pc <= Len(targets)`. The model has no failed loop step, so TLC does not check this path. On success the order stays `Loop`, then `F4Post`, which the three `design_f4last*.cfg` runs check. After a failed step, `HEAD` can have no tag. F4 then tags `HEAD` against the nearest accepted tag on its first-parent chain, as a hook does (D4). The test `backfill_all_repairs_head_after_a_failed_target` shows this case.

The return value counts the tags that this run created (the `created` flag of `ensure_tag`). A target that a hook tagged between two steps is not counted. For `--since` this changes the count only in that race.

Discarded alternative: a second function `backfill_all`. It duplicates the loop and the F4 step.

### D3. The fold cache keeps one graph

The loop keeps only the fold of the last graph commit (`FoldCache::keep_only`). In first-parent order the next target folds forward from it. In topological order a switch to another line of history finds no cached fold for the base, and `fold_at` reads the delta chain of the base from the root. The misses fall on the first mainline child after each merged branch and on each merge of another root. Cost: O(merges × first-parent depth) delta applications, quadratic on a history where every mainline commit is a merge. Memory stays one graph. Accepted for this change; a cache that keeps a fold until its last child in the target list is processed is a change to `FoldCache`, not to this command.

### D4. Tags are the only state

The target list is computed once, from the tags and the `HEAD` at the start. If a hook tags a target while the loop runs (a user commits during the backfill), `ensure_tag` sees the tag and returns it without a write. The loop takes the graph lock per target, so no two writers compute one commit at the same time (v1 D13). A delta that another writer (a hook, a fetch adoption) writes during the run follows the hook rule: its base is the nearest accepted tag at that time, which may not be the first parent (TLC `design_hooks.cfg`). The deltas that the loop writes keep the first-parent base (TLC `design.cfg`).

### D5. Bisect and rebase

During a bisect or a rebase the F4 step skips the `HEAD` repair (v1 E3 gate). The loop still tags every commit reachable from the detached `HEAD`, also commits that the rebase later discards. Those tags are harmless: `post-rewrite` keeps the tags of old commits too. The README says so; the command does not refuse.

## Invariants

- I1. For every target `s` with a parent, at the time the loop reaches `s`, the first parent of `s` has an accepted tag (`sync::accepted_tag`), or a tag that fails the D8 rule.
- I2. After the run, every commit reachable from the `HEAD` that the target read used has a tag.
- I3. The set of tags that existed before the run does not change (tags are create-only, v1 D8).
- I4. Every delta that the loop writes has `base_source_sha` equal to the first parent of its commit and `parent_graph_rev` equal to the graph commit of the first parent's tag, when that tag is accepted.

## Risks / Trade-offs

- A long history means a long run. Each target takes and releases the lock, so hooks run in between. Same as `--since`.
- `--topo-order` on a big repository walks the whole history in git before the first delta. Accepted; `rev-list` is fast next to one delta.
- Each `ensure_tag` call reads the whole first-parent chain and every tag: O(N) per target, O(N²) for the run. Pre-existing in `sync`; accepted here.

## Design review

Reviewer: a Claude subagent (Opus) with a TLA+ model, before implementation. Model: `design.tla`, main config `design.cfg`, ten variant configs `design_*.cfg`, results in `design.tlc.log`. The model holds 9 commits as git builds them (a merged side branch and a second root), every subset of start tags, rejected tags, alias tags, and another writer between two steps.

| Config | Result |
|---|---|
| `design.cfg` (topological order, F4 first, another writer, aliases) | no error over 2,975,551 states: I1, I2, I3, the first-parent base of every loop delta, termination |
| `design_f4last.cfg` (F4 after the loop) | no error: every delta of the run has the first-parent base |
| `design_noreverse.cfg` (no `--reverse`) | I1 violated |
| `design_skew.cfg` (default order, older dates on the branch) | I1 violated |
| `design_fponly.cfg` (first-parent scope) | I2 violated |
| `design_rejected.cfg` (a start tag fails D8) | the child gets a root delta (D1, last paragraph) |
| `design_f4first.cfg` (F4 first, `HEAD` untagged) | `HEAD` gets a non-first-parent base (D2) |
| `design_hooks.cfg` (another writer) | a hook delta gets a farther base (D4) |
| `design_f4last_hooks.cfg` (F4 after the loop, two other-writer steps) | no error over 2,268,820 states: I1, I1 with accepted tags, I2, I3, the first-parent base of every delta of the run, termination |
| `design_f4last_rejected.cfg` (F4 after the loop, rejected start tags, one other-writer step) | no error over 3,945,906 states: I1, I2, I3, termination |

The last two rows come from the second pre-merge review (F4). They check the shipped order of `--all` with other writers and with rejected tags.

Findings folded in: E1 (accepted tag in I1, a line per rejected tag), E2 (F4 after the loop for `--all`), E3 (spec wording "that `--all` writes"), E4 (alias in the spec scenario and the test), E5 (the order requirement and the skewed dates in the test), E6 (cost bound in D3), E7 (I2 wording, D5), E8 (`filter`, created count, "reachable from `HEAD`" in the usage), E9 (wording).
