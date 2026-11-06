# embedding-store Specification

## Purpose
TBD - created by archiving change add-embedding-store. Update Purpose after archive.
## Requirements
### Requirement: Embedding key derivation
The system SHALL derive the embedding key of a `Node` as the BLAKE3 hash of the fields `kind`, `qn`, `sig`, and `body_hash`, cut to 16 bytes. Each field SHALL be preceded by its byte length as a 4-byte little-endian integer, as in the node id of v1. `kind` SHALL be the text form of the kind, and `body_hash` SHALL be the 16 raw bytes of the v1 field `Node.body_hash`. The graph repository SHALL NOT store `emb_key` or any database identifier. A consumer SHALL derive `emb_key` from the `Node` alone. This change SHALL NOT change `body_hash`, the node id, or the delta format.

#### Scenario: Key is a pure function of the node
- **WHEN** two consumers on two machines derive `emb_key` from equal `Node` records
- **THEN** both get the same 16 bytes

#### Scenario: Edit elsewhere keeps the key
- **WHEN** a commit changes the body of function `g` and leaves function `f` in the same file unchanged
- **THEN** the `emb_key` of `f` does not change

#### Scenario: Rename changes the key
- **WHEN** a commit renames function `f` to `g` with the same body
- **THEN** the `emb_key` of the new node differs from the `emb_key` of the removed node

#### Scenario: Body change changes the key
- **WHEN** a commit changes one byte in the body of function `f`
- **THEN** the `emb_key` of `f` changes

### Requirement: Model fingerprint
The system SHALL compute `model_fp` as the BLAKE3 hash of the length-prefixed fields model name, version of the `fastembed` crate, BLAKE3 hash of the model and tokenizer files as loaded, token limit, dimension count, and template version. The embedder SHALL pass the token limit to `fastembed` as `max_length`. The system SHALL encode `model_fp` as 64 lowercase hex characters. A change to any input SHALL give a new `model_fp`.

#### Scenario: Template change gives a new fingerprint
- **WHEN** the template version changes
- **THEN** `model_fp` changes and the rows under the old `model_fp` stay

#### Scenario: Token limit change gives a new fingerprint
- **WHEN** `giraph.embedMaxTokens` changes from 1536 to 1024
- **THEN** `model_fp` changes, the rows under the old `model_fp` stay, and the next embed fills the new `model_fp` for the whole graph

### Requirement: Embeddable nodes and embed text
The system SHALL embed only nodes of the kinds `Class`, `Function`, `Method`, and `Variable`. The system SHALL build the embed text from the template `"{kind} {qn}\n{sig}\n{body}"`. `{body}` SHALL be the lines `span[0]` to `span[1]` of the blob `<source sha>:<file>`, where the source sha is the one in the subject of the graph commit. The system SHALL read the blob from git and never from the working tree. The embedder SHALL truncate the text to the token limit. The embedder SHALL split the texts of one embed call into model calls, in ascending token count, and SHALL return the vectors in the order of the texts. A model call SHALL hold at most 8 texts and at most 2048 padded tokens, where the padded tokens of a model call are its text count times the token count of its longest text. A text over 2048 tokens SHALL run in a model call of its own. The estimated working memory of each model call SHALL be at or below the memory budget less the peak resident memory of the process after the model loads. The estimate SHALL count each text of a model call at the token count of the longest text of that model call. For a model with dynamic quantization, and for the precision `int8`, each text SHALL run in a model call of its own. A text whose own estimate is over the budget SHALL run in a model call of its own, and the embedder SHALL report the count of such texts on standard error. The memory budget and the bounds of a model call SHALL NOT change the embed text, the truncation, or `model_fp`, and SHALL NOT change a vector beyond floating-point rounding. The memory budget SHALL apply to each process on its own. The memory of one model call SHALL NOT depend on the number of nodes in the repository. With the default model in fp32, the design of the change `fix-embed-token-batching` measures under 1.5 GB per model call above the loaded model.

#### Scenario: Body comes from git
- **WHEN** `giraph embed` runs while the working tree holds an uncommitted edit of a function body
- **THEN** the embed text of that function uses the body of the committed blob

#### Scenario: Folder nodes get no vector
- **WHEN** `giraph embed` embeds a graph with `Folder`, `File`, and `Function` nodes
- **THEN** only the `Function` nodes get rows

#### Scenario: Long texts do not pad short texts
- **WHEN** one embed call holds 100 texts of 50 tokens and 2 texts of 2048 tokens
- **THEN** no model call holds both a text of 50 tokens and a text of 2048 tokens

#### Scenario: Budget bounds each model call
- **WHEN** the memory budget is 8 GiB, the process peak after the model loads is 3 GiB, and the texts of one embed call have mixed lengths
- **THEN** the estimated working memory of each model call with more than one text is at or below 5 GiB; the budget limits this estimate, not the measured peak

#### Scenario: Text over the budget
- **WHEN** the estimate of one text is over the memory budget
- **THEN** the embedder embeds that text alone and reports one text over the budget

#### Scenario: Long bodies do not multiply memory
- **WHEN** one embed call holds 1000 texts of 2048 tokens each
- **THEN** every model call holds one text, and the vectors come back in the order of the texts

#### Scenario: Short texts share a model call up to the text count
- **WHEN** one embed call holds 9 texts of 10 tokens and the memory budget is not the bound
- **THEN** one model call holds 8 texts and one model call holds 1 text

### Requirement: Vector store backends
The system SHALL implement the trait `VectorStore` with two backends. The URL `sqlite:` SHALL select SQLite with the `sqlite-vec` extension in the file `<graph common dir>/giraph/vectors.sqlite`, and `sqlite:<absolute path>` SHALL select that file, whose parent directory SHALL pass the same directory checks as the default directory. The URLs `postgres://…` and `postgresql://…` SHALL select Postgres with pgvector 0.8 or later. The SQLite backend SHALL search exactly. The Postgres backend SHALL search through an HNSW index. The SQLite backend SHALL use write-ahead logging mode and a busy timeout of 5 seconds. It SHALL create the directory `<graph common dir>/giraph` with mode 0700, SHALL refuse a directory that is a symbolic link, belongs to another user, or others can open, and SHALL check before it connects that the database file and its `-wal` and `-shm` files are each absent or a regular file of this user. A binary without the cargo feature `vector-postgres` SHALL refuse a Postgres URL with the message `postgres vector backend not built`.

#### Scenario: Worktrees share one SQLite file
- **WHEN** the drains of two worktrees of one source repository embed with the URL `sqlite:`
- **THEN** both write to `<graph common dir>/giraph/vectors.sqlite`, and a key that both embed has one row

#### Scenario: Symbolic link next to the store file
- **WHEN** `vectors.sqlite-wal` is a symbolic link
- **THEN** the command does not open the store and exits with a non-zero status that names the file

#### Scenario: Postgres not built
- **WHEN** a binary without `vector-postgres` gets the vector URL `postgres://db/giraph`
- **THEN** the command fails with `postgres vector backend not built`

### Requirement: Store schema
Each backend SHALL hold, for each dimension count `D`, the table `emb_s<V>_<D>` with the columns `model_fp`, `emb_key`, and `v`, and the primary key `(model_fp, emb_key)`, where `V` is the vector schema version. Each backend SHALL hold the table `emb_s<V>_rev` with the columns `graph_root`, `graph_rev`, `model_fp`, and `done_at`, and the primary key `(graph_root, graph_rev, model_fp)`. On Postgres the tables SHALL live in the schema `giraph`, `v` SHALL be `halfvec(D)`, and the system SHALL create one partial HNSW index with `WHERE model_fp = '<model_fp>'` before the first insert of a model. Each Postgres query on a vector table SHALL hold `model_fp` as a literal that the system checked as 64 lowercase hex characters. On SQLite, `v` SHALL be a float32 vector in the format of `sqlite-vec`. Every schema statement SHALL use `IF NOT EXISTS`. On Postgres the schema statements SHALL run in one transaction under `pg_advisory_xact_lock`, and the errors `42P07` and `23505` SHALL count as success. The system SHALL NOT drop a table of another schema version. The vector table names SHALL NOT collide with the index tables `gg_s<version>_*`.

#### Scenario: Two dimension counts coexist
- **WHEN** a model with 768 dimensions and a model with 384 dimensions embed the same repository
- **THEN** the store holds `emb_s1_768` and `emb_s1_384`, and each holds only rows of its own dimension count

#### Scenario: Repeated schema step
- **WHEN** `giraph embed` runs against a store that holds the schema
- **THEN** the command creates nothing and reports no error

#### Scenario: Two machines create the schema at once
- **WHEN** two machines run the first `giraph embed` against one empty Postgres database at the same time
- **THEN** both succeed and the database holds one copy of each table and index

#### Scenario: Shared database with the index store
- **WHEN** one Postgres database holds the index tables of the capability `graph-index-store` and the vector tables
- **THEN** no table name is in both sets, and a schema step of one store changes no table of the other

### Requirement: Content-addressed write
The system SHALL insert vector rows with `ON CONFLICT DO NOTHING`. The system SHALL NOT update or delete a vector row. The system SHALL NOT need a lock between concurrent writers. The system SHALL commit the rows in batches of at most 1000 rows.

#### Scenario: Two writers embed one key
- **WHEN** two writers insert the same `(model_fp, emb_key)` at the same time
- **THEN** the store holds one row for that key and both writers succeed

#### Scenario: Re-embed is a no-op
- **WHEN** `giraph embed` runs twice for the same graph commit and `model_fp`
- **THEN** the second run inserts zero rows

### Requirement: Embed command
The command `giraph embed [--rev <rev>] [--model <name>] [--vectors <url>] [--max-memory <size>] [--max-tokens <n>] [--precision <p>]` SHALL resolve the graph commit `G`: with `--rev`, the accepted tag of source commit `<rev>`; without it, the graph commit of the view of the source `HEAD`. It SHALL fold the graph at `G`, derive `emb_key` for each embeddable live node, query the store for the keys that are absent under the configured `model_fp` in batches of 1000 keys, embed only the absent nodes, insert them, and then insert one row `(graph_root, G, model_fp)` in `emb_s<V>_rev`. `graph_root` SHALL be the value of `giraph.sourceRoot` in the graph repository config. The command SHALL skip all work when that row exists. When the store is unreachable, the command SHALL exit with a non-zero status and SHALL NOT write the coverage row.

#### Scenario: Only new nodes are embedded
- **WHEN** a commit adds one function to a repository whose parent graph commit is covered
- **THEN** `giraph embed` for that commit embeds exactly one node

#### Scenario: Coverage row marks completion
- **WHEN** `giraph embed --rev <rev>` completes
- **THEN** each embeddable live node of the fold at the tag of `<rev>` has a row under the configured `model_fp`, and the coverage row of that graph commit exists

#### Scenario: Store down
- **WHEN** the vector store is unreachable
- **THEN** `giraph embed` exits with a non-zero status, writes no coverage row, and the hooks and the graph repository are not affected

#### Scenario: Model switch
- **WHEN** the configured model changes and `giraph embed` runs
- **THEN** the command embeds each embeddable live node of the fold under the new `model_fp`, and the rows under the old `model_fp` stay

### Requirement: Queue drain
The command `giraph embed --queue` SHALL drain the queue of the source worktree in its state directory `<git dir>/giraph`. It SHALL open every queue file with `O_NOFOLLOW`. It SHALL take an exclusive lock on `embed.lock` without a wait, and SHALL exit with status 0 and print one line when another drain holds it. No process SHALL delete `embed.lock`. When neither queue file holds a byte, it SHALL exit with status 0 before it resolves the vector URL, connects to the store, or loads the model. When `embed.queue.draining` does not exist, it SHALL take the lock of `embed.queue`, check that the open file and the path name one inode, and rename the file to `embed.queue.draining` with a rename that fails when the target exists. On a failure of that check or rename it SHALL exit with a non-zero status and change no queue file. It SHALL run the embed step for each line of `embed.queue.draining` in file order. It SHALL log and skip a line that is not 40 lowercase hex characters, a graph commit that does not exist, a line whose source objects are missing, and a line whose fold, decode, model step, or store write fails with an error that is not a connection error. On a connection error of the store (connect, IO, timeout, pool acquire) it SHALL exit with a non-zero status and keep `embed.queue.draining`. When all lines are done, it SHALL delete `embed.queue.draining` and seal the queue again, until `embed.queue` is absent or empty.

#### Scenario: Drain after an outage
- **WHEN** the queue holds three graph commits and the store becomes reachable
- **THEN** the drain embeds the three commits in queue order, and afterwards neither `embed.queue` nor `embed.queue.draining` holds a line

#### Scenario: Append during a drain
- **WHEN** a hook appends a line while the drain embeds the lines of `embed.queue.draining`
- **THEN** the drain embeds that line in the same run, after the sealed lines

#### Scenario: Two drains
- **WHEN** a user runs `giraph embed --queue` while a drain child of the watcher holds `embed.lock`
- **THEN** the command prints one line, exits with status 0, and changes no queue file

#### Scenario: A line that always fails
- **WHEN** the store rejects the vectors of one queued graph commit with a data error and accepts the others
- **THEN** the drain logs that graph commit, writes no coverage row for it, and embeds each later line

#### Scenario: Crash during a drain
- **WHEN** a drain is killed after it sealed the queue and before it deleted `embed.queue.draining`
- **THEN** the next drain embeds the lines of `embed.queue.draining` before any line of `embed.queue`

### Requirement: Semantic search
The function `query::semantic_search` SHALL take a `GraphRead`, a `VectorStore`, a query vector, `k`, `model_fp`, and the graph commit of the view. It SHALL derive `emb_key` from each embeddable live node of the `GraphRead`, and SHALL fail with `index changed; retry` when the scan of those nodes is truncated. It SHALL ask the store for the `k × 8` nearest keys under `model_fp` by cosine distance, and keep only the keys of live nodes. The Postgres backend SHALL set `hnsw.ef_search` to the limit, at most 1000, and `hnsw.iterative_scan` to `relaxed_order` for each such query, and SHALL cut a limit above 1000 to 1000. When fewer than `k` nodes remain, it SHALL ask again with the limit multiplied by 4, at most two more times. It SHALL return at most `k` nodes in the order of distance, then node id, `exhausted` true when fewer than `k` nodes remain after the last widening, and `coverage` `covered` or `gap` from the coverage row of the graph commit. When the working overlay is applied, it SHALL return `unembedded_working_nodes`, the count of embeddable nodes that the working delta adds and whose key the store does not hold. The command `giraph search <text> [--rev <rev>] [--k <n>] [--vectors <url>]` SHALL embed `<text>` with the configured model and call this function. Without `--rev`, the command SHALL use the view resolution of the capability `graph-query-server`: the graph commit of the tag of the source `HEAD`, and `WORKING.jsonl` only under the v1 reader rule. With `--rev`, the command SHALL use the accepted tag of source commit `<rev>` and no working delta, and SHALL fail with `no graph for <rev>; run giraph backfill` when no accepted tag exists. The command SHALL print the file, kind, qualified name, and distance of each node, and a warning that names the graph commit when `coverage` is `gap`.

#### Scenario: Removed code is not returned
- **WHEN** a function was removed in commit R and the store still holds its vector
- **THEN** `giraph search --rev R` does not print that function

#### Scenario: Historic commit
- **WHEN** `giraph search --rev <old>` runs and the coverage row of the tag of `<old>` exists
- **THEN** the command returns nodes that are live at `<old>`, also nodes removed since

#### Scenario: Graph HEAD lags
- **WHEN** a user runs `git reset --hard <sha>` with no hook, so the graph `HEAD` still names the graph commit of the old source `HEAD`, and then runs `giraph search <text>`
- **THEN** the command searches the fold of the tag of `<sha>`

#### Scenario: Wide request on Postgres
- **WHEN** a client asks for `k` 50 on the Postgres backend and the store holds 1000 vectors of live nodes
- **THEN** the result holds 50 nodes and `exhausted` is false

#### Scenario: Coverage gap
- **WHEN** the coverage row of the graph commit of the view does not exist under `model_fp`
- **THEN** the command prints a warning that names the graph commit and returns results from the keys that exist

### Requirement: Store selection and configuration
The system SHALL select the vector store from `--vectors <url>`, else from the environment variable `GIRAPH_VECTOR_URL`, else from the git config key `giraph.vectorUrl`. The system SHALL select the model from `--model <name>`, else from `GIRAPH_EMBED_MODEL`, else from the git config key `giraph.embedModel`, else `jinaai/jina-embeddings-v2-base-code` with 768 dimensions. The system SHALL select the memory budget of a model call from the `giraph embed` option `--max-memory <size>`, else from `GIRAPH_EMBED_MAX_MEMORY`, else from the git config key `giraph.embedMaxMemory`, else 8 GiB. A size SHALL be a positive integer with an optional unit `k`, `m`, `g`, or `t`, an optional `i`, and an optional `b`, in any case, where each unit is a power of 1024. A value that overflows 64 bits SHALL be a bad size. A bad size SHALL be an error before the model loads, and SHALL be a transient error of a queue line. `giraph embed`, `giraph search`, and the queue drain SHALL resolve the budget; the MCP server SHALL use 8 GiB. The system SHALL select the token limit from the `giraph embed` and `giraph search` option `--max-tokens <n>`, else from `GIRAPH_EMBED_MAX_TOKENS`, else from the git config key `giraph.embedMaxTokens`, else 1536. A token limit SHALL be a positive integer. A bad token limit SHALL be an error before the model loads. The system SHALL select the precision from the `giraph embed` and `giraph search` option `--precision <p>`, else from `GIRAPH_EMBED_PRECISION`, else from the git config key `giraph.embedPrecision`. A precision SHALL be `fp32`, `fp16`, or `int8`, in any case. `fp32` SHALL load the ONNX file of the `fastembed` model list, `fp16` SHALL load `model_fp16.onnx`, and `int8` SHALL load `model_quantized.onnx` in the same directory. With no precision set, the precision SHALL be `fp16` for `jinaai/jina-embeddings-v2-base-code` and `fp32` for every other model; it SHALL NOT depend on the network or the model cache. A precision whose file is absent SHALL be an error. A model setting that does not resolve SHALL make the MCP server leave the semantic search tool unlisted and log the error, and SHALL NOT stop the server. A setting that resolves but fails when the model loads SHALL fail each call of the tool. The system SHALL read the five git config keys from the source common config. The model SHALL be in the built-in list of `fastembed`; another name SHALL be an error before any download. With no vector URL, `giraph embed` and `giraph search` SHALL exit with a non-zero status and a message that names the option, the variable, and the key. The system SHALL refuse a URL in the git config key that holds a password in its user part or in a `password` query parameter, with a message that names the key. A password in the user part or in a `password` query parameter SHALL print as `***` in every log line, error, and result. The system SHALL NOT read a store URL or a model from `.giraph.toml`, and SHALL NOT read `GIRAPH_DATABASE_URL`. A binary without the cargo feature `embed` SHALL fail `giraph embed` and `giraph search` with `embedding support not built`.

#### Scenario: No URL
- **WHEN** no `--vectors` option is given, `GIRAPH_VECTOR_URL` is unset, and `giraph.vectorUrl` is absent
- **THEN** `giraph embed` exits with a non-zero status and names `--vectors`, `GIRAPH_VECTOR_URL`, and `giraph.vectorUrl`

#### Scenario: Git config selects SQLite
- **WHEN** `git config giraph.vectorUrl sqlite:` is set and `GIRAPH_VECTOR_URL` is unset
- **THEN** `giraph embed` writes to `<graph common dir>/giraph/vectors.sqlite`

#### Scenario: Password in git config
- **WHEN** `giraph.vectorUrl` is `postgres://u:secret@h/db` or `postgres://u@h/db?password=secret`
- **THEN** the command refuses the URL, names `giraph.vectorUrl`, and prints no part of `secret`

#### Scenario: Branch switch keeps the model
- **WHEN** two branches hold different `.giraph.toml` files and the user switches between them
- **THEN** `model_fp` does not change

#### Scenario: Unknown model
- **WHEN** `giraph.embedModel` names a model outside the built-in list of `fastembed`
- **THEN** `giraph embed` exits with a non-zero status, names the model, and downloads nothing

#### Scenario: Default precision
- **WHEN** no precision is set and the model is `jinaai/jina-embeddings-v2-base-code`
- **THEN** the embedder loads `onnx/model_fp16.onnx`, and `model_fp` covers its bytes

#### Scenario: Default precision of another model
- **WHEN** no precision is set and the model is `BAAI/bge-small-en-v1.5`
- **THEN** the embedder loads the file of the `fastembed` model list and makes no request for an fp16 file

#### Scenario: Precision change gives a new fingerprint
- **WHEN** `giraph.embedPrecision` changes from `fp16` to `fp32`
- **THEN** `model_fp` changes and the rows under the old `model_fp` stay

#### Scenario: Budget from git config
- **WHEN** `git config giraph.embedMaxMemory 4g` is set, `GIRAPH_EMBED_MAX_MEMORY` is unset, and no `--max-memory` option is given
- **THEN** the memory budget is 4 GiB

#### Scenario: Bad budget
- **WHEN** `GIRAPH_EMBED_MAX_MEMORY` is `lots`
- **THEN** `giraph embed` exits with a non-zero status, names the value, and loads no model

