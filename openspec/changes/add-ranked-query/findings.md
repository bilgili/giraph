# Findings: add-ranked-query

This file records the benchmark run of task 4.2 (design D14 and Risks).

## Run

- Result directory: `bench/results/giraph-2026-11-17-ranked-query`.
- Corpus: this repository (`gf-add-ranked-query`) at `93feaffd06096fcae8a1d52fcbaa71a272765174`.
- Questions: `q26` to `q30`, the question type `semantic`.
- Binary: the release binary without the feature `embed`. The tool list has no `semantic_search`, so the recipe is one `query` call.
- Token method: bytes divided by 4 (an estimate).
- Baseline: `bench/results/giraph-2026-11-06-v0.13.0`, the `giraph search <text> --k 5` recipe of a build with `embed`.

## Hits and tokens

| Question | `query` hit | `query` tokens | Baseline hit | Baseline tokens |
|---|---|---:|---|---:|
| q26 | yes | 673 | yes | 218 |
| q27 | yes | 316 | yes | 218 |
| q28 | yes | 326 | yes | 201 |
| q29 | yes | 312 | yes | 191 |
| q30 | yes | 343 | yes | 208 |
| Mean | 5/5 | 394 | 5/5 | 207 |

The hit rate is equal. `query` uses about 1.9 times the tokens of the baseline. The bytes/4 estimate counts a 32-character hex id about 3 times too low, so the real ratio is higher. The pre-merge review removed the repeat of the id and the name in `seeds` (design D10). This run measured the shape before that change.

The mean wall time is 0.030 s for each question with `query`. The baseline takes about 1.28 s for each question, because each `giraph search` call loads the model.

## Timing of the variant reads and of `counts()`

`GraphRead` has no timer. The wall time of the whole MCP call is an upper bound of each part (design, Deviations). `query` holds the variant reads and `counts()`. `graph_status` holds the same `counts()`. The store is SQLite.

| Corpus | `query` p95 | `graph_status` p95 |
|---|---:|---:|
| giraph | 49.1 ms | 14.4 ms |
| skinny | 77.8 ms | 32.5 ms |

The implementer kept the 95th percentile (p95) only. The 50th percentile is not recorded. Both values of `query` are far below the trigger of 500 ms in Risks. Thus the variant reads stay, and the one read of all symbol nodes is not measured. `counts()` stays, and the `count_nodes` read is not added.

## Constants

No constant changed. `SEED_MAX` stays 5, the tier weights stay 8, 4, 2, and 1, and `CAND_MAX` stays 2,000.

## Limits of this run

The corpus is mostly Rust. Its proven share is 0.002 (58 `CALLS` edges against 25,541 `USAGE` edges), and the Rust files have no `CALLS` edge. Thus the walk has almost no edge to follow. This run does not test the walk, the edges, `dfs`, or the budget fill. `WALK_NODES`, `WALK_EDGES`, and the halving of the walked score have no benchmark evidence. A later run on a corpus with a high proven share, such as the Python corpus `skinny` (proven share 0.174), can test them.
