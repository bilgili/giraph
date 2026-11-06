## 1. Design gate

- [x] 1.1 Run the design review with the TLA+ model (`design.tla`, `design.cfg`). Fold each finding into `design.md` (revision 3, findings R1 to R4).
- [x] 1.4 Review the parts outside the model, and fold findings N1 to N13 into `design.md` (revision 4).
- [x] 1.2 Get user answers to Q1 to Q4 of `design.md`. All four are decided (design "Open Questions").
- [x] 1.3 Run `openspec validate add-mcp-query-server --strict`.

## 2. Shared validator

- [x] 2.1 Add `graph::fold::touched(records)` with the exact key set of design D5, and the `PreState` type that fails on a key it did not load.
- [x] 2.2 Add the sync `graph::fold::validate(records, &PreState)`.
- [x] 2.3 Add a property test through `touched` and a loader: `validate` accepts a delta exactly when `fold::apply` succeeds. Generate each failure class of design D5. (Loader for now: `PreState::of_graph`; move to `read::load_prestate` over `memory` in 3.4.)

## 3. Index store

- [x] 3.1 Add the module `read` (`GraphRead` with `Send` futures and `&mut self`, `read::load_prestate`, `read::Sorted`), and in `store` the async `IndexStore`, `ReadTxn`, `WriteTxn`, `SlotKey`, `SlotRev`, `AnyStore`, `AnyReadTxn`, `AnyWriteTxn`, and the generic `store::advance` over a `Stream` and `store::reset`. (Done: `GraphRead`, `load_prestate`, the store traits as associated types, the driver with `poison`. Moved to 3.5, where a SQL backend first needs them: `read::Sorted`, `AnyStore`, `AnyReadTxn`, `AnyWriteTxn`, and `close`.)
- [x] 3.1a Add the compile-time `assert_send` test for every store future (`store::tests::store_futures_are_send`). Tool futures get theirs in 5.4.
- [x] 3.2 Add the connection interface: `StoreUrl` (with the `postgres://` parse and the `not built` error), `SecretUrl` redaction, `ConnectOptions`, `store::connect`, and `AnyStore`.
- [x] 3.3 Add the `memory` backend with the `Arc` swap at commit.
- [x] 3.4 Add the generic async conformance suite (`tests/store_conformance.rs`) and run it on `memory`. Move `validate_agrees_with_apply` onto `read::load_prestate` over `memory`. (Done: cases (a) to (d), (f), and (g) as concurrent resets; the concurrency cases yield inside the write transaction, so a missing writer lock fails them.)
- [x] 3.5 Add `AnyStore`, `AnyRead`, `AnyWrite`, and `close` (no `read::Sorted`: SQL `ORDER BY` uses byte-order columns, design D1). Add `SqliteStore` on `sqlx` behind the default feature `store-sqlite`: one file per slot, versioned table names, `to_last`, WAL mode, `busy_timeout`, a writer pool of size 1 with `BEGIN IMMEDIATE` through `begin_with` (check that the pinned `sqlx` has it), a read-only reader pool, the slot row as the first read, `lstat` checks of the three files, and rebuild on corruption. Put the schema text and row codecs in shared code for the later `PgStore`.
- [x] 3.6 Run the conformance suite on `sqlite`, including a kill during a write, two concurrent advances on an empty and a full slot, and the byte-exact cases (h) for mixed case, `%`, `_`, `.`, and non-ASCII names.
- [x] 3.7 Add backend selection from `--store`, `GIRAPH_INDEX_URL`, and the git config key `giraph.indexUrl` (refuse a password there), and parse `--vectors`, `GIRAPH_VECTOR_URL`, and `giraph.vectorUrl` with the same rule for `add-embedding-store`; (done: `store::url::select`, and `serve::Server::open` reads `--store`, `GIRAPH_INDEX_URL`, and `giraph.indexUrl` from the common config; the vector URL uses the same `select` in `add-embedding-store`) the namespace, the store directory checks, and the fallback to `memory:`.
- [x] 3.8 Add a unit test that a `postgres://` URL fails with `postgres index backend not built` and that no log line holds the password.

## 4. Query semantics

- [x] 4.1 Add `query::overlay` over a base `GraphRead`, with the `find_nodes` over-fetch rule.
- [x] 4.2 Add `query`: search, get node (`count_edges`), callers and callees (`edges_to_last` for unproven calls), impact (one capped `edges_to` batch per depth level), file graph, limits, and `truncated`.
- [x] 4.3 Unit tests: proven and unproven callers, impact depth and cap, overlay add, remove, and replace, deterministic order. (`tests/query.rs`: the overlay of `diff(a, b)` reads as `b` on the oracle, `memory`, and `sqlite`, probing the keys of both graphs; every tool agrees on every backend; five overlay and rule mutants fail the suite.)

## 5. Server

- [x] 5.1 Expose `sync::accepted_tag`, `Working::read` with the blake3 hash of the bytes, and `watch::probe` that never uses an over-long absolute socket path (`/proc/self/fd` on Linux; elsewhere the absolute path when it fits, else a link in a private `mkdtemp` directory).
- [x] 5.2 Add the sync module `view` (`view::resolve`, one `repo.tags()` per request, the cache of exact views) and the `view` block.
- [x] 5.3 Add the advance policy of design D8: the chain channel from the blocking task, poison, reset with `keep_only(G)`, busy as `Moved`, and the read check `rev() = G` (step 6).
- [x] 5.4 Add `serve::protocol`: (done before the protocol: `serve::Server::call`, the request pipeline, and `serve::tools`, the JSON schemas and mapping; tested on real repositories in `tests/serve.rs`) the line framer (1 MiB, `-32700`) under `rmcp` through an in-memory duplex transport, and the tool dispatch with `select!` on the cancellation token and the deadline.
- [x] 5.5 Add the runtime of design D15: `current_thread` scheduler, `spawn_blocking` bridge, per-slot async mutex, tool call deadline, cancellation.
- [x] 5.6 Add the `giraph mcp` command.

## 6. Integration tests

- [x] 6.1 Protocol: handshake, tool list, malformed line, line over 1 MiB, unknown method (`-32601` from `rmcp`), no response after a cancel, standard input close.
- [x] 6.2 Read-only: refs, objects, notes, and graph worktree files are unchanged after every tool runs.
- [x] 6.3 Hook non-interference: a `post-commit` during a long server fold gets the graph lock at once.
- [x] 6.4 View: reset without a hook, untagged `HEAD`, no graph.
- [x] 6.5 Working overlay: live edit, killed watcher, stale base, invalid delta, probe during `watch -d`, a socket path over 104 bytes, and a rewrite with the same size and inode.
- [x] 6.6 Two worktrees, two slots; two servers on one slot; two concurrent tool calls in one server; a cancelled tool call during an advance leaves the old revision. (`tests/serve.rs`; the cancel case is the store rollback of conformance cases (b) and the dropped write transaction, plus the protocol cancel in `tests/mcp.rs`.)
- [x] 6.8 Hook start time: `giraph hook post-commit` starts no async runtime (compare the start time with v1). (`tests/mcp.rs`: the only runtime builder is in `fn mcp`, and no hook, watcher, or command module uses tokio; the start time is in 7.1.)
- [x] 6.7 Backend parity: every tool gives byte-identical results on `memory` and `sqlite` apart from `view.store`.

## 7. Measurements and docs

- [x] 7.1 Measure each row of the performance budget in `tests/measure.rs` and write the values into `design.md`. (`tests/measure_mcp.rs`; every row is met.)
- [x] 7.2 Document `giraph mcp`, the tools, the store selection table of design D6 with a one-line `git config` example per backend, and an MCP client configuration example in the README, in Simplified Technical English. (The repository has no README; the page is `docs/mcp-server.md`, beside `docs/port-status.md`.)
- [x] 7.3 Write the alignment list of design D10 into the `add-embedding-store` change, or hand it to its owner. (Verified on `refs/heads/claude/suspicious-rubin-45e938`, revision 3: all nine items. It carries spec deltas for `graph-query-server`, so archive this change first.)
- [x] 7.4 Run the codex review before the merge. Fold or dismiss each finding. (Seven findings: six fixed, one dismissed; see design "Pre-merge review".)
