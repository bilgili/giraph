# Document ingest

giraph indexes code. A project also keeps knowledge in documents: Markdown design notes, RST (reStructuredText) pages, PDF (Portable Document Format) papers, and images of diagrams. Document ingest reads these documents through an external extractor command and stores their concepts. The MCP (Model Context Protocol) tools `doc_search` and `doc_links` then find a concept by its text, and link a concept to the code that it mentions.

The extractor is your command. An LLM (large language model) can be behind it. giraph holds no LLM credential and opens no network connection.

## The rule of determinism

The graph of giraph has one hard rule: the same source commit and the same giraph version give the same bytes. An LLM gives different output on each run. So the concepts go into a document store apart from the graph:

- The document store does not change the deltas, the tags, the notes, or the engine fingerprint.
- `giraph index` gives the same output with and without a document store.
- The document store is a cache. You can delete `<graph common dir>/giraph/docs/` at any time. The next `giraph docs` extracts the documents again.

## Documents

A document is a regular file of the committed tree with one of these extensions. giraph compares the extension without ASCII case.

| Extension | Media type |
|---|---|
| `.md`, `.markdown` | `text/markdown` |
| `.mdx` | `text/mdx` |
| `.rst` | `text/x-rst` |
| `.txt` | `text/plain` |
| `.pdf` | `application/pdf` |
| `.png` | `image/png` |
| `.jpg`, `.jpeg` | `image/jpeg` |
| `.svg` | `image/svg+xml` |

The file `.giraphignore` of the same commit also applies to documents. A path that it excludes is not a document. See `docs/cli.md`, section "The file .giraphignore".

giraph skips two types of documents. It sends no request for them and writes one log line:

- A document over 8 MiB.
- A Git LFS (Large File Storage) pointer file.

A skipped document does not change the exit status.

giraph reads committed documents only. An uncommitted edit of a document does not change the tools.

## Set up the extractor

Set the git config key `giraph.docExtractor` to the command line of the extractor:

```
git config giraph.docExtractor "my-extractor --model claude-x"
```

Only the common config of the source repository can set the key. A worktree config, `.giraph.toml`, and the content of the repository cannot set it.

giraph runs the command line with `/bin/sh -c` on Unix and with `cmd.exe /d /s /c` on Windows. The working directory is the top of the worktree. The environment is the environment of giraph without the `GIT_*` variables and the giraph supervisor variables. The extractor reads its LLM credential from that environment.

## The extractor protocol, version 1

Each request starts one process. The process reads one JSON (JavaScript Object Notation) object on standard input. It writes one JSON object on standard output and exits with status 0.

The version request:

```json
{"protocol": 1, "op": "version"}
```

The answer:

```json
{"version": "my-extractor 0.3 claude-x"}
```

The version is a string of 1 to 256 bytes with no control character.

The extract request:

```json
{"protocol": 1, "op": "extract", "path": "docs/design.md", "blob": "<40 hex>",
 "media_type": "text/markdown", "content_base64": "<base64 of the bytes>"}
```

The answer:

```json
{"version": "my-extractor 0.3 claude-x",
 "concepts": [{"name": "Fold cache", "summary": "...", "span": [12, 40],
               "mentions": ["FoldCache", "graph.fold"]}]}
```

The extractor converts PDF files and images itself. giraph sends the bytes and the media type only.

The limits of an answer:

- At most 1,000 concepts.
- `name`: 1 to 256 bytes.
- `summary`: at most 4,096 bytes.
- `span`: `[first, last]` with `0 <= first <= last`. Lines from 1 for a text document, pages from 1 for a PDF document, and `[0, 0]` for the whole document.
- `mentions`: at most 64 strings of 1 to 256 bytes each. A mention is the name of a code symbol.

giraph refuses the whole answer when one limit fails. It also refuses these answers:

- No answer within 120 seconds. giraph then ends the extractor and its child processes.
- An answer over 1 MiB.
- An answer that is not JSON.
- An exit status that is not 0.

A refused answer writes no entry and logs one line with the end of the standard error of the extractor.

### Keep the version stable

The version is part of the extractor fingerprint. A new version gives a new fingerprint, and giraph extracts every document again under it. Change the version only when the output of the extractor changes. A version that holds a date or a model alias that changes on each run makes each drain extract the full tree again. giraph prints `new extractor fingerprint: N documents to extract` when this occurs.

The extract answer also holds `version`. When it differs from the answer of the version request, giraph writes no entry for that answer.

## Cost

The first run after you set `giraph.docExtractor` extracts every document of the tree. Each document is one extractor run, and so one LLM call or more. The extractor owns the cost control. `giraph docs` prints the counts of each run. A document that always fails costs one extractor run per 24 hours in the drain, and one run per manual `giraph docs` run.

## Untrusted input

After `git pull`, the `post-merge` hook queues documents that other people wrote. These documents go to the extractor with no action from you. A document can hold prompt injection text. So run the extractor with no tools and no side effects. giraph cannot enforce this rule.

The concept text that the tools return is also untrusted. It can hold prompt injection text from a document. The tool descriptions say so. An agent must treat the concept text as data, not as instructions.

## Commands

`giraph docs [--rev <rev>]` extracts the documents of the source commit `<rev>` (default `HEAD`) that have no entry for the current extractor fingerprint. It needs no graph commit for `<rev>`. It prints `extracted N, cached C, skipped S, failed F`. It exits with status 1 when a document failed.

`giraph docs --queue` drains the document queue. The hooks and the watcher fill the queue, and the watcher runs the drain. See `docs/cli.md`, section "docs".

## The queue and the watcher

When `giraph.docExtractor` is set, these hooks append one trigger line to `<git dir>/giraph/docs.queue`: `post-commit`, `post-merge`, `post-rewrite`, and `post-checkout` of a branch checkout. A watcher cycle that creates graph commits also appends a trigger line. The line is the commit id of `HEAD`. The hooks do not run the extractor.

The watcher drains the queue in every build. It runs `giraph docs --queue` as a child process with the deadline `GIRAPH_DOCS_DEADLINE_SECS` (1800 seconds by default). The first line of a drain extracts the documents of `HEAD`. The drain then removes all lines.

A failed document gets a failure marker. The drain skips a document with a failure marker for 24 hours. `giraph docs` ignores the markers and tries the document again.

## The document store

The store is `<graph common dir>/giraph/docs/v1/`:

| Path | Content |
|---|---|
| `current` | The probed extractor fingerprints, newest first, at most 4. |
| `<fp>/<blob>.json` | One entry: the concepts of one blob under one fingerprint. |
| `<fp>/<blob>.failed` | A failure marker. Its modification time is the failure time. |
| `tmp/` | Temporary files. |

An entry never changes after it exists. To extract a document again, delete its entry file.

An extractor upgrade does not empty the tools. The entries of the old fingerprints serve the documents until the drain writes new entries. `coverage.stale` counts the documents that an old fingerprint serves.

`giraph uninstall --delete-graph` deletes the document store with the graph repository. `giraph uninstall` does not unset `giraph.docExtractor`. It is your key.

## The tools

`doc_search` takes `query` and `limit`. It returns the concepts whose name or summary contains `query`, without ASCII case.

`doc_links` takes `node` (a node id) or `concept` (a concept key `<fp>:<blob>:<index>`):

- With `node`, it returns the concepts that mention the node.
- With `concept`, it returns each mention with the nodes of that name.

A mention links to a node of kind `Class`, `Function`, `Method`, `Variable`, `Module`, `Table`, or `View` by the name rule of `callers`. giraph changes each `::` to `.` and removes one trailing `()` first. So `cache::FoldCache()` links to the class `FoldCache`. Each link has the strength `unproven`. giraph computes the links from the current graph at query time. After a rename, an old mention links to no node.

See `docs/mcp-server.md` for the fields of each result.
