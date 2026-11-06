## MODIFIED Requirements

### Requirement: Model fingerprint
The system SHALL compute `model_fp` as the BLAKE3 hash of the length-prefixed fields model name, version of the `fastembed` crate, BLAKE3 hash of the model and tokenizer files as loaded, token limit, dimension count, and template version. The embedder SHALL pass the token limit to `fastembed` as `max_length`. The system SHALL encode `model_fp` as 64 lowercase hex characters. A change to any input SHALL give a new `model_fp`.

#### Scenario: Template change gives a new fingerprint
- **WHEN** the template version changes
- **THEN** `model_fp` changes and the rows under the old `model_fp` stay

#### Scenario: Token limit change gives a new fingerprint
- **WHEN** `giraph.embedMaxTokens` changes from 1536 to 1024
- **THEN** `model_fp` changes, the rows under the old `model_fp` stay, and the next embed fills the new `model_fp` for the whole graph

### Requirement: Embeddable nodes and embed text
The system SHALL embed only nodes of the kinds `Class`, `Function`, `Method`, and `Variable`. The system SHALL build the embed text from the template `"{kind} {qn}\n{sig}\n{body}"`. `{body}` SHALL be the lines `span[0]` to `span[1]` of the blob `<source sha>:<file>`, where the source sha is the one in the subject of the graph commit. The system SHALL read the blob from git and never from the working tree. The embedder SHALL truncate the text to the token limit. The embedder SHALL split the texts of one embed call into model calls, in ascending token count. The estimated working memory of each model call SHALL be at or below the memory budget less the peak resident memory of the process after the model loads. The estimate SHALL count each text of a model call at the token count of the longest text of that model call. For a model with dynamic quantization, and for the precision `int8`, each text SHALL run in a model call of its own. A text whose own estimate is over the budget SHALL run in a model call of its own, and the embedder SHALL report the count of such texts on standard error. The memory budget SHALL NOT change the embed text, the truncation, or `model_fp`, and SHALL NOT change a vector beyond floating-point rounding. The memory budget SHALL apply to each process on its own.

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
