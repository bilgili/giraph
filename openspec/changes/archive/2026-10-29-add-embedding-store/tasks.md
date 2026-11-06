## 0. Preconditions

- [x] 0.1 Implement this change in three phases. `add-mcp-query-server` was implemented in parallel; it is now merged on `main` (`d7c8db2`) and archived as `openspec/changes/archive/2026-10-29-add-mcp-query-server`.
  - Phase A (now): the parts that do not use `add-mcp-query-server`. These are tasks 1.1 to 1.3, 2.1 without `vector-postgres` and `sqlx`, 2.2, the model tests of 2.4, and tasks 5 and 6. The drain calls a local trait `EmbedCommit` for one graph commit. Phase A gives a fake for the tests and a stub that reports `vector store not built` as a transient error. Phase A does not change `store/`, `read.rs`, or `graph/fold.rs`.
  Phase B: `embed` adds `sqlite-vec`, `libsqlite3-sys` (for `sqlite3_auto_extension`), and `store-sqlite`. `vector-postgres` came with task 3.2 (note I5).
- [x] 0.2 Check that the `VectorStore` trait on `main` matches design D11 and D13. Record each difference in the design before code.
  No trait exists on `main` (also after `d7c8db2`) or in the archived MCP change. Design note I1 defines it and records the differences from the MCP D10 sketch (`openspec/changes/archive/2026-10-29-add-mcp-query-server`/design.md).
- [x] 0.3 Record the amendment of MCP D15 (D15 here): `embed` and `search` build a runtime.
  Design D15 and note I2.

## 1. Key and model (pure)

- [x] 1.1 Add `embed::key` with `emb_key(&Node) -> Hash16` (length-prefixed `kind`, `qn`, `sig`, raw `body_hash`) and `EMBEDDABLE = [Class, Function, Method, Variable]`.
- [x] 1.2 Add `embed::model` with `resolve()` (option, environment, `giraph.embedModel`, default; built-in list only), `model_fp()` (name, `fastembed` version, hash of the model and tokenizer files, `MAX_TOKENS = 2048`, dims, template), `embed_text(node, blob)` (lines of `span`), and `TEMPLATE_VERSION = 1`. Pass `MAX_TOKENS` as `max_length`.
  Phase A: `Embedder::load` reads the model and tokenizer files through `hf-hub` and loads them with `try_new_from_user_defined`, so the file hash covers the bytes as loaded. `Cargo.toml` pins `fastembed = "=7.5.0"`, the value of `FASTEMBED_VERSION`.
- [x] 1.3 Unit tests: equal nodes give equal keys; an edit of another function keeps the key; a rename changes the key; a body change changes the key; `model_fp` changes on each input, `MAX_TOKENS` and the model file hash included; the embed text matches the template byte for byte.

## 2. Configuration and features

- [x] 2.1 Add the cargo features `embed` (not default: `fastembed`, `sqlite-vec`, turns on the `sqlx` SQLite dependency of `store-sqlite`) and `vector-postgres` (`sqlx` Postgres, `pgvector`).
  Phase A: the feature `embed` has `fastembed` and `hf-hub` only. Phase B adds `sqlite-vec`, the `sqlx` SQLite dependency, and `vector-postgres`. `vector-postgres` turns on `embed` and the `sqlx` Postgres driver, with no `pgvector` crate (note I7).
- [x] 2.2 Add `--model <name>`, `GIRAPH_EMBED_MODEL`, and `giraph.embedModel` with the MCP D6 order. `.giraph.toml` does not change.
  The commands `embed` and `search` parse `--model`. `giraph mcp` gets it with task 7.3.
- [x] 2.3 Add `embed::config::vector_url`: `--vectors <url>`, `GIRAPH_VECTOR_URL`, and `giraph.vectorUrl` with the MCP D6 order. Refuse a password in the user part or a `password` query parameter of the git config key. Extend `SecretUrl` to redact a `password` query parameter.
  `embed::config`. `SecretUrl` in `store::url` also redacts `password` query parameters, so the git config refusal of `giraph.indexUrl` covers them too.
- [x] 2.4 Tests: each source wins over the next for both settings; both password forms in git config are refused and never printed; an unknown model fails before a download; a branch switch with another `.giraph.toml` keeps `model_fp`; `GIRAPH_DATABASE_URL` has no effect.
  Unit tests in `embed::config` and `store::url`; `tests/embed_model.rs`; `embed::model::tests::unknown_model_fails_before_a_download`.

## 3. Vector store backends

- [x] 3.1 Add `store::vector::sqlite`: file location, the directory and `lstat` checks of MCP D7 (also for the parent directory of `sqlite:<absolute path>`), WAL, `busy_timeout`, `sqlite-vec` registration through `sqlite3_auto_extension` before the first connection. Check that `sqlite-vec` links against the SQLite library of `sqlx`.
  `store::vector::sqlite`. The conformance test proves that `vec_distance_cosine` runs on the `sqlx` connections.
- [x] 3.2 Add `store::vector::postgres`: schema `giraph`, `CREATE EXTENSION IF NOT EXISTS vector` with a clear permission message, `halfvec(D)`, one partial HNSW index per `model_fp`, `model_fp` as a checked literal in every query, schema statements in one transaction under `pg_advisory_xact_lock` with `42P07` and `23505` as success, and `nearest` with `SET LOCAL hnsw.ef_search = min(limit, 1000)`, `hnsw.iterative_scan = relaxed_order`, and a sort by distance.
  `store::vector::postgres::PgVectors`; `store::vector::AnyVectors` and `embed::run::open_store` select the backend (note I7).
- [x] 3.3 Both: tables `emb_s<V>_<D>` and `emb_s<V>_rev`, `IF NOT EXISTS`, `ON CONFLICT DO NOTHING`, `absent_keys` in batches of 1000, inserts committed per batch.
  Both backends.
- [x] 3.4 One generic conformance module for both backends: the schema step twice is a no-op; two concurrent inserts of one key leave one row; two dimension counts give two tables; `nearest` returns the exact top rows on SQLite.
  `store::vector::conformance`, run by `tests/vector_conformance.rs`.
- [x] 3.5 Postgres runs the conformance module against `pgvector/pgvector:pg17` through `testcontainers`. Tests: `EXPLAIN` shows that `nearest` uses the partial index; `nearest(200)` returns 200 rows; two concurrent first `ensure_schema` calls both succeed; no vector table name matches `gg_s%`.
  `tests/vector_postgres.rs::postgres_vectors_conform`. It needs a Docker host (`DOCKER_HOST`, note I5).

## 4. Embed command

- [x] 4.1 `giraph embed [--rev <rev>]`: resolve `G`, fold with `sync::fold_at`, derive keys, `absent_keys`, read blobs at the source sha of `G`, embed, insert per batch, `mark_rev` with `giraph.sourceRoot`. Skip when `rev_done`. Build a `current_thread` runtime; run the fold, git reads, and inference on `spawn_blocking`.
  `embed::run`. Store calls use `Runtime::block_on` from the main thread (note I2).
- [x] 4.2 Integration tests on the SQLite backend: only the new function is embedded on the second commit; a second run inserts zero rows; a store that is down gives a non-zero exit and no coverage row; a model switch embeds the full fold under the new fingerprint.
  `tests/embed.rs`, with the test model `test:<dims>` (note I4). The "store down" case is a `sqlite:` file that cannot be created.

## 5. Queue

- [x] 5.1 `embed::queue` (standard library and `libc` only): `append` with the open flags, the 1-second lock wait, the inode check with 3 tries (any `lstat` error is a mismatch), the newline repair, one `write` (a short write is an error), and the 1 MiB bound; `pending(state_dir)`.
- [x] 5.2 `giraph embed --queue`: `worker_init` first, the drain lock, the empty-queue exit before the URL, store, or model, the seal with the inode check and a no-replace rename (`renamex_np` `RENAME_EXCL` on macOS, `renameat2` `RENAME_NOREPLACE` on Linux), the line classification (only connection errors are transient), the delete, the loop until the queue is empty.
  Phase B: the drain step is `embed::run::Drainer`. Setup failures (no URL, store down, model load) are transient (note I6).
- [x] 5.3 Make `repo.create_tag` report a created tag, make `sync::run` return the created graph commits in order, and move `gc --auto` out of `sync::run` into `sync::gc_auto`. The hook worker and the watcher cycle call `append` for each returned commit, then `gc_auto`. No import of `embed::model` or `store::vector` in those paths. `init` and `backfill` do not call `append`.
  The callers call the existing `repo.gc_auto()` after `embed::enqueue`. No wrapper `sync::gc_auto` is added. `embed::enqueue` owns the D6 gate.
- [x] 5.4 Tests: a commit with the store down leaves the tag, one queue line, and exit status 0; no URL gives no queue file; a symbolic link queue is refused; a rebase of three commits gives three lines in order; a rerun of a hook appends nothing; a watcher repair queues its tag; an append during a drain is embedded after the sealed lines; a seal that races an append while `embed.queue` is absent loses no line; a line with a data error is skipped and later lines are embedded; a second drain exits 0 and changes nothing; a seal fails when `embed.queue.draining` exists; a drain killed after the seal resumes the sealed file first; a glued partial line is repaired by the next append.
  Unit tests in `embed::queue`. Integration tests in `tests/embed.rs` (feature `embed`).
- [x] 5.5 A stress test: many concurrent appends while a drain seals in a loop. Each appended line is embedded or still in a queue file at the end.

## 6. Watcher drain loop

- [x] 6.1 Add the drain loop thread to `watch::daemon`: the 5-second `pending` check, `supervise::run` with `GIRAPH_EMBED_DEADLINE_SECS`, standard input closed, the worktree top as working directory, the shared stop flag, one child at a time, the backoff, waits that check the stop flag every 100 ms, and the join before the stop reply.
- [x] 6.2 Tests: two commits are covered within 10 seconds of the second commit; a URL set after the start is used with no restart; with the store down, the waits grow and the line stays; `watch --stop` during a drain and during a 5-minute wait exits within 5 seconds; a SIGKILL of the daemon ends the drain child group; a long drain does not delay `WORKING.jsonl`.
  All in `tests/embed.rs`. The stop test uses a backoff wait of 1 to 2 seconds, not one of 5 minutes: every wait checks the stop flag in the same loop.

## 7. Semantic search

- [x] 7.1 `query::semantic_search`: the key map from a `find_nodes` scan (truncation is `index changed; retry`), `nearest` with `k × 8`, two widenings by 4, order by distance then node id, `exhausted`, `coverage`, `unembedded_working_nodes`.
  `query::semantic`, with a unit test over a fake `VectorStore`.
- [x] 7.2 `giraph search <text> [--rev <rev>] [--k <n>]`: `view::resolve` or the tag of `<rev>` (no tag is `no graph for <rev>; run giraph backfill`), `sync::fold_at`, `store::reset` into `memory:`, overlay when the view accepts `W`, print, warning on a gap.
  `embed::run::search`. The view line, the hits, and the gap, `exhausted`, and working notes go to standard output.
- [x] 7.3 MCP tool `semantic_search` in `serve`: listed only with a resolved vector URL and the feature `embed`; result with the `view` block; a store error is a tool error.
  `serve::semantic::Tool`. `Server::tools()` is the one tool list; `protocol::list_tools` uses it. The store opens and the model loads on the first call. `giraph mcp` takes `--vectors` and `--model`.
- [x] 7.4 Tests: a removed function is not returned at the later commit and is returned at the earlier commit; a warning on a commit with no coverage row; a `git reset --hard` with no hook searches the tag of the new `HEAD`; the same node set on the SQLite and Postgres vector backends on a small fixture where HNSW is exact, with a distance tolerance; `unembedded_working_nodes` counts the working additions; the tool is absent with no URL.
  `tests/embed.rs` on the SQLite backend, the absent tool with no URL included. The comparison is `tests/vector_postgres.rs::sqlite_and_postgres_agree`.

## 8. Docs and validation

- [x] 8.1 Document `--vectors`, `GIRAPH_VECTOR_URL`, `giraph.vectorUrl` (recommended over the environment for the watcher), `--model`, `GIRAPH_EMBED_MODEL`, `giraph.embedModel`, `PGPASSWORD`, `giraph embed`, `giraph search`, the MCP tool, the cargo features, and the statements that drop old vector tables, in the README in Simplified Technical English.
  The repository has no README. `docs/embedding-store.md` holds the text, like `docs/mcp-server.md` of add-mcp-query-server, and `docs/mcp-server.md` lists the tool. It also has the Postgres parts.
- [x] 8.2 Run `openspec validate add-embedding-store --strict`.
- [x] 8.3 Run the codex review before the merge. Fold or dismiss each finding.
  Eight findings, all fixed (design note I8).
