## Why

An agent often asks the same question in many sessions, and it often follows the same wrong lead. graphify records the result of a query (`graphify save-result` with `useful`, `dead_end`, or `corrected`) and writes a lessons file (`graphify reflect`). Later queries show the lessons next to the nodes.

## Recommendation

Defer this change. Hindsight memory and claude-mem already keep session findings on this machine, and they cover more than graph queries. Implement this change only if an agent without those tools must use giraph, for example over `add-http-mcp-transport`.

## Order

Order 12 of 17. This change adds one local append-only file, two tools, and one annotation field. The data is local to one clone and never shared, so it has no effect on determinism. Concurrent appends from two servers need one rule. The design review can record "no TLA+ model" if the append is one atomic write per line.

## What Changes

- A new MCP (Model Context Protocol) tool `record_finding` with `question`, `node_ids`, `outcome` (`useful`, `dead_end`, or `corrected`), and an optional `note`. It appends one JSON (JavaScript Object Notation) line to `<git dir>/giraph/findings.jsonl` with the source commit of the view.
- A new MCP tool `findings` with an optional `node` argument. It returns the findings that name the node, newest first. Without `node`, it returns the newest findings.
- `get_node` gets a field `findings` with the count per outcome when the count is not zero.
- A finding for a node id that the current fold does not have stays in the file and counts as stale. `findings` marks it `stale: true`.
- The file is local. `giraph push` does not send it. A user can delete it at any time.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: the tools `record_finding` and `findings`, and the `findings` field of `get_node`.

## Impact

- `crates/giraph/src/findings.rs` (new): the append and the read.
- `crates/giraph/src/serve/tools.rs`, `crates/giraph/src/serve/mod.rs`: the tools. This is the first tool that writes; it writes outside the graph repository only.
- `docs/mcp-server.md`.

## Non-goals

- A lessons file made by an LLM (large language model).
- Shared findings across clones.
