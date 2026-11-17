## Why

An agent often asks "how does `main` reach `write_delta`". With `callees`, it must walk one level per call and guess the branch. graphify has `shortest_path` and `graphify path A B`, which return the hops between two nodes and the weakest edge on the way.

## Order

Order 16 of 17. This change is one breadth-first search over the existing primitive reads of `GraphRead`, with a deterministic tie rule. One tool. No state machine, so the design review can record "no TLA+ model".

## What Changes

- A new MCP (Model Context Protocol) tool `path` with `from` and `to` (node ids), `kinds` (default `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS`), `directed` (default true), `include_unproven` (default false), and `max_hops` (default 6, at most 8).
- The tool runs a breadth-first search from `from`. It visits neighbours in node id order, so the same graph always gives the same path. With `include_unproven`, it also follows `USAGE` edges by the name rule of `callers`.
- The result is the list of hops, each `{from, to, kind, strength}`, plus `weakest` (`proven` or `unproven`) and `length`. No path within `max_hops` gives an empty list and `found: false`.
- The tool visits at most 10,000 nodes. A search that reaches the limit sets `truncated` true.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: the tool `path`.

## Impact

- `crates/giraph/src/query/path.rs` (new): the search.
- `crates/giraph/src/serve/tools.rs`, `crates/giraph/src/serve/mod.rs`: the tool.
- `README.md`, `docs/mcp-server.md`.

## Non-goals

- All paths, or the k shortest paths.
