## 1. Harness

- [x] 1.1 Write `bench/run.py`: recorder, MCP stdio client, token counter, scorer, report writer, and the three backends with one recipe per question type.
- [x] 1.2 Write `bench/questions/giraph.jsonl`: 46 questions with answer keys taken from the code and from `git log`, each marked with the tool classes that can answer it.
- [x] 1.3 Write `bench/README.md` in Simplified Technical English: how to run on any repository, the corpus format, the recipes, the metrics.
- [x] 1.4 Guard every setup step with a memory limit (design D3b). The embed memory itself is fixed in giraph 0.4.0 (`embed-memory-budget`).

## 2. Run

- [x] 2.1 Build `giraph` 0.4.0 with `cargo build --release -p giraph --features embed`.
- [x] 2.2 Run the harness on the giraph repository at `7f66703` with the backends `git`, `gitnexus`, `giraph`.
- [x] 2.3 Write `bench/results/giraph-<date>/findings.md`: what each backend wins, token cost per answered question, setup cost, limits of the method.

## 3. Review and merge

- [x] 3.1 Design review by a subagent (no TLA+ model; see `design.md`). Fold the findings in.
- [x] 3.2 `openspec validate add-benchmark-harness --strict`.
- [x] 3.3 Claude pre-merge review of `git diff main...add-benchmark-harness` (Opus); fold the findings in. Done: 15 of 16 findings taken; finding 1 (merge deltas make the removal recipe miss) was contradicted by the run (both removal questions hit) and taken only as `--no-merges` on the final sort.
- [x] 3.4 Merge into `main` and archive this change. Merged as the fast-forward to `5f39670`; archived with release 0.7.0.
