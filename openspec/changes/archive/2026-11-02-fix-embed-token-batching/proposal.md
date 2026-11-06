# Fix: embed memory and token-aware batching

## Why

`giraph embed` on the giraph repository (6,255 embeddable nodes) reaches 19.9 GB of resident memory in 5.8 seconds and does not stop there (measured on `caebcb4`, see the design). The memory budget of `embed-memory-budget` does not fix it: main at 0.6.0 takes 2,564 seconds and peaks at 9.7 GB on the same repository. Two causes:

- The `ReshapeFusion` graph optimizer of the ONNX Runtime build that the crate `ort` bundles makes one run of the default model need about 4 KB per pair of padded tokens: 17 GB for one fp32 text of 2048 tokens. The same model in the Python package of the same ONNX Runtime version needs 1 GB. Disabling that one optimizer brings a run to about 1.5 GB and makes it three times faster.
- The memory arena of the ONNX Runtime keeps the peak of every model call, so the process holds the sum of the worst model calls. The embed step also sends only 32 texts per embed call, so the sort of `embed-memory-budget` sees only 32 texts.

## What Changes

- The embedder disables the optimizer `ReshapeFusion` and the memory arena of the ONNX Runtime through the session options of `fastembed`.
- The function `pack` of `embed-memory-budget` also bounds each model call (one ONNX run) by a token budget (2048 padded tokens) and a text count (8). Both are constants with a comment on the memory that they imply. The memory budget, the token limit, and the precision settings do not change.
- The embed step hands up to 1000 texts to one embed call and inserts the rows of that call in one transaction. The store rows, the keys, and `model_fp` do not change.
- A unit test checks that no model call exceeds the token budget or the text count and that every text lands in exactly one model call. A property test checks both bounds with the memory cap.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `embedding-store`: the requirement "Embeddable nodes and embed text" bounds each model call by the text count and the padded tokens, in addition to the memory budget.

## Impact

- `crates/giraph/src/embed/model.rs`: the two constants, the bounds in `pack`, and the session options of the `fastembed` embedder.
- `crates/giraph/src/embed/run.rs`: the step chunk size.
- `crates/giraph/Cargo.toml`: the crate `ort` becomes a direct optional dependency of the feature `embed`, for the type of the CPU execution provider option. It is already in the lock file through `fastembed`, same version.
- `docs/embedding-store.md`: the section "Memory budget".
- No change to the delta format, the vector schema, `emb_key`, or `model_fp`.
