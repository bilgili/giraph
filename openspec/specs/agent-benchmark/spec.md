# agent-benchmark Specification

## Purpose
TBD - created by archiving change add-benchmark-harness. Update Purpose after archive.
## Requirements
### Requirement: Benchmark command
The script `bench/run.py <repo> [--rev <commit>] [--questions <file>] [--backends <list>] [--out <dir>] [--work <dir>] [--no-clone] [--skip-setup] [--only <ids>] [--max-rss-gb <n>] [--giraph-bin <path>] [--gitnexus-bin <path>]` SHALL run every question of the corpus against every named backend and SHALL write `results.jsonl`, `summary.md`, `setup.json`, and `raw/<id>.<backend>.txt` to the output directory. The default corpus SHALL be `bench/questions/<repo name>.jsonl`. The default output directory SHALL be `bench/results/<repo name>-<date>`. The script SHALL need only the Python 3 standard library.

#### Scenario: Run on a new repository
- **WHEN** a user runs `bench/run.py ~/p/app --questions app.jsonl`
- **THEN** the script clones `~/p/app` into the work directory, sets up each backend in the clone, runs each question, and writes the four outputs

### Requirement: Corpus format
A corpus SHALL be a JSONL file. Each question SHALL have `id`, `type`, `question`, `args`, `kind` (`path`, `sha`, or `symbol`), `match` (`all` or `any`), `expect` (a list of key items), and `can` (the tool classes that can answer it). A question MAY have `rank` (the key items must be among the first `rank` distinct candidates) and `absent` (key items that must not appear). A line without `id` SHALL be the header; its `rev` names the commit the keys describe, and the script SHALL use it as the default of `--rev` and SHALL stop when the corpus is at another commit. Lines that start with `#` SHALL be comments.

#### Scenario: Comment line
- **WHEN** a corpus line starts with `#`
- **THEN** the script skips it

### Requirement: One recipe per backend and question type
Each backend SHALL answer a question type with one fixed sequence of calls that depends only on `args`. A backend with no recipe for a type SHALL record the row with `supported: false` and a reason, and SHALL make no call. The giraph backend SHALL have a recipe for every history type (`commit`, `history`, `first`, `removed`, `renamed`, `at_rev`). The giraph recipes of `callers`, `callees`, `impact`, `tests`, `inherits`, `typeref`, and `at_rev` SHALL name the node with `qn` and `file`, and SHALL make no `search_nodes` call. The giraph recipe of `importers` SHALL name the file with `file`. The recipes of `callers`, `impact`, `tests`, and `inherits` SHALL send proven edges only, unless the header of the corpus has `"include_unproven": true`. The recipe of `typeref` SHALL always send unproven edges, because a `TYPE_REF` edge targets a name. A question with a `skip` field SHALL get `supported: false` with that reason and no call. A question of one of these types, or of the type `importers`, with no `args.file` SHALL be a corpus error, which the script SHALL report before it calls a backend.

#### Scenario: Unsupported type
- **WHEN** the GitNexus backend gets a question of type `history`
- **THEN** the row has `supported: false`, `calls: 0`, and `hit: false`

#### Scenario: One-call recipe
- **WHEN** the giraph backend gets a question of type `callers`
- **THEN** it calls `callers` with `qn`, `file`, and `shape` `brief`, with no `include_unproven`, and the row has `calls: 1`

#### Scenario: Question with no file
- **WHEN** a corpus has a `callers` question with no `args.file`
- **THEN** the script stops with an error that names the question id, and calls no backend

### Requirement: Cost record
For each call the script SHALL record the wall time, the input bytes and tokens (the command line or the tool name with its arguments), the output bytes and tokens (the text an agent would read), whether it failed, and whether it is a lookup (a call whose output only feeds the next call). The row SHALL hold the sums and the count of failed calls. The token method SHALL be `tiktoken:cl100k_base`, and `setup.json` SHALL name it. When `tiktoken` is not importable, or its encoding does not load, the script SHALL stop before the setup with an error that names the package and the option `--allow-byte-estimate`. With that option, and when `tiktoken` or its encoding does not load, the token method SHALL be `bytes/4`, `setup.json` SHALL say `bytes/4 (estimate)`, and the report SHALL start with a line that says the token numbers are estimates.

#### Scenario: No tiktoken
- **WHEN** `tiktoken` is not installed and the command line has no `--allow-byte-estimate`
- **THEN** the script stops with an error before it clones the repository
- **AND** the error names `tiktoken` and `--allow-byte-estimate`

#### Scenario: Encoding does not load
- **WHEN** `tiktoken` is installed, its encoding `cl100k_base` cannot load, and the command line has no `--allow-byte-estimate`
- **THEN** the script stops with an error before it clones the repository

#### Scenario: Byte estimate on request
- **WHEN** `tiktoken` is not installed and the command line has `--allow-byte-estimate`
- **THEN** every token count is the byte count divided by four, rounded up, and `setup.json` says `bytes/4 (estimate)`
- **AND** the first line of `summary.md` says that the token numbers are estimates

### Requirement: Quality score
The script SHALL extract the distinct candidates of the key kind, in order of first appearance, from the concatenated output of all calls that are not lookups. With `rank`, only the first `rank` candidates count. Recall SHALL be the share of key items that a candidate matches. A question with `absent` items SHALL be a miss when any of them appears. Precision SHALL be the share of candidates that match a key item, and SHALL be absent for `symbol` keys. A `match: all` question SHALL be a hit when recall is 1; a `match: any` question SHALL be a hit when recall is above 0. A path matches when the two are equal or one ends with a slash and the other. A sha matches when one is a prefix of the other; a sha candidate SHALL have 7 to 12 or exactly 40 hex characters.

#### Scenario: Node id is not a sha
- **WHEN** the output holds a 32-character hex node id
- **THEN** it is not a sha candidate

### Requirement: Setup cost apart from query cost
`setup.json` SHALL record for each backend the time of each setup step, its peak RSS, the size on disk, and the token count of the MCP tool schema. The steps `gitnexus analyze`, `giraph init`, `giraph backfill`, and `giraph embed` SHALL run under a memory guard that kills the step and its child processes above `--max-rss-gb`. The checkout loop that tags the other commits and the server start are not guarded. The script SHALL open every MCP server, and make the first `graph_status` call of giraph, before the first question, so no question pays for the start. The harness SHALL run every question in a clone at `--rev` (default: the HEAD of the repository) and SHALL stop the run when the clone moves to another commit.

#### Scenario: giraph setup
- **WHEN** the giraph backend sets up
- **THEN** `setup.json` holds `init_s`, `backfill_s`, `embed_s`, `index_warm_s`, `graph_repo_kb`, `index_kb`, `vectors_kb`, `tags`, and `commits`

### Requirement: Report
`summary.md` SHALL have a setup table, a per-backend table (questions, supported, hits, hit rate, hit rate over supported questions, mean recall, mean precision, calls, failed calls, tokens per question, tokens per question with the tool schema spread over the questions, tokens per hit, wall time per question), a per-type table, and a per-question table.

#### Scenario: Per-type cell
- **WHEN** a backend supports no question of a type
- **THEN** the per-type cell says `n/a`

### Requirement: Type-reference questions
The corpus SHALL be able to ask which functions take or return a type, with the question type `typeref` and the arguments `name` (the type) and `file` (the file that defines the type). The argument `file` SHALL be required. The key SHALL be the set of function and method names whose signature names the type, including generic bounds and `where` clauses. Each backend SHALL answer `typeref` with one fixed recipe: the git backend with `git grep -n -w -p` of the name, the GitNexus backend with `impact` upstream of the name, and the giraph backend with one `impact` call that has `qn` and `file`, the edge kind `TYPE_REF`, unproven edges, and depth 1.

#### Scenario: A trait used through generic bounds
- **WHEN** the question asks which functions take the trait `IndexStore`
- **AND** most of those functions name it only in a bound such as `S: IndexStore`
- **THEN** the key holds those functions
- **AND** a backend that records no edge for a bound misses the question

#### Scenario: A parameter on its own line
- **WHEN** a free function lists the type on a parameter line below its `fn` line
- **THEN** the git recipe still names the function, because `-p` prints the function header above the match
- **AND** for a line inside a method body, `-p` can print the `impl` line instead, so the recipe does not name every function that uses the type

#### Scenario: Giraph recipe of a type question
- **WHEN** the giraph backend gets a `typeref` question with `name` and `file`
- **THEN** it makes one `impact` call with `qn`, `file`, `kinds` `["TYPE_REF"]`, `include_unproven` true, and `depth` 1, and no `search_nodes` call

### Requirement: Commit questions through the history tool
The giraph backend SHALL answer the question type `commit` with one call of the MCP tool `commit_changes` with `rev` set to the `sha` argument of the question. The recipe SHALL make no shell call.

#### Scenario: Commit recipe
- **WHEN** the giraph backend gets a question of type `commit` with `sha` `fec7dbe`
- **THEN** it calls `commit_changes` with `rev` `fec7dbe`, and the row has `calls: 1`

<<<<<<< HEAD
### Requirement: Semantic questions without embeddings
When the giraph binary has no feature `embed`, the giraph backend SHALL answer the question type `semantic` with one call of the MCP tool `query` with `question` set to the text of the question. The recipe SHALL make no shell call. The backend SHALL treat the binary as one without `embed` when the MCP tool list of the server has no `semantic_search`. With the feature `embed`, the recipe SHALL stay the `giraph search` call.

#### Scenario: Release binary
- **WHEN** the giraph backend runs a release binary without `embed` and gets a question of type `semantic`
- **THEN** it calls `query` once, and the row has `calls: 1`
=======
### Requirement: Python corpus
The repository SHALL hold a corpus `bench/questions/skinny.jsonl` for the Python repository `skinny` at one named commit. The corpus SHALL have at least 24 questions. It SHALL have a `callers` question for each of these cases: a call through a module-level import, a call through an import inside a function, a call through `self`, and a class instantiation. It SHALL have a question of the type `importers`, whose key is the set of the files that import one module. The keys SHALL come from the source and from `git`, not from giraph output.

#### Scenario: Importers question
- **WHEN** the giraph backend gets a question of type `importers` for `src/skinny/backend_select.py`
- **THEN** it calls `impact` with `file` `src/skinny/backend_select.py`, `kind` `Module`, `kinds` `["IMPORTS"]`, `depth` 1, and `shape` `files`
- **AND** the row is a hit only when the output holds every file of the key

#### Scenario: Call through self
- **WHEN** the corpus asks for the callers of `Renderer._apply_camera_override` with the key `src/skinny/renderer.py`
- **THEN** a backend whose output does not hold that file gets `hit: false`

### Requirement: Proven share
After the giraph setup, the script SHALL count the `CALLS` edges and the `USAGE` edges of a full index of the clone, in total and for each file extension of the source file of the edge. `setup.json` SHALL hold `calls`, `usage`, and `proven_share`, which is `calls` divided by the sum of both, rounded to three decimals, in total and for each extension (`by_extension`). A failure of the count SHALL give `proven_share_error` and SHALL NOT stop the setup. The setup table of the report SHALL show the three total numbers.

#### Scenario: Proven share of a Python repository
- **WHEN** the full index of the clone has 5,589 `CALLS` edges and 46,637 `USAGE` edges
- **THEN** `setup.json` has `calls` 5589, `usage` 46637, and `proven_share` 0.107
>>>>>>> graph-quality-proposals

