## Why

An AI coding agent can answer questions about a repository in three ways: with bare git, with GitNexus, or with giraph. Nobody has measured what each way costs the agent (calls, bytes, tokens, time) or how often each way gives the right answer. giraph claims one advantage that the other two do not have: a graph for every commit, so questions about history get symbol-level answers. The claim needs numbers.

## What Changes

- Add `bench/`, a benchmark harness in Python 3 with no dependencies outside the standard library. `bench/run.py <repo>` runs a question corpus against the backends `git`, `gitnexus`, and `giraph`, and writes `results.jsonl`, `summary.md`, `setup.json`, and the raw output of every call.
- Add `bench/questions/giraph.jsonl`, a corpus of 46 questions about the giraph repository with an answer key for each. The corpus covers definitions, callers, callees, impact, file members, trait implementors, file dependencies, tests, search by meaning, and six history types: the symbol-level changes of a commit, the commits that changed a function, the first implementation, the removal of a function, the old name of a renamed file, and the callers of a function at an old commit.
- Add `bench/README.md`, which explains how to run the harness on any repository and how to write a corpus.
- Add `bench/results/giraph-<date>/`, one full run on the giraph repository, with `findings.md`.

## Capabilities

### New Capabilities

- `agent-benchmark`: the harness, the corpus format, the recipes, the scoring, and the report.

### Modified Capabilities

None.

## Impact

- New directory `bench/`. No Rust code changes. No change to the `giraph` binary or its documentation. The run needs giraph 0.4.0 or newer, which has the embed memory budget.
- The harness clones the corpus repository into a work directory and runs `giraph init`, `giraph backfill`, `giraph embed`, and `gitnexus analyze` in the clone. The source repository stays as it is.
- The run needs a `giraph` binary built with the feature `embed`, and a local `gitnexus` on `PATH`.
