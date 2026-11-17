## Why

giraph indexes code only. A project also keeps knowledge in documents: Markdown design notes, RST (reStructuredText) pages, PDF (Portable Document Format) papers, and images of diagrams. graphify reads these inputs with an LLM (large language model) and links their concepts to code. An agent that uses giraph cannot ask "which document explains the fold cache" or "which code does this design note describe".

The graph of giraph has one hard rule: the same source commit and the same giraph version give the same bytes. An LLM gives different output on each run. So document knowledge cannot go into the deltas, the tags, or the fold. It needs its own store.

## Order

Order 1 of 17 (most complex). This change adds a non-deterministic layer, an external extractor protocol, a new store, and a link rule between two worlds. It needs a `design.md` and a TLA+ (Temporal Logic of Actions) model of the store write and the link refresh before implementation.

## What Changes

- A new capability `document-ingest`. It keeps a document store apart from the graph repository. The graph repository and the fold do not change.
- A document is a tracked blob whose extension is in the document list: `.md`, `.markdown`, `.mdx`, `.rst`, `.txt`, `.pdf`, `.png`, `.jpg`, `.jpeg`, `.svg`. The key of a document entry is the blob hash plus the extractor fingerprint. This is the same content-addressed rule as the embedding store.
- giraph does not call an LLM itself. The git config key `giraph.docExtractor` names an extractor command. giraph sends one JSON (JavaScript Object Notation) request per document on standard input and reads one JSON answer: a list of concepts, each with a name, a summary, a span, and the code names it mentions. giraph holds no LLM credential.
- The command `giraph docs [--rev <rev>]` extracts the documents of a commit that have no entry. The command `giraph docs --queue` drains a queue that the hooks and the watcher fill, as `giraph embed --queue` does. A queue line is a trigger: the drain extracts the documents of `HEAD`.
- A link from a concept to a code node is always unproven. giraph matches a mentioned name to nodes by the `callers` name rule. giraph computes links at query time from the current fold, so a code change never makes a stored link stale.
- Two new MCP (Model Context Protocol) tools: `doc_search` (concepts whose name or summary matches a text) and `doc_links` (the concepts that mention a node, or the nodes that a concept mentions).
- The default build has the command and the tools. No extractor command means no entries, and the tools return empty results with a `reason` field.

## Capabilities

### New Capabilities

- `document-ingest`: the document domain, the extractor protocol, the document store, the queue, and the link rule.

### Modified Capabilities

- `graph-query-server`: the tools `doc_search` and `doc_links`.
- `graph-repo-sync`: the hooks append a document trigger line, as they append an embed queue line.
- `working-tree-watcher`: the watcher drains the document queue in every build, and a watcher cycle that creates graph commits appends a trigger line.

## Impact

- `crates/giraph/src/docs/` (new): domain filter, extractor client, store, queue drain.
- `crates/giraph/src/docs/store.rs`: the document store, a directory of immutable JSON files (design D1).
- `crates/giraph/src/serve/tools.rs`, `crates/giraph/src/serve/mod.rs`: two tools.
- `crates/giraph/src/queue.rs` (moved from `embed/queue.rs`): one queue protocol for the embed queue and the document queue.
- `crates/giraph/src/hook.rs`: the queue line.
- `crates/giraph/src/watch/daemon.rs`, `crates/giraph/src/watch/mod.rs`: the document drain loop and the trigger line.
- `crates/giraph/src/platform/`: the extractor process tree and the exclusive create of temporary files.
- `crates/giraph/src/main.rs`: the command `docs`.
- `README.md`, `docs/cli.md`, `docs/mcp-server.md`, new `docs/document-ingest.md`.

## Open questions

`design.md` answers both questions:

- The extractor command converts PDF and image files (design D11). giraph sends the bytes and the media type.
- The watcher drains the document queue in every build (design D10).

## Non-goals

- Audio and video transcription.
- Web pages and URLs (`graphify add <url>`).
- Any change to the delta format, the tags, or the engine fingerprint.
