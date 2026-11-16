## 1. Harness

- [x] 1.1 Stop when `tiktoken` or its encoding does not load; add `--allow-byte-estimate` and the estimate marks in `setup.json` and `summary.md` (design D1).
- [x] 1.2 Add the question type `importers` with its three recipes (design D3).
- [x] 1.3 Change the giraph recipes of `callers`, `callees`, `impact`, `tests`, `inherits`, `typeref`, and `at_rev` to one call (design D4).
- [x] 1.4 Add the corpus check that each question of these types has `args.file`; add `args.file` to the rows of `bench/questions/giraph.jsonl` that lack it (design D4).
- [x] 1.5 Record `calls`, `usage`, and `proven_share`, in total and for each language, in `setup.json`; show the total in the setup table (design D5).

## 2. Corpus

- [x] 2.1 Write `bench/questions/skinny.jsonl` with the questions of design D2. Take each key from `git grep` and the source at `fe91152f`.
- [x] 2.2 Update `bench/README.md` (design D3, D5, D6).

## 3. Verify

- [x] 3.1 Run the corpus on `skinny` with `tiktoken` and store the result under `bench/results/skinny-<date>/`.
- [x] 3.2 Run the `giraph` corpus and compare its hit counts with `bench/results/giraph-2026-11-06-v0.13.0`.
- [x] 3.3 Run `openspec validate bench-python-corpus --strict`.
