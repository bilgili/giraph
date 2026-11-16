## Context

`bench/run.py` runs a fixed recipe of calls for each backend and each question type, and counts the tokens of each call. The token method is `tiktoken:cl100k_base` when `tiktoken` is importable and its encoding loads, else `bytes/4`; the fallback catches every exception. `setup.json` names the method. The results of `bench/results/giraph-2026-11-06-v0.13.0` say `bytes/4`.

The giraph recipes of `callers`, `callees`, `impact`, `tests`, `inherits`, `typeref`, and `at_rev` have two steps: `search_nodes` gives the node id, and the tool takes the id.

A corpus is a JSONL file. Its header names the commit that the keys describe. The harness clones the repository that the command line names.

The change `query-answer-economy` gives `callers`, `callees`, and `impact` a node reference by `qn` with `file`, or by `file` with `kind: "Module"`, and the shape `brief`.

## Goals / Non-Goals

**Goals:**
- A token count that a reader can compare between backends.
- A corpus that fails when a Python proof rule breaks.
- Recipes that use the cheapest correct call.

**Non-Goals:**
- A tokenizer inside the repository. `tiktoken` stays an optional install.
- A model in the loop. The harness still runs fixed recipes.
- A corpus for each language. A later change can add one.
- A cost comparison with the stored results. The recipes and the token method change, so only the hit counts of an old run compare with a new run.

## Decisions

### D1. No silent byte estimate

When `tiktoken` is not importable, or its encoding `cl100k_base` does not load, `run.py` stops before the setup. The error names `pip install tiktoken`, the cause, and the option `--allow-byte-estimate`. With the option, the method is `bytes/4`. `setup.json` then says `bytes/4 (estimate)`, and `summary.md` starts with a line that says the token numbers are estimates and that node ids count about three times too low.

Discarded: keep the fallback and add a warning. The archived results show that a reader does not see it.

### D2. The corpus `skinny.jsonl`

The header names the commit `fe91152f`. The corpus has at least 24 questions. Each row of this table is at least one question:

| Type | What the key pins |
|---|---|
| `define` | a function that two files define (`select_backend`) |
| `callers` | a function with callers through a module-level import |
| `callers` | a function with callers through an import inside a function (`select_backend` from `pbrt/parity.py`) |
| `callers` | a method that another method calls through `self` (`Renderer._apply_camera_override`) |
| `callers` | a class that a function instantiates (`HeadlessRenderer`) |
| `callees` | a function with 11 callees in three files (`plan_bringup`) |
| `impact` | a function, depth 3 |
| `members` | a file of 9,677 lines (`renderer.py`) |
| `inherits` | one level (`NeuralWeightPublisher`) and two levels (`SamplingPlugin`) |
| `deps` | a file with imports at module level and inside functions (`headless.py`) |
| `importers` | a module with 42 importing files (`backend_select.py`) |
| `tests` | a function with a test that reaches it only through another function (`resolve_walk`) |
| `typeref` | a class in seven signatures (`BringupPlan`) |
| `commit`, `history` | a commit and a function with four changes |

The keys come from `git grep` and from reading the source at that commit, not from giraph output. Each `callers` question that names an unproven case of today has `match: all`, so it fails until the proof exists.

### D3. The type `importers`

`args.file` is the path of the module. The key is the set of paths of the files that import it.

- `git`: `git grep -lE` with one fixed pattern that the harness builds from the stem of `args.file`: a line that starts with optional white space, then `import` or `from`, and names the stem as a whole word. `bench/README.md` gives the pattern. An import on several lines inside parentheses, and a relative import that names only `.`, are misses of this backend.
- `gitnexus`: a `cypher` query over `IMPORTS`.
- `giraph`: `impact` with the node reference `file: <args.file>` and `kind: "Module"`, `kinds: ["IMPORTS"]`, `depth: 1`, and `shape: "files"`. The recipe does not send `include_unproven`: an unproven `IMPORTS` edge targets a module name, and no rule matches that name to a Module node.

### D4. One-call recipes

The giraph recipes of `callers`, `callees`, `impact`, `tests`, `inherits`, `typeref`, and `at_rev` send `qn` (the name of `args.name`) and `file` (`args.file`). They make no `search_nodes` call. `callers` and `callees` send `shape: "brief"`.

The recipes of `callers`, `impact`, `tests`, and `inherits` send proven edges only: they send no `include_unproven`. A corpus opts in to name matches that no rule proves once, with `"include_unproven": true` in its header. `giraph.jsonl` sets it, because Rust has no full resolver. A question does not choose. The recipe of `typeref` always sends `include_unproven: true`: a `TYPE_REF` edge targets a name, so a proven-only call finds none. Discarded: a flag on each question. It lets one corpus mix both modes by accident.

Each question of these types must have `args.file`. The harness checks that when it reads the corpus, with no call to a backend. The rows of `bench/questions/giraph.jsonl` that lack it get it in this change.

### D5. Proven share

After the giraph setup, the harness runs `giraph index` on the clone and counts the `CALLS` and the `USAGE` edges of the delta: in total, and for each file extension of the source file of the edge. It writes `calls`, `usage`, and `proven_share` (`calls / (calls + usage)`, rounded to three decimals) to `setup.json`, with the same three numbers for each extension (`by_extension`). The binary has no report by language row; that report is the real fix and is out of scope. A failed count writes `proven_share_error` and does not stop the setup. The count runs only when `giraph index` exits with 0. `summary.md` shows the total in the setup table.

The number counts distinct edges, not call sites. A `USAGE` edge can come from a call or from a name passed as an argument, so a change of the usage rules moves the number with no change of the proofs. `bench/README.md` says that the number compares two runs of one engine version only as a trend, and two engine versions only next to the hit counts.

### D6. Tests

`bench/README.md` documents the option, the type, and the corpus. The harness has no unit tests today; task 3.1 runs the corpus on `skinny` and stores the result under `bench/results/`.

## No TLA+ model

No TLA+ model: this change edits a script that runs fixed sequences of calls. It has no state machine, no concurrency, and no ordering that a model can check. The design review confirmed this.

## Risks / Trade-offs

- [A run without `tiktoken` now fails] → The error names the fix and the option.
- [The corpus names a private repository] → The harness takes the path on the command line. A user without `skinny` runs the `giraph` corpus.
- [The first run of the corpus has misses] → That is the purpose. The misses name the changes that fix them.
- [The cost numbers of the stored results do not compare with a new run] → `bench/README.md` says so. The hit counts compare.
