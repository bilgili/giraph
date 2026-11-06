## Context

`run::Ctx::embed_commit` sends the absent nodes of one graph commit to the model in chunks of 32 texts (`BATCH`). `Embedder::embed` passes each chunk to `fastembed`, which pads the chunk to its longest text (`PaddingStrategy::BatchLongest`) and truncates each text to 2048 tokens (`MAX_TOKENS`).

Measured peak memory in MiB above the peak of the model load, for `jinaai/jina-embeddings-v2-base-code` on the ONNX Runtime CPU provider (macOS, 48 GB host). The load peak is about 2.8 GiB. The values are the lifetime peak footprint from `/usr/bin/time -l`. Each text is `"a "` repeated `l` times, so it has about `l` tokens.

| texts | tokens | peak above the load |
|---|---|---|
| 1 | 512 | 1044 |
| 1 | 1024 | 4594 |
| 1 | 1200 | 6299 |
| 1 | 2048 | 16720 |
| 8 | 512 | 12345 |
| 81 | 50 | 9590 |
| 8 | 2048 | killed (out of memory) |

The memory grows about linearly with the count of texts and about quadratically with the padded length. Short texts cost more per token: 81 texts of 50 tokens take 118 MiB per text. The CPU memory arena of ONNX Runtime is not the cause. With the arena off, one text of 2048 tokens and a mixed run of 234 texts take the same peak.

On macOS, `ru_maxrss` from `getrusage` leaves out compressed pages and reads low. A first set of measurements used it and was up to 40% low.

## Goals / Non-Goals

**Goals:**
- The estimated memory of each model call stays at or below the budget that the user sets, less the peak of the process after the model load.
- Short texts go to the model in large calls; long texts go in small calls.
- The default budget is 8 GiB.

**Non-Goals:**
- A change of `model_fp` by the budget. The token limit (D7) and the precision (D8) change `model_fp` on purpose.

## Decisions

### D1. The embedder owns the split

`Embedder::embed` receives any count of texts. It counts the tokens of each text with the tokenizer of the loaded model. The tokenizer applies the same truncation as the model call. The pure function `model::pack` sorts the texts by token count and makes groups. A group of `n` texts whose longest text has `l` tokens costs `n * cost(l)`. A group grows while its cost stays at or below the budget. The embedder runs one model call for each group, with `batch_size` equal to the group size. Then it puts the vectors back in the input order.

The embedder owns the split because only it knows the token counts and the architecture. `run.rs` and `serve` do not change their calls. `run::BATCH` stays at 32, so one chunk and one insert transaction do not change.

Discarded: a split in `run.rs`. It has no tokenizer, so it can only count characters. Discarded: the `batch_size` argument of `fastembed`. It is a fixed count and does not see the length of the texts.

### D2. The budget setting

The system reads the budget from `--max-memory <size>` of `giraph embed`, else `GIRAPH_EMBED_MAX_MEMORY`, else the git config key `giraph.embedMaxMemory` of the source common config, else 8 GiB. This is the order of the model setting (MCP D6). The drain child of the watcher reads the variable and the key. A size is a positive integer with an optional unit `k`, `m`, `g` or `t`, an optional `i`, and an optional `b`, in any case. Each unit is a power of 1024. A bad size is an error before the model loads.

The budget limits the whole process. After the model loads, the embedder reads the peak memory of the process: the lifetime peak footprint on macOS, `ru_maxrss` on other systems. The budget of one model call is the budget less that peak. The peak is a little higher than the memory in use, so the error is on the safe side. When the budget is at or below that peak, each text runs alone (D4). The default model takes about 3 GiB, so the default leaves about 5 GiB for one model call.

`giraph embed`, `giraph search`, and the drain child resolve the budget in `Ctx::open`. The drain child gets the environment of the watcher, so the git config key is the reliable source for it. A bad size is a transient error for a queue line: the drain keeps the line and tries again. The MCP server embeds one query text and uses the default budget. The budget is per process. Drains in two worktrees, a manual embed, and the MCP server each have their own model and budget.

### D3. The cost model

`cost(l) = 4 * layers * l * (7 * heads * l + 64 * hidden)` bytes. The embedder reads `num_hidden_layers`, `num_attention_heads` and `hidden_size` from the `config.json` of the model. When a field is absent, it uses 12 layers, the vector dimension count as `hidden`, and `hidden / 64` heads. For the default model, the formula gives 4032 bytes per square token and 2.36 MB per token. The estimate is above each row of the table: 122 MiB per text at 50 tokens (118 measured), 20736 MiB at 2048 tokens (16720 measured). A unit test holds each row. The margin at short texts is 3%.

The constants come from one model on one provider, for each precision (D8). The budget is the adjustment for another host or model.

Discarded: a measure of the real memory during the call. A call that is too large fails or swaps before the measure can act.

### D4. A text over the budget runs alone

When the cost of one text is over the budget of one model call, the embedder puts the text in a group of its own and runs it. It writes one line to standard error with the count of these texts. With the default model and the default budget, the estimate of a text over about 930 tokens is over the budget of one model call. Such a text can take up to 17 GiB at 2048 tokens. The real floor of the peak is the cost of one text at the token limit. Only a lower token limit removes it (D7).

Discarded: a truncation that depends on the budget. The vector of a key would then depend on the budget of the process that embedded it. The store keys vectors by content and `model_fp`, so two hosts with different budgets would store different vectors under one key.

### D5. The chunk of the embed step stays at 32

`run::BATCH` stays at 32. The sort inside a chunk of 32 keeps one long text from padding the short texts. A larger chunk saves its work later. Its long texts could then take longer than the deadline of the drain child (1800 s), and the drain would never commit a chunk.

Discarded: a chunk of 256. It gives larger model calls for short texts, but it puts the deadline of the drain at risk and loses more work on a stop.

### D6. One text per call for dynamic quantization

`fastembed` puts one model call into one tensor. Dynamic quantization sets one range over that tensor, so the vector of a text depends on the other texts of the call. For such a model, the embedder gives each text a call of its own. The vector of a text then does not depend on the budget. For other models, a different group changes a vector by floating-point rounding only. Rows of a dynamic model that came from calls of 32 texts stay in the store; `model_fp` does not change.

### D7. A setting for the token limit, default 1536

The token limit was the constant 2048. It becomes a setting: `--max-tokens <n>` of `giraph embed` and `giraph search`, else `GIRAPH_EMBED_MAX_TOKENS`, else the git config key `giraph.embedMaxTokens`, else 1536. `model::Settings::resolve` resolves the model name, the memory budget, and the token limit in one place. `Ctx::open` and the MCP server call it.

The token limit is already an input of `model_fp` (add-embedding-store D9). A new limit therefore gives a new vector space: the rows of the old limit stay, and the next embed fills the new one. The default changes from 2048 to 1536, so the first embed after an upgrade embeds the whole graph again. `giraph search` and the MCP server must resolve the same limit as the embed, or the coverage row is missing. For this reason, the git config key is the recommended source.

At 1536 tokens, the estimate of one text is about 12 GiB with the default model. This is less than the 20 GiB at 2048, but it is still more than the default budget. D4 still applies to such a text.

Discarded: a limit that the budget sets. D4 gives the reason.

### D8. A setting for the precision, default fp16

The repository of the default model holds three ONNX files: `model.onnx` (fp32), `model_fp16.onnx`, and `model_quantized.onnx` (int8, dynamic quantization). The `fastembed` list names only `model.onnx`. The embedder loads the bytes itself, so it can load any of them. The setting is `--precision fp32|fp16|int8` of `giraph embed` and `giraph search`, else `GIRAPH_EMBED_PRECISION`, else the git config key `giraph.embedPrecision`. With no setting, the precision is fp16 for the default model and fp32 for every other model. A model whose weights are in external data has no such files, so a precision other than fp32 is an error for it.

The default depends on the model name only. A first design loaded the fp16 file when a request for it succeeded, else the fp32 file. A review found that an offline host, or an error of Hugging Face during a drain, then picked fp32 and started a re-embed under another `model_fp`. The fp16 constants of `Arch` were also measured on one model only. Another model with an fp16 file that does not fuse the attention would get an estimate about 28 times too low.

`model_fp` hashes the bytes of the loaded file, so each precision has its own vector space. `Arch` has its own constants for fp16: its export fuses the attention, and its memory is much lower. The int8 file uses the fp32 constants.

Measured on 52 pieces of 40 lines of real Rust code, with a budget of 8 GiB, a token limit of 1536, and the lifetime peak footprint:

| precision | peak | time | cosine to fp32 (mean, minimum) | same nearest neighbour as fp32 | overlap of the 5 nearest |
|---|---|---|---|---|---|
| fp32 | 7.4 GiB | 17.4 s | 1, 1 | 52 of 52 | 1.00 |
| fp16 | 3.8 GiB | 12.2 s | 1.0000, 1.0000 | 52 of 52 | 1.00 |
| int8 | 4.3 GiB | 18.2 s | 0.991, 0.986 | 45 of 52 | 0.93 |

A first run of this table gave times up to 70 times longer. It ran after a run that had filled the swap of the host, so its times are not valid.

Measured fp16 peaks above the load (about 0.9 GB): 1 text of 1536 tokens 359 MiB, 8 texts of 1536 tokens 2672 MiB, 32 texts of 1024 tokens 5313 MiB, 256 texts of 50 tokens 1036 MiB. No vector held a NaN or an infinite value.

The int8 file quantizes the weights and the inputs of the matrix products. Dynamic quantization needs one text for each model call (D6), so int8 is the slowest. Without a budget, fp32 on 49 of these texts reached a peak footprint of 94 GB and did not finish.

Discarded: int8 as the default. It uses more memory than fp16 and moves 7 of 52 nearest neighbours. Discarded: an 8-bit float. ONNX Runtime on the CPU has no 8-bit float kernels for this model.

### D9. Options and the drain child

`--model`, `--max-tokens`, and `--precision` set inputs of `model_fp`. The drain child and the MCP server read only the environment and the git config. An embed with such an option fills a vector space that the drain and the MCP server do not read. `--model` already works like this (add-embedding-store D12), so the new options follow it. The documentation tells the user to set these values in git config.

Discarded: options only for the budget, and the inputs of `model_fp` only from the environment and git config. It is the safer seam, but it removes options that the user asked for and changes `--model`.

A model setting that does not resolve does not stop `giraph mcp`. The MCP server writes the error to standard error and does not list the semantic search tool. The other tools stay available. A setting that resolves but fails at load, for example an unknown model name or an absent precision file, fails each call of the tool, because the model loads at the first call.

## No TLA+ model

No TLA+ model: `pack` is a pure function with one owner. `embed` runs on one thread. The change adds no state, no concurrency, and no new ordering. The order of insert and coverage row (add-embedding-store D5) does not change. A property test of `pack` replaces a model: the groups are a partition of the texts, each group of more than one text is at or below the cap, and the groups are in ascending token count.

## Risks / Trade-offs

- [The cost model is wrong for another model or provider] → The budget is the adjustment. A model with fewer layers or heads gets a lower estimate from its `config.json`.
- [The default budget does not hold for long texts] → D4 runs them alone and reports them. A lower token limit is the fix. It changes `model_fp` and makes a full re-embed, so it is a separate decision.
- [The token count runs the tokenizer twice] → Tokenization takes a small part of the time of a model call.
- [The budget is measured once] → The embedder reads the peak after the model load only. A long drain child does not see later growth. The budget limits the estimate of each model call, and the spec says so.
- [Freed memory stays in the footprint] → A mixed run of 234 texts at 8 GiB peaked about 1.7 GiB above its largest single call. The allocator keeps freed pages of earlier calls in the footprint.

## Measured result

The kernel footprint of the whole process, from `/usr/bin/time -l`, for 234 texts:

| texts | budget | peak footprint |
|---|---|---|
| 234 of 50 tokens | 6 GiB | 5.2 GiB |
| 234 of 50 tokens | 12 GiB | 11.2 GiB |
| 200 of 50, 30 of 400, 4 of 1200 tokens | 8 GiB | 10.7 GiB (the 4 long texts run alone, D4) |

With texts in the budget, the peak stays in the budget. A text over the budget runs alone and sets the peak.
