## Context

The harness compares three sources of answers for one agent task: answer a question about a git repository. The three sources differ in what they index. Bare git indexes bytes and commits. GitNexus indexes the symbols and calls of one checkout. giraph indexes the symbols, calls, and deps of every commit, plus an embedding store. A fair comparison needs the same questions, the same corpus commit, a fixed recipe for each backend, and one scorer.

No TLA+ model: the harness is a sequential script with no concurrent state and no protocol of its own. It only calls the MCP protocol that `graph-query-server` already specifies and models.

## Goals / Non-Goals

Goals:

- Measure the cost of an answer: calls, input bytes and tokens, output bytes and tokens, wall time.
- Measure the quality of an answer: hit, recall, and precision against an answer key.
- Separate the setup cost (index build, graph build, embeddings) from the query cost.
- Run on any git repository from one command. The corpus is a data file.
- Give every history question a giraph recipe, because the per-commit graph is the feature to test.

Non-goals:

- Drive a real language model. The harness records what an agent would read, not what a model would say.
- Count tokens exactly. `tiktoken` is used when it is installed; else the count is bytes divided by four, and the report names the method.
- Compare the remote GitNexus server. The harness runs the local `gitnexus` binary, so the setup cost is measured on the same machine.

## Decisions

### D1. One owner per concern, one file

`bench/run.py` holds six owners: the recorder (`Session`, `Call`), the MCP client (`McpClient`), the memory guard (`guarded`), the three backends (`GitBackend`, `GitnexusBackend`, `GiraphBackend`), the scorer (`score`), and the driver (`main`). A backend owns only its recipes and its setup. The scorer never knows which backend made the text. The driver owns the HEAD of the corpus: it checks after every row that the corpus still points at the benchmarked commit, and stops the run when it does not.

Alternative discarded: one module per backend. The backends share no code except the recorder, so a package adds files and no clarity.

### D2. A recipe is a fixed function of the question type and its arguments

Each backend has one recipe per question type. A recipe is the sequence of calls a careful agent would make with that tool, with no judgement in the loop. Where a tool needs a node id before a query (`callers`, `impact` in giraph), the recipe makes the lookup call and counts it. Where a backend has no way to answer a type, the recipe raises `Unsupported`, and the row records `supported: false` with the reason. GitNexus has no history tools, so the six history types are unsupported for it. That is a result, not a gap in the harness.

Alternative discarded: let the harness pick the best tool per question. That measures the harness, not the backend.

### D3. The giraph history recipes read the graph repository with git

`giraph mcp` answers for the checked-out commit only. The history is in the graph repository: one delta file `deltas/<source sha>.jsonl` in the tree of the graph commit of that source commit, and one tag `src/<sha>` for each commit. The tree of one graph commit does not hold the deltas of all earlier commits, so a grep over the history is one shell call over every tree: `git rev-list --all | xargs -n 2000 git grep -l -F <text> | sed 's/^[0-9a-f]*://' | sort -u`. The revs come last, so the call has no pathspec; a graph tree holds nothing but `deltas/`. A merge commit gets a delta against its first parent, so it repeats the changes of the merged branch; the recipes that sort the shas pass `--no-merges` to `git log`. A delta line `add_node` carries the qualified name and the file of the node, so a grep for `"qn":"<qn>"` lists the deltas that added or re-added that node. `remove_node` and `RENAMED_FROM` carry ids only, so the removal and rename recipes first grep an `add_node` line to get the id. The recipe for the first implementation sorts the shas it found by commit date in the source repository (`git log --no-walk=sorted --reverse`), because the graph commits of merged branches are not in source order. The recipe for a question at an old commit checks out that commit in the corpus clone, and the `post-checkout` hook moves the graph; the recipe then asks the MCP server. This recipe runs only when the corpus is a clone.

A delta re-adds a node when any field of its record changes, and the record holds the line span. So a commit that shifts the lines of a file re-adds every node below the shift. The grep for a qualified name therefore lists more commits than the ones that changed the body of that node. The body hash in the same line tells them apart, but the recipe does not use it; the precision column shows the cost.

### D3a. Every commit gets a tag, not only the first-parent chain

`giraph backfill --since <root>` tags the first-parent chain of `HEAD`. In a merge-heavy history that is a small part of the commits (18 of 195 in giraph). The commits on the merged branches have no delta, so a history question about them finds only the merge commit. The harness tags the rest with the tool giraph already has: it checks out each untagged commit in topological order, and the `post-checkout` hook writes the delta against the nearest tagged ancestor, which is the parent in that order. The time of this loop is a setup cost (`tag_rest_s`), reported apart.

Alternative discarded: a `giraph backfill --all` flag. It is the right tool, but it is a giraph change, not a harness change. A later change can add it; the harness then calls it instead of the loop.

### D3b. A memory guard around every setup step

`giraph embed` of version 0.3.0 with the default model (`jinaai/jina-embeddings-v2-base-code`, 2048 tokens) and a batch of 32 texts needed more than 20 GB of attention buffers, and once took the desktop down. The harness runs each setup step under a guard that reads the RSS of the step and its descendants twice a second and kills the whole tree above `--max-rss-gb` (12 by default). `setup.json` records the peak RSS of each step. The sum counts shared pages more than once, and the guard can miss a burst faster than half a second; it is a safety net, not a measurement of the exact peak.

The giraph change `embed-memory-budget` (released as 0.4.0) gives `giraph embed` a memory budget (`--max-memory`, default 8 GiB), a token limit (default 1536), and fp16 as the default precision. The benchmark runs that version, so the guard is a safety net only.

### D4. The scorer extracts candidates and compares them with the key

The key of a question has a kind: `path`, `sha`, or `symbol`. The scorer extracts all candidates of that kind from the concatenated output with one regular expression per kind. Recall is the share of key items that a candidate matches. Precision is the share of candidates that match a key item; it says how much noise the agent reads. For `symbol` keys the identifier set is too dense, so the scorer reports no precision. `match: all` needs every key item for a hit; `match: any` needs one.

A sha candidate is 7 to 12 hex characters or exactly 40, so the 32-character node ids of giraph do not count as shas. A path candidate has at least one slash and an extension. The absolute path of the corpus is removed from the text first.

Three rules keep a hit honest. A call that only feeds the next call (`search_nodes` for an id, `git rev-parse`, a grep for ids) is a lookup: it counts in the cost, and its output is not scored, so the definition file in a lookup answer does not make a hit. A question with one answer (`first`, `removed`) has `rank: 1`: the key must be the first distinct candidate; search has `rank: 5`. A question at an old commit has `absent` keys: files that call the symbol at HEAD but not at that commit; an answer that names one is a miss. The `semantic` recipe of git takes its words from the question text (every word of four letters or more that is not a stopword), not from a hand-picked list.

### D5. Setup is paid once and reported apart from queries

`setup.json` records, per backend, the setup time of each step, the size on disk, and the tokens of the tool schema that an MCP client loads once per session. For giraph, the first `graph_status` call folds the delta chain into the index store; the harness makes that call during setup, so no question pays for it.

### D6. The corpus is a clone, never the source repository

The harness clones the repository into a work directory with `git clone --no-local`, so `giraph init` installs its hooks and `gitnexus analyze` writes its `.gitnexus` in the clone. The flag `--no-clone` runs in place for a repository that already has both, and the at-rev recipe is then unsupported.

## Risks / Trade-offs

- The bytes/4 token method under-counts code tokens for some tokenizers. The report names the method; `pip install tiktoken` makes the count exact for `cl100k_base`.
- The git recipes are one person's choice of commands. Another agent would type other commands. The recipes are in one table in `run.py`, so a reader can judge or change them.
- A `match: all` key with a wide net (callers, members) makes a miss out of one missing item. Recall shows how close the miss was.
- giraph has few proven `CALLS` edges for Rust; its callers come from `USAGE` edges with `include_unproven`. The report says so.

## Migration Plan

None. The change adds files only.

## Open Questions

- Should the corpus grow to a second repository in another language (Python or TypeScript), where giraph has proven `CALLS` edges? A later change can add `bench/questions/<repo>.jsonl` without touching the harness.
