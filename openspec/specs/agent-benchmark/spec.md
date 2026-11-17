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
Each backend SHALL answer a question type with one fixed sequence of calls that depends only on `args`. A backend with no recipe for a type SHALL record the row with `supported: false` and a reason, and SHALL make no call. The giraph backend SHALL have a recipe for every history type (`commit`, `history`, `first`, `removed`, `renamed`, `at_rev`).

#### Scenario: Unsupported type
- **WHEN** the GitNexus backend gets a question of type `history`
- **THEN** the row has `supported: false`, `calls: 0`, and `hit: false`

#### Scenario: Two-step recipe
- **WHEN** the giraph backend gets a question of type `callers`
- **THEN** it calls `search_nodes` and then `callers`, and the row has `calls: 2`

### Requirement: Cost record
For each call the script SHALL record the wall time, the input bytes and tokens (the command line or the tool name with its arguments), the output bytes and tokens (the text an agent would read), whether it failed, and whether it is a lookup (a call whose output only feeds the next call). The row SHALL hold the sums and the count of failed calls. The token method SHALL be `tiktoken:cl100k_base` when `tiktoken` is importable, else `bytes/4`, and `setup.json` SHALL name it.

#### Scenario: No tiktoken
- **WHEN** `tiktoken` is not installed
- **THEN** every token count is the byte count divided by four, rounded up, and `setup.json` says `bytes/4`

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
The corpus SHALL be able to ask which functions take or return a type, with the question type `typeref` and the arguments `name` (the type) and an optional `file` (the file that defines the type). The key SHALL be the set of function and method names whose signature names the type, including generic bounds and `where` clauses. Each backend SHALL answer `typeref` with one fixed recipe: the git backend with `git grep -n -w -p` of the name, the GitNexus backend with `impact` upstream of the name, and the giraph backend with a `search_nodes` lookup followed by `impact` over `TYPE_REF` edges with unproven edges and depth 1.

#### Scenario: A trait used through generic bounds
- **WHEN** the question asks which functions take the trait `IndexStore`
- **AND** most of those functions name it only in a bound such as `S: IndexStore`
- **THEN** the key holds those functions
- **AND** a backend that records no edge for a bound misses the question

#### Scenario: A parameter on its own line
- **WHEN** a free function lists the type on a parameter line below its `fn` line
- **THEN** the git recipe still names the function, because `-p` prints the function header above the match
- **AND** for a line inside a method body, `-p` can print the `impl` line instead, so the recipe does not name every function that uses the type

### Requirement: Commit questions through the history tool
The giraph backend SHALL answer the question type `commit` with one call of the MCP tool `commit_changes` with `rev` set to the `sha` argument of the question. The recipe SHALL make no shell call.

#### Scenario: Commit recipe
- **WHEN** the giraph backend gets a question of type `commit` with `sha` `fec7dbe`
- **THEN** it calls `commit_changes` with `rev` `fec7dbe`, and the row has `calls: 1`

### Requirement: Semantic questions without embeddings
When the giraph binary has no feature `embed`, the giraph backend SHALL answer the question type `semantic` with one call of the MCP tool `query` with `question` set to the text of the question. The recipe SHALL make no shell call. The backend SHALL treat the binary as one without `embed` when the MCP tool list of the server has no `semantic_search`. With the feature `embed`, the recipe SHALL stay the `giraph search` call.

#### Scenario: Release binary
- **WHEN** the giraph backend runs a release binary without `embed` and gets a question of type `semantic`
- **THEN** it calls `query` once, and the row has `calls: 1`

