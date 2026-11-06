## Why

giraph 0.8.0 adds `TYPE_REF` edges: an edge from a function, method, field, or type to each type that its signature names. The agent benchmark has no question that this edge answers, so a run cannot show what the edge adds. The most common question that it answers is "which functions take or return type X". An agent asks it before it changes a type.

## What Changes

- Add the question type `typeref` to the harness: "Which functions take or return type T?". The key is the set of function and method names whose signature names `T`, including generic bounds such as `S: T`.
- Add three questions to `bench/questions/giraph.jsonl`: `FoldCache` (a struct, 6 functions), `IndexStore` (a trait, 12 functions that name it in a signature or a generic bound; functions that take a concrete implementor are not in the key), and `Group` (a struct, 2 functions). The corpus grows from 46 to 49 questions.
- Add one recipe per backend:
  - git: `git grep -n -w -p T`. The `-p` flag prints the function header above each match, so a parameter on its own line still names its function.
  - GitNexus: `impact` upstream of `T`, the same tool as its `impact` questions. GitNexus has no edge for a type use, so the run records what this recipe returns.
  - giraph: `search_nodes` for `T`, then `impact` with `kinds: ["TYPE_REF"]`, `include_unproven: true`, `depth: 1`.
- Update `bench/README.md` with the new row of the recipe table.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-benchmark`: one more question type and its recipes.

## Impact

- `bench/run.py`, `bench/questions/giraph.jsonl`, `bench/README.md`. No Rust code changes.
- Earlier result directories stay as they are. They have 46 rows per backend; runs after this change have 49.
