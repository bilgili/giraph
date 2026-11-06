## Why

After OpenSpec changes `compact-answers` and `add-commit-changes-tool`, the agent benchmark (`bench/results/giraph-2026-11-04-compact/`) uses 32,812 giraph tokens over 49 questions. The history questions use 13,268 of them, which is 40 percent:

| type | question | tokens | recipe |
|---|---|---:|---|
| `renamed` (q43, q44) | which path did file F have before | 5,631 | three shell `git grep` calls over every graph tree |
| `removed` (q41, q42) | which commit removed X | 4,287 | three shell `git grep` calls, then `git log` |
| `first` (q37 to q40) | which commit added X | 2,068 | a lookup, a shell `git grep`, then `git log` |
| `history` (q34 to q36) | which commits changed X | 1,014 | a lookup, then a shell `git grep` |

The recipes read the raw delta records: ids, body hashes, spans. A `remove_node` record carries only an id, so a recipe must pair it with an `add_node` of an older delta to name it. A span move re-adds a node, so the raw records report it as a change. `history` q35 finds one of its two commits.

`commit_changes` already answers "what did one commit change" with these rules. The same rules, applied to every commit and filtered by name or file, answer the four history questions in one MCP (Model Context Protocol) call each.

## What Changes

- A new MCP tool `history` with the optional arguments `name`, `path`, `change`, `order`, `rev`, and `limit`. At least one of `name` and `path` is required.
- The tool walks every commit that `rev` (default `HEAD`) reaches. For each tagged non-merge commit, it compares the fold of the base with the fold of the commit by the code of `commit_changes`.
- With `name`, each item is one node with that name that the commit added, changed, moved to another file, or removed: `{commit, change, file, from?, kind, qn?}`. Span-only moves are not items.
- Without `name`, each item is one file under `path` that the commit added, changed, renamed, or removed: `{commit, change, file, from?}`. A rename comes from the `RENAMED_FROM` lineage of the commit.
- `change` keeps only some changes. `order` is `newest` (default) or `oldest`.
- The result is `{changes: {items, truncated}, untagged}`.
- The walk uses a private fold cache that keeps one fold per open base, and it stops when its call ends. It does not read the index store or the working delta, and its result has no `view` block.
- `history::compare` and the walk share a new `history::diff`.
- The benchmark recipes `history`, `first`, `removed`, and `renamed` call `history`.
- The answer keys of q34 and q35 leave out one commit each that does not change the function (`4f487ca`, `fec7dbe`). An audit of the function text at each key commit found them; the corpus header states the rule.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: a new requirement "History tool"; "View resolution" and "Query tools" name `history` beside `commit_changes`.

## Impact

- `crates/giraph/src/history.rs`: new functions `diff` and `walk`.
- `crates/giraph/src/repo/read.rs`: a new function `walk_order`.
- `crates/giraph/src/sync/mod.rs`: `accepted_tags`; `crates/giraph/src/repo/read.rs`: `commit_subjects`, `delta_blobs`.
- `crates/giraph/src/serve/tools.rs`: the schema, the argument parse, and the JSON of `history`.
- `crates/giraph/src/serve/mod.rs`: `history` runs on the blocking pool apart from the view, with a cancel flag.
- `crates/giraph/tests/serve.rs`: a test on a small repository.
- `README.md`, `docs/mcp-server.md`: the tool row.
- `bench/run.py`, `bench/README.md`: four recipes; `bench/results/giraph-2026-11-04-history/`: a rerun with `findings.md`.
