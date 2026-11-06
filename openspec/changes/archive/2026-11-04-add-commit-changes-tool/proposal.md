## Why

The MCP (Model Context Protocol) server of giraph has no history tool. The agent benchmark on `main` (`bench/run.py`, results in `bench/results/giraph-2026-11-03/`) answers "what did commit Z change" with a `git grep` of the raw delta lines of that commit. One answer costs 6,300 to 10,400 tokens. These answers are 15 percent of all giraph tokens in the run.

The raw delta is a poor answer for three reasons:

- A `remove_node` record carries only an id. The agent cannot name a removed node from the delta.
- A changed node is a `remove_node` plus an `add_node` with the same id. The agent must pair the records to see a change.
- The engine re-adds a node when its line span moves, also when its body hash does not change. A commit that adds ten lines at the top of a file re-adds every node below them. The raw delta reports these nodes as changes.

A compact list of the names that a commit added, changed, and removed, grouped by file, answers the same questions. A projection from the raw answers gives 1,100 to 1,500 tokens before the span-only re-adds leave the list.

## What Changes

- A new MCP tool `commit_changes` with the arguments `rev`, `path`, and `limit`. The source repository resolves `rev` to a commit. The tool finds the graph commit of that commit through the tag `src/<sha>`, under the tag acceptance rule of the hook. It finds the base by the base rule of the hook: the nearest first-parent ancestor with an accepted tag now.
- The tool folds the graph commit of the base and of the commit through the fold cache of the server. It compares the two folds. It reads no delta file directly.
- The result groups the changes by file. Each file entry holds `added`, `changed`, and `removed` lists of `{name, kind, qn?, sig?}`, a `moved` count, and a `status` when the commit added or removed the file.
- A node whose only difference is its span goes into the `moved` count of its file. Any other difference (body hash, `exported`, label, name) makes it `changed`. A node whose signature changed (a new id with the same kind, file, and qualified name) counts as one changed node, not as a removal and an addition.
- The result names the source commit, its git parents, and the base source commit of the delta. For a merge commit, the delta is against the first parent. The result says so through its parents. For a commit that changed no graph content, the result has no file entries.
- The benchmark recipe `commit` in `bench/run.py` calls `commit_changes`. A new benchmark run records the hits, the precision, and the tokens of the `commit` questions q31 to q33.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: a new requirement "Commit changes tool"; "View resolution" and "Query tools" name the exceptions of the new tool.
- `agent-benchmark`: the `commit` recipe of giraph calls `commit_changes`.

## Impact

- `crates/giraph/src/graph/changes.rs` (new): the pure comparison of two graphs.
- `crates/giraph/src/sync/mod.rs`: `tagged_base`, the base rule of `ensure_tag` as one function.
- `crates/giraph/src/history.rs` (new): the resolution of `rev` to a source commit, its graph commit, and the graph commit of its base, and the two folds.
- `crates/giraph/src/repo/read.rs`: a read of the git parents of a commit.
- `crates/giraph/src/serve/tools.rs`: the schema, the argument parse, and the JSON shape.
- `crates/giraph/src/serve/mod.rs`: the call path. The tool reads no index store and no working delta. The fold cache lock recovers from poisoning.
- Tests in `crates/giraph/src/graph/changes.rs` and `crates/giraph/tests/serve.rs`.
- `README.md` and `docs/mcp-server.md`: the tool row.
- `bench/run.py`, `bench/README.md`, and a new result directory `bench/results/giraph-2026-11-03-commit-changes/`.

## Follow-up (not in this change)

A second tool `symbol_history` lists the commits that added, changed, or removed a qualified name, with the same body-hash rule. It replaces the shell greps over every graph tree in the benchmark types `history`, `first`, `removed`, and `renamed` (7.5 percent of the giraph tokens). It needs a walk over the first-parent chain of graph commits with one fold step per commit, and an index from name to commits. That walk and that index are a separate design.
