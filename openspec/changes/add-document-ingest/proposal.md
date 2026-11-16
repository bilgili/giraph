## Why

giraph indexes code only. A project also keeps knowledge in documents: Markdown design notes, RST (reStructuredText) pages, PDF (Portable Document Format) papers, and images of diagrams. graphify reads these inputs with an LLM (large language model) and links their concepts to code. An agent that uses giraph cannot ask "which document explains the fold cache" or "which code does this design note describe".

The graph of giraph has one hard rule: the same source commit and the same giraph version give the same bytes. An LLM gives different output on each run. So document knowledge cannot go into the deltas, the tags, or the fold. It needs its own store.

## Order

Order 1 of 17 (most complex). This change adds a non-deterministic layer, an external extractor protocol, a new store, and a link rule between two worlds. It needs a `design.md` and a TLA+ (Temporal Logic of Actions) model of the store write and the link refresh before implementation.

## What Changes

- A new capability `document-ingest`. It keeps a document store apart from the graph repository. The graph repository and the fold do not change.
- A document is a tracked blob whose extension is in the document list: `.md`, `.mdx`, `.rst`, `.txt`, `.pdf`, `.png`, `.jpg`, `.svg`. The key of a document entry is the blob hash plus the extractor fingerprint. This is the same content-addressed rule as the embedding store.
- giraph does not call an LLM itself. The git config key `giraph.docExtractor` names an extractor command. giraph sends one JSON (JavaScript Object Notation) request per document on standard input and reads one JSON answer: a list of concepts, each with a name, a summary, a span, and the code names it mentions. giraph holds no LLM credential.
- The command `giraph docs [--rev <rev>]` extracts the documents of a commit that have no entry. The command `giraph docs --queue` drains a queue that the hooks fill, as `giraph embed --queue` does.
- A link from a concept to a code node is always unproven. giraph matches a mentioned name to nodes by the `callers` name rule. giraph computes links at query time from the current fold, so a code change never makes a stored link stale.
- Two new MCP (Model Context Protocol) tools: `doc_search` (concepts whose name or summary matches a text) and `doc_links` (the concepts that mention a node, or the nodes that a concept mentions).
- The default build has the command and the tools. No extractor command means no entries, and the tools return empty results with a `reason` field.

## Capabilities

### New Capabilities

- `document-ingest`: the document domain, the extractor protocol, the document store, the queue, and the link rule.

### Modified Capabilities

- `graph-query-server`: the tools `doc_search` and `doc_links`.
- `graph-repo-sync`: the hooks append a document queue line, as they append an embed queue line.

## Impact

- `crates/giraph/src/docs/` (new): domain filter, extractor client, store, queue drain.
- `crates/giraph/src/store/`: a document table beside the vector tables, or a separate SQLite file.
- `crates/giraph/src/serve/tools.rs`, `crates/giraph/src/serve/mod.rs`: two tools.
- `crates/giraph/src/hook.rs`: the queue line.
- `crates/giraph/src/main.rs`: the command `docs`.
- `README.md`, `docs/cli.md`, `docs/mcp-server.md`, new `docs/document-ingest.md`.

## Open questions

- Is PDF and image text conversion in giraph, or only in the extractor command? This proposal puts it in the extractor command.
- Does the watcher drain the document queue, as it drains the embed queue?

## Non-goals

- Audio and video transcription.
- Web pages and URLs (`graphify add <url>`).
- Any change to the delta format, the tags, or the engine fingerprint.
