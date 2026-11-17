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

## 4. Review fixes

- [x] 4.1 Make the recipes proven-only by default; move `include_unproven` to the corpus header; keep it always on for `typeref`; remove `proven_only` from the questions (design D4).
- [x] 4.2 Make the scorer read an expected sha that has no letter, bounded by non-alphanumerics; add `60678710` to s23.
- [x] 4.3 Run the skinny corpus against the giraph binary from before the Python proof rules and store it as the control.
- [x] 4.4 Make `proven_share()` safe (try/except, `proven_share_error`, skip on a nonzero `index_exit`, parse `add_` lines with `json.loads`); count by file extension (design D5).
- [x] 4.5 Resolve the corpus revision before the clone; re-pin `giraph.jsonl` to `93feaff`; add `skip` to the history questions; run the giraph corpus and compare it with v0.13.0.
- [x] 4.6 Warn on a nonzero setup exit; record repository names, the commit, and the `tiktoken` version; document the limit of `import_pattern`; add `importers` to `NEEDS_FILE`; document the stored `proven_share`.
- [x] 4.7 Re-derive the keys s03, s04, s05, s06, s09, s10, s18, s19 of `skinny.jsonl` from the source; fix the counts in design D2.

## 5. Review fixes (branch review)

- [x] 5.1 Modify "Type-reference questions": the giraph recipe is one `impact` call with `qn` and `file`; `file` is required.
- [x] 5.2 Name `importers` in the types that need `args.file`.
- [x] 5.3 Correct and shorten the sentences of `bench/README.md`.
- [x] 5.4 Run `openspec validate bench-python-corpus --strict`.
