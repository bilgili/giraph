## Why

An agent in a new repository needs a map before it asks good questions. `graph_status` gives counts only. graphify writes `GRAPH_REPORT.md`: the hub nodes, the communities, the surprising connections, the ambiguous edges, and a short list of suggested questions. An agent reads one page and knows where to start.

## Order

Order 11 of 17. This change composes the outputs of other changes into one page. It is simple only after `add-hub-and-cycle-analysis` and `add-community-detection` land. Without them, the report has counts, languages, and the largest files only. No state machine, so the design review can record "no TLA+ model".

## What Changes

- A new command `giraph report [--rev <rev>] [-o <file>]` writes one Markdown page. A new MCP (Model Context Protocol) tool `graph_report` returns the same page.
- The page sections, in this order:
  1. Summary: the source commit, the node and edge counts per kind, the `CALLS` share of all `CALLS` and `USAGE` edges (not a call proof rate, because `USAGE` also holds plain references), and the languages with file counts.
  2. Hubs: the top 10 symbols by proven degree, from `add-hub-and-cycle-analysis`.
  3. Cycles: the import cycles, from `add-hub-and-cycle-analysis`.
  4. Communities: label, size, and cohesion, from `add-community-detection`.
  5. Bridges: the top 5 cross-community edges, from `add-community-detection`.
  6. Suggested questions: at most 7 questions from fixed templates over the sections above, for example "What calls `<top hub>`?" and "Why does `<file a>` import `<file b>`?".
- A section whose source change has not landed is absent. The page says which sections are absent. (Changed by `design.md` D2: the three changes land together, so each section is always present, and an empty section holds `None.`)
- The page is deterministic for the same fold and the same giraph version. Its size stays under 4,000 tokens, by the bytes-divided-by-4 rule.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-analytics`: the report page and its section rule.
- `graph-query-server`: the tool `graph_report`.

## Dependencies

- `add-hub-and-cycle-analysis` (sections 2 and 3).
- `add-community-detection` (sections 4 and 5).

## Impact

- `crates/giraph/src/report.rs` (new): the page builder.
- `crates/giraph/src/main.rs`: the command.
- `crates/giraph/src/serve/tools.rs`: the tool.
- `README.md`, `docs/cli.md`, `docs/mcp-server.md`.

## Non-goals

- Questions from an LLM (large language model).
- The MCP resource `giraph://report`. `add-http-mcp-transport` has a closed resource list. A later change can add the row (`design.md` D8).
