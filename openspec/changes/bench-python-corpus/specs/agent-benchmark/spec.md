## MODIFIED Requirements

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

## ADDED Requirements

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
