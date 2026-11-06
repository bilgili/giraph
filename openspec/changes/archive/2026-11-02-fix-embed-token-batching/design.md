# Design: embed memory and token-aware batching

Design state: **REVIEWED**, revision 4. The archived design of `add-embedding-store` is cited as "ES Dn". The archived design of `embed-memory-budget` is cited as "MB Dn". Revision 2 folded the design review (findings E10 to E19, see "Design review"). Revision 3 records the root cause that the measurements of the review found, and replaces the fixed padded lengths of revision 1 by one session option. Revision 4 moves the change onto main after `embed-memory-budget` (giraph 0.6.0); see "Reconciliation with embed-memory-budget on main".

## Context

The embed step (`embed::run::Ctx::embed_commit`, ES D4) collects the embeddable live nodes of one graph commit, asks the store for the absent keys, and embeds the absent nodes. On main at 0.6.0 it cuts the absent keys into chunks of `BATCH = 32`, builds the embed text of each chunk, calls `TextEmbed::embed` once per chunk, and inserts the rows of the chunk in one transaction.

Since `embed-memory-budget`, the embedder sorts the texts of one embed call by token count and packs them into model calls (MB D1). The function `pack` grows a model call while the estimated memory stays in a cap. The cap is the memory budget (`--max-memory`, default 8 GiB) less the peak of the process after the model load (MB D2). The estimate `Arch::cost` uses constants that MB D3 measured on the default model. The token limit is a setting with the default 1536 (MB D7). The precision is a setting; with no setting, it is fp16 for the default model and fp32 for every other model (MB D8). With dynamic quantization, and with `int8`, each text runs in a model call of its own (MB D6).

`fastembed` 7.5.0 tokenizes a model call with `PaddingStrategy::BatchLongest` and truncates to the token limit. It creates the session with graph optimization level 3, the default memory arena, and one intra-op thread per core. Its `InitOptionsUserDefined` exposes the execution providers, the token limit, the thread count, and session config entries.

Terms (the terms of the current spec): an **embed call** is one `TextEmbed::embed` call. A **model call** is one ONNX run inside an embed call. Revisions 1 to 3 called these a "model call" and a "batch".

### Measurements

All on the giraph repository at `caebcb4` (6,255 embeddable nodes), before `embed-memory-budget`: default model `jinaai/jina-embeddings-v2-base-code` in fp32, token limit 2048, release build with `--features embed`, macOS on Apple Silicon, 48 GB. `giraph embed --vectors sqlite:<scratch>` on a clone with its own graph repository from `giraph init`, under `/usr/bin/time -l`, with a watchdog that kills the process at a resident set size (RSS) cap.

| Build | Peak RSS | Wall time | Note |
|---|---|---|---|
| before (`caebcb4`, `BATCH = 32`) | 19.9 GB | 5.8 s | killed by the watchdog at 19 GB; still growing |
| revision 1 (five padded lengths, 8192 tokens per model call, arena on) | 10.0 GB | 6.7 s | killed at 8 GB; still growing |
| revision 2 (2048 tokens per model call, at most 8 texts, arena off) | 6.0 GB | 69 s | killed at 6 GB; growing 70 MB per second |
| **revision 3** (revision 2 plus `ReshapeFusion` off) | **6.3 GB** | **369 s** | **completed: 6,255 nodes embedded** |
| release 0.6.0 (`embed-memory-budget`, `ReshapeFusion` on, fp16, token limit 1536) | 9.7 GB | 2,564 s | benchmark session; host load 18 to 33 |
| **revision 4** (this merge: 0.6.0 plus the 8-text and 2048-token limits, `ReshapeFusion` off, arena off) | **3.4 GB** | **808 s** | **completed: 6,255 nodes embedded**; fp16, token limit 1536; process tree, sampled twice a second; host load 9 to 20 |

The rows of revision 4 and release 0.6.0 use the defaults of 0.6.0 (fp16, token limit 1536) and a process-tree RSS sample. The earlier rows use fp32 and `time -l`. The two groups do not compare exactly.

One model call, one process each, maximum RSS from `time -l`, loaded model alone 3.07 GB:

| Model call | Peak above the model, `ReshapeFusion` on | Peak above the model, `ReshapeFusion` off | Time, off |
|---|---|---|---|
| 8 texts × 120 tokens | 2.3 GB | 0.1 GB | 0.3 s |
| 8 × 250 | 5.4 GB | 0.4 GB | 0.5 s |
| 4 × 505 | 6.8 GB | 0.3 GB | 0.5 s |
| 8 × 505 | — | 0.3 GB | 1.3 s |
| 2 × 1015 | 9.3 GB | 0.4 GB | 0.5 s |
| 8 × 1015 | — | 0.7 GB | 4.9 s |
| 1 × 2040 | 17.3 GB | 1.4 GB | 0.7 s |
| 4 × 2040 | — | 2.05 GB | 5.3 s |
| 8 × 2040 | — | 2.05 GB | 8.0 s |

The same model file in the Python package `onnxruntime` 1.31.0 and 1.31.1 (the Microsoft build) runs `[1, 2048]` with 1.0 GB above the model at every optimization level. The crate `ort` 2.0.0-rc.15 links its own build of ONNX Runtime 1.31.0. With that build and `ort` alone (no `fastembed`), optimization level 0 needs 1.5 GB above the model and levels 1 to 3 need 17 GB. Disabling only the optimizer `ReshapeFusion` through the session config entry `optimization.disable_specified_optimizers` gives the level-0 memory at level 3, and a run three times faster.

Two more facts from the probes: a model call of one fixed shape run 30 times holds a flat RSS (no leak per run), and with the arena on, RSS keeps the peak of every shape that ran (the arena never shrinks).

A later benchmark ran `giraph embed` of main at 0.6.0 (fp16, token limit 1536, memory budget 8 GiB) on the giraph repository: 2,564 s and a peak of 9.7 GB. So the memory budget of `embed-memory-budget` alone does not fix the problem.

## Goals / Non-Goals

**Goals:**
- Peak memory of one model call under about 2 GB above the loaded model with the default model, independent of the repository size.
- `giraph embed` completes on the giraph repository.
- No change to `emb_key`, `model_fp`, the store schema, or the rows.
- One test that fails when a model call exceeds the token budget or the text count.

**Non-Goals:**
- A faster embed step. Fewer padding tokens and the faster runs are side effects.
- A setting for the token budget or the text count. Constants are enough until a user needs another value. The memory budget of MB D2 stays the setting of the user.
- A change of the default precision, of the token limit, or of the cost constants of `Arch`.
- A change to the search path beyond the session options. A search embeds one text.
- A fix of the optimizer in `ort` or ONNX Runtime. This change works around it and names it.

## Decisions

### D1. The embedder owns the model calls; the step owns the transaction size

The seam is `TextEmbed::embed(&[String]) -> Vec<Vec<f32>>`. The contract is: any number of texts in, one vector per text out, in input order. The `fastembed` embedder splits an embed call into model calls inside this call (MB D1, D2). The embed step does not know a model call. It cuts the absent keys into chunks of `KEY_BATCH` (1000) keys, builds the texts of one chunk, calls `embed` once, and inserts the rows of the chunk in one transaction. `KEY_BATCH` is the row limit per transaction of the spec ("Content-addressed write") and the key limit of `absent_keys`, so the limit has one owner. The test model (`test:<dims>`) embeds each text alone and needs no model calls.

Why: only the embedder knows the tokenizer, so only it can count tokens. A chunk of 1000 texts gives `pack` enough texts to sort; a chunk of 32 sorts only 32 texts. A crash loses at most the work of one chunk (up to 1000 texts, where `BATCH = 32` lost 32); the next run finds the inserted keys absent no more.

Discarded alternative: a method `token_len` on the trait and the planner in the step. It spreads one concern over two modules and gives the test model a method it does not need.

### D2. A token budget and a text count bound one model call

`TOKEN_BUDGET = 2048` padded tokens and `MAX_BATCH = 8` texts per model call. `pack` sorts the texts of an embed call by token count. It grows a model call only while the model call holds at most `MAX_BATCH` texts, `count × longest <= TOKEN_BUDGET`, and the estimate of MB D2 stays in the cap. Sorting keeps the padding of a model call small. So the longest texts run alone, texts of up to 1024 tokens run in pairs, texts of up to 256 tokens run eight at a time. A text over `TOKEN_BUDGET` runs alone. This happens only when the user sets a token limit over 2048. A compile-time assertion keeps the default token limit at or below `TOKEN_BUDGET`.

Why these values: the attention scores of one model call are `count × 12 heads × longest² × 4 bytes` per buffer, at most `TOKEN_BUDGET × longest × 48` bytes, 201 MB at 2048 tokens. The measurements fix the rest: one text of 2048 tokens peaks at 1.4 GB above the model; four of them peak at 2.05 GB and take 5.3 s, against 4 × 0.7 s one at a time. So a bigger budget costs memory and gains no time for long texts. `MAX_BATCH` bounds the short model calls: eight texts of 1015 tokens peak at 0.7 GB. The measured peak of every allowed model call is under 1.5 GB above the model. `TOKEN_BUDGET` and `MAX_BATCH` apply to every model, so a larger `--max-memory` does not increase the throughput of a small model above these bounds; this limit is intentional.

Why the token count comes from `Tokenizer::encode` of the model tokenizer: with `BatchLongest`, a single encoding gets no padding, so its length is the unpadded count after truncation to the token limit, special tokens included. No clone, no second tokenizer. MB D1 already counts tokens this way.

Discarded alternatives:
- A budget of 8192 tokens (revision 1): four texts of 2048 tokens peak at 2.05 GB and run no faster than one at a time.
- Five fixed padded lengths with filler texts (revision 1). It was a guess at a per-shape arena growth; the root cause is D3. The fillers made a search run a full model call for one text (review E11).

### D3. Two session options: `ReshapeFusion` off, memory arena off

The embedder creates the session with the config entry `optimization.disable_specified_optimizers = ReshapeFusion` and the CPU execution provider with `with_arena_allocator(false)`. Both go through `InitOptionsUserDefined` of `fastembed`.

`ReshapeFusion` is the root cause of the memory peak (see "Measurements"): with it, one run of one text of 2048 tokens needs 17 GB and 4 s; without it, 1.4 GB and 0.7 s. The optimizer is part of level 1, and `fastembed` fixes level 3, so disabling the one optimizer by name is the only lever. The Microsoft build of the same ONNX Runtime version does not show the problem, so the cause is in the build that `ort` links, not in the model.

The arena keeps the peak of every shape that ran, so with it the process holds the sum of the worst model calls of each shape. Without it, a run returns its memory, and the RSS of the full run oscillates between 1.3 GB and 4.4 GB around the loaded model. The cost is one allocation per tensor per run, which the measurements do not show.

Discarded alternatives:
- Optimization level 0. Not reachable through `fastembed`.
- A fork of `fastembed`, or an own session with `ort` and an own tokenizer and pooling. Much more code, and `model_fp` names the `fastembed` version as the owner of pooling and normalization.
- Padding to a few fixed lengths. It cannot fix a per-run peak of 17 GB.

### D4. The crate `ort` becomes a direct dependency

The type of the CPU execution provider option (`ort::ep::CPU`) is not re-exported by `fastembed`. The crate is in the lock file at 2.0.0-rc.15 through `fastembed`. `Cargo.toml` adds it as an optional dependency of the feature `embed`, same exact version, `default-features = false`. Cargo unifies the features with those of `fastembed`, so nothing new is compiled.

### D5. The vectors do not depend on the model call

The store is content-addressed (ES D1) and the first writer wins (ES D5). The embed text, the template version, the token limit, and `model_fp` do not change. The padded positions carry attention mask 0, so a float model ignores them in attention and in mean pooling; a different model call changes a vector only in float rounding, as it did with `BATCH = 32`. The two session options change no floating-point operation of the model as far as the measurements show: the arena is an allocator, and `ReshapeFusion` rewrites shape subgraphs. Neither option is an input of `model_fp`. The spec has no rule on the order of insertion, so a sort by token count changes no observable behaviour. `model_fp` stays, so no row is embedded again.

A dynamically quantized model derives its quantization scale from the whole activation tensor, so its vectors depend on the other texts of the model call. MB D6 runs each text of such a model in a model call of its own, and so does `--precision int8`. Revision 3 refused such models in `Embedder::load`. Revision 4 drops the refusal: MB D6 already makes the vectors independent of the model call, and the refusal would remove the shipped option `--precision int8`.

## Reconciliation with embed-memory-budget on main

Main shipped `embed-memory-budget` (giraph 0.5.0, then 0.6.0) after revision 3 of this change. Both changes bound the memory of one model call. This section gives one owner to each concern.

| Concern | Main (`embed-memory-budget`) | This change, revision 3 | Owner after revision 4 |
|---|---|---|---|
| Split of an embed call | `pack(lens, cap, cost)`, sorted | `plan(lens)`, sorted | `pack` in `embed/model.rs`. It takes the bounds of D2 next to the cap. `plan` is dropped. |
| Bound of one model call | Estimate `Arch::cost` in the memory budget | `TOKEN_BUDGET`, `MAX_BATCH` | All three bounds in `pack`. A model call grows only while each bound holds. |
| Root cause of the peak | None | `ReshapeFusion` off, arena off (D3) | The session options of D3, new on main. |
| Chunk of the step | `BATCH = 32` | `KEY_BATCH` (1000) | `STEP_CHUNK = KEY_BATCH` in `embed/run.rs` (D1). |
| Token limit | Setting, default 1536, input of `model_fp` | Constant `MAX_TOKENS = 2048` | The setting of MB D7. The constant is dropped. |
| Precision | Setting, default by model name (MB D8) | None | MB D8, unchanged. |
| Dynamic quantization | Each text alone (MB D6) | Refused | MB D6. The refusal is dropped (D5). |
| `model_fp`, `emb_key`, schema | Unchanged by the budget | Unchanged | Unchanged. The session options are not inputs of `model_fp`. |

The `Arch` constants for fp32 come from runs with `ReshapeFusion` on. With D3, the real memory of a long fp32 text is about 12 times lower than the estimate. Revision 4 keeps the constants, so the estimate is an upper bound. For fp32, the cap can cut a model call of medium texts before `MAX_BATCH`, and the embedder can report a long text as over the budget when it is not. For fp16, the default of the default model, the `Arch` constants are small, so `TOKEN_BUDGET` and `MAX_BATCH` are the bound. New measurements with `ReshapeFusion` off for fp16 and int8 must come before a change of the constants.

Discarded alternative: remove the memory budget, `Arch`, and `peak_rss`, and keep only the bounds of D2. The bounds of D2 are measured in fp32 only. The removal would also drop the shipped option `--max-memory`, the variable `GIRAPH_EMBED_MAX_MEMORY`, and the git config key `giraph.embedMaxMemory`, and a key that a user set would become silently ignored. The kept estimate costs some speed in fp32 and never more memory.

## Risks / Trade-offs

- The optimizer name `ReshapeFusion` is a string that ONNX Runtime matches against its transformer names. A runtime that does not know the name ignores the entry. An upgrade of `ort` must repeat the one-model-call measurement (one text of 2048 tokens, `time -l`).
- The measurements use fp32 and a token limit of 2048. Revision 4 runs fp16 and a token limit of 1536 by default. Nobody has measured the full run of revision 4 with these defaults.
- The fp32 estimate of `Arch` is too high with D3 (see "Reconciliation"). The estimate is safe, but it can make fp32 model calls smaller than necessary.
- The arena is off for the search path too. A search embeds one text, so the cost is one run of allocations.
- The texts are tokenized twice (count, then run). Negligible next to inference.
- A crash now loses up to 1000 texts of work instead of 32.

## Design review

Reviewer: a Claude subagent (Opus) with the TLA+ model of `add-backfill-all`; no TLA+ model for this change: a pure planner with one owner and no concurrent state. Findings folded in: E10 (the arena can be turned off; measure before more planner code; the measurements then found `ReshapeFusion`), E11 and E15 (fillers and fixed padding dropped), E12 (dynamic quantization refused; revision 4 replaces the refusal by MB D6), E13 (one meaning per term), E14 (truncation wording in D2), E16 (the 2048 bucket runs alone), E17 (`KEY_BATCH` is the one owner of the chunk size), E18 (seam kept), E19 (spec delta updated). Revision 4 adds no state and no concurrency, so it needs no TLA+ model.
