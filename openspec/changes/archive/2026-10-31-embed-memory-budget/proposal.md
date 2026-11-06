## Why

`giraph embed` sends the absent nodes of a graph commit to the model in fixed batches of 32 texts. `fastembed` pads each batch to its longest text, up to 2048 tokens. The attention memory of one model call grows with the batch size times the square of the padded length. One long function in a batch makes all 32 texts cost 2048 tokens. On a large first embed the process uses many gigabytes and puts the host under memory pressure. The user cannot limit this.

## What Changes

- The embedder splits each model call into sub-batches. The estimated working memory of each sub-batch stays at or below a memory budget.
- The embedder sorts the texts by token count before it splits them, so one sub-batch holds texts of similar length.
- A new setting gives the memory budget: `--max-memory <size>`, else `GIRAPH_EMBED_MAX_MEMORY`, else the git config key `giraph.embedMaxMemory`, else 8 GiB.
- A new setting gives the token limit: `--max-tokens <n>`, else `GIRAPH_EMBED_MAX_TOKENS`, else the git config key `giraph.embedMaxTokens`, else 1536. The old limit was the constant 2048. **BREAKING**: the token limit is an input of `model_fp`, so the new default embeds the whole graph again.
- A new setting gives the precision of the model file: `--precision fp32|fp16|int8`, else `GIRAPH_EMBED_PRECISION`, else the git config key `giraph.embedPrecision`, else fp16 when the model has an fp16 file. **BREAKING**: the default file changes, so `model_fp` changes. With the default model, fp16 uses about half of the peak memory of fp32 and gives the same nearest neighbours.
- The budget covers the whole process: the embedder subtracts the peak memory after the model loads.
- A model with dynamic quantization gets one text per model call, so its vectors do not depend on the budget.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `embedding-store`: the requirement "Embeddable nodes and embed text" adds the memory budget of a model call. The requirement "Store selection and configuration" adds the sources of the budget.

## Impact

- `crates/giraph/src/embed/model.rs`: the budget resolver, the size parser, the packing function, and the sub-batches of `Embedder`.
- `crates/giraph/src/embed/run.rs`: the option `--max-memory`, and the budget in `Ctx::open`.
- `README.md` and `docs/embedding-store.md`: the new setting.
- `model_fp` has no new input. For a model without dynamic quantization, a different group changes a vector by floating-point rounding only, as the chunks of 32 already do.
- A text whose estimate is over the budget still runs, alone. With the default model, one text at the 1536-token limit can take about 12 GiB.
