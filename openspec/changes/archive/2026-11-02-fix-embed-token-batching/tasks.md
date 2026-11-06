## 1. Planner

- [x] 1.1 Add `TOKEN_BUDGET` and `MAX_BATCH` to `embed/model.rs`, with the memory comment (design D2).
- [x] 1.2 Add the unit test: for several length lists, every model call holds at most `MAX_BATCH` texts, its count times its longest text is at most `TOKEN_BUDGET`, and every index appears once.

## 2. Embedder

- [x] 2.1 Add `ort` as an optional dependency of the feature `embed` (design D4).
- [x] 2.2 Create the session with `ReshapeFusion` disabled and the memory arena off (design D3).
- [x] 2.3 Implement `Embedder::embed` over the planned model calls: token counts from the model tokenizer, one run per model call, vectors in input order (design D2).
- [x] 2.4 Revision 3 refused dynamically quantized models. Revision 4 drops this task (design D5).

## 3. Step

- [x] 3.1 Replace `BATCH` by a chunk of `KEY_BATCH` keys in `embed/run.rs` and update the module comment (design D1).

## 4. Verify

- [x] 4.1 Measure peak RSS before and after with `/usr/bin/time -l`, and one model call per allowed configuration, and record them in the design.
- [x] 4.2 `cargo test --workspace --locked` and `cargo test -p giraph --features embed --lib embed::model`.
- [x] 4.3 Update `docs/embedding-store.md` with one section on memory.
- [x] 4.4 `openspec validate fix-embed-token-batching --strict`.

## 5. Reconciliation with embed-memory-budget (revision 4)

- [x] 5.1 Put the bounds of design D2 into `pack` next to the memory cap, and remove `plan`.
- [x] 5.2 Pass the token limit setting to `fastembed`, and remove the constant `MAX_TOKENS`.
- [x] 5.3 Keep each text of a dynamically quantized model alone (embed-memory-budget D6), and remove the refusal.
- [x] 5.4 Extend the property test of `pack` with the bounds of design D2.
- [x] 5.5 Merge the two memory sections of `docs/embedding-store.md` into "Memory budget".
- [x] 5.6 Move the spec delta to the requirement "Embeddable nodes and embed text" of the current spec.
- [x] 5.7 Measure a full `giraph embed` on the giraph repository with the defaults of revision 4 (fp16, token limit 1536), and record it in the design. Result: 3.4 GB peak, 808 s, 6,255 nodes embedded.
