## Why

Two questions come early in a review of an unknown codebase: "which symbols does everything depend on" and "where are the dependency cycles". graphify answers the first with `god_nodes` and the second with `find_import_cycles`. giraph gives the edge counts of one node through `get_node`, but it cannot rank nodes or find cycles.

## Order

Order 14 of 17. This change adds two pure functions over one fold and two tools. A degree count and Tarjan's strongly connected components algorithm are standard and deterministic when the input order is fixed. No state machine, so the design review can record "no TLA+ model".

## What Changes

- A new MCP (Model Context Protocol) tool `hubs` with `limit` (default 10), `kinds` (the node kinds, default `Class`, `Function`, `Method`), `direction` (`in`, `out`, or `both`, default `in`), and `path` (a file prefix).
- The score of a node is its count of proven `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS` edges in the chosen direction. Ties break by node id. `USAGE` edges do not count, because they are not proven. Both ends of a proven `IMPORTS` edge are `Module` nodes, so `IMPORTS` counts only when `kinds` includes `Module`.
- A new MCP tool `cycles` with `level` (`file` or `symbol`, default `file`) and `limit`.
  - `file` level: a graph of files with an edge from file `a` to file `b` when `a` has a resolved `IMPORTS` edge to a node in `b`.
  - `symbol` level: proven `CALLS` edges between symbols.
  - The tool runs Tarjan's algorithm over the nodes in id order and returns each strongly connected component of two or more members, largest first.
- Both functions live in one module `graph::analysis`. `add-orientation-report` reuses them.

## Capabilities

### New Capabilities

- `graph-analytics`: the hub score and the cycle rule.

### Modified Capabilities

- `graph-query-server`: the tools `hubs` and `cycles`.

## Impact

- `crates/giraph/src/graph/analysis.rs` (new): degree ranking and Tarjan's algorithm.
- `crates/giraph/src/serve/tools.rs`, `crates/giraph/src/serve/mod.rs`: two tools.
- `README.md`, `docs/mcp-server.md`.

## Non-goals

- Betweenness or PageRank scores. They cost more and add little over degree for a first map.
