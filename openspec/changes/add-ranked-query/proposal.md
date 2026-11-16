## Why

An agent often starts with a question, not a name: "how does the watcher stop". `search_nodes` matches bytes exactly and is case-sensitive, so the agent must guess a name first. `semantic_search` answers questions but needs the build feature `embed`, and the release packages do not have it.

graphify answers a question in one call. It scores node names against the words of the question, takes the best nodes as seeds, walks their neighbours, and stops at a token budget. The agent gets a small subgraph, not a list of names.

## Order

Order 5 of 17. This change adds a scoring rule, a walk with a budget, and a result shape. All parts are pure functions over the existing graph reads. No state machine, so the design review can record "no TLA+ model". The scoring rule needs a benchmark to tune it.

## What Changes

- A new MCP (Model Context Protocol) tool `query` with `question`, `budget` (default 2,000 tokens, at most 8,000), `depth` (default 2), and `mode` (`bfs` or `dfs`).
- Step 1, seeds. giraph splits the question into words: lower case, split on non-letters and on camel case, without stopwords. It scores each symbol node by tiers: exact name, name prefix, qualified-name segment, substring. An IDF (inverse document frequency) weight per word lowers common words. Ties break by node id.
- Step 2, optional meaning seeds. When the build has `embed` and a vector store, giraph adds the top `semantic_search` hits as seeds.
- Step 3, walk. giraph walks proven edges from the seeds. Nodes in test paths get a lower score unless the question has the word "test".
- Step 4, budget. giraph adds nodes in score order until the estimated tokens reach `budget`. The estimate is bytes divided by 4, the rule of the benchmark.
- The result holds the seeds with their scores, the nodes, and the edges between them, in a compact shape.
- The benchmark answers the question type `semantic` with `query` when the binary has no feature `embed`. The run compares the hits with the `semantic_search` recipe.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: the tool `query`.
- `agent-benchmark`: a recipe that uses `query`.

## Impact

- `crates/giraph/src/query/ranked.rs` (new): words, scores, walk, budget.
- `crates/giraph/src/serve/tools.rs`, `crates/giraph/src/serve/mod.rs`: the tool.
- `bench/run.py`, `bench/README.md`, a new result directory.
- `README.md`, `docs/mcp-server.md`.

## Follow-up (not in this change)

Ship the feature `embed` in the release packages for Linux and macOS. That change touches `release-packaging` and the package size.

## Non-goals

- An LLM (large language model) call inside giraph.
