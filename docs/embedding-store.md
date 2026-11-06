# giraph embedding store

The embedding store gives semantic search over the code graph. giraph embeds the body of each class, function, method, and variable with a local model. It keeps the vectors in a vector store. `giraph search` and the MCP tool `semantic_search` find the nodes nearest in meaning to a text query. The design is `openspec/changes/add-embedding-store/design.md`.

The vector store is a cache. The graph repository stays the only source of truth. You can delete the vector store at any time and run `giraph embed` again. The keys are content hashes, so the result is the same rows.

## Build

The embedding store is in the cargo feature `embed`. The feature is not in the default build:

```sh
cargo build --release --features embed
```

The feature `embed` downloads ONNX Runtime at build time, one time. The first model load downloads the model files into the Hugging Face cache (`~/.cache/huggingface`, or `HF_HOME`). The hooks never load the model and never use the network.

Without the feature, `giraph embed` and `giraph search` fail with `embedding support not built`.

The Postgres vector store is in the cargo feature `vector-postgres`. It turns on `embed`:

```sh
cargo build --release --features vector-postgres
```

## Set up

1. Select a vector store. Use the git config key:

   ```sh
   git config giraph.vectorUrl sqlite:
   ```

2. Optional: select a model. The default is `jinaai/jina-embeddings-v2-base-code`:

   ```sh
   git config giraph.embedModel BAAI/bge-small-en-v1.5
   ```

3. Start the watcher. It embeds each new commit in the background:

   ```sh
   giraph watch -d
   ```

Without a watcher, run `giraph embed --queue` after your commits. `giraph backfill` writes no queue line: run `giraph embed --rev <rev>` for a backfilled commit.

## Commands

| Command | What it does |
|---|---|
| `giraph embed [--rev <rev>]` | Embeds the nodes of the graph of `<rev>` (default `HEAD`) that have no vector. A second run does nothing. |
| `giraph embed --queue` | Embeds the graph commits in the queue that the hooks wrote. The watcher runs it for you. |
| `giraph search <text> [--rev <rev>] [--k <n>]` | Prints the `k` nodes (default 10) nearest to `<text>`. Without `--rev`, the search uses the view of the MCP server: the graph of the checked-out commit, plus the uncommitted edits when the watcher runs. |

`giraph embed`, `giraph search`, and `giraph mcp` take `--vectors <url>` and `--model <name>`.

A search prints a warning when the graph commit has no vectors for the model. Run `giraph embed` to fill the gap. A node that only the uncommitted edits add has no vector. The search counts such nodes and tells you.

## The MCP tool

`giraph mcp` lists the tool `semantic_search` when the binary has the feature `embed` and a vector store URL is set. The tool takes `text` and `k` (default 10, at most 500). It returns `items` (each with `node` and `distance`), `coverage` (`covered` or `gap`), `exhausted` (`true` when fewer than `k` nodes match), `unembedded_working_nodes`, and the `view` block of the other tools. A vector store error is a tool error. The other tools still work.

## Vector store

One URL selects the vector store:

| Value | Store |
|---|---|
| `sqlite:` | One SQLite file per graph repository: `<graph repo>/.git/giraph/vectors.sqlite`. All worktrees share it. One machine only. |
| `sqlite:<absolute file>` | That SQLite file. Its directory must be a private directory (mode 0700) of this user. |
| `postgres://…` or `postgresql://…` | Postgres with pgvector 0.8 or later. Many machines can share it. Needs the feature `vector-postgres`; without it, the URL fails with `postgres vector backend not built`. |

giraph reads the URL from the first of these that is set:

1. The command option `--vectors <url>`.
2. The environment variable `GIRAPH_VECTOR_URL`.
3. The git config key `giraph.vectorUrl` in the source repository.

With no URL, no vector store is used. The hooks then write no queue lines. The watcher reads the git config key, but it does not read the environment of your shell. So use the git config key when the watcher runs.

Do not put a password in the git config key, in the user part or in a `password` query parameter. `.git/config` is a plain text file, so giraph refuses such a URL. A Postgres store takes its password from `PGPASSWORD` or `~/.pgpass`. Logs never show a password. giraph never reads a URL or a model from `.giraph.toml`, because that file is repository content.

### Postgres

giraph keeps its tables in the schema `giraph`. The first embed runs `CREATE EXTENSION IF NOT EXISTS vector`, `CREATE SCHEMA IF NOT EXISTS giraph`, and creates the tables and one HNSW index for each model. The user of the URL must have the permission to do this. If it does not, the error message names the statement. Then a database administrator runs that statement one time.

The HNSW index is approximate. A search reads at most 1,000 rows for each query. The tables use `halfvec`, so the distances are rounded to about 3 digits.

Each table name starts with `emb_s1_`. The index store of `giraph mcp` uses names that start with `gg_s`, so both kinds of tables can be in one database.

## Model

giraph reads the model name from the first of these that is set: `--model <name>`, `GIRAPH_EMBED_MODEL`, the git config key `giraph.embedModel`, the default. The name must be in the built-in model list of `fastembed`. An unknown name fails before any download.

Each model has a fingerprint. A change of the model, of its files, or of the embed text gives a new fingerprint. The rows of the old fingerprint stay. The next embed fills the new fingerprint for the whole graph.

## Precision

The model repository can hold the model in three number formats. giraph reads the precision from the first of these that is set: `--precision fp32|fp16|int8`, `GIRAPH_EMBED_PRECISION`, the git config key `giraph.embedPrecision`. With no setting, giraph loads `model_fp16.onnx` for the default model, and the file of the `fastembed` model list for every other model. A precision whose file is not in the model repository is an error.

For the default model on 52 pieces of real code, with the default budget and token limit:

| Precision | Peak memory | Time | Same nearest neighbour as fp32 |
|---|---|---|---|
| `fp32` | 7.4 GiB | 17 s | 52 of 52 |
| `fp16` | 3.8 GiB | 12 s | 52 of 52 |
| `int8` | 4.3 GiB | 18 s | 45 of 52 |

giraph 0.6.0 measured this table, before the embedder turned `ReshapeFusion` off (see "Memory budget").

`int8` embeds each text in a call of its own, and it changes the nearest neighbours of some texts. The precision is part of the model fingerprint, so a change starts a new set of vectors. The watcher drain and the MCP server read only the environment and the git config. Set the model, the token limit, and the precision in git config, so that every process uses the same vectors.

## Token limit

The embedder cuts each text to the token limit. giraph reads the limit from the first of these that is set: `--max-tokens <n>`, `GIRAPH_EMBED_MAX_TOKENS`, the git config key `giraph.embedMaxTokens`, the default 1536. The limit is part of the model fingerprint. A new limit starts a new set of vectors, and the next embed fills it for the whole graph. `giraph search` and the MCP server must use the same limit, so set the git config key:

```sh
git config giraph.embedMaxTokens 1024
```

## Memory budget

The model pads all texts of one model call to the longest text. giraph sorts the texts by token count and splits them into model calls. A model call holds at most 8 texts and at most 2048 padded tokens: the text count times the token count of the longest text. A text over 1024 tokens runs alone, because two such texts pad to more than 2048 tokens. The estimated memory of each model call also stays in the budget. So the memory of one model call does not grow with the number of nodes. The rest of the step still grows with the repository: the graph, the source blobs of one commit, and the texts of one chunk of 1000 keys.

The embedder turns off two parts of the ONNX Runtime session. The graph optimizer `ReshapeFusion` of the runtime build that giraph links makes one fp32 text of 2048 tokens need 17 GB. Without it, that text needs 1.4 GB above the loaded model. The memory arena keeps the peak of every model call, so the embedder turns the arena off too. With the defaults (fp16, token limit 1536), `giraph embed` on the giraph repository (6,255 nodes) peaked at 3.4 GB of resident memory and took 808 seconds on an Apple Silicon laptop. Other jobs ran on that laptop at the same time. Release 0.6.0, without these two changes, peaked at 9.7 GB and took 2,564 seconds on the same repository.

giraph reads the budget from the first of these that is set: `--max-memory <size>`, `GIRAPH_EMBED_MAX_MEMORY`, the git config key `giraph.embedMaxMemory`, the default `8g`. A size is a number with an optional unit `k`, `m`, `g` or `t`, in powers of 1024, for example `512m` or `8GiB`. The watcher drain reads the git config key, so set the key for the drain:

```sh
git config giraph.embedMaxMemory 6g
```

The budget covers the whole process. The default model takes about 1 GiB in fp16 and 3 GiB in fp32 when it loads. A text whose estimate is over that part runs alone, and giraph writes a line that gives the count of such texts. Such a text can go over the budget. Each process has its own budget. The fp32 estimate comes from measurements with `ReshapeFusion` on, so it is higher than the memory that a model call uses now.

## Queue

Each hook that makes a graph commit writes one line to `<git dir>/giraph/embed.queue`. The hook loads no model and opens no store. The watcher drains the queue in a child process, one child at a time. The queue stops at 1 MiB; a full queue skips the line and writes a log line. A skipped or lost line costs only the coverage of that one commit: the next embed covers all live nodes.

## Remove the vectors

Delete the SQLite file and its `-wal` and `-shm` files together. Stop the watcher and the servers first:

```sh
rm <graph repo>/.git/giraph/vectors.sqlite*
```

A later version can use new vector tables. giraph never drops a table of another version. To drop the version 1 tables by hand, run `DROP TABLE` on each table whose name starts with `emb_s1_`. In Postgres, these tables are in the schema `giraph`, for example `DROP TABLE giraph.emb_s1_768, giraph.emb_s1_rev;`.

## Environment variables

| Variable | Use |
|---|---|
| `GIRAPH_VECTOR_URL` | The vector store URL. |
| `GIRAPH_EMBED_MODEL` | The model name. |
| `GIRAPH_EMBED_PRECISION` | The precision of the model file: `fp32`, `fp16`, or `int8`. |
| `GIRAPH_EMBED_MAX_TOKENS` | The token limit of one text. The default is 1536. |
| `GIRAPH_EMBED_MAX_MEMORY` | The memory budget of the embed process, for example `8g`. The default is 8 GiB. |
| `GIRAPH_EMBED_DEADLINE_SECS` | The deadline of one drain child, in seconds. The default is 1800. |
| `HF_HOME` | The Hugging Face cache of the model files. |
| `PGPASSWORD` | The password of a Postgres vector store. You can also use `~/.pgpass`. |
