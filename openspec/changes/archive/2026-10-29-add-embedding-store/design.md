# Design: giraph embedding store

Design state: **REVIEWED**, revision 3. Revision 1 was written on `0e4e293`, before v1. Revision 2 aligns the change with giraph v1 (merged on `main` at `7e7d970`, archived as `openspec/changes/archive/2026-10-23-add-giraph-v1`, cited as "v1 Dn") and with the change `add-mcp-query-server` (design revision 5, cited as "MCP Dn"). That change is merged on `main` at `d7c8db2` and archived as `openspec/changes/archive/2026-10-29-add-mcp-query-server`; "MCP Dn" cites its archived design. Its specs are the capabilities `graph-index-store` and `graph-query-server`. Revision 3 folds the design review (findings E1 to E16, see "Design review"). The section "Revision changes" lists each change.

## Context

v1 keeps the code graph as a chain of delta files in a separate graph repository. The tag `refs/tags/src/<sha>` is the link from a source commit to its graph commit. The tag is the truth; the graph `HEAD` is a derived pointer that `sync` repairs lazily (v1 D10, D11). The watcher keeps `deltas/WORKING.jsonl` equal to the delta of the working tree against the graph of the source `HEAD`.

These v1 facts constrain this change:

- Each `Node` record has `body_hash` already. It is the first 16 bytes of the BLAKE3 hash of the byte range of the definition (`gg-extract::defs::body_hash`). A `File` node holds the hash of the whole file. A `Folder` node holds 16 zero bytes.
- `Node.span` is a pair of 1-based line numbers, not a byte range. Embedded blocks keep the line numbers of the host file.
- The node id is BLAKE3 over length-prefixed fields `(kind, file, qn, sig)`, cut to 16 bytes (`NodeId::of`). The qualified name holds the module path, for example `a.f` for `f` in `a.py`.
- The state directory of a source worktree is `<git dir>/giraph`. giraph creates it with mode 0700 and opens every file in it with `O_NOFOLLOW` (v1 D16). No process deletes `watch.lock`.
- The watcher daemon runs no cycle in-process. Each cycle is a child under `supervise::run` with a hard deadline (v1 D12). The supervisor ends a child group with SIGTERM, then SIGKILL after `GRACE` (2 seconds). `watch --stop` waits at most 5 seconds (`STOP_TIMEOUT`).
- `sync::run` ensures the tags of its targets, repairs notes and the graph `HEAD`, and then runs `git gc --auto`. It returns no value today.
- The graph repository config holds the marker `giraph.sourceRoot=<root commit>`.
- `.giraph.toml` is repository content. No store URL comes from it (v1 G18, MCP D6).

`add-mcp-query-server` defines the parts that this change uses:

- The trait `VectorStore` (MCP D10). This change implements it.
- The store selection rule: command option, then environment variable, then git config key, then default (MCP D6).
- The view resolution `view::resolve` and the working overlay (MCP D3, D4).
- The read trait `GraphRead`, the module `query`, the backend `store::memory`, and the driver `store::reset` (MCP D1, D5).
- The async rule (MCP D15). This change amends it (D15).

So this change depends on `add-mcp-query-server`. It merges after that change.

## Goals / Non-Goals

**Goals:**
- One content-addressed vector store. It is local (`sqlite:`) or shared by many machines (`postgres://`). One line of configuration selects it.
- No change to the delta format or to the bytes of a graph commit.
- Work per commit in proportion to the number of new definition bodies.
- Fast, offline hooks. A hook appends one line to a file. It opens no database and loads no model.
- Semantic search over the same view as the structure tools. The command `giraph search` and the MCP tool `semantic_search` call one function.

**Non-Goals:**
- A change to `body_hash`, to the node id, or to the delta format.
- Structure-aware embeddings (neighbour aggregation, node2vec).
- Approximate search on SQLite, index tuning, quantization other than `halfvec`, and benchmarks.
- Garbage collection of vectors for removed code.
- Vectors for nodes that only the working delta adds.
- Vectors for `File`, `Folder`, and `Module` nodes.
- Authentication, multi-tenant isolation, or a hosted service.

## Decisions

### D1. The reference is a derived content hash, not a database id

The graph never stores a database id or a vector key. A consumer derives the key from a `Node`:

`emb_key = BLAKE3(len ‖ kind ‖ len ‖ qn ‖ len ‖ sig ‖ len ‖ body_hash)`, cut to 16 bytes.

Each `len` is the byte length of the next field as a 4-byte little-endian integer. `kind` is the text form of the kind. `body_hash` is the 16 raw bytes of v1 `Node.body_hash`. This is the field encoding of `NodeId::of`. The store uses `(model_fp, emb_key)` as its primary key.

Why: the graph repository is pushed and its commits must stay deterministic. A row id is local. A content hash is equal on all machines. The store is a cache that a user can rebuild: delete it, run `giraph embed`, and get the same keys.

Discarded alternative: a field `emb_key` in the `Node` record. It changes the delta format, and the hash is cheap.

### D2. The key covers name and signature, not only the body

The embed text holds the kind, the qualified name, and the signature (D10). The key hashes the same inputs. So a rename embeds the node again. The name is the most informative token for code search, so a vector of the body alone gives worse results.

Two consequences of v1:

- The qualified name holds the module path. So a move of a definition to another file changes the key, and the node is embedded again. Revision 1 claimed that a move keeps the key; v1 makes that false. Moves are rare next to edits, so this is accepted.
- `body_hash` covers the byte range of the definition. The embed text reads the whole lines of `span` (D10). Two definitions with one key can differ in the text before the definition on its first line or after it on its last line. The first writer wins (D5). Accepted: the definitions are equal.

Discarded alternative: a key of `body_hash` alone, with a vector of the body alone. It saves work on a rename and gives worse retrieval.

### D3. Two backends behind `VectorStore`, selected by URL (revisited)

Revision 1 used Postgres only and discarded SQLite because one SQLite file cannot be shared between machines. That reason applies only when the user works on more than one machine. Work on one machine is the common case, and it must not need a database server. So this change has two backends, as MCP D10 lists them:

| URL | Backend | Location | Search | Sharing |
|---|---|---|---|---|
| (absent) | none | — | the commands fail; the MCP tool is not listed | — |
| `sqlite:` or `sqlite:<absolute path>` | SQLite with the `sqlite-vec` extension, on `sqlx` | default: one file per graph repository, `<graph common dir>/giraph/vectors.sqlite` | exact, by a scan | one machine; each machine embeds again |
| `postgres://…` or `postgresql://…` | Postgres with pgvector 0.8 or later, on `sqlx` | the database of the URL | HNSW (approximate) | many machines |

The SQLite file is one per graph repository, not one per worktree. The keys are content-addressed, so all worktrees share the rows. Several processes use the file at the same time: drain children of several worktrees write, and servers and `giraph search` read. SQLite in write-ahead logging (WAL) mode allows one writer and many readers.

Postgres stays the backend for sharing. A content-addressed key makes concurrent writers on many machines safe with no lock.

Discarded alternatives:
- LanceDB: its versioned tables look like a fit, but content-addressed keys and the fold already give each revision its key set. Arrow and DataFusion add build cost for no gain.
- usearch: deletes leave tombstones, it needs a C++ build, and it has no SQL metadata.
- DuckDB (user decision, MCP D9): one process opens a file read-write, and no other process can then read it. The drain child and a server cannot share it.
- Plain SQLite with the distance computed in Rust: every query moves every vector of one model through the row decoder. `sqlite-vec` computes the distance in the engine with one SQL shape that matches Postgres. MCP D10 names `sqlite-vec`.

### D4. Embed the fold, not the delta

`giraph embed` folds the graph at one graph commit `G`, derives the key of each embeddable live node (D10), asks the store which keys are absent, and embeds only those. The fold comes from the v1 fold cache (`sync::fold_at`) in memory. The embed path does not use an index store slot.

Why: the fold is idempotent and does not depend on order. A model switch needs no parent tracking. A queue line that is lost, skipped, or out of order costs nothing for the live nodes: the next fold covers them all.

Discarded alternative: embed only the `add_node` records of one delta. It costs less per commit, but it needs a chain of covered parents, and it breaks on a model switch, on backfill order, and on a drain out of order.

`ponytail:` one fold per embed. Move to the delta when the fold of the largest repository costs more than the embedding step.

### D5. Coverage marker per graph commit

The table of revisions holds `(graph_root, graph_rev, model_fp, done_at)`. `giraph embed` writes one row after all vector batches commit. It skips all work when the row exists.

`graph_rev` is the graph commit id. It identifies the fold alone, on every machine: the same id means the same fold. `graph_root` is the value of `giraph.sourceRoot` in the graph repository config. It groups the rows of one repository in a shared database, for listing and for cleanup by hand. Revision 1 used "the commit id of the root delta". v1 can write more than one root delta in one graph repository (`init`, `backfill`, the checkout fallback), so that value is not one value per repository.

The row is a hint, not a guard. A missing row costs one absent-key pass. A row with missing vectors cannot occur: the embed command writes the row last, after the vector batches commit, and no process deletes a vector row.

### D6. Queue file from `sync` to the drain

`sync::run` returns the graph commits of the tags that it created, in creation order. `repo.create_tag` reports whether it created the tag or found it (finding E5). Each caller of `sync::run` that passes the gate below appends one line per returned graph commit: the hook worker, and the watcher cycle (whose `HEAD` repair can create a tag, v1 F5). The line is the 40-character graph commit id and a newline. The file is `embed.queue` in the state directory `<git dir>/giraph` of the source worktree (v1 D16). v1 forbids runtime files in the source worktree, so revision 1's path `.giraph/embed.queue` is not used.

The append runs before `git gc --auto`. `sync::run` no longer runs `gc --auto`; each caller runs `sync::gc_auto` after its append. Reason: `gc --auto` is a write section that can pass the hook deadline. The supervisor then kills the worker when the section ends, and a later append never runs (finding E5).

The caller appends only when all of these are true:

- The binary has the cargo feature `embed` (D14).
- A vector URL is configured: `GIRAPH_VECTOR_URL` is set, or the git config key `giraph.vectorUrl` exists. The caller does not parse or open the URL.
- The file is smaller than 1 MiB. Otherwise the caller writes one line to its log and skips the append. This bounds the file when no drain runs.

`giraph init` and `giraph backfill` append nothing. The first queued commit after `init` embeds the whole fold (D4). A backfill of many commits would queue one full fold for each commit; a user runs `giraph embed --rev <rev>` for each historic commit that they want to search.

Why a file: v1 gives the hook a hard deadline and no network. The model load alone breaks the deadline. An append to a file needs no IPC (inter-process communication) and survives a restart of the watcher.

Discarded alternatives:
- The hook spawns a detached embedder. Each commit loads the model again, and concurrent spawns compete for the CPU and the GPU.
- The drain scans all graph tags for missing coverage rows. After a backfill it embeds every historic commit, and it has no order.
- The drain embeds only the tag of the source `HEAD`. Commits made while no drain runs lose their removed nodes, so search at those commits reports a gap. The queue keeps those commits.

### D7. Queue protocol

The state directory holds three files for the queue:

- `embed.queue`: the open file. Appenders write to it.
- `embed.queue.draining`: the sealed file. Only the drain reads it.
- `embed.lock`: the drain lock. One drain at a time holds an exclusive `flock` on it. No process deletes `embed.lock`, the same rule as `watch.lock` (finding E7).

Every open uses `O_NOFOLLOW` and `O_CLOEXEC`. A created file gets mode 0600. `embed::queue` owns the file names, both protocols, and `pending(state_dir) -> bool` (a file holds a byte), which the watcher calls (finding E16). `embed::queue` uses only the standard library and `libc`.

**Append.**
1. Open `embed.queue` with `O_WRONLY | O_APPEND | O_CREAT | O_NOFOLLOW`.
2. Take an exclusive `flock` on the descriptor. Wait at most 1 second.
3. Compare the device and inode of the descriptor (`fstat`) with the device and inode of the path (`lstat`). An `lstat` error, `ENOENT` included, is a mismatch (finding E6). On a mismatch, close the descriptor and go to step 1. Stop after 3 tries.
4. If the file is not empty and its last byte is not a newline, write a newline first (finding E8).
5. Write the line with one `write` call. A short write is an error. Close the descriptor, which releases the lock.

A timeout, a failed check, or an error writes one line to the log of the caller. The hook still exits 0. A lost line costs only the coverage row of that one commit: the next queued commit embeds all live nodes (D4).

**Drain (`giraph embed --queue`).**
1. Take an exclusive `flock` on `embed.lock` without a wait. If another drain holds it, print one line and exit 0.
2. If neither queue file holds a byte, exit 0. This step runs before the drain resolves the URL, connects to the store, or loads the model (finding E9).
3. If `embed.queue.draining` does not exist: open `embed.queue`, take its `flock`, check that the descriptor and the path name one inode, and rename it to `embed.queue.draining` with a rename that fails when the target exists (`renamex_np` with `RENAME_EXCL` on macOS, `renameat2` with `RENAME_NOREPLACE` on Linux). On any failure, exit with a non-zero status and change nothing (finding E7). If `embed.queue` does not exist, exit 0.
4. Read the lines of `embed.queue.draining` in order. Run the embed step (D4) for each line.
   - A line that is not 40 lowercase hex characters, a graph commit that does not exist, a missing source object, a fold or decode error, a model error, and a store error that rejects the data are permanent for that line. Log the line and the error, and go to the next line.
   - Only a connection-level store error (connect, IO, timeout, pool acquire) is transient. Exit with a non-zero status and keep the file.
   - A skipped line costs only its coverage row (D4, finding E2).
5. When all lines are done, delete `embed.queue.draining`. Go to step 3.

Why the inode check on append: the drain renames the open file. An appender that opened the old file before the rename can get the lock after the drain has released it. Without the check, the appender writes into a sealed file that the drain has already read, and the line is lost. With the check, the appender sees that the path names another file and opens the path again. An appender that holds the lock before the drain asks for it finishes its write first, so the sealed file holds that line.

Order: the drain finishes the sealed file before it seals the next one, so lines run in the order in which they were written. A crash at any step leaves `embed.queue.draining` or `embed.queue`, and the next drain runs it again. The embed step is idempotent, and the coverage row (D5) makes a repeated line cheap.

The TLA+ model `design.tla` checks this protocol (see "Design review").

Discarded alternatives:
- Remove each line in place after it succeeds. The rewrite and an append race, and the race loses lines.
- An offset file next to the queue. The truncation of the queue and the reset of the offset are two writes, and a crash between them loses or repeats lines.
- Skip a line after N transient failures. It needs a failure count that survives a crash. The classification in step 4 gives the same liveness: the TLA+ configuration `poison-permanent.cfg` (a permanent error skips the line at once) passes, and `poison.cfg` (revision 2, all errors transient) fails.

### D8. The drain runs in a supervised child

The watcher daemon gets a second loop on its own thread: the drain loop. The daemon runs no embed in-process (v1 D12). The drain loop runs when the binary has the feature `embed`. It does not check for a URL; the child resolves it (finding E9). Each round:

1. Every 5 seconds, call `embed::queue::pending`. Do nothing while it is false.
2. Run `giraph embed --queue` as a child under `supervise::run`, with standard input closed and the worktree top as the working directory. The deadline is `GIRAPH_EMBED_DEADLINE_SECS`, 1800 seconds by default. The cancel flag is the stop flag of the daemon. The child calls `supervise::worker_init` first, like `watch --cycle`, so it ends its group when the daemon dies (finding E3).
3. On exit status 0, start the next round. On another status or a timeout, wait before the next round. The wait starts at 1 second and doubles up to 5 minutes. A success resets it.

Every wait of the drain loop (the 5-second poll and the backoff) checks the stop flag at least every 100 ms. On stop, the daemon joins the drain thread before it replies to `watch --stop`. The join takes at most `GRACE` plus 100 ms, which is less than `STOP_TIMEOUT` (finding E3).

The two loops of the daemon share only the stop flag. The drain child takes no graph lock: it reads immutable objects and create-only tags, like the MCP server (MCP D2). It runs no git write, so it opens no write section of `supervise`.

A deadline kill loses at most the batch in flight. Each batch commits on its own, so the next run continues from the absent keys.

Without a watcher, a user runs `giraph embed --queue` by hand. The drain lock (D7) keeps it apart from a drain child.

A URL that only the shell of the hooks knows (an environment variable) does not reach the daemon. The child then fails each round, and the lines stay. The README recommends the git config key.

Discarded alternatives:
- The drain in the daemon process (revision 1). v1 D12 forbids a cycle in-process, and the daemon would link the model and the runtime.
- A separate daemon `giraph embed --follow`. It needs a second lifecycle: an instance lock, a stop socket, and a detach. `watch::daemon` already owns one.
- The drain child in the cycle loop. An embed of a large fold takes minutes, and the cycle loop must update `WORKING.jsonl` within 2 seconds.

### D9. One model fingerprint per slice of the store

`model_fp` is the BLAKE3 hash of length-prefixed fields: the model name, the version of the `fastembed` crate (which fixes pooling and normalization), the BLAKE3 hash of the model and tokenizer files as loaded, `MAX_TOKENS`, the dimension count, and `TEMPLATE_VERSION` (finding E11). It is 64 lowercase hex characters. `MAX_TOKENS` is 2048; the embedder passes it to `fastembed` as `max_length`. Rows under an old `model_fp` stay. A model switch is a full embed of the fold under the new fingerprint.

Why: vectors of different models, model files, truncation, or templates do not compare. The fingerprint keeps them apart with no schema change. The execution provider (CoreML on macOS, CPU elsewhere) is not an input. It changes low bits only, and the first writer wins (D5).

### D10. Embeddable nodes and embed text

The embeddable kinds are `Class`, `Function`, `Method`, and `Variable`. `File` and `Module` bodies are whole files, which the model truncates. `Folder` nodes have no body.

The embed text is `"{kind} {qn}\n{sig}\n{body}"`. `{body}` is the lines `span[0]` to `span[1]` of the blob `<source sha>:<file>`. The source sha comes from the subject `src <sha>` of the graph commit. The embedder reads the blob through the v1 `repo` read path, never from the working tree. The embedder truncates the text to `MAX_TOKENS`. `TEMPLATE_VERSION` is 1.

### D11. Search reuses the view of the structure tools

One function serves both callers:

`query::semantic_search(read: &mut impl GraphRead, vectors: &impl VectorStore, query: &[f32], k, model_fp, graph_root, graph_rev)`

1. Scan the embeddable live nodes of `read` with `find_nodes` (empty name prefix, the embeddable kinds, limit `counts().nodes`). A truncated result is the error `index changed; retry` (finding E15). Derive the key of each node. Build a map from key to nodes.
2. Ask `nearest` for `k × 8` keys. Keep the keys in the map. When fewer than `k` nodes remain, ask again with the limit times 4, at most two more times.
3. Return up to `k` nodes with their distance, in the order of distance, then node id. A key with more than one live node gives each node. Return `exhausted: true` when fewer than `k` nodes remain after the last widening (finding E15).
4. Return `coverage`: `covered` when `rev_done(graph_root, graph_rev, model_fp)` is true, else `gap`.
5. When the working overlay is applied, return `unembedded_working_nodes`: the count of embeddable nodes that the working delta adds and whose key `absent_keys` reports (MCP D10).

The join and the result order run in `query`, not in a database, so they do not depend on the backend. The distances and the candidate set do: HNSW is approximate and `halfvec` rounds, while SQLite compares float32 vectors exactly (finding E10). The live-key filter derives the key from the `Node` rows of `GraphRead`.

**HNSW candidate limit (finding E1).** pgvector returns at most `hnsw.ef_search` rows from an HNSW scan (40 by default), so a plain `LIMIT` above that returns fewer rows. The Postgres `nearest` runs in one transaction with `SET LOCAL hnsw.ef_search = min(limit, 1000)` and `SET LOCAL hnsw.iterative_scan = relaxed_order`, and sorts the rows by distance again. A limit above 1000 is cut to 1000, and the result then reports `exhausted` when it holds fewer than `k` nodes.

The two callers:
- The MCP tool `semantic_search` in `serve`. It uses the view (MCP D3), the slot and its advance policy (MCP D8), and the overlay (MCP D4) of every other tool. Its result carries the `view` block.
- The command `giraph search <text> [--rev <rev>] [--k <n>]`. Without `--rev` it calls `view::resolve` on the source worktree: it follows the tag of the source `HEAD`, not the graph `HEAD`, and it accepts `WORKING.jsonl` only under the v1 reader rule. With `--rev`, the view is the accepted tag of that source commit, with `exact` true and no working delta. A `--rev` with no accepted tag is the error `no graph for <rev>; run giraph backfill` (finding E15). The command folds `G` with `sync::fold_at`, loads it into a `memory:` store with `store::reset`, opens a read transaction, and adds the overlay when the view accepts `W`.

Why the CLI uses `memory:`: the advance policy belongs to `serve` (MCP D8). One cold fold per command costs 437 ms for 10,000 commits (v1 Measurements). This is acceptable for a command.

Discarded alternatives:
- Pass the live key set to SQL as an array. At 100,000 keys per query, it is slower than an oversampled index scan and a hash set in Rust.
- `GraphRead::nodes_by_emb_key`. Add it only when a measurement shows that the scan in step 1 is too slow (MCP D10 item 7).

`ponytail:` step 1 scans all nodes of the view on each call. Upgrade: the server caches the key map per exact `G`, which never changes, and applies the overlay on top.

### D12. Store and model selection, and secrets

The vector store and the model follow the selection rule of MCP D6:

| Setting | Command option | Environment variable | Git config key | Default |
|---|---|---|---|---|
| vector store | `--vectors <url>` | `GIRAPH_VECTOR_URL` | `giraph.vectorUrl` | none |
| model | `--model <name>` | `GIRAPH_EMBED_MODEL` | `giraph.embedModel` | `jinaai/jina-embeddings-v2-base-code` |

- The commands `giraph mcp`, `giraph embed`, and `giraph search` take both options. The drain child gets neither option, so it uses the environment, the git config, or the default.
- The order of precedence is the command option, then the environment variable, then the git config key, then the default. One resolver for each setting, `embed::config::vector_url` and `embed::model::resolve`, serves every caller.
- giraph reads the git config keys from the source common config with `git config --file <common dir>/config --get`, like `giraph.graphRepo`. A per-worktree config cannot change them, and they never enter a commit. So a branch switch or an uncommitted edit cannot change `model_fp` (finding E4).
- The model must be in the built-in list of `fastembed`. A name outside that list is an error, and giraph downloads nothing.
- No store URL and no model come from `.giraph.toml`. Revision 2 read the model from the table `[embedding]`. Repository content then chose the model: a branch with another value flipped `model_fp`, and a fresh clone could start a download of several GB (finding E4).
- With no URL, `giraph embed` and `giraph search` exit with a non-zero status and a message that names the three sources. `giraph mcp` does not list the tool `semantic_search`.
- A URL in the git config key must hold no password, in the user part or in a `password` query parameter, because `.git/config` is a plain text file. giraph refuses such a URL with a message that names the key (finding E12). Postgres gets the password from `PGPASSWORD` or `~/.pgpass`, which the `sqlx` Postgres driver reads.
- A URL in the command option or in the environment can hold a password. The type `SecretUrl` (MCP D6) replaces the password of the user part and the value of a `password` query parameter with `***` in every log line, error, and result.
- giraph does not read `GIRAPH_DATABASE_URL`.

### D13. Schema and table names

The vector schema has its own version, `VECTOR_SCHEMA = 1`, written as `V` below. `D` is the dimension count.

Postgres:
- The tables live in the schema `giraph` (`CREATE SCHEMA IF NOT EXISTS giraph`): `emb_s<V>_<D>` and `emb_s<V>_rev`. The index tables of MCP D6 use the names `gg_s<version>_*`. So the names cannot collide, also when both kinds of tables live in one database.
- `emb_s<V>_<D>(model_fp text, emb_key bytea, v halfvec(D), primary key (model_fp, emb_key))`.
- `emb_s<V>_rev(graph_root text, graph_rev text, model_fp text, done_at timestamptz, primary key (graph_root, graph_rev, model_fp))`.
- One partial HNSW index per model: `emb_s<V>_<D>_<first 16 hex of model_fp>` with `halfvec_cosine_ops` and `WHERE model_fp = '<model_fp>'`. `ensure_schema` creates it before the first insert of that model.
- `ensure_schema` runs its statements in one transaction under `pg_advisory_xact_lock` on a fixed key. It treats the errors `42P07` (duplicate table) and `23505` (unique violation) as "done", so two machines can run it at the same time (finding E13).
- Each query puts `model_fp` into the SQL text as a literal, after a check that it is 64 lowercase hex characters. The planner uses a partial index only when the predicate matches. A bind parameter in a generic plan does not match.
- `ensure_schema` runs `CREATE EXTENSION IF NOT EXISTS vector`. On a permission error, the message names the statement that a database administrator must run.

SQLite:
- The default file is `<graph common dir>/giraph/vectors.sqlite`. The directory and file checks are those of the index store (MCP D7): directories with mode 0700, no symbolic link, owned by this user; the database file and its `-wal` and `-shm` files are each absent or a regular file of this user, checked with `lstat` before the connection. For `sqlite:<absolute path>`, the parent directory of the file must pass the same directory checks (finding E12).
- WAL mode and a `busy_timeout` of 5 seconds.
- `emb_s<V>_<D>(model_fp text, emb_key blob, v blob, primary key (model_fp, emb_key))`. `v` is the float32 vector in the format of `sqlite-vec`. `emb_s<V>_rev` has the columns of Postgres.
- `nearest` runs `SELECT emb_key, vec_distance_cosine(v, ?) AS d … WHERE model_fp = ? ORDER BY d LIMIT ?`.
- The process registers `sqlite-vec` with `sqlite3_auto_extension` once, before the first connection. The extension must link against the same SQLite library as `sqlx`.

Both backends:
- Every schema statement uses `IF NOT EXISTS`.
- A binary never drops a table of another schema version. A user drops old versions by hand; the README names the statements.
- Inserts use `ON CONFLICT DO NOTHING`. No process updates or deletes a vector row.

### D14. The embedder is `fastembed`, in the drain child and in the commands only

The drain child, `giraph embed`, `giraph search`, and `giraph mcp` (for the query text) load the model through the `fastembed` crate (ONNX Runtime). The hooks and the watcher daemon never load it. The default model is `jinaai/jina-embeddings-v2-base-code` with 768 dimensions. D12 selects the model. The dimension count comes from the model.

Cargo features:
- `embed` (not default): `fastembed`, `sqlite-vec`, the SQLite vector backend, the commands `embed` and `search`, the drain loop, the append, and the MCP tool. It turns on the `sqlx` SQLite dependency of the MCP feature `store-sqlite` (finding E14). `ort` downloads ONNX Runtime at build time, so the default build stays offline.
- `vector-postgres` (needs `embed`): the Postgres vector backend, with `sqlx` Postgres and the `pgvector` crate.
- Without `embed`, `giraph embed` and `giraph search` fail with `embedding support not built`. Without `vector-postgres`, a `postgres://` vector URL fails with `postgres vector backend not built`.

### D15. Async boundary (amends MCP D15)

`VectorStore` is async with `&self` (MCP D10, N11). MCP D15 says that only `giraph mcp` builds a runtime. This change amends that rule: `giraph embed` (also as the drain child) and `giraph search` build a `tokio` runtime with the `current_thread` scheduler too (finding E14). The hooks and the watcher daemon still never build one. The fold, the `repo` reads, and the model inference are synchronous. They run on `spawn_blocking`.

## Data flow

Commit path. The additions are in bold.
source commit → hook worker → delta → graph commit → tag `src/<sha>` → **`sync::run` returns the created graph commits → append each to `<git dir>/giraph/embed.queue` (D7)** → `gc --auto` → hook exits.

Drain path:
watcher drain loop → `embed::queue::pending` → `supervise::run(giraph embed --queue)` → `embed.lock` → seal `embed.queue` → for each line: `rev_done`? → fold `G` → keys of embeddable live nodes → `absent_keys` in batches of 1000 → embed text from source blobs → model → `insert` per batch → `mark_rev` → delete the sealed file.

Search path:
query text → model → `query::semantic_search` → `nearest(k × 8)` → filter by the keys of live nodes of the view (`GraphRead`, with the overlay) → top `k`, `exhausted`, `coverage`, `unembedded_working_nodes`.

## Seams

| Seam | Producer → consumer | State owner | Failure, retry | Concurrency and order | Security boundary |
|---|---|---|---|---|---|
| `sync` → queue | hook worker and watcher cycle → `embed::queue::append` | state directory | lock timeout → log, line lost, next fold covers it | `flock` plus inode check; FIFO by sealed file | state directory 0700, `O_NOFOLLOW` |
| watcher → drain child | `watch` drain loop → `supervise::run` | `supervise` | non-zero or timeout → backoff 1 s to 5 min | one drain per worktree (`embed.lock`) | child of the same user; `worker_init` |
| drain and commands → vector store | `embed`, `query` → `impl VectorStore` | backend | connection error → retry later; data error → skip the line; store down → tool error, structure tools still work | insert-only, content-addressed, no lock | URL rule of D12; file checks on SQLite |
| vector store → query | `nearest` → live-key filter | `query` | — | join and order independent of the backend | — |

Module owners:
- `embed::key` owns `emb_key` derivation and the embeddable kinds. It is pure. v1 `graph::model` stays unchanged.
- `embed::model` owns `model_fp`, `MAX_TOKENS`, the template, the model resolver, and the `fastembed` calls.
- `embed::config` owns the vector URL resolver.
- `embed::queue` owns the queue files, the append, the drain protocol, and `pending` (D7). It uses only the standard library and `libc`.
- `store::vector::{sqlite, postgres}` own every SQL statement of the vector store, one file per backend.
- `query::semantic_search` owns the join, the widening, and the result order.
- `sync::run` returns the created graph commits and no longer runs `gc --auto`.
- `cli::embed`, `cli::search`, and the MCP tool are thin callers.
- The hook worker and the watcher cycle gain one call to `embed::queue::append`. They import nothing from `embed::model` or `store::vector`.

## Revision changes

Revision 2. The numbers 1 to 9 are the items of MCP D10, "Changes that `add-embedding-store` needs before it merges".

1. Item 1: the requirement "Node body hash" is gone. v1 has `body_hash` (16-byte BLAKE3 prefix). The key uses it as is (D1).
2. Item 2: the capability `code-graph` is gone. The change adds no requirement to `code-graph-engine`, because nothing there changes.
3. Item 3: the queue is `<git dir>/giraph/embed.queue`, opened with `O_NOFOLLOW` (D6). A protocol with a sealed file and an inode check replaces the removal of lines in place, which lost lines in a race with a hook (D7).
4. Item 4: the drain runs in a child under `supervise::run`, from a second loop of the watcher daemon (D8).
5. Item 5: the store is `impl VectorStore`, async with `&self`, with two backends (D3, D13, D15).
6. Item 6: search uses `view::resolve`: the tag of the source `HEAD` and the v1 reader rule for `WORKING.jsonl` (D11).
7. Item 7: the live-key filter derives the key from `GraphRead` nodes (D11).
8. Item 8: `GIRAPH_DATABASE_URL` is gone. The URL comes from `--vectors`, `GIRAPH_VECTOR_URL`, or `giraph.vectorUrl`, with the MCP D6 rule (D12).
9. Item 9: the tables are `emb_s<V>_<D>` and `emb_s<V>_rev` in the schema `giraph`. The index tables are `gg_s<version>_*` (D13).

Other changes in revision 2:
- The SQLite vector backend is in this change (D3). Revision 1 discarded it for a reason that holds only on more than one machine.
- `emb_key` is 16 bytes with length-prefixed fields, like the node id (D1). Revision 1 used 32 bytes with zero-byte separators.
- `graph_root` is `giraph.sourceRoot` (D5).
- Only `Class`, `Function`, `Method`, and `Variable` nodes get vectors (D10). The body comes from the lines of `span`, because a v1 `Node` has no byte range.
- The scenario "a file move keeps the key" is gone, because v1 qualified names hold the module path (D2).
- The append runs only with the feature `embed` and a configured URL, and stops at 1 MiB (D6).
- The MCP tool `semantic_search` is in this change, because the MCP server exists first (D11).
- `[embedding] dims` is gone. The model gives the dimension count (D14).

Revision 3 folds the findings E1 to E16 of "Design review".

## Risks / Trade-offs

- [A Postgres server is a runtime dependency for sharing] → only the drain child, `embed`, `search`, and the MCP tool use it. `sqlite:` needs no server. The hooks and the graph repository never depend on a vector store.
- [Vectors do not reproduce bit for bit across machines (CoreML on macOS, CPU elsewhere)] → the first writer wins; one key means one text (D2).
- [Vectors of removed code accumulate] → no garbage collection in this change. Storage grows with the number of distinct bodies. Add `giraph embed gc` later.
- [HNSW insert during a backfill] → the partial index exists before the bulk insert, which is slower than a build after the load. A flag `--defer-index` can follow.
- [The first `CREATE INDEX` of a new model scans the whole `emb_s<V>_<D>` table and blocks inserts of other machines for that time] → a model switch is rare. Upgrade: `CREATE INDEX CONCURRENTLY` outside the schema transaction.
- [Oversampling misses on a narrow historic revision] → two widenings and the iterative scan on Postgres; the result reports `exhausted`.
- [The exact scan on SQLite is O(rows of one model)] → about 300 MB of float32 per 100,000 vectors of 768 dimensions. Accepted for one machine. Upgrade: a `vec0` index of `sqlite-vec`, or Postgres.
- [A lost or skipped queue line] → only a coverage gap for that commit; search reports `gap` (D7).
- [A URL in the shell environment of the hooks only] → the hooks append, the drain child fails and retries. The README recommends `giraph.vectorUrl`.
- [The first `embed` on a machine downloads the model] → `fastembed` caches it. It needs network access once.
- [`ort` downloads ONNX Runtime at build time] → the feature `embed` is not default.
- [The drain child competes with the user for CPU] → one drain per worktree, and the deadline bounds each run. Upgrade: a nice level for the child.
- [The model file hash costs time at each model load] → BLAKE3 of about 300 MB takes well under one second, next to a model load of several seconds.

## Design review

Reviewer: an independent Opus agent with extra-high effort, on revision 2 (commit `51bf4dc`). It checked the nine items of MCP D10 and the v1 facts, and found all nine items met. It found no blocker, five major findings, and eleven minor findings. Revision 3 folds all of them.

| Id | Severity | Section | Finding | Disposition |
|---|---|---|---|---|
| E1 | major | D11, D13 | pgvector HNSW returns at most `hnsw.ef_search` (40) rows, so the widening has no effect | fixed: `SET LOCAL ef_search`, iterative scan, cap 1000, `exhausted` (D11) |
| E2 | major | D7 | a line that always fails was transient and blocked the queue for ever (TLC counterexample, `poison.cfg`) | fixed: only connection errors are transient (D7 step 4) |
| E3 | major | D8 | the drain loop did not fit the stop timing; the child had no `worker_init` | fixed: stop checks every 100 ms, join before the reply, `worker_init`, stdin closed (D8) |
| E4 | major | D9, D12, D14 | the model came from repository content, so a branch or an edit changed `model_fp` | fixed: model from option, environment, or `giraph.embedModel`; no `[embedding]` table (D12) |
| E5 | major | D6 | no caller knew which tags it created; `gc --auto` ran before the append; cycle repairs were not queued | fixed: `sync::run` returns created commits, append before `gc --auto`, cycle appends too (D6) |
| E6 | minor | D7 | an `lstat` error treated as a match loses lines (TLC mutant `m-enoentpasses`) | fixed: any `lstat` error is a mismatch (D7) |
| E7 | minor | D7 | a rename over an existing sealed file, or an unlinked `embed.lock`, loses lines (TLC mutants) | fixed: no-replace rename, inode check before the seal, `embed.lock` never deleted (D7) |
| E8 | minor | D7 | a short write glues two lines | fixed: newline repair under the lock; a short write is an error (D7) |
| E9 | minor | D6, D8 | URL gate at daemon start; a model load before the lock | fixed: the drain loop gates on queue bytes; the child checks the lock and the queue first (D7, D8) |
| E10 | minor | D11 | the claim "same result on every backend" is false for distances | fixed: only the join and the order are backend-independent (D11); test changed (tasks 7.4) |
| E11 | minor | D9 | `model_fp` missed `max_length` and the model files | fixed: `MAX_TOKENS` and the hash of the model files are inputs (D9) |
| E12 | minor | D12, D13 | `?password=` escaped the rules; a custom SQLite path had no directory check | fixed (D12, D13) |
| E13 | minor | D13 | concurrent first `ensure_schema` calls race | fixed: advisory lock, `42P07` and `23505` are "done" (D13); `CONCURRENTLY` is a recorded upgrade |
| E14 | minor | D15 | MCP D15 said that only `mcp` builds a runtime | fixed: explicit amendment (D15); `embed` turns on `sqlx` SQLite (D14) |
| E15 | minor | D11 | `--rev` with no tag, a silent short result, and scan truncation were not specified | fixed (D11) |
| E16 | minor | D8 | the watcher needed the queue file names | fixed: `embed::queue::pending` (D7) |

**TLA+ model.** `design.tla` models the paths `embed.queue` and `embed.queue.draining` as names of inodes. Each inode has content, its own `flock`, and a sealed flag. An inode number is reused only when no path and no open descriptor names it. The model holds the holder of `embed.lock`, the state of each appender (step, descriptor, line, tries) and of each drain (step, descriptors, read cursor), and the written and embedded lines with their order. It runs 2 appenders with 2 appends each, 1 or 2 drains, at most 1 appender death and 2 drain deaths at any step, 1 transient exit, and manual drain starts.

Properties:
- `NoLostLine`: each line whose write succeeded is embedded, or is in a file that a path names.
- `NoWriteAfterSeal`: no write lands in an inode after its rename to `embed.queue.draining`.
- `AtMostOneDrainer` and `DrainerHoldsLock`.
- `FIFO`: the order of first embeds follows the order of writes.
- `AllEmbedded` (liveness, with fairness): each written line is embedded at last.
- `OthersEmbedded`: the same for each line except one line that always fails.

| Configuration | Checks | Result |
|---|---|---|
| `design.cfg` | safety, 2 drains | pass, 4,341,304 distinct states |
| `live.cfg` | safety and liveness, 1 drain that restarts after each exit | pass, 3,730,474 distinct states |
| `poison.cfg` | one line always fails, revision 2 classification | fail: a later line is never embedded (finding E2) |
| `poison-skip.cfg` | the same, with a skip after 2 failures | pass, 3,999,850 distinct states |
| `poison-permanent.cfg` | the same, with the classification of D7 step 4 as implemented: a permanent error skips the line at once, a transient error exits and keeps the sealed file | pass, 3,730,474 distinct states |
| `probes.cfg` | five reachability probes | each probe is reached, so the properties are not vacuous |

Each mutant fails as expected: `m-noinodecheck`, `m-enoentpasses`, and `m-renamenoflock` fail `NoWriteAfterSeal` and `NoLostLine`; `m-deleteearly` and `m-sealoverdraining` fail `NoLostLine`; `m-queuefirst` fails `FIFO`; `m-noembedlock` fails `DrainerHoldsLock` and `NoLostLine`. The log is `design.tlc.log`. It records the SHA-256 of `design.tla` and of each configuration that TLC checked (task 8.3, finding ES-08).

Model assumptions: a local POSIX file system (a `flock` per open file, atomic rename and unlink, an open descriptor keeps its inode); descriptors with `O_CLOEXEC`; no NFS. Not modelled: the 1 MiB bound, partial writes (E8), backoff timing, and store contents.

## Implementation notes

These notes record the facts that the implementation found, and the decisions that the design text leaves open. Phase A is on commit `c2bf6eb`. Phase B starts after the merge of `add-mcp-query-server` at `4d57007` into the branch of this change. After that change merged on `main` (`d7c8db2`, archived as `openspec/changes/archive/2026-10-29-add-mcp-query-server`), this branch merges `main`.

**I1. `VectorStore` (task 0.2).** No `VectorStore` trait exists on `main`, also after the merge of `add-mcp-query-server` (`openspec/changes/archive/2026-10-29-add-mcp-query-server`). MCP D10 gives only a sketch. This change defines the trait in `store::vector`, with the six methods of the sketch. These are the differences from the sketch:
- Each method returns `impl Future<Output = …> + Send`, like `IndexStore` (MCP N11). The sketch uses `async fn`.
- `EmbKey` is `Hash16` (D1).
- The error type has two kinds: `Connection` (connect, IO, timeout, pool acquire) and `Data` (all other errors). The drain uses the kinds for the D7 classification.
- Only `ensure_schema` takes the dimension count. The backend keeps the dimension count of each `model_fp` that `ensure_schema` saw. A call with a `model_fp` that `ensure_schema` did not see is a `Data` error. So each caller calls `ensure_schema` first.

**I2. Async boundary (task 0.3, D15).** D15 amends MCP D15: `giraph embed`, the drain child, and `giraph search` build a `tokio` runtime with the `current_thread` scheduler. The implementation keeps the fold, the git reads, and the model inference on the main thread, outside the runtime. It calls `Runtime::block_on` for each store call. So no synchronous step runs inside an async task, which is the reason for `spawn_blocking` in D15. This is simpler than `spawn_blocking`, because the model and the fold cache need no move into a closure.

**I3. SQLite path.** D13 makes `sqlite:<absolute path>` the path of the database file. MCP D10 calls it a directory. This change uses D13: the value names the file, and its parent directory passes the directory checks of MCP D7.

**I4. Test model.** The integration tests cannot download a model. With the feature `test-seams`, the model name `test:<dims>` selects a fake embedder. It hashes the text into a vector of `<dims>` values. Its `model_fp` uses the same function as a real model.

**I5. Postgres.** The Postgres backend (tasks 3.2 and 3.5) needs a Docker host for its tests. No Docker host was available for phase B. A later step on the same branch added the backend, when a Colima Docker host was available. `tests/vector_postgres.rs` starts one `pgvector/pgvector:pg17` container for each test. `testcontainers` reads `DOCKER_HOST`, not the active `docker` context. With no Docker host, the tests print `skipped: no Docker host` and pass. `GIRAPH_TEST_PG_URL` selects an existing pgvector server instead: the URL of an admin database with no password, and the password in `PGPASSWORD`. Each test then creates its own databases `gg_vec_test_*` and drops them at the end. The tests also pass on a pgvector server with PostgreSQL 18.

**I6. Drain setup errors.** The drain opens the store and the model on its first line. A missing URL, a store that does not open, and a model that does not load are transient: the drain exits with a non-zero status and keeps the queue file. These errors come from a setting or the host, not from the line, so a skip would lose every queued commit. The 1 MiB bound (D6) limits the queue while the setting is wrong. A model error during the inference of one line stays permanent (D7).

**I7. Postgres backend.** These are the decisions that D13 leaves open:
- Vectors cross the wire as the text form of `halfvec` (`[x,y,…]`) with a cast in SQL. So the feature `vector-postgres` adds only the `sqlx` Postgres driver, not the `pgvector` crate that D14 names. The `pgvector` crate does not release in step with `sqlx` 0.9.
- `AnyVectors` in `store::vector` dispatches over the backends with an enum, like `AnyStore` of the index store, because `VectorStore` is not object safe. `embed::run::open_store` is the one place that maps a URL to a backend. `embed` and the MCP tool both call it.
- `ensure_schema` treats `42P07` and `23505` as "done" with a retry of the whole transaction, at most two times. The error rolls the transaction back, so a retry sees the objects of the other session and creates the rest.
- `ensure_schema` also creates `emb_s<V>_rev`. Each caller calls `ensure_schema` first (I1).
- A permission error (`42501`) names the statement that a database administrator must run.
- `insert` sends one batch in one statement (`unnest` of two arrays), so the batch commits on its own.
- The planner uses the partial HNSW index when it has statistics. On a table with no `ANALYZE`, it can use the primary key, which gives an exact result. The `EXPLAIN` test runs `ANALYZE` first.

**I8. Codex review (task 8.3).** Codex reviewed `main..HEAD` at `cc82d99`. Each finding is fixed:

| ID | Severity | Finding | Fix |
|---|---|---|---|
| ES-01 | major | `Ctx::open` classified an `ensure_schema` error as permanent, so a schema or permission error skipped every queued line (I6) | Every `Ctx::open` error is transient. |
| ES-02 | major | The classifiers made host errors permanent: SQLite extended `IOERR` and `BUSY` codes, Postgres timeouts and lock timeouts | SQLite classifies by the primary result code. Postgres adds the classes `53` and `58`, and `57014` and `55P03`. Unit tests cover both. |
| ES-03 | major | A missing source blob gave an empty body, an embedding under a content key, and a coverage row | A missing or oversized blob is a permanent error for the line (D7 step 4). No coverage row is written. |
| ES-04 | major | A percent-encoded query key (`p%61ssword`) passed the git config check and the redaction | `SecretUrl` decodes each query key before the check. A unit test covers it. |
| ES-05 | major | The MCP tool loaded the model inside the request, so a timeout or a cancel discarded the load | The load runs in its own task and fills a `OnceCell`. A cancelled request leaves the load running. |
| ES-06 | major | The `semantic_search` result skipped the 1 MiB result cap | The result goes through the shared view block and cap. |
| ES-07 | minor | `giraph fetch` and `push` lost `gc --auto` when `sync::run` stopped calling it | `share::fetch` calls `gc_auto` after `sync::run`. |
| ES-08 | minor | No TLA+ configuration modelled the implemented classifier, and the log named revision 2 | `PoisonPermanent` and `poison-permanent.cfg` model it. All configurations ran again on TLC; the log records the hash of each source. |

## Open Questions

None.
