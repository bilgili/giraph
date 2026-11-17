## Why

The reason for a piece of code is often in a comment next to it: `// SAFETY: ...`, `# WHY: ...`, `// NOTE: ...`, or a reference such as `ADR-0007`. giraph drops all comments, so an agent cannot ask "why is this lock global". graphify makes such comments first-class rationale nodes and links them to the code.

Markdown files are in the tree domain of giraph, but `docs/port-status.md` records that no heading becomes a node: upstream labels a heading `Section`, and giraph has no such kind. graphify has section nodes and a `get_section` tool that returns the text of one heading.

## Order

Order 10 of 17. This change adds two node kinds and one edge kind (a persisted-format change, like `add-schema-and-package-nodes`), a comment scan per language, and one tool that reads a blob. No state machine, so the design review can record "no TLA+ model". The format change needs an Opus review.

## What Changes

- A new node kind `Section`. The Markdown and RST (reStructuredText) rows emit one `Section` node per heading. Its qualified name is the heading path, for example `Install.With uv`. A section `CONTAINS` its sub-sections.
- A new node kind `Note` and a new edge kind `ANNOTATES`. The engine scans the comments of each file for the markers `NOTE:`, `WHY:`, `SAFETY:`, `HACK:`, and `ADR-<digits>`. Each hit gives one `Note` node with the marker as its name. The `ANNOTATES` edge goes to the definition directly below the comment, or else to the innermost definition that holds the comment (`design.md` D5).
- The node stores the span only, not the text. The text stays in the blob.
- A new MCP (Model Context Protocol) tool `get_text` with `id` and `max_chars` (default 8,000). It reads the blob of the node file at the source commit of the view and returns the lines of the span. It works for every node kind, not only for sections and notes.
- The engine fingerprint changes.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: the `Section` kind, the `Note` kind, the `ANNOTATES` edge, and the marker rule.
- `graph-query-server`: the tool `get_text`.

## Impact

- `crates/giraph/src/graph/model.rs`, `crates/giraph/src/graph/codec.rs`: the kinds.
- `crates/gg-extract/src/lang/markdown.rs`, `crates/gg-extract/src/lang/rst.rs`: sections.
- `crates/gg-extract/src/notes.rs` (new): the comment scan over the comment nodes of each grammar.
- `crates/giraph/src/serve/tools.rs`: `get_text`, which reads a blob through `repo::read`.
- Both store backends and the conformance suite.
- `docs/port-status.md`, `README.md`, `docs/mcp-server.md`.

## Open questions

- Is `TODO:` a rationale? It is common and can make many nodes. Decided in `design.md` D4: no, the engine drops it.

## Non-goals

- An LLM (large language model) summary of a comment.
