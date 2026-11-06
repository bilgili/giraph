## 1. Model

- [x] 1.1 Add `parse_size`, `resolve_max_memory`, and `pack` to `embed/model.rs`, with unit tests and a property test of `pack` (design D1, D2).
- [x] 1.2 Read the architecture from `config.json` and add the cost function (design D3).
- [x] 1.3 Split the model call of `Embedder::embed` into groups and report the texts over the budget (design D1, D4).
- [x] 1.4 Give `model::load` the budget. Subtract the peak after the load. Give each text its own call under dynamic quantization (design D2, D6). Pass the default budget from `serve`.

## 2. Embed command

- [x] 2.1 Add `--max-memory <size>` to `giraph embed` and resolve the budget in `Ctx::open` (design D2).
- [x] 2.2 Keep `run::BATCH` at 32 (design D5).

## 3. Documentation

- [x] 3.1 Add the setting to `README.md` and `docs/embedding-store.md`.

## 4. Token limit

- [x] 4.1 Add `parse_tokens`, `resolve_max_tokens`, `Flags`, and `Settings` to `embed/model.rs` (design D7).
- [x] 4.2 Give `--max-tokens <n>` to `giraph embed` and `giraph search`. Use `Settings` in `Ctx::open` and the MCP server.
- [x] 4.3 Document the setting.

## 5. Precision

- [x] 5.1 Add `Precision`, `resolve_precision`, and the fp16 constants of `Arch` to `embed/model.rs` (design D8).
- [x] 5.2 Load the file of the precision, with the fp16 default and the fp32 fallback. Treat `int8` as dynamic quantization.
- [x] 5.3 Give `--precision <p>` to `giraph embed` and `giraph search`. Document the setting.

## 6. Verify

- [x] 6.1 Run `cargo fmt --check`, `cargo clippy --all-targets --features embed -- -D warnings`, and `cargo test -p giraph --features embed`.
- [x] 6.2 Measure the peak memory of short, medium, and mixed sets of texts with budgets of 6, 8, and 12 GiB.
- [x] 6.3 Run `openspec validate embed-memory-budget --strict`.
