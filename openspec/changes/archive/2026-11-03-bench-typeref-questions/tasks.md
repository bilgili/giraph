## 1. Questions and recipes

- [x] 1.1 Derive the keys from the source at `7f66703`: every `fn` whose signature, from `fn` to the first `{` or `;`, names the type as a whole word.
- [x] 1.2 Add `q47` to `q49` to `bench/questions/giraph.jsonl`.
- [x] 1.3 Add the `typeref` recipe to the three backends in `bench/run.py`.
- [x] 1.4 Add the `typeref` row to the recipe table in `bench/README.md`.

## 2. Run

- [x] 2.1 Run the three new questions on the 0.8.0 setup, then all 49 questions into `bench/results/giraph-2026-11-03/`.
- [x] 2.2 Update `bench/results/giraph-2026-11-03/findings.md`.

## 3. Review

No TLA+ model: the change adds one fixed recipe per backend to a sequential script, with no state machine.

- [x] 3.1 Claude review of the diff (Sonnet: a bounded change in one module). Fold the findings in. Done: no serious findings; taken: the wording of q48, a narrower `-p` scenario, the GitNexus `ambiguous` status and the q49 limit in the findings; not taken: an `absent` decoy for q49 (it changes the scoring of one question for one backend) and a pathspec that drops `.md` files from the git recipe (the other git recipes search all files too).
- [x] 3.2 `openspec validate bench-typeref-questions --strict`.
