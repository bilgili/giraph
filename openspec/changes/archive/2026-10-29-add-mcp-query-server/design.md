# Design: giraph MCP query server and index store

Design state: **IN IMPLEMENTATION**, revision 6. Revision 6 records implementation findings (sections 2 and 3 of the tasks): limited reads cut in canonical order, SQL order columns instead of a sort adapter, and SQLite tables without slot columns. Revision 5 records the user answers to Q2 and Q3 and the store selection by configuration (D6). Revision 4 folds the review of the parts outside the model (findings N1 to N13). Revision 2 folds user decisions: all Rust, Postgres later behind the connection interface (D6), and async store and server (D15). Revision 3 folds the TLA+ design review (findings R1 to R4, see "Design review"). Base: `main` at `7e7d970` (v1 merged and archived). References: v1 design `openspec/changes/archive/2026-10-23-add-giraph-v1/design.md` (cited as "v1 Dn"), main specs `openspec/specs/`, and the open change `add-embedding-store` (worktree `.claude/worktrees/add-embedding-store`, based on the pre-v1 commit `0e4e293`).

## Context

v1 stores the graph as a chain of delta files in a separate graph repository. The graph repository is the only source of truth. A fold of the chain of `refs/tags/src/<sha>` gives the graph at source commit `<sha>` (v1 D3, D14). The watcher keeps `deltas/WORKING.jsonl` equal to the delta of the working tree against the graph of the source `HEAD` (v1 D12). The v1 spec defers two items to milestone 2: an MCP (Model Context Protocol) server for agents, and any local index, which the server owns.

The user adds two inputs to this change:

1. The index storage must sit behind an interface. SQLite, Postgres with pgvector, and later databases must fit behind it.
2. The open change `add-embedding-store` adds a content-addressed vector store on Postgres. This change must leave a seam that it can use.

## Goals / Non-Goals

**Goals:**
- An agent gets graph answers for the commit that its source worktree has checked out, plus the uncommitted edits that the watcher reports.
- Every answer is the state of one consistent view. It never mixes a working delta with the graph of a different `HEAD`.
- The graph repository stays the only source of truth. Every index is a cache that the server rebuilds from the graph repository.
- The server never makes a hook wait and never writes the graph repository.
- Storage backends are interchangeable. Query semantics and fold strictness have one owner each, not one per backend.
- The seam for vectors is defined, so `add-embedding-store` plugs in with no change to the server structure.

**Non-Goals:**
- A vector store implementation, an embedder, and semantic search (`add-embedding-store`).
- A Postgres index backend. The interface admits it. A later change supplies it.
- Snapshot records in the graph repository (D11).
- Writes from the server to the graph repository, and repair of an untagged `HEAD` by the server (D2).
- Network transports (HTTP, server-sent events). The server uses standard input and output only.
- Type inference, new edge kinds, and new node kinds.
- Agent hooks that start the server.

## Architecture overview

```
 agent (MCP client)                       giraph mcp (one process per source worktree)
 ┌──────────────┐  JSON-RPC on stdio  ┌──────────────────────────────────────────────────────────┐
 │ tools/call   │ ──────────────────▶ │ serve::protocol ──▶ view::resolve ─────────▶ serve::tools │
 └──────────────┘ ◀────────────────── │      (framer, rmcp)  (h, G, exact, W)        (dispatch)  │
                                      │                           │                    │         │
                                      │           read-only git   ▼                    ▼         │
                                      │   repo: tags, chain,  store::advance     query           │
                                      │   source HEAD,        (generic driver)   over GraphRead  │
                                      │   WORKING bytes            │                    ▲         │
                                      │   watch::probe             ▼                    │         │
                                      │                     AnyStore ──── AnyReadTxn ──┤         │
                                      │                     memory | sqlite |           │         │
                                      │                     (postgres later)   query::overlay     │
                                      │                                        (WORKING on top)   │
                                      └──────────────────────────────────────────────────────────┘
 graph repo (truth, read-only here)           <graph common dir>/giraph/index/<worktree>.sqlite (cache, never committed)
```

Data flow for one tool call:

1. `serve::protocol` decodes one JSON-RPC request.
2. `view::resolve` reads the source `HEAD` `h`, the accepted tag target `G` of `h`, and the working delta `W` if the reader rule accepts it (D3, D4).
3. `store::advance` brings the slot of this graph worktree to `G` (D8). It reads deltas from the graph repository and validates each delta with `graph::fold::validate` before the backend writes it.
4. The tool opens a read transaction on the slot. It wraps the transaction in `query::overlay` when `W` is present.
5. `query` computes the answer over the `GraphRead` primitives.
6. `serve::protocol` writes the answer with the `view` block.

## Decisions

### D1. Module boundaries

| Owner | Owns | Input across seam | Output across seam | Must not |
|---|---|---|---|---|
| `read` (async trait module) | `trait GraphRead`, the `PreState` loader `read::load_prestate`, and the sort adapter `read::Sorted` that puts every primitive result in the model order (N8, N12) | a `GraphRead` and keys | sorted rows; a `PreState` | Know a backend; contain query semantics |
| `view` (sync) | View resolution (D3) and the `WORKING.jsonl` acceptance (D4). `serve` and the later `giraph search` reuse it (N12) | source worktree, graph repo | `View` | Be async; write anything |
| `query` (async, no IO of its own) | Tool semantics: search ranking, callers, callees, impact closure, file graph, the deterministic order of each result, result limits | `&mut impl GraphRead`, typed tool arguments | typed results with a `truncated` flag | Do IO except through `GraphRead`; know a backend; know MCP |
| `query::overlay` (async, no IO of its own) | The working overlay: a `GraphRead` that applies the records of one `Working` delta on top of a base `GraphRead` | base `GraphRead`, decoded `Delta` | `impl GraphRead`, or a validation error | Write anything; decide whether `W` is accepted |
| `graph::fold` (pure, sync, extended) | Fold, `touched(records) -> Keys` (D5), the type `PreState`, and the new `validate(records, &PreState)`: the one statement of fold strictness | `Records`, the pre-state rows of the touched keys | `Ok` or `FoldError` | Do IO; be async |
| `store` (async) | `trait IndexStore`, `trait ReadTxn`, `trait WriteTxn`, the connection interface (`StoreUrl`, `ConnectOptions`, `store::connect`), the enums `AnyStore`, `AnyReadTxn`, and `AnyWriteTxn`, the shared schema text and row codecs, the generic driver `store::advance` and `store::reset`, the conformance suite | slot key, graph commit ids, delta stream, `Graph` | read transactions that implement `GraphRead` | Read git; decide which graph commit a slot must hold; contain query semantics |
| `store::memory`, `store::sqlite` (later `store::postgres`) | One concrete backend each: connect, raw row writes inside a transaction, the batched primitive reads (as unordered sets, except `find_nodes`), the slot row, its own SQL text | raw records from the driver | primitive read results | Validate deltas (the driver does it); contain query semantics |
| `serve` (async) | The tokio runtime, the line framer and the `rmcp` service, tool schemas, dispatch, the advance policy, the `view` block, error mapping, the blocking-pool bridge to `view`, `repo`, and the fold cache | stdio bytes; `view` and `repo` calls on `spawn_blocking` | stdio bytes | Write the graph repository; take the graph lock; run `sync`; compute graph algorithms; issue SQL |
| `repo` (reused, read path only) | Tags, chain read with its tree check (v1 D8), source `HEAD`, first-parent walk, `Working::read` (new: bytes and their blake3 hash) | sha strings | commit ids, `Chain`, bytes | (unchanged) |
| `sync` (reused) | The tag acceptance rule. This change exposes it as `sync::accepted_tag(repo, sha) -> Option<String>`, which wraps `tag_mismatch` | sha | accepted tag target | (unchanged) |
| `watch` (reused) | The new probe `watch::probe(state dir) -> Probe { Live, NotLive, Error }` (D4) | state directory path | probe result | (unchanged) |
| `cli` | `giraph mcp [--store <url>]` | argv | calls `serve::run` | Contain policy |

The data flow is one way: `serve` → `view` → `repo` (read), `serve` → `store` (cache writes), `serve` → `query` → `read` (semantics). `store` and `query::overlay` call `read::load_prestate`, then `graph::fold::validate`. No module below `serve` knows MCP. No module except a backend knows SQL. The v1 modules (`graph`, `repo`, `sync`, `watch`, hooks) stay synchronous and do not link tokio code paths (D15).

**The primitive read surface (`GraphRead`).** All backends and the overlay implement the same small set of reads. `query` composes every tool from these reads, so a new backend adds no query code. Each read is async and takes a batch, so a network backend (Postgres) pays one round trip per batch, not one per row. The methods take `&mut self`, because an `sqlx` transaction needs `&mut` for each query (N2). Every returned future is `Send` (D15).

```rust
// Each method returns `impl Future<Output = …> + Send` (written as `async fn` here for reading).
pub trait GraphRead: Send {
    async fn nodes(&mut self, ids: &[NodeId]) -> Result<Vec<Node>>;                          // found ids only
    async fn find_nodes(&mut self, q: &NodeQuery) -> Result<Vec<Node>>;                      // name or qn: exact | prefix | substring; kinds; file prefix; limit + 1; sorted
    async fn nodes_in_files(&mut self, files: &[String]) -> Result<Vec<Node>>;               // partitions (Folder: "<dir>/")
    async fn edges_from(&mut self, from: &[NodeId], kinds: &[EdgeKind], limit: Option<usize>) -> Result<Vec<Edge>>;
    async fn edges_to(&mut self, to: &[Target], kinds: &[EdgeKind], limit: Option<usize>) -> Result<Vec<Edge>>;
    async fn edges_to_last(&mut self, names: &[String], kinds: &[EdgeKind], limit: Option<usize>) -> Result<Vec<Edge>>; // Name targets by last segment (N3)
    async fn count_edges(&mut self, ids: &[NodeId], dir: Dir, kinds: &[EdgeKind]) -> Result<Vec<(NodeId, EdgeKind, u64)>>;
    async fn deps_of(&mut self, files: &[String]) -> Result<Vec<Dep>>;
    async fn has_edges(&mut self, keys: &[Edge]) -> Result<Vec<Edge>>;                       // present keys only (validator)
    async fn has_deps(&mut self, keys: &[Dep]) -> Result<Vec<Dep>>;                          // present keys only (validator)
    async fn counts(&mut self) -> Result<Counts>;                                            // nodes, edges, deps
}
```

**Order (N8).** A backend returns every primitive with no `limit`, except `find_nodes`, as an unordered set. A primitive with a `limit` returns the first `limit` rows in canonical order, so the cut is the same on every backend (implementation finding: without this rule the `impact` cap would depend on the backend). Implementation (revision 6): no `read::Sorted` adapter. A SQL backend sorts with `ORDER BY` on columns whose byte order is the model order: ids as 16-byte blobs, `kind` as the wire name, and a target as `to_val` (id hex or name) then `to_is_name` (node first), which is exactly `Target::cmp`. It sorts the merged rows of chunked `IN` lists again in Rust with the model `Ord`. The conformance suite checks every ordered read against the in-memory oracle. So the result of a tool does not depend on the backend. `find_nodes` alone sorts and cuts in the database, because its `limit` must cut the sorted list. Its SQL uses byte-exact predicates only: `instr`/`substr` on SQLite and `strpos`/`left` on Postgres, never `LIKE` (SQLite `LIKE` ignores ASCII case and treats `%` and `_` as wildcards). It sorts on binary text (`COLLATE BINARY` on SQLite, `COLLATE "C"` on Postgres). Node ids are stored as 16-byte blobs, so their byte order equals the order of their hex text.

**Unproven-call lookup (N3).** `callers` and `impact` with `include_unproven` need the `USAGE` edges whose `to_name` equals the node `name` or ends with `.` plus the `name`. A store keeps the derived column `to_last`: the text after the last `.` of `to_name`, or all of it when it has no `.`. `edges_to_last` reads that column through an index. `query` keeps the rows whose `to_name` equals `name` or ends with `.name`. The `memory` backend keeps the same key in a map.

 Lineage records (`RENAMED_FROM`) are not part of `GraphRead`. They are not part of a fold equality either (v1 G1).

The traits use return-position `impl Future + Send` in traits (Rust 1.75 or later; the workspace uses edition 2024), with static dispatch. The server holds the closed enum `AnyStore { Memory, Sqlite, Postgres }`. Each match arm of a delegating method returns a different opaque transaction type, so delegation also needs the enums `AnyReadTxn` and `AnyWriteTxn` (N2). Discarded alternative: `dyn IndexStore` with the `async-trait` crate. It boxes every future and adds a proc-macro dependency. The set of backends is closed and known at build time, so an enum is enough. A cargo feature removes a variant.

Discarded alternative: one trait method per tool, with SQL per backend (for example a recursive common table expression for `impact`). Each backend then owns a copy of the tool semantics, and copies drift. The working overlay also cannot merge into a backend query. Cost of the choice: `impact` makes one `edges_to` batch per depth level, so at most 8 round trips (D13).

### D2. The server is read-only for the graph repository

The server reads tags, commits, blobs, the source `HEAD`, and `WORKING.jsonl`. It writes only its own index store. It never takes the graph lock (`<graph common dir>/giraph.lock`), never runs `sync::run`, and never runs a command of v1 D10 `repo::run_write`.

Rationale:
- A hook waits at most 5 s for the graph lock (v1 D10). A server that holds the lock during a long fold would make hooks drop events.
- The data that the server reads needs no lock. A graph commit is immutable. A tag is create-only and never moves (v1 D8). The watcher replaces `WORKING.jsonl` with a rename, so a reader sees an old file or a new file, never a partial file (v1 D12).
- One owner of the hook policy stays one owner. `sync` alone decides tags, notes, and graph `HEAD` moves.

Discarded alternative: the server runs the `HEAD` repair of `sync::run` when the tag of `HEAD` is missing. That makes the server a second writer of policy and makes it take the graph lock. The next hook run or watcher cycle repairs the tag (v1 F4, F5), and the server reports `exact: false` until then (D3).

### D3. View resolution

A view is the tuple `(h, G, exact, W)`. `view::resolve` computes it at the start of each tool call:

1. Read the source `HEAD` `h` (`repo::read::source_head`). If the worktree has no commit, the tool fails with the error `no source HEAD`.
2. Read `T = sync::accepted_tag(h)`. If `T` exists: `G = T` and `exact = true`.
3. If `T` does not exist: walk the first-parent chain of `h` (`repo::read::first_parents`) to the first commit `b` with an accepted tag. Then `G = tag(b)` and `exact = false`. The walk uses the same acceptance rule as `ensure_tag` (v1 D10). If no ancestor has an accepted tag, the tool fails with the error `no graph for this worktree; run giraph init or giraph backfill`.
4. Compute `W` by the rules of D4. `W` is absent when `exact` is false.

Cost (N12). `view` reads all tags once per request with one `repo.tags()` call, and walks the first-parent chain against that map. It caches `h → G` for an exact view, because a tag never moves. It does not cache a fallback view, because a hook can create the tag of `h` at any time.

The server uses the tag of the source `HEAD`, not the `HEAD` of the graph worktree. The graph `HEAD` is a derived pointer that `sync` repairs lazily (v1 D10 step 5). The tag is the truth (v1 D11). The graph `HEAD` can lag after a `git reset` with no hook. A view built on it would pair `W` (base `h`) with the fold of another commit.

**Consistency claim.** The fold of `G` is immutable, and D4 accepts `W` only when `W.base_source_sha = h` and `G = tag(h)`. So a served view is always the graph of one real state: the commit `h` plus one working delta that the watcher wrote for `h`. A `HEAD` move during the resolution can make the view old by the length of one request. It cannot make the view inconsistent. The next request sees the new `HEAD`. The TLA+ property `ServedConsistent` states this (see "Design review").

Every tool result has a `view` block:

```json
{"source_head":"<40 hex>","graph_rev":"<40 hex>","graph_source":"<40 hex>","exact":true,
 "working":"applied|absent|no_watcher|probe_error|stale_base|invalid","engine_match":true,"store":"sqlite","slot":"main"}
```

`graph_source` is the source sha in the subject of `G`. `engine_match` is false when the fingerprint of the fold differs from the fingerprint of this binary. A mismatch is not an error: the fold is still a correct graph of its engine (v1 D3).

### D4. Working overlay

The server accepts `WORKING.jsonl` under the v1 reader rule (working-tree-watcher spec, "Working-tree delta"): its `base_source_sha` is the source `HEAD`, and a live watcher holds the instance lock. The checks run in this order:

1. `exact` is true (D3).
2. `Working::read` returns the bytes from one `open` and one read, and the blake3 hash of the bytes. An absent file gives `working: absent`.
3. `watch::probe(state dir)` gives `Live`. `NotLive` gives `working: no_watcher`. `Error` gives `working: probe_error` (N5).
4. The header decodes, `kind` is `working`, `base_source_sha = h`, and `parent_graph_rev = G`. Otherwise `working: stale_base` (or `invalid` for a decode error). The v1 watcher writes `parent_graph_rev` as the graph commit that it computed against (`watch::cycle`). Because tags never move, the base check implies the parent check. The parent check stays as a direct guard on the pair that the overlay combines (finding R4).
5. `graph::fold::validate(W.records, pre)` succeeds, where `pre = read::load_prestate(touched(W.records), txn)` on the read transaction of the slot at `G`. Otherwise `working: invalid`.

The server keeps the decoded `W` and the hash of its bytes between requests. It reads the file on each request, and it decodes the bytes again only when the hash changes. Discarded alternative (finding R3): a cache key of `(device, inode, size, modification time)`. The watcher's temporary file can take the inode that the last rename freed, a save can keep the size, and the modification time can be coarse. The model then serves an old `W` without end (`ServesCurrent` fails). The read costs O(size of `WORKING.jsonl`), which is small next to the decode.

**Liveness probe.** `watch::probe` connects to `watch.sock` in the state directory and closes the connection at once. It never uses the absolute socket path: macOS limits a socket path to 104 bytes, and the path of this worktree is already 95 bytes. The daemon avoids the limit with `chdir`, which a server with several threads cannot use (N5). So `watch::probe` opens the state directory with `O_DIRECTORY | O_NOFOLLOW`. On Linux it connects through `/proc/self/fd/<dirfd>/watch.sock`. Elsewhere it connects to the absolute path when the path fits in 104 bytes, else through a symbolic link to the state directory in a new private (0700) `mkdtemp` directory under the per-user temporary directory, which it removes after the connect. Implementation finding (revision 6): the macOS SDK does not export `connectat`, so the link takes its place. An error other than `ENOENT` and `ECONNREFUSED` is `Error`. Only the holder of the instance lock binds the socket (v1 D12, binding comes after the lock). A connection that succeeds proves a live holder. A stale socket file with no listener gives `ECONNREFUSED`. The probe checks that the peer runs as the same user. The daemon reads end-of-file at once, which is not `stop`, and goes on (current code in `watch::daemon::serve_ready`). So a probe does not delay `watch --stop`. So the probe needs no change to the watcher protocol.

Discarded alternative: a non-blocking test of the `flock` on `watch.lock`. For the time of the test, the probe holds the lock. A `giraph watch -d` in that window fails with "a watcher is already running". The socket probe has no such window.

**Overlay semantics.** `query::overlay::Overlay` holds the removed and added sets of `W`. Each primitive returns `base result − removed ∪ added rows that match the query`, in canonical order. `find_nodes` asks the base for `limit + |removed nodes|` rows, and each limited edge read asks for `limit + |removed edges|` rows, so removed rows cannot shrink the result below the limit. (The query layer adds its own `+ 1` for `truncated`.) The overlay first validates `W` with `load_prestate` and `validate`, so it shares the one statement of fold strictness. The store never holds `W`. A working delta changes on each save, and a store write per save has no benefit.

### D5. Index store contract

```rust
// Each method returns `impl Future<Output = …> + Send` (written as `async fn` here for reading).
pub trait IndexStore: Send + Sync {
    fn backend(&self) -> &'static str;
    async fn read(&self, slot: &SlotKey) -> Result<impl ReadTxn + '_>;        // consistent snapshot; reads the slot row first
    async fn write(&self, slot: &SlotKey) -> Result<impl WriteTxn + '_>;      // exclusive for the slot
    async fn slots(&self) -> Result<Vec<(SlotKey, SystemTime)>>;              // with last use (N9)
    async fn drop_slot(&self, slot: &SlotKey) -> Result<()>;
    async fn close(self) -> Result<()>;                                       // drains the pools
}
pub trait ReadTxn: GraphRead {
    fn rev(&self) -> Option<&SlotRev>;                                        // None: empty or poisoned slot
}
pub trait WriteTxn: ReadTxn {                                                 // reads see the writes of this transaction
    async fn clear(&mut self) -> Result<()>;
    async fn put(&mut self, records: &Records) -> Result<()>;                 // raw rows, no checks; batched inserts; fills `to_last`
    async fn set_rev(&mut self, rev: Option<SlotRev>) -> Result<()>;          // None marks the slot poisoned; sets last use
    async fn commit(self) -> Result<()>;                                      // all or nothing; drop = rollback
}
pub struct SlotKey { pub ns: String, pub worktree: String }                   // D7
pub struct SlotRev { pub graph_rev: String, pub fingerprint: Hash16, pub schema: u32 }
```

The generic driver owns every rule. A backend owns only rows:

- `store::advance(store, slot, from, to, deltas)`: `deltas` is an `impl Stream<Item = Result<Delta>> + Send` (N1, D15). Open a write transaction. If `rev()` is not `from`, roll back and return `Moved(current)`. For each delta in stream order: compute `keys = graph::fold::touched(records)`, run `pre = read::load_prestate(keys, &mut txn)`, run `graph::fold::validate(records, &pre)`, then `txn.put(records)`. Then `set_rev(Some(to))` and `commit`. A validation error rolls back and returns the error. The slot keeps `from`.
- `store::reset(store, slot, to, graph)`: open a write transaction, `clear`, `put` the full graph as add records in batches, `set_rev(Some(to))`, `commit`.
- `graph::fold::touched(records)` gives exactly these keys (N4): the keys of every removed edge, node, and dep; the ids and keys of every added node, edge, and dep; the `from` id of every added edge; and the ids of every removed node. For a removed node the loader also reads every edge from that node in the pre-state (`edges_from` with no kind filter). `read::load_prestate` loads all of them with one batch per read kind: `nodes`, `has_edges`, `has_deps`, and `edges_from`.
- `PreState` answers only for the keys that it loaded. A question about any other key returns a `FoldError` whose message starts with `not loaded:` and names the key. So a gap in `touched` makes `validate` fail loudly, never answer "absent".
- `graph::fold::validate` is the one statement of fold strictness. It is synchronous and pure: it reads only the `PreState` rows that the driver loaded for the touched keys. So the fold rules stay in `graph`, with no async code, and a network backend pays one round trip per read kind per delta. `fold::apply` keeps its current checks (v1 D14). A property test asserts that `validate` and `apply` accept the same deltas. The test builds `PreState` through `touched` and a loader, not from the whole graph, so it also tests `touched` and the loader. Until the `memory` backend exists, the loader is the reference loader `PreState::of_graph`; task 3.4 moves the test onto `read::load_prestate` over `memory`. The test target overlaps the pre-state, so removed nodes keep edges and edges are removed and added back; five validator mutants each fail it. Its generator makes each failure class: a remove of an absent edge, node, or dep; an add of a present one; an added edge from an absent node; a removed node that keeps an edge; and a node removed and added back with its edges (N4). The checks of `validate`: each removed edge, node, and dep exists in the pre-state; each added node id is absent after the removes; each added edge and dep is absent after the removes; each added edge starts at a node of the post-state; each removed node that the delta does not add back keeps no edge in the post-state.

**Atomicity rule.** A backend must make a write transaction all or nothing, and must make a read transaction see one committed state. SQLite meets this with `BEGIN IMMEDIATE` and write-ahead logging (WAL) mode. Postgres meets it with `SELECT … FOR UPDATE` on the slot row in the write transaction, and `REPEATABLE READ` for a read transaction. **The locked row must exist before the transaction starts (finding R2).** `FOR UPDATE` on an absent row locks nothing, so two first writers of a new slot both pass the compare-and-set on `None`, and the model breaks `SlotIsFold`. So `IndexStore::write` first runs `INSERT INTO slot … ON CONFLICT DO NOTHING` with `graph_rev` null in its own statement, then begins the write transaction and locks the row. SQLite needs no such step: `BEGIN IMMEDIATE` locks the whole database file, and each slot has its own file (D7). The conformance suite gets case (g): two concurrent first writers of an empty slot commit once. The `memory` backend holds the slot in one `Arc<MemSlot>`. A write builds a new `MemSlot` and swaps the `Arc` at commit, so an old read keeps its snapshot.

**Conformance suite.** `store::conformance` is one generic async test module. Each backend runs it. It checks: (a) after `advance` or `reset` to `G`, every primitive equals the same primitive over `fold(G)` in memory, on random commit sequences (the v1 property-test generator); (b) a delta that `validate` rejects leaves the slot unchanged; (c) an `advance` with a wrong `from` returns `Moved` and changes nothing; (d) a read transaction open across a commit sees the old state; (e) a killed process during a write leaves the old state (SQLite and Postgres only); (f) two concurrent `advance` calls on one slot from two connections commit once; (h) names and query strings with mixed case, `%`, `_`, `.`, and non-ASCII bytes give the same `find_nodes` result on every backend (N8).

`memory` is the reference backend: it is the oracle of (a) and the default for tests. Discarded alternative: one trait with one method per record kind and no driver. Each backend then repeats the order and the strictness rules.

### D6. Connection interface

One interface opens every backend. The Postgres backend of a later change plugs into it with no change to `serve` or to the driver.

```rust
pub enum StoreUrl { Memory, Sqlite { path: Option<PathBuf> }, Postgres { url: SecretUrl } }
pub struct ConnectOptions {
    pub max_connections: u32,        // readers; sqlite adds one writer pool of size 1 (N7); postgres: 4 in total
    pub acquire_timeout: Duration,   // 5 s
    pub statement_timeout: Duration, // 30 s; postgres: SET statement_timeout; sqlite: busy_timeout
    pub namespace: String,           // D7
}
pub async fn connect(url: &StoreUrl, opts: &ConnectOptions) -> Result<AnyStore>;
pub enum AnyStore { Memory(MemStore), #[cfg(feature = "store-sqlite")] Sqlite(SqliteStore), #[cfg(feature = "store-postgres")] Postgres(PgStore) }
```

- `StoreUrl::parse` accepts `memory:`, `sqlite:`, `sqlite:<absolute directory>`, and `postgres://…` or `postgresql://…`. A `postgres` value in a binary without the feature `store-postgres` fails with `postgres index backend not built`. This change has no such feature. The variant and the parse rule exist now, so the later change only adds the backend module and the feature.
- `SecretUrl` holds the URL and never prints the password: its `Debug` and `Display` write `postgres://user:***@host/db`. Logs and the `view` block use that form.
- **Selection by configuration (user decision).** A user exchanges a store with one line of configuration and no code change. Two store kinds use the same rule: the index store (`IndexStore`, this change) and the vector store (`VectorStore`, `add-embedding-store`).

  | Store | Command option | Environment variable | Git config key | Default |
  |---|---|---|---|---|
  | index | `--store <url>` | `GIRAPH_INDEX_URL` | `giraph.indexUrl` | `sqlite:` (user decision, Q2) |
  | vector | `--vectors <url>` | `GIRAPH_VECTOR_URL` | `giraph.vectorUrl` | none: vector tools stay off |

  The order of precedence is the command option, then the environment variable, then the git config key, then the default. The server reads the git config keys from the source common config with `git config --file <common dir>/config --get`, the same as `giraph.graphRepo` (v1 D8). So a per-worktree config cannot change them, and the keys never enter a commit. Example: `git config giraph.indexUrl sqlite:` and `git config giraph.vectorUrl postgres://giraph@db.lan/giraph`.
- The default index store is `sqlite:` when the binary has the default feature `store-sqlite`, else `memory:`.
- A URL in a git config key must hold no password, because `.git/config` is a plain text file. The server refuses such a URL with a message that names the key. Postgres gets the password from `PGPASSWORD` or `~/.pgpass`, which the `sqlx` Postgres driver reads. A URL in the command option or the environment can hold a password; `SecretUrl` redacts it.
- The server never reads a store URL from `.giraph.toml`, because that file is repository content (v1 G18).
- `connect` runs the schema step (`CREATE TABLE IF NOT EXISTS`) once per connection pool. The schema version is part of every table name: `gg_s<version>_slot`, `gg_s<version>_node`, `gg_s<version>_edge`, and `gg_s<version>_dep` (N6). On Postgres the tables live in the schema `giraph`. So two binaries with different schema versions in one shared database use different tables and never drop the tables of each other. The tables also never collide with the `emb_*` tables of `add-embedding-store`. A server never drops tables of another version. On SQLite, a slot file whose tables have another version is removed and built again (D7). On a shared database, the user drops old versions by hand; the README names the statement.
- When `connect` fails, the server logs the error with the redacted URL and uses `memory:` for the session. `view.store` then names `memory`.

### D7. Slots, location, and lifecycle

- A slot holds the materialized fold of one graph commit. Its key is `(namespace, worktree)`. `worktree` is the id of the graph worktree: `main` for the graph repository itself, and `<id>` for `<graph repo>.worktrees/<id>` (v1 D16 mapping). A store holds at most one revision per slot.
- `namespace` keeps clones apart in a store that more than one clone uses, for example one Postgres database for two machines. For a network store its default is `<host name>:<absolute path of the graph common dir>`, and `GIRAPH_INDEX_NAMESPACE` overrides it. For SQLite the namespace is always `local`, because each slot has its own file (N9). A host rename or a moved repository changes the default namespace of a network store. So the server also drops each slot of any namespace whose last use is older than 30 days (N9).
- A slot is not shared between clones even when two clones hold the same graph commit. Two clones can give one source sha two graph commits (v1 D17), so a shared slot would make the clones advance and reset it in turn. Content is still correct in that case, because a slot at `G` holds `Fold(G)`. The namespace only stops the waste.
- More than one server can serve one worktree (two agents). They share the slot. The compare-and-set in `advance` makes the second writer see `Moved` and read again. A backend serializes write transactions of one slot.
- `store::sqlite` keeps one file per slot: `<graph common dir>/giraph/index/<worktree>.sqlite`, with its `-wal` and `-shm` side files. The graph common directory is the `.git` directory of the graph repository. One file per slot means that a long `reset` of one worktree never makes another worktree wait for the database lock (N10). The server creates `<graph common dir>/giraph` and `…/index` with mode 0700. It refuses them when they are symbolic links, belong to another user, or others can open them. It reuses the checks of `state::dir` (v1 D16). That directory is the security boundary. SQLite opens the path itself, and `sqlx` cannot pass a no-follow flag. So before `connect` the server checks the database file and both side files with `lstat`: each must be absent or a regular file of this user (N10). The file is outside every graph tree, so no graph commit can contain it (v1 D8 builds trees with plumbing). No giraph command pushes, fetches, or copies it.
- At start, the server drops each slot of its namespace whose graph worktree no longer exists. The rule is the `prunable` rule of v1 D16. This step is best effort.
- A store is a cache. Deletion of `index/`, or of the file set `<worktree>.sqlite*` of one slot, is always safe, also after a `SIGKILL` left the side files. When SQLite reports a corrupt file or not a database, the server removes the file set of that slot and builds it again (N10). Discarded alternative: schema migrations. A rebuild from the graph repository is always possible, so migrations add code and give no data safety.

### D8. Advance policy

`serve` calls the driver with the `G` of the view:

1. Read `rev()` of the slot. If it is `G`, do nothing.
2. If the slot has a revision `R`: read `repo.chain(G, stop = |c| c == R)` on the blocking pool. The v1 `Chain` iterator is not `Send` and reads from a `git cat-file` child. So the blocking task walks it and sends each delta into a bounded `tokio::sync::mpsc` channel of 16 deltas (N1). If the walk stops at `R`, call `store::advance(slot, R, G, ReceiverStream)`. If it does not stop at `R`, the blocking task reports that before the first delta, and step 3 runs.
3. Otherwise (empty slot, poisoned slot, or `R` is not a graph ancestor of `G`): fold `G` in memory with the v1 fold cache (`sync::fold_at`) on the blocking pool. Clone the graph out of the cache, call `FoldCache::keep_only(G)`, then call `store::reset(slot, G, graph)`. So the server holds at most one cached fold (N1).
4. On `Moved(R')`, or on a store busy error (SQLite `SQLITE_BUSY` after `busy_timeout`, a pool acquire timeout): start again at step 1 once. On a second `Moved` or busy error, return the error `index busy; retry` (N10).
5. On a validation error in step 2: log it, mark the slot poisoned (`rev = None`), and run step 3. A chain that fails validation means a corrupt store or a corrupt chain. A reset from a fresh fold tells them apart: a fold error comes from the chain, and the tool reports it.
6. Open the read transaction. **Its `rev()` must be `G` (finding R1).** Otherwise run steps 1 to 5 once more, then open the read transaction again. If `rev()` is still not `G`, return the error `index busy; retry`. Between the end of the advance and the read, another lane of this server or another server can advance or reset the slot to a different graph commit. The in-process mutex of D15 covers only the advance. Without this check, a request serves the rows of one commit under the `view` of another (`ServedConsistent` fails, mutants `m-norevcheck` and `m-norevcheck-lanes`).

The chain read checks the tree of each link that no local tag reaches (v1 D8). The server reads only accepted tag targets, so its chain reads take the fast path (one empty `git log`).

Cost ceilings:
- A checkout to an unrelated branch makes step 3 run: one cold fold (437 ms for 10,000 commits, v1 Measurements) plus one full write of the slot. Upgrade path: more than one revision per slot, kept in least-recently-used order.
- Step 2 is O(records in the new deltas).

### D9. Backends in this change

- `memory`: the reference backend. One `Arc<MemSlot>` per slot: the `Graph` of v1, plus secondary maps `by_name`, `by_qn`, `by_file`, and `edges_by_target`. Its async methods do no IO and return at once. No persistence, so each server start runs one cold fold. It needs no new dependency beyond the runtime (D15).
- `sqlite`: `SqliteStore` on `sqlx` with the `sqlite` feature, behind the default cargo feature `store-sqlite`. WAL mode, `busy_timeout` of 5 s, `foreign_keys` off (the driver checks integrity). Each slot file has two pools (N7): a writer pool of size 1, and a reader pool opened read-only. A write transaction starts with `BEGIN IMMEDIATE` through `begin_with` of `sqlx`, so `sqlx` tracks it and rolls it back when the transaction is dropped. The pinned `sqlx` version must have `begin_with`; task 3.5 checks it. A raw `execute("BEGIN IMMEDIATE")` is forbidden: `sqlx` does not track it, so a cancelled transaction would go back to the pool with the write lock still held. A read transaction reads the slot row as its first statement, because a WAL snapshot starts at the first read.
- SQLite and Postgres get two concrete backend structs, `SqliteStore` and later `PgStore`, not one generic `SqlStore<DB>` (N6). The binding rules differ more than one value can hold. SQLite binds one scalar per key, while Postgres binds arrays (`= ANY($1)`, and `unnest` for composite keys). A nullable `to_id` or `to_name` compares with `IS` on SQLite and with `IS NOT DISTINCT FROM` on Postgres. The two structs share the table shape, the schema text template, the row codecs (`Node` and `Edge` to and from columns), and the conformance suite. All queries are runtime-checked strings, not the `sqlx::query!` macros, so a build needs no database.
- SQLite tables have no `ns` or `worktree` column, because the file is the slot; the slot table holds one row. A shared Postgres store keeps both columns. Implementation of `gg_s1_edge`: `(kind, from_id, to_val, to_is_name, to_last)` with that primary key, `WITHOUT ROWID`.
- Tables of a shared store (names with the schema version prefix of D6): `slot(ns, worktree, graph_rev, fingerprint, schema, last_used)`, `node(ns, worktree, id, kind, file, qn, sig, name, label, span_start, span_end, body_hash, exported)`, `edge(ns, worktree, kind, from_id, to_id, to_name, to_last)`, `dep(ns, worktree, file, path)`. Indexes on `(ns, worktree)` plus: `node(qn)`, `node(name)`, `node(file)`, `edge(from_id, kind)`, `edge(to_id, kind)`, `edge(to_last, kind)`, `dep(file)`. Substring search scans the slot. Upgrade path: an FTS5 (full-text search 5) table on SQLite or a `pg_trgm` index on Postgres when a measurement shows that the scan is too slow.
- `postgres`: not in this change (user decision). These parts exist: the `StoreUrl::Postgres` variant, the `SecretUrl` type, the reserved feature name `store-postgres` (the `AnyStore::Postgres` variant comes with `PgStore`), the shared schema text and row codecs, and the conformance suite. The later change adds `PgStore`, the feature, and a conformance run against a `pgvector/pgvector` container. It changes no code in `serve`, `query`, `read`, or the driver. The same database can then hold the vector tables of `add-embedding-store` (D10).

Discarded alternative: `rusqlite` for SQLite and `sqlx` or `tokio-postgres` for Postgres later. Two driver crates give two connection, error, and transaction models. `sqlx` serves both, it is async, and `add-embedding-store` chose it already. Cost: `sqlx` brings `tokio` and a larger build. The SQLite part still compiles the bundled SQLite C code.

Discarded alternative (user decision): DuckDB as the local store. Only one process can open a DuckDB file read-write, and no other process can then read it. So two servers of one worktree, or a server and an embedder, cannot share the store, and the shared slot of D7 and D8 fails. The workload is point reads and small delta transactions, which a row store serves better than a column store. `duckdb-rs` is synchronous and `sqlx` does not support it, so it adds a third driver model. Its bundled C++ build is large. Its HNSW index (`vss`) saves to disk only as an experimental feature. For ad-hoc analysis, a user can `ATTACH` the SQLite files read-only from DuckDB, with no change to giraph.

Discarded alternative: memory only, with no interface. The user asked for interchangeable databases. A persistent store also removes the cold fold at each server start for large repositories, and it is the place where a vector join can run later.

Discarded alternative: a separate crate for the store. The traits name `Node`, `Edge`, `NodeId`, and `Records` from `giraph::graph::model`. A separate crate makes a crate cycle, the same problem as v1 D1. Cargo features keep the heavy dependencies optional.

### D10. Vector seam and interaction with add-embedding-store

Structure and vectors are two kinds of derived state with different identity, sharing, and lifecycle:

| | Index store (this change) | Vector store (`add-embedding-store`) |
|---|---|---|
| Key | slot and graph commit id | `(model_fp, emb_key)`, content-addressed |
| Write | compare-and-set advance, rebuildable | insert-only, `ON CONFLICT DO NOTHING` |
| Sharing | one machine | many machines |
| Truth | none, cache of the graph repository | none, cache of embeddings of blobs |

So this change keeps two traits and does not merge them. One backend can implement both. For example, one Postgres database can hold the index tables and the `emb_{D}` tables. The user can also pair a local `sqlite` index store with a shared Postgres vector store.

**Vector store backends.** The vector store URL selects one of these (D6). The backends belong to `add-embedding-store` or a later change; this change fixes only the selection rule and the trait.

| URL | Backend | Location | Search | Sharing |
|---|---|---|---|---|
| (absent) | none | — | vector tools are not listed | — |
| `sqlite:` or `sqlite:<absolute directory>` | SQLite with the `sqlite-vec` extension, on `sqlx` | one file per graph repository: `<graph common dir>/giraph/vectors.sqlite` (vectors are content-addressed, so all worktrees share it) | exact, brute force | one machine; each machine embeds again |
| `postgres://…` | Postgres with pgvector | the database of the URL | HNSW (approximate) | many machines |

A local `sqlite:` vector store needs several processes on one file: the embedder writes while servers read. SQLite in WAL mode allows this, which is one reason DuckDB is not used (D9).

The vector seam, for `add-embedding-store` to implement:

```rust
// Async with `&self`, like `IndexStore` (N11). Each method returns `impl Future<Output = …> + Send`.
pub trait VectorStore: Send + Sync {
    async fn ensure_schema(&self, dims: u32, model_fp: &str) -> Result<()>;
    async fn absent_keys(&self, model_fp: &str, keys: &[EmbKey]) -> Result<Vec<EmbKey>>;
    async fn insert(&self, model_fp: &str, rows: &[(EmbKey, Vec<f32>)]) -> Result<()>;
    async fn mark_rev(&self, graph_root: &str, graph_rev: &str, model_fp: &str) -> Result<()>;
    async fn rev_done(&self, graph_root: &str, graph_rev: &str, model_fp: &str) -> Result<bool>;
    async fn nearest(&self, model_fp: &str, query: &[f32], limit: usize) -> Result<Vec<(EmbKey, f32)>>;
}
```

The server composes a later `semantic_search` tool from `nearest` and the view: it asks for `k × 8` keys, keeps the keys of live nodes of the view (through `GraphRead`, so the working overlay applies), and widens the limit as in its D8. The join runs in `query`, not in a database. So the result is the same for every pair of backends. Nodes that only the working delta adds have no vector (a non-goal of `add-embedding-store`). So the result carries `unembedded_working_nodes: <count>` when `working` is `applied` (N11).

**Changes that `add-embedding-store` needs before it merges.** That change is based on `0e4e293`, before v1. These items conflict with v1 or with this design:

1. Its requirement "Node body hash" exists in v1 already. v1 `Node.body_hash` is the first 16 bytes of a blake3 hash of the body span (`gg-extract::defs::body_hash`). Drop the requirement, or state it as a reference to v1. Do not redefine it.
2. Its capability `code-graph` must be `code-graph-engine`, the v1 name.
3. Its queue file `.giraph/embed.queue` is in the source worktree. v1 D16 forbids runtime files in the worktree. Use `<git dir>/giraph/embed.queue`, opened with `O_NOFOLLOW` (v1 D16 state directory).
4. Its watcher drain runs the embedder in the daemon. v1 D12 says that the daemon runs no cycle in-process. The drain must be a supervised child (`supervise::run`) or a separate process.
5. Its `embed::store` becomes `impl VectorStore` (async, `&self`). Its `search` command reuses `view` for "graph HEAD plus WORKING", so it follows the tag of the source `HEAD` and the reader rule (D3, D4) and not the graph `HEAD`.
6. Its store functions are sync in its design. They become async: a sync call inside the server runtime needs `block_on`, which panics there (N11).
7. `emb_key` is derived from a `Node` of `GraphRead`. Add `GraphRead::nodes_by_emb_key` only if the live-key filter measures too slow as a scan.
8. Its `GIRAPH_DATABASE_URL` becomes `GIRAPH_VECTOR_URL` (user decision, Q3), with the git config key `giraph.vectorUrl` and the selection rule of D6. Its rule "the URL comes from the environment only" becomes the D6 rule: no URL from `.giraph.toml`, and no password in a git config key.
9. A shared Postgres database holds the index tables in the schema `giraph` with versioned names (D6), so they cannot collide with its `emb_{D}` and `emb_rev` tables.

### D11. Snapshot records stay reserved

v1 reserves the header kind `snapshot` and the path `snapshots/<sha>.jsonl` (v1 D3). This change does not write them.

Rationale:
- A persistent index store is the checkpoint for the server. After the first build, a server start reads the slot and folds only the new deltas.
- A snapshot file in a graph commit breaks the v1 tree check: each link adds exactly its own delta file (v1 D8). It also changes the trust model of `fetch`, which then must check a snapshot against a full index (v1 D17). That is a change to `graph-repo-sync` with its own model check.
- The cold fold for the `memory` backend is 437 ms for 10,000 commits (v1 Measurements), inside the start budget.

Trigger for a later change: a cold fold of a real repository that takes more than 2 s, or a need to share checkpoints between machines.

### D12. MCP protocol subset

- Transport: JSON-RPC 2.0 on standard input and output, one message per line (the MCP stdio transport). Standard output carries protocol messages only. Logs go to standard error.
- Methods: `initialize`, `notifications/initialized`, `ping`, `tools/list`, `tools/call`. Any other request gets error `-32601`. A notification with an unknown method is ignored.
- Version: the server supports every protocol version that `rmcp` knows, at least `2025-06-18` and `2025-03-26` (rmcp 3.8: 2024-11-05 to 2026-07-28). It answers `initialize` with the version of the client when it supports that version, else with the newest one. Implementation finding (revision 6): pinning two versions would undo the reason for the SDK.
- Capabilities: `tools` only, with `listChanged: false`.
- Tool results: `content` holds one `text` item with the JSON result. `structuredContent` holds the same JSON object. A tool error is a result with `isError: true` and a message, not a JSON-RPC error, so the agent sees it.
- Implementation: the official Rust MCP SDK `rmcp` with its tool macros. `serve` puts its own line framer under `rmcp` (N13). The framer reads standard input line by line, refuses a line over 1 MiB with a JSON-RPC error, answers a line that is not JSON with `-32700`, and gives the other lines to `rmcp` through an in-memory duplex transport. So the limits of D13 and the `-32700` rule do not depend on the codec of `rmcp`. Task 6.1 checks `-32601` against `rmcp`. The store already needs `tokio` (D15), so the main cost of `rmcp` is gone, and the SDK follows new protocol versions. `serve` keeps the tool schemas and the dispatch in one file, so a change of SDK touches one file. Discarded alternative (revision 1): a hand-written JSON-RPC loop. It was the smaller choice only while the server had no async runtime.
- Requests can run at the same time. `rmcp` runs each request as its own task, so every handler future is `Send` (D15). `ping` and `tools/list` answer while a tool call runs. `rmcp` reports `notifications/cancelled` through the cancellation token of the request context; it does not drop the handler future. So each tool handler runs its work in `tokio::select!` with the token and the deadline (D15). Task 6.1 checks that `rmcp` sends no response after a cancel.
- Language: Rust, in the `giraph` binary (user decision). Discarded alternatives: (a) a Python server that reads the graph repository itself. It makes a second owner of the codec, the fold, the tag acceptance rule, and the reader rule, and the two owners drift. (b) A Python MCP layer (FastMCP) over a Rust `giraph query --json` command. It makes only the protocol layer easier (about 10 % of the work), and it adds a second toolchain, an environment to install, and a JSON command contract. (c) Python reads the SQLite store directly. The store schema then becomes a public contract, and Python still needs its own view resolution and overlay.

### D13. Tools

| Tool | Arguments | Result |
|---|---|---|
| `graph_status` | none | the `view` block, `counts`, the engine fingerprint of the binary and of the fold |
| `search_nodes` | `query`; `field`: `qn` (default) or `name`; `mode`: `substring` (default), `prefix`, `exact`; `kinds`; `file_prefix`; `limit` | nodes. Order: exact matches first, then by `qn` bytes, then by id |
| `get_node` | `id`, or `qn` with optional `file` and `kind` | the matching nodes (more than one when a `qn` occurs in more than one file), each with in and out edge counts per kind (`count_edges`, no edge rows) |
| `callers` | `id`; `include_unproven` (default false); `limit` | `CALLS` edges to `id` with `strength: proven`. With `include_unproven`: also `USAGE` edges whose `to_name` equals the node `name` or ends with `.` plus the `name`, with `strength: unproven` |
| `callees` | `id`; `include_unproven` (default true); `limit` | `CALLS` edges from `id` with the target node; `USAGE` edges from `id` with `to_name` |
| `impact` | `id`; `kinds` (default `CALLS`, `INHERITS`, `IMPLEMENTS`, `IMPORTS`); `include_unproven` (default false); `depth` | the nodes that reach `id` through reverse edges of `kinds`, each with its smallest depth. Breadth-first, nodes of one depth sorted by id. A File or Module start adds every node of its partition to the start set |
| `file_graph` | `path` | the nodes of the partition of `path`, their outgoing edges, the incoming edges from other partitions, and the deps of the file |

Limits: `limit` defaults to 50, maximum 500. `depth` defaults to 3, maximum 8. `impact` visits at most 1,000 nodes, and each of its `edges_to` batches asks for at most `1,000 − visited + 1` rows, so a hub node does not load all its edges (N3). Each list result has `truncated: true` when a limit cut it. A serialized result over 1 MiB is cut at the last whole item, with `truncated: true`. An unknown node id gives a tool error `unknown node <id>`.

### D14. Failure behavior

| Failure | Behavior |
|---|---|
| No source `HEAD`, no tagged ancestor | tool error with the command that fixes it (D3) |
| Tag of `HEAD` missing | answer from the nearest tagged ancestor, `exact: false`, `working: absent` |
| `WORKING.jsonl` rejected | answer without it, `working` names the reason (D4) |
| Chain read or fold error | tool error; the slot keeps its old revision |
| Store file corrupt or not a database (SQLite) | the server removes the file set of the slot and builds it again (D7) |
| Store not usable (permissions, a side file that is not a regular file, connection refused) | the server logs the error and falls back to `memory:` for the session; `view.store` is `memory` |
| Store busy (another writer) | `busy_timeout` 5 s (SQLite), `acquire_timeout` 5 s (pool); the busy error then counts as `Moved` in D8 step 4 |
| Store connection lost (Postgres later) | tool error; the pool reconnects on the next call; the slot keeps its last committed revision |
| Tool call longer than 60 s | the tool call deadline ends the future: tool error `timed out`; a write transaction rolls back (D15) |
| A git child stalls | it holds one blocking-pool thread. The tool call deadline ends the call. The git child runs on until it ends. Upgrade path: run git reads under `supervise::run` |
| Request cancelled by the client | the handler leaves its `select!` on the cancellation token; the dropped write transaction rolls back; no response is sent |
| Liveness probe fails | `working: probe_error`; the answer has no working delta |
| Malformed JSON-RPC line | JSON-RPC error `-32700`; the server goes on |
| Standard input closes | the server exits 0 |

### D15. Async runtime

The store, its queries, and the server loop are async (user decision). The v1 code stays synchronous.

- Runtime: `tokio` with the `current_thread` scheduler and the blocking pool. `rmcp` spawns a task per request, so every future that a handler awaits must be `Send`, also on this scheduler (N2). Only `giraph mcp` builds a runtime. The hooks, the watcher, and the other commands never start one, so the hook start time of v1 does not change.
- Bridge to v1 code: `serve` runs every call into `view`, `repo`, `sync`, and `watch` (git children, the chain read, the cold fold) with `tokio::task::spawn_blocking`. A value that is not `Send` never crosses the bridge. The chain crosses as a channel of `Delta` values (D8 step 2). The fold cache stays inside a `std::sync::Mutex` that only blocking tasks lock (N1). These calls never run on the runtime thread, so a slow git child does not stop `ping` or other requests.
- Pure code stays sync: `graph::fold::validate`, the codec, and the fold. The driver loads the rows that a pure step needs with async reads first, then calls the pure step (D5). So no async code enters `graph`.
- Concurrency in one server: several tool calls can run at the same time. They share one view cache and one connection pool. One async mutex per slot serializes the advance step (D8) in the process, so two calls of one server never race on one slot. The compare-and-set of `store::advance` still guards against other processes. Read transactions run in parallel.
- Cancellation: the handler runs `select!` on the cancellation token of the request and on the deadline. The branch that wins drops the tool future, which drops its open transaction. A dropped write transaction rolls back, because `commit` is the only commit point (D5). A dropped read transaction has no effect. The overlay cache changes only after a full decode and validation, in one assignment, so a cancel cannot leave it half built.
- Deadline: each tool call runs under `tokio::time::timeout` of 60 s. `GIRAPH_MCP_DEADLINE_SECS` sets it.
- Send bounds (N2): every trait method returns a `Send` future. Every value that crosses an await point in `serve`, `query`, `read`, and `store` is `Send`: no `Rc` and no `RefCell`, and the `W` cache is an `Arc<Mutex<…>>`. A compile-time test `assert_send` passes each `AnyStore` future and each tool future to a function that requires `Send`. The same code then runs on a multi-thread scheduler with no change.

Discarded alternative: sync store traits, with an async Postgres backend that blocks on its own runtime. That hides a runtime inside a backend and blocks the server thread on network latency. The user asked for async queries.

## Seams

| Seam | Producer → consumer | State owner | Failure, retry, timeout | Delivery | Concurrency and order | Security boundary | Claim | Verification |
|---|---|---|---|---|---|---|---|---|
| agent → server | MCP client → `serve::protocol` | none | malformed line → `-32700`, go on | one response per request, none after a cancel | concurrent calls; advance serialized per slot (D15) | the client is the user's agent; arguments are untrusted input; limits bound work | every result has a `view` block | protocol tests over a pipe |
| graph repo → server | `repo` read path → `view` | graph repo (`sync`) | missing tag → fallback, `exact: false` | read only | no lock; immutable objects, create-only tags | sha validation (v1 D8); acceptance rule | `ServedConsistent` | TLA+ model; reset-without-hook test |
| watcher → server | `WORKING.jsonl` + `watch.sock` → `view` | watcher (`repo::working`) | rejected file or failed probe → answer without it | latest file at read time | atomic rename; content hash check | state directory checks; peer user check | reader rule of v1 D12 | tests: killed watcher, stale base, invalid delta |
| server → store | `store::advance`/`reset` → backend over `store::connect` | store backend | validation error → rollback, poison, reset; cancel → rollback | all or nothing | write serialized per slot (async mutex in the process, slot lock in the store); compare-and-set on `from` | store directory mode 0700, no symbolic links; URL from flag or environment only, password redacted | `SlotIsFold` | conformance suite; TLA+ two servers |
| store → query | `ReadTxn` (+ overlay) → `read::Sorted` → `query` | backend | read error → tool error | snapshot read | read sees one commit | none | tool result independent of backend | conformance (a) plus tool tests on both backends |
| server → vector store (later) | `serve` → `impl VectorStore` | vector backend | store down → tool error, structure tools still work | insert-only | content-addressed | URL from environment only | live-key filter | `add-embedding-store` tests |

## Design review

Revision 3. An independent review agent (Opus, effort xhigh) wrote the TLA+ (Temporal Logic of Actions) model `design.tla` with 16 configurations, and ran TLC 2.19 on all of them. The agent stopped on a connection loss before it wrote its report. The main session read the model and `design.tlc.log` and wrote this section. A second review covered the parts outside the model (revision 4, below).

**Model.** Source commits `c0 <- c1` and `c0 <- c2` with graph commits `g0`, `g1`, `g2`. `Delta[g1]` only adds rows, so it also passes validation on the wrong pre-state `Fold[g2]`: the validator alone is not a compare-and-set. Create-only tags. `HEAD` moves with no hook. Separate fair repair steps for the hook and sync. A watcher that computes outside the lock, writes `WORKING.jsonl` through a temporary file and a rename (inodes alternate), and can be stopped or killed with `SIGKILL`. Requests are servers × lanes (D15): the lanes of one server share one `W` cache and one first-in-first-out advance mutex. Each request resolves the view in separate steps, runs the D8 advance, opens one read snapshot, applies the D4 acceptance, and answers. One store slot with write transactions in two steps (begin with the compare-and-set read, then commit) and a cancel between them. The validator of `W` is adversarial: it never rejects, so only the header and view guards keep `W` consistent.

**Properties.** `ServedConsistent`: an answer holds `Fold(G)`, `G` is `tag(h)` when `exact`, or the tag of a strict ancestor when not, and an applied `W` has `base = h` and `parent = G`. `SlotIsFold`: a slot at `G` holds `Fold(G)`. `NoGraphWrites`: no server step changes a tag, a `HEAD`, or `WORKING.jsonl`. `ServesCurrent` (liveness): after the user stops, each request answers the exact current `HEAD` and the current `W` when a watcher is live, and no `W` when none is live.

| Configuration | What | States (distinct) | Depth | Result |
|---|---|---|---|---|
| `design.cfg` | two servers, one lane each, watcher, cancels; revision 3 guards; safety | 28,213,409 (7,291,968) | 66 | pass |
| `view.cfg` | one server, watcher; safety and liveness | 2,588,039 (699,218) | 39 | pass |
| `slot.cfg` | two servers, no watcher; compare-and-set, read check, cancels; safety and liveness | 15,215,671 (4,328,342) | 75 | pass |
| `slot-wide.cfg` | larger user budget; safety | 2,432,031 (510,572) | 69 | pass |
| `lanes.cfg` | one server, two concurrent lanes; safety and liveness | 12,274,341 (3,487,509) | 70 | pass |
| `nobase-parent.cfg` | base check replaced by the parent check | 2,588,039 (699,218) | 39 | pass |
| `m-norevcheck.cfg` | revision 2 as drafted: no `rev() = G` check on the read | — | 19 | `ServedConsistent` fails (R1) |
| `m-norevcheck-lanes.cfg` | the same, one server with two lanes | — | 18 | `ServedConsistent` fails (R1) |
| `m-lockabsentrow.cfg` | Postgres `FOR UPDATE` on an absent slot row | — | 18 | `SlotIsFold` fails (R2) |
| `m-idcache.cfg` | `W` cache keyed by file identity | — | — | `ServesCurrent` fails (R3) |
| `m-nocas.cfg` | advance without the compare-and-set | — | 27 | `SlotIsFold` fails |
| `m-graphhead.cfg` | fold selected by the graph worktree `HEAD` | — | 11 | `ServedConsistent` fails |
| `m-nobase.cfg` | `W` accepted without the base check | — | 15 | `ServedConsistent` fails |
| `m-noexact.cfg` | `W` accepted while `exact` is false | — | 14 | `ServedConsistent` fails |
| `m-noprobe.cfg` | `W` accepted without the liveness probe | — | — | `ServesCurrent` fails |
| `m-repairtag.cfg` | the server writes the missing tag | — | 5 | `NoGraphWrites` fails |

Each mutant fails at the property that its guard protects, so each guard of D2, D3, D4, D5, and D8 is necessary in the model.

**Findings and their fixes:**
- R1 (blocker, D8). Between the advance and the read, another lane or server moves the slot to another graph commit. The answer then holds the rows of one commit under the `view` of another. Fix: D8 step 6, the read transaction must have `rev() = G`.
- R2 (major, D5, Postgres). `FOR UPDATE` on an absent slot row locks nothing, so two first writers both commit. Fix: create the slot row before the write transaction (D5), and conformance case (g).
- R3 (major, D4, liveness). A cache keyed by `(device, inode, size, modification time)` can see one identity for two contents. Fix: key the cache by the blake3 hash of the bytes (D4).
- R4 (minor, D4). Also check `parent_graph_rev = G`. The base check implies it while tags never move. The direct check costs nothing and guards the pair that the overlay combines (D4 step 4).

**Review of the parts outside the model (revision 4).** A second review agent (Opus, effort xhigh) read the design and the v1 code for the parts that the model does not cover. Serena was not usable (no `rust-analyzer`), so it read the code with plain reads. Each finding and its fix:

- N1 (major, D8, D15). The v1 `Chain` iterator is not `Send` and reads from a git child, so it cannot leave `spawn_blocking`; `sync::fold_at` returns a borrow and the cache grows. Fix: a bounded channel of `Delta` values from the blocking task, `advance` over a `Stream`, and `keep_only(G)` after each reset (D8).
- N2 (major, D12, D15). `rmcp` spawns each request, so handler futures must be `Send`; `sqlx` needs `&mut` per query; `AnyStore` delegation needs transaction enums; `rmcp` cancels through a token. Fix: `Send` futures and an `assert_send` test, `&mut self` reads, `AnyReadTxn` and `AnyWriteTxn`, `select!` on the token (D1, D12, D15).
- N3 (major, D13). The suffix match of `include_unproven` and the edge counts of `get_node` had no primitive. Fix: the column `to_last` with `edges_to_last`, `count_edges`, and a `limit` on edge reads (D1, D13).
- N4 (major, D5). `touched` was not defined, and the property test bypassed it. Fix: the exact key set, `FoldError::NotLoaded`, and a test through the loader with each failure class (D5).
- N5 (major, D4). The absolute socket path can pass the macOS limit of 104 bytes (95 bytes here). Fix: connect relative to a directory descriptor, and `working: probe_error` (D4).
- N6 (major, D6, D9). A drop on schema mismatch in a shared database, bare table names, and one generic `SqlStore<DB>` do not work for Postgres. Fix: versioned table names in a `giraph` schema, and two concrete backend structs with shared schema text and row codecs (D6, D9).
- N7 (major, D9). One pool cannot keep one write connection, and a raw `BEGIN IMMEDIATE` is not tracked. Fix: a writer pool of size 1, a read-only reader pool, `begin_with`, and the slot row as the first read (D9).
- N8 (minor, D1). Backend sorting would re-implement the model order, and `LIKE` is not byte-exact. Fix: the sort adapter `read::Sorted`, byte-exact predicates in `find_nodes`, and conformance case (h) (D1, D5).
- N9 (minor, D7). The default namespace changes with the host name or the path. Fix: the namespace `local` for SQLite, and pruning by last use for network stores (D7).
- N10 (minor, D7, D14). Side files after a crash, one database lock for all worktrees, a busy error that is not `Moved`, and an `O_NOFOLLOW` open that guards nothing. Fix: one file per slot, rebuild on corruption, busy counts as `Moved`, and `lstat` checks of all three files (D7, D8, D14).
- N11 (major, D10). A sync `VectorStore` cannot run in the server runtime, and working nodes have no vectors. Fix: an async `VectorStore` with `&self`, and the count `unembedded_working_nodes` (D10).
- N12 (minor, D1, D3). No owner for `GraphRead` and the loader, view resolution inside `serve`, and a git call per ancestor on each request. Fix: the modules `read` and `view`, one `repo.tags()` per request, and a cache of exact views (D1, D3).
- N13 (minor, specs). The `rmcp` codec owned the line rules, and several texts disagreed. Fix: a line framer under `rmcp` (D12), and the spec, task, diagram, and risk texts now agree.

**Pre-merge review (task 7.4).** A codex review of `7e7d970..258b6dd` gave seven findings (verdict: request changes). Each one and what this change did:

| # | Severity | Finding | Decision |
|---|---|---|---|
| C1 | blocker | `SecretUrl` redacted only the userinfo password; `?password=` reached logs and `store_fallback`. | Fixed: every secret span is redacted (userinfo, and query parameters whose name holds `pass`, `secret`, or `token`); the git config check uses the same rule. |
| C2 | major | A result could pass 1 MiB. | Fixed: `serve::tools::cap` drops whole items from the end of the longest list and sets `truncated` before the protocol layer. |
| C3 | major | An unusable SQLite file failed at the first call, not at open, so the `memory:` fallback never ran. | Fixed: `Server::open` opens the slot before it publishes the server. |
| C4 | major | Two processes could repair one slot file twice and end on two databases. | Fixed: one repair path under the lock file `<worktree>.sqlite.lock` (never deleted), with a recheck after the lock. |
| C5 | major | Corruption found after open was a permanent error. | Fixed: a corrupt error carries `store::CORRUPT`; `Server::call` marks the slot, which records the bad inode, and retries once; the repair replaces the file only while that inode is in place. Residual: a server that still holds pools on the old inode keeps a private copy until it reopens; its answers stay a correct fold. |
| C6 | major | `get_node` with `file` used a limited prefix search and could miss the node. | Fixed: it reads the exact partition. |
| C7 | minor | `file_graph` works in proportion to the partition before its cut. | Dismissed: a partition is one file of at most 1 MiB (v1 D15), and the unlimited in-edge read is a marked `ponytail` ceiling. |

Each fix has a test that fails without it (mutants for C4 and C5; the C6 test fails on the old code).

Run the model again:

```sh
sany design.tla
tlc design.tla -config design.cfg -workers auto
```

## Byte and count budgets

| Budget | Value | Owner |
|---|---|---|
| `WORKING.jsonl` read | `codec::MAX_DELTA_BYTES` (v1) | `Working::read` |
| One JSON-RPC request line | 1 MiB | `serve::protocol` |
| One tool result | 1 MiB | `serve::tools` |
| `limit` | 50 by default, 500 maximum | `query` |
| `impact` visited nodes | 1,000 | `query` |
| `impact` depth | 3 by default, 8 maximum | `query` |
| Tool call deadline | 60 s (`GIRAPH_MCP_DEADLINE_SECS`) | `serve` |
| Pool connections | 4 | `store::connect` |

## Performance budget

Measured (task 7.1) on an Apple M5 Pro, macOS, git 2.54.0, release build, `--test-threads 1`. Source: `crates/giraph/tests/measure_mcp.rs`. Run it with `cargo test --release --test measure_mcp -- --ignored --nocapture --test-threads 1`.

| Claim | Budget | Measured | Status |
|---|---|---|---|
| Warm tool call, no change since the last request (view resolution, slot check, working probe, `graph_status` counts) | < 20 ms | 10.2 ms (median of 21, `memory:`, 50-file repository) | met |
| Tool call on a slot of 100,000 nodes, `limit` 50 | < 100 ms on `sqlite` and `memory` | `search_nodes` substring: 7.4 ms `memory`, 8.4 ms `sqlite`; `callers` with unproven calls: 1.7 ms `memory`, 5.5 ms `sqlite` (medians of 7) | met |
| Advance by one commit delta of 50 changed files (500 replaced nodes, 10,000-node slot) | < 50 ms | 2.4 ms `memory`, 17.9 ms `sqlite` | met |
| First build for 10,000 commits and 2,000 nodes | < 2 s on `sqlite` | 53 ms `reset` of 2,000 nodes, plus the v1 cold fold of 437 ms for 10,000 commits: about 0.5 s | met |
| `impact` with 1,000 visited nodes on `sqlite` | < 500 ms | 7.7 ms (median of 5; fan-out 10, depth 3) | met |

Other values from the same run:
- A first build of a 100,000-node slot: 88 ms on `memory`, 3.4 s on `sqlite`. A server start on a large repository pays this once; later starts read the slot (D11).
- A no-op `post-commit` hook run (task 6.8): 309 ms median of 11. The hook path builds no async runtime (`tests/mcp.rs`, `only_the_mcp_command_builds_a_runtime`).

## Risks / Trade-offs

- [`sqlx` and `tokio` grow the binary and the build] → only `giraph mcp` starts a runtime; `store-sqlite` is a cargo feature, and `memory:` works without it.
- [Async code meets the sync v1 code] → one bridge (`spawn_blocking` in `serve`); pure steps stay sync (D15).
- [A Postgres store shared by many clones] → the slot namespace keeps clones apart (D7); content stays correct even when two clones share a slot.
- [Two copies of the graph in memory with the `memory` backend during a write] → the `Arc` swap keeps the old snapshot until the last reader drops it. Accepted for one server.
- [Agents read an old graph while the tag of `HEAD` is missing] → `exact: false` in every result. The next hook or watcher cycle repairs the tag.
- [A stalled git child holds a blocking-pool thread] → the 60 s tool deadline ends the call (D14); the git child runs on until it ends. Upgrade: run git reads under `supervise::run`.
- [Substring search scans the slot on `sqlite`] → measured in the tasks. Upgrade: FTS5.
- [A branch switch to an unrelated line of history costs a cold fold and a full slot write] → accepted ceiling (D8). Upgrade: more than one revision per slot.
- [The two embedding and index URL variables can confuse users] → D10 item 7 recommends `GIRAPH_VECTOR_URL`.

## Migration Plan

New command and new cache file only. Rollback: stop the servers and delete `<graph common dir>/giraph/index/` with all its `*.sqlite*` files. No graph repository data changes.

## Open Questions

- Q1. Backends in this change. Decided (user): `memory` and `sqlite` now. Postgres comes later. The connection interface for it is in this change (D6).
- Q2. Default backend. Decided (user): `sqlite:` when built, else `memory:`.
- Q3. `GIRAPH_DATABASE_URL` in `add-embedding-store`. Decided (user): rename it to `GIRAPH_VECTOR_URL` (D10 item 8).
- Q4. Store exchange. Decided (user): every store is selected by a URL in one line of configuration (D6), with no code change. DuckDB is not used (D9).
