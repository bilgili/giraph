## Why

The benchmark harness (`bench/run.py`) has one corpus, for the `giraph` repository, which is Rust. Rust has no resolver, so that corpus does not measure proven edges. A manual benchmark of giraph 1.0.1 on the Python repository `skinny` found defects that the Rust corpus cannot show: calls through `self`, class instantiation, imports inside a function, and the files that import a module.

The manual benchmark also found a defect of the harness. Without `tiktoken`, the harness counts tokens as bytes divided by four. A 32-character hex node id is then 10 tokens. A byte-pair tokenizer gives about 35. One `callers` answer is 781 tokens by bytes and 1,260 by the tokenizer, while `git grep` output changes little. The results of `bench/results/giraph-2026-11-06-v0.13.0` use `bytes/4`, so they favour giraph.

The change `query-answer-economy` adds a node reference by name and the shape `brief`. The recipes do not use them yet.

## What Changes

- **BREAKING**: when `tiktoken` or its encoding does not load, the harness stops with an error. The option `--allow-byte-estimate` runs it with `bytes/4`, and the report then marks each token number as an estimate.
- A new corpus `bench/questions/skinny.jsonl` for the Python repository `skinny` at commit `fe91152f`.
- A new question type `importers`: which files import module M.
- The giraph recipes of `callers`, `callees`, `impact`, `tests`, `inherits`, `typeref`, and `at_rev` send `qn` and `file` in place of a `search_nodes` call. `callers` and `callees` send the shape `brief`. Each question of these types needs `args.file`.
- `setup.json` records the number of `CALLS` edges and of `USAGE` edges of the giraph graph and their ratio, in total and for each file extension.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-benchmark`: "Cost record" (the token method), "One recipe per backend and question type" (the one-call recipes), and two new requirements: "Python corpus" and "Proven share".

## Impact

- `bench/run.py` (the token method, the option, the recipes, the type `importers`, the corpus check, the edge counts), `bench/README.md`, `bench/questions/giraph.jsonl` (`args.file` where a row lacks it), new `bench/questions/skinny.jsonl`.
- The cost numbers of the stored results do not compare with a new run. The hit counts do.
- No change of a crate.
- This change needs the arguments of `query-answer-economy`. It lands after that change.
