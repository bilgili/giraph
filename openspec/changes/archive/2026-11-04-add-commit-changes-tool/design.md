## Context

The graph repository holds one graph commit per tagged source commit. The tag `refs/tags/src/<sha>` points to it. The tree of that graph commit holds the delta `deltas/<sha>.jsonl`. The hook makes the delta against the base `b`: the nearest first-parent ancestor of `<sha>` whose tag passes the acceptance rule D8 at that moment (`sync::ensure_tag`, check F7). The git parent of the graph commit is the graph commit of `b`. A root delta has no git parent.

A tag can also point to the graph commit of an ancestor. The hook writes this "empty-delta alias" when a commit changes no graph content (v1 AC-11). The acceptance rule D8 (`sync::tag_mismatch`) accepts a tag when the subject of its graph commit is `src <sha>`, or `src <b>` with `b` an ancestor of `<sha>`.

Tags are create-only, but they appear in any order. `giraph init` writes a root delta at `HEAD`; a later `backfill` tags the older commits and leaves that root delta in place. A commit that the hook skipped (rebase gate, supervise deadline) gets its tag later from `backfill`, after its children have tags against an older base.

A node id is `blake3(kind, file, qn, sig)`. The span, the body hash, the name, the label, and `exported` are payload, not identity. A delta that changes the payload of a node writes a `remove_node` and an `add_node` with one id (a replace, v1 D3). A node whose span moved is a replace with an equal body hash.

`sync::fold_at` folds a graph commit through a `FoldCache`. The cache is a pure memo: a graph commit is immutable, so an entry never goes stale. The fold of a graph commit reads one delta when the cache holds its git parent. The MCP server holds one `FoldCache` behind a mutex. The slot reset (`advance::fold_of`) uses it too and keeps one entry after each use (add-mcp-query-server N1).

## Goals / Non-Goals

**Goals:**
- One tool call answers "what did commit Z change" with names, grouped by file.
- A span-only re-add is not a change.
- The tool names removed nodes.
- The tool reuses the fold cache. It adds no reader of a single delta file.
- The answer is correct for every order in which tags appear.
- The tool says what a merge commit returns.

**Non-Goals:**
- A history of one symbol over many commits (`symbol_history`). See the follow-up in the proposal.
- Edge changes. An edge carries ids, and the question asks for names.
- Dep changes. A dep is a resolver probe and most dep paths do not exist (design review finding 4).
- Renames. A rename is one removal and one addition. The `RENAMED_FROM` lineage stays out of this result.
- The working tree. The tool reads committed history only.
- A diff between two arbitrary commits.

## Decisions

### D1. Owners and data flow

- `sync` owns the base rule. A new function `sync::tagged_base(repo, tags, sha)` returns the nearest first-parent ancestor of `sha` with an accepted tag, and that tag target. `ensure_tag` and the new tool both call it, so the F7 rule has one owner (design review finding 1).
- `graph::changes` (new, pure) owns the comparison rule. `changes::between(pre, post, path)` reads only nodes. It calls no git.
- `history` (new) owns the resolution and the cache use. `history::commit_changes(repo, cache, rev, path, limit)` resolves `rev`, picks the two graph commits, folds them through `sync::fold_at`, and calls `changes::between`. It returns an owned `CommitChanges`.
- `repo::read::parents(dir, commit)` (new) returns the git parents of a source commit.
- `serve::tools` owns the schema, the argument parse, and the JSON shape.
- `serve::Server::call_once` runs the tool on the blocking pool with the fold cache of the server. The tool skips the view, the index store, the slot advance, and the working overlay. So it also works when the index store is broken.

Data flow: `rev` → `resolve_commit(source)` → `sha` → `tags()` → `accepted_tag(sha)` = graph commit `c` → `tagged_base(sha)` = `(b, p)` → `fold_at(p)`, `fold_at(c)` → `between(fold(p).graph, fold(c).graph)` → `CommitChanges` → JSON → `cap`.

The design does not read `deltas/<sha>.jsonl` and pair its records. The delta has no names for removals, so the tool needs a fold of the base anyway. With that fold in the cache, the fold of `c` normally costs one delta read and one apply.

### D2. Resolution of `rev`

`history::resolve` runs steps 1 to 5 without the fold cache; `history::compare` runs step 6 and the folds under the cache lock (pre-merge review finding 3).

1. `repo::resolve_commit(source, rev)` gives the full sha. It uses `--end-of-options`, so `rev` cannot be an option. An unknown `rev` is a tool error.
2. `repo.tags()` reads all tags once. `sync::accepted_tag(repo, tags, sha)` gives `c`. No accepted tag is the tool error `no graph commit for <sha>; run giraph backfill`.
3. `parents(source, sha)` gives the git parents.
4. With no git parent, `sha` is a root commit: `base` is null and the first fold is the empty graph.
5. Else `sync::tagged_base(repo, tags, sha)` gives `(b, p)`. No tagged ancestor is the tool error `no graph commit on the first-parent chain of <sha>; run giraph backfill`. The tool does not compare against the empty graph here: that would list every node of the repository as added (finding 1, the init snapshot root).
6. When `p == c`, the commit changed no graph content. The result has no file entries, and the tool folds nothing.

The design does not take the git parent of `c` as the base. Three real states make it wrong (design review finding 1, checked with TLC in `design.tla`, part H):

- The init snapshot root: `c` has no git parent, but `b` has a tag now.
- A revert behind an alias: `b` got its tag after `sha`, and `sha` reverts `b`. The tag of `sha` aliases an older commit, so the graph side says "no change".
- A wrong `base`: the git parent of `c` can be an alias target, which names another source commit than the real base (5 of 191 deltas in the benchmark repository).

The tool takes no lock in the graph repository. It reads immutable objects and create-only tags.

### D3. Comparison rule

`between(pre, post)` walks the nodes of both graphs in id order. The structural kinds `File`, `Module`, and `Folder` never enter a list. Every other node falls in one class:

- **added**: the id is in `post` only.
- **removed**: the id is in `pre` only.
- **moved**: the id is in both, and the nodes differ only in `span`.
- **changed**: the id is in both, and the nodes differ in another field: body hash, `exported`, label, or name.
- unchanged: equal nodes. Not reported.

Then the rule pairs a removed node and an added node with equal `(kind, file, qn)`, when each of `pre` and `post` has exactly one node for that key. The pair is one **changed** node (the `post` node). A signature change gives a new id, because `sig` is part of the id; this pairing reports it as a change of one function. A key with two or more nodes in one graph (overloads) stays as removals and additions, also when only one overload is removed and one added (pre-merge review finding 2). The rule counts the candidate keys in one pass over each graph.

The brief named the body hash as the only test for "changed". The design also counts a change of `exported`, label, or name (design review finding 6). In TypeScript the `export` keyword sits outside the definition node, so the body hash does not see it. An export flip is a real change; only a span move is not.

A `File` node in `post` only gives `status: "added"`. A `File` node in `pre` only gives `status: "removed"`. A `File` node that differs in any field gives a file entry with no status. So a commit that edits only a comment still lists the file.

A file entry exists only when its `File` node or one of its list-kind nodes differs. Deps do not create an entry: a dep change alone comes from a rebuild of a file that the commit did not touch (finding 4). Entries sort by file path. Each list sorts by `(qn, sig, kind)`.

Decision for span-only re-adds: the result keeps a per-file `moved` count and drops the nodes. The count tells the agent that the file changed in more places than the lists show. A list of moved names would bring back most of the noise that this tool removes.

Known limit (finding 7): `body_hash` hashes the bytes of the definition node. In Python, TypeScript, and Java a class node holds its methods, so a method edit also lists the class as `changed`. Rust `impl` blocks are separate, so the benchmark does not show this. The design keeps the class in the list: the class did change, and a filter rule per language is a separate decision.

### D4. Merge commits and multi-commit deltas

The base of a merge commit is its first parent when that parent has a tag. The comparison then holds every change that the merged branch brings to the first-parent line, the same as `git diff <merge>^1 <merge>`. The result has `parents` with two or more shas, so the agent can see a merge.

When an untagged commit sits between `base` and `sha`, the comparison spans more than one commit. The result names `base`. The agent compares `base` with the first entry of `parents`.

The design does not compute a merge against its second parent, or a "merge-only" change. The question "what did the merge bring in" is the first-parent answer.

### D5. Result shape

```json
{"commit": "<sha>", "parents": ["<sha>", ...], "base": "<sha>" | null,
 "engine_changed": true,        // only when the two folds have different engine fingerprints
 "files": {"items": [
   {"file": "src/a.rs", "status": "added",
    "added": [{"name": "f", "kind": "Function"}],
    "changed": [{"name": "call", "kind": "Method", "qn": "Server.call"}],
    "removed": [{"name": "from", "kind": "Method", "qn": "Error.from", "sig": "(e: io::Error)"}],
    "moved": 3}
 ], "truncated": false}}
```

- An empty list, a zero `moved`, and an absent `status` are left out.
- `qn` is the qualified name with the qualified name of the file module and its `.` cut off. It is present only when it differs from `name`. For a top-level function it is absent; for a method it names the owner. When the qualified name does not start with the module prefix, `qn` is the full qualified name. The module qualified name comes from the `Module` node of the file in `post`, else in `pre`.
- `sig` is present only when two entries of one list have the same `name` and `qn` (overloads, finding 8).
- `engine_changed` is true when the engine fingerprint of `pre` differs from that of `post` (v1 G15). The lists then include changes that the new engine makes, not only the commit. A root commit has no `pre` fingerprint and no flag.
- The result has no `view` block. History does not depend on the source `HEAD` or the working tree.

### D6. Limits and the path filter

`path` (optional) keeps only the files whose path starts with it. An agent uses it to read one part of a large or truncated answer (finding 8). `limit` (default 50, at most 500) caps the number of file entries, with `truncated` true when it cuts the list. The 1 MiB cap of `tools::cap` then cuts whole file entries from the end of `files.items`. Lists inside a file entry are not pages; `cap` does not cut them.

### D7. Fold cache use

The tool runs these steps on the blocking pool under one acquisition of the cache mutex (finding 3):

1. `fold_at(p)`, then `keep_only(p)`. The cache now holds `p` only.
2. `fold_at(c)`. When `p` is the git parent of `c` (the normal case), this reads one delta.
3. `get(p)` and `get(c)` give two shared borrows. `between` compares them.
4. `keep_only(p)`.

The tool does not call `advance::fold_of`: that function calls `keep_only` per fold, so step 3 would find no `p`. It does not release the lock between the folds: another request could evict `p` (TLC: `SafeCompare` fails with `SplitLock`).

`keep_only(p)`, not `keep_only(c)`, at both points (finding 2, TLC: `MemBound` and `Answered` fail with `keep_only(c)`):

- The cache holds at most two folds during the call, and one after it, also when a slot reset left a third fold in the cache.
- A call that passes the 60 s tool deadline runs on in its blocking task. With `keep_only(c)` it would evict `p`, and every retry would fold the chain from the root again. With `keep_only(p)` a retry finds `p` and folds one delta.
- A second question about the same commit folds one delta. A question about the child of `c` folds two deltas from `p`.

The cost: a question about a commit with no cached ancestor folds the chain from the root.

A root commit has no base fold. The tool folds the commit, compares it with the empty graph, and keeps that fold (`keep_only(c)`), inside `MemBound`.

`Server::call` sends `commit_changes` to its own path before the corrupt-store retry. The tool reads no store, and its error text holds the client's `rev`, so a text match there must never rebuild the slot (pre-merge review finding 1). The tool keeps the request deadline and cancellation of the protocol layer.

A panic while the tool holds the lock would poison the mutex. Every later slot reset would then fail. The cache inserts only whole folds, so the tool and `fold_of` take the guard of a poisoned lock with `PoisonError::into_inner` (finding 3).

The lock blocks a concurrent slot reset for the time of up to two folds. The reset needs a fold only when the slot cannot advance by deltas. The design accepts this wait.

### D8. Tests

- `graph::changes` unit tests on hand-built graphs: a span-only move (moved count, no list entry); a body change (changed); an `exported` change (changed); a removal (removed, with its name); an addition; a signature change (paired as one changed node); two overloads (not paired, `sig` present); a file added and a file removed (status); a `File` node change alone (entry with no lists); a dep change alone (no entry); `qn` cut to the local name; the `path` filter.
- `sync` keeps its tests; `tagged_base` has the old F7 behaviour.
- `crates/giraph/tests/serve.rs` through `Server::call` on a real repository with hooks: a body change and a span-only move in one commit; a removal; a merge commit with `--no-ff` whose result lists the function of the merged branch and two parents; a commit with no graph change; a short sha `rev`; an unknown `rev`; a commit with no tag; a root delta written before its parent got a tag (the init snapshot case).

## TLA+ model

The design review wrote `design.tla` and `design.cfg` beside this file. The model has two parts:

- Part H: tags from the hook, from a failed hook and a later backfill, and from an init snapshot. It checks that the pre side gives the true history (`HistoryCorrect`) and the true base (`BaseCorrect`).
- Part C: the shared fold cache, the mutex, the slot reset, and retries after the tool deadline. It checks `SafeCompare` (both folds present at the compare), `MemBound` (at most two folds), and the liveness property `Answered`.

TLC results:

| Configuration | Result |
|---|---|
| This design (`design.cfg`: source-side base, `keep_only(p)`, one lock) | All invariants and `Answered` hold, 4,320 states |
| Graph-parent base (the first draft) | `HistoryCorrect` and `BaseCorrect` fail: init tags commit 1 as a root, backfill tags 0, the result lists everything as added |
| `keep_only(c)` (the first draft) | `MemBound` fails (cache holds P, C, H); `Answered` fails (a retry loop with cache {C}) |
| Lock released between the two folds | `SafeCompare` fails |

Run: `sany design.tla`, then `tlc design.tla -config design.cfg`.

## Risks / Trade-offs

- A question about an old commit with no cached ancestor folds the whole chain (about 0.5 s for 195 commits of this repository). → The cache keeps the base fold, so questions about the same or neighbour commits are fast. A fold index per commit is a separate change.
- `engine_changed` results can list many nodes. → The flag tells the agent why; `path` narrows the answer.
- The `(kind, file, qn)` pairing can join two different nodes when one is removed and an unrelated one with the same qualified name is added in the same commit. → That case is a replacement of the definition, and "changed" is the right word for it.

## Known limits

- `qn` cutting needs the module qualified name as a prefix of the definition qualified name. For Java and Go, and for `__init__.py` and `index` modules, the prefix differs, so `qn` is the full qualified name (D5 fallback).
- `cap` drops a whole file entry. One file entry over 1 MiB (a root commit, an engine change, a large generated file) cannot be read, because `path` does not narrow below one file.
- In a shallow clone, the boundary commit has no parents in git. The tool treats it as a root commit and lists every node as added.
- No test covers `engine_changed` end to end: it needs graph commits from two engine fingerprints. The JSON test covers the flag.

## Design review log

Reviewer: Claude Opus, independent, effort xhigh. Findings and their fate:

1. BLOCKER, pre side from the git parent of the tag target. Fixed: D1, D2 (source-side base rule, `sync::tagged_base`).
2. SHOULD-FIX, `keep_only(c)`. Fixed: D7 (`keep_only(p)` twice).
3. SHOULD-FIX, lock scope and poisoning. Fixed: D7.
4. SHOULD-FIX, deps are resolver probes. Fixed: deps out of the result, D3.
5. SHOULD-FIX, the spec delta conflicts with "View resolution" and "Query tools". Fixed: MODIFIED entries in the spec delta.
6. NOTE, `moved` hides `exported` flips. Fixed: D3 (only a span-only difference is a move).
7. NOTE, a class repeats its methods. Kept, recorded as a known limit in D3.
8. NOTE, no follow-up for truncated results; overloads print the same. Fixed: `path` filter (D6), `sig` on collision (D5).
9. NOTE, benchmark: hits kept, q31 precision stays about 0.56 because the commit changed four more files than the key lists. Recorded; the findings report it.

## Pre-merge review log

Reviewer: Claude Opus, independent, over `git diff main...HEAD`. No blockers. Findings and their fate:

1. SHOULD-FIX, the corrupt-store retry of `Server::call` matches error text, and the tool echoes `rev`. Fixed: `commit_changes` takes its own path in `call`, before the retry (D7).
2. SHOULD-FIX, the pairing counted only removed and added nodes. Fixed: counts over each whole graph (D3); test `overload_that_stays_blocks_the_pairing`.
3. SHOULD-FIX, the resolution ran under the cache lock. Fixed: `history::resolve` and `history::compare` (D2).
4. SHOULD-FIX, test gaps. Fixed: no tagged ancestor, `limit` and `truncated`, the alias tag target, and a JSON test for `qn`, `sig`, `status`, `moved`, and `engine_changed`. `engine_changed` end to end stays untested (Known limits).
5. SHOULD-FIX, `docs/mcp-server.md` said each result has a `view` object. Fixed.
6. NOTE, `only_span_differs` listed fields. Fixed: struct update, so a new field counts as a change.
7. NOTE, `qn` cutting for Java, Go, `__init__`, `index`. Recorded in Known limits.
8. NOTE, one file entry over 1 MiB. Recorded in Known limits.
9. NOTE, every resolve failure read as `unknown revision`. Fixed: the error now carries the git message. `accepted_tag` reading a git error as "no tag" predates this change and stays.
10. NOTE, shallow clones. Recorded in Known limits.
11. NOTE, the root case of D7. Fixed: D7 states it.
12. NOTE, `tasks.md` unchecked. Fixed.
