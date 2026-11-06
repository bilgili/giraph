## Why

Agents need semantic search over the code graph. The graph repository stores structure, not meaning. An embedding store gives each definition a vector. A consumer finds the vector of a node through a key that it derives from the node, so the graph commits do not change. One store can serve one machine (SQLite) or many machines (Postgres).

giraph v1 is merged. The change `add-mcp-query-server` (merged on `main`, archived as `openspec/changes/archive/2026-10-29-add-mcp-query-server`) defines the `VectorStore` seam, the store selection rule, and the view that this change uses. Revision 1 of this change was written before v1 and conflicted with both in nine places. Design section "Revision changes" lists them.

## What Changes

- Derive `emb_key` from a v1 `Node`: BLAKE3 over the length-prefixed fields `kind`, `qn`, `sig`, and the v1 `body_hash`, cut to 16 bytes. The graph and the delta format do not change.
- Implement the trait `VectorStore` (the seam of MCP D10) with two backends: `sqlite:` (SQLite with `sqlite-vec`, one shared file `<graph common dir>/giraph/vectors.sqlite`) and `postgres://` (pgvector). The store is content-addressed: one row per `(model_fp, emb_key)`.
- Select the vector store with `--vectors <url>`, else `GIRAPH_VECTOR_URL`, else the git config key `giraph.vectorUrl`. There is no default. A git config URL holds no password.
- Add the command `giraph embed [--rev <rev>] [--queue]`. It folds the graph at one graph commit, finds the keys that the store does not hold, embeds those definitions, and marks the graph commit as covered.
- Make `sync::run` return the graph commits of the tags that it creates. The hook worker and the watcher cycle append each one to `<git dir>/giraph/embed.queue`, before `gc --auto`. A hook never opens a database and never loads a model.
- Make the watcher daemon run `giraph embed --queue` as a supervised child when the queue is not empty.
- Add `query::semantic_search`, the command `giraph search <text> [--rev <rev>] [--k <n>]`, and the MCP tool `semantic_search`. All of them use the view of the structure tools: the tag of the source `HEAD` and the v1 reader rule for `WORKING.jsonl`.
- Select the model with `--model <name>`, else `GIRAPH_EMBED_MODEL`, else the git config key `giraph.embedModel`, else `jinaai/jina-embeddings-v2-base-code`. Repository content (`.giraph.toml`) never selects a store or a model.

## Capabilities

### New Capabilities
- `embedding-store`: key derivation, model fingerprint, embed text, the two backends, the schema, content-addressed writes, the commands `embed` and `search`, the queue drain, and the configuration.

### Modified Capabilities
- `graph-repo-sync`: `sync::run` returns the created graph commits, and the hook worker and the watcher cycle append them to the embed queue (ADDED requirement).
- `working-tree-watcher`: the daemon supervises the embed drain (ADDED requirement).
- `graph-query-server` (`openspec/specs/graph-query-server`): the tool `semantic_search` (ADDED requirement).

## Impact

- Depends on `add-mcp-query-server`: `VectorStore`, `SecretUrl`, the selection rule, `view`, `GraphRead`, `query`, `store::memory`, and `store::reset`. It is merged on `main` at `d7c8db2`.
- New modules: `embed::key`, `embed::model`, `embed::queue`, `store::vector::sqlite`, `store::vector::postgres`, `query::semantic_search`, `cli::embed`, `cli::search`.
- New cargo features: `embed` (not default: `fastembed`, `sqlite-vec`) and `vector-postgres` (`sqlx` Postgres, `pgvector`).
- Amends MCP D15 (`openspec/changes/archive/2026-10-29-add-mcp-query-server`/design.md): `giraph embed` and `giraph search` also build a `tokio` runtime. The hooks and the watcher daemon still never do.
- New files: `embed.queue`, `embed.queue.draining`, and `embed.lock` in the state directory; `vectors.sqlite` in `<graph common dir>/giraph` with the `sqlite:` backend.
- Hooks: one append per created tag, before `gc --auto`. The hook deadline and the hook exit status do not change.
- Watcher: a second loop that supervises drain children. The cycle loop does not change.
- No change to the delta format, the graph commits, `push`, or `fetch`.
