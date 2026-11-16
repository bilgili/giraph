# Notes: query-answer-economy

## Benchmark of task 5.2

### Setup

- Binary: `target/release/giraph` of this change, built from the worktree.
- Repository: a clone of `skinny` at commit `fe91152f`, in a scratch directory. `giraph init` and `giraph backfill --all` ran in the clone only. The backfill tagged 1,106 commits in 7 minutes 53 seconds.
- Client: the MCP (Model Context Protocol) client `mcp.py` of the earlier benchmark, with the store `sqlite:`.
- Token counter: `bpe.py`, the offline byte-level BPE (byte pair encoding) counter of the earlier benchmark (Qwen BPE). A count is the tokens of the tool name and the arguments, plus the tokens of the result text.
- Tasks: the 20 tasks of the earlier benchmark (`T1` to `T20`). The script `bench.py` runs each task two times on one server: with the old arguments, and with the new arguments.

The old arguments are the calls of the earlier benchmark: a `search_nodes` call for the `id`, then the tool with `id` and `shape: "names"`. The new arguments use a node reference (`qn`, `file`, `kind`) in place of the `id` lookup, and `shape: "brief"` where the task needs names and lines only. The tasks `T4`, `T8`, `T12`, and `T13` have the same arguments in both runs. Their change comes from the new answer form (`deps` as a count in `T4` and `T8`, `commits` in `T12`).

The column "1.0.1" holds the giraph counts of the earlier benchmark, at the same commit. Another engine wrote that graph, so compare the columns "old arguments" and "new arguments" only. The column shows where the binary alone changed a count.

### Results

Each cell holds the tokens and, in parentheses, the number of tool calls.

| Task | 1.0.1 | Old arguments | New arguments |
|---|---|---|---|
| T1 define | 233 | 233 (1) | 133 (1) |
| T2 callers | 1,554 | 1,514 (2) | 514 (1) |
| T3 callees | 1,019 | 1,028 (2) | 271 (1) |
| T4 outline of a big file | 15,470 | 3,527 (1) | 3,527 (1) |
| T5 impact, 3 hops, files | 473 | 732 (2) | 481 (1) |
| T6 subclasses, 1 level | 563 | 563 (2) | 233 (1) |
| T7 descendants, 3 levels | 708 | 708 (2) | 227 (1) |
| T8 imports of a file | 3,922 | 2,795 (1) | 2,795 (1) |
| T9 reverse imports | 852 | 1,152 (2) | 913 (1) |
| T10 tests that cover a function | 409 | 409 (2) | 233 (1) |
| T11 type references | 687 | 687 (2) | 269 (1) |
| T12 history of a function | 259 | 533 (1) | 533 (1) |
| T13 commit changes | 2,671 | 2,671 (1) | 2,671 (1) |
| T14 callers of a common name | 24,259 | 24,067 (3) | 5,747 (2) |
| T15 Slang callers | 741 | 741 (2) | 259 (1) |
| T16 readers of a constant | 419 | 419 (2) | 139 (1) |
| T17 substring search | 3,954 | 4,169 (1) | 1,241 (1) |
| T18 callers of a method | 542 | 589 (3) | 257 (2) |
| T19 read a function body | 339 | 170 (1) | 164 (1) |
| T20 cross-language reference | 707 | 707 (2) | 132 (1) |
| **Sum** | **59,781** | **47,414 (35)** | **20,739 (22)** |

The new arguments use 56 percent fewer tokens than the old arguments, and 13 fewer calls. The tool list (`tools/list`) costs 2,978 tokens.

### Observations

- `T4`: the outline of `renderer.py` goes from 15,470 to 3,527 tokens. The 500 dependency rows are now `{count}`.
- `T8`: the `IMPORTS` edges now carry `to_file`. The answer has no dependency rows, so it is smaller although each edge has one more key.
- `T12`: `commits` adds the subject and the date of each commit. The answer has 274 tokens more than in 1.0.1, and the agent needs no `git log` call.
- `T14`: `shape: "brief"` gives 295 unproven callers in 5,747 tokens, against 24,067 tokens for the `names` shape.
- `T18`: `qn: "_apply_camera_override"` names two methods. The first call is the tool error that lists the two candidates with their files and lines. The second call adds `file`. The sum counts both calls.
- `T19`: the task needs the last line of the span, so it keeps `shape: "names"`. The search with no `field` gives the same node.
- `T5` and `T9`: the old arguments cost more than in 1.0.1. The two graphs come from two engines, and this benchmark does not examine the difference. The new arguments remove the `id` lookup.
