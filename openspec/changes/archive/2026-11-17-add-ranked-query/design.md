## Context

`serve/mod.rs` owns `Server::call` and `Server::call_once`. `call_once` resolves the view, advances the slot, applies the working overlay, and passes the tool to `serve/tools.rs`. `tools.rs` owns the schemas, the argument readers, and the result shapes. `query/mod.rs` owns the graph semantics, generic over `GraphRead` (`read.rs`).

`GraphRead::find_nodes` matches bytes exactly and is case-sensitive. A `Substring` match on `Field::Any` reads `qn`. The SQLite store runs `instr(qn, ?)`, so each substring read is one scan of the node table. `counts()` gives the node count of the view.

`semantic_search` lives in `serve/semantic.rs` and exists only with the build feature `embed` and a vector URL. `tools::call` has no access to it.

The benchmark (`bench/run.py`) answers the question type `semantic` for giraph with the shell call `giraph search <text> --k 5`. That call needs the feature `embed` and a vector store. The MCP server lists `semantic_search` in `tools/list` only when both exist.

This change is the first of five changes in one group: `add-ranked-query`, `add-branch-impact-tool`, `add-work-memory`, `add-shortest-path-tool`, and `add-cli-queries`. The section "Composition" lists the shared code.

## Goals / Non-Goals

**Goals:**
- One call answers a question in plain words with a small subgraph.
- The result fits a token budget that the client sets.
- The same question at the same view gives byte-identical results on every platform.
- The tool works in the release binary, which has no feature `embed`.

**Non-Goals:**
- An LLM (large language model) call inside giraph.
- A new primitive read in `GraphRead`. The tool uses the existing reads only.
- Fuzzy matching (edit distance) or stemming.
- A change of `search_nodes`.

## Decisions

### D1. Ownership and seams

| Behaviour | Owner | Seam |
|---|---|---|
| Word split, stopwords, tiers, IDF (inverse document frequency), test-path rule, walk, budget fill | `query/ranked.rs` (new) | `ranked::run(r: &mut impl GraphRead, ask: &Ask, extra: &[NodeId]) -> Result<Ranked>` |
| Schema, argument parse, JSON shape | `serve/tools.rs` | `tools::query_tool(r, args, extra)`; `tools::call` sends `"query"` there with `extra = []` |
| Meaning seeds (feature `embed`) | `serve/mod.rs` (`call_once`) | It calls `semantic::Tool::call` first, takes the node ids of the hits, and passes them as `extra` |
| Benchmark recipe | `bench/run.py` | The giraph backend picks the recipe from the build of the binary |

`ranked.rs` does no IO and knows no JSON. `Ranked` holds the seeds with their scores, the selected nodes in selection order, the selected edges, and `truncated`.

Discarded: a ranked mode inside `search_nodes`. That tool has a page shape and a byte-exact contract. Its clients rely on both.

### D2. Word split

The tool splits `question` into words with these rules, in this order:

1. Split on each character that is not alphanumeric (`char::is_alphanumeric`).
2. Split each part at a camel-case boundary: a lower-case letter or digit before an upper-case letter (`stopNow` gives `stop`, `Now`). Split also before the last upper-case letter of an upper-case run that a lower-case letter follows (`HTTPServer` gives `HTTP`, `Server`).
3. Lower-case each word with `str::to_lowercase`.
4. Drop each word with fewer than 2 characters, and each stopword (D3).
5. Drop a repeated word. Keep the first 8 words (`MAX_WORDS`).

A question with no word after step 5 is a tool error: `question has no search words`.

The same function splits the name and each `.` segment of the qualified name (QN) of a node. Thus a word and a name part compare by the same rule.

The spec said "split on non-letters". A digit stays part of a word (`utf8`, `v2`), so the spec now says "non-alphanumeric".

### D3. Stopwords

`ranked.rs` holds one sorted constant list of English function words: `a`, `about`, `an`, `and`, `are`, `as`, `at`, `be`, `by`, `can`, `do`, `does`, `for`, `from`, `how`, `i`, `if`, `in`, `into`, `is`, `it`, `its`, `me`, `my`, `of`, `on`, `or`, `our`, `show`, `that`, `the`, `their`, `then`, `there`, `this`, `to`, `up`, `was`, `we`, `what`, `when`, `where`, `which`, `who`, `why`, `will`, `with`, `you`. The list has no code word, such as `get`, `set`, `new`, `run`, `test`, or `file`. The IDF weight (D5) lowers a common code word.

### D4. Candidates and tiers

The symbol kinds are `Function`, `Method`, `Class`, and `Variable`. `File`, `Folder`, and `Module` nodes are never seeds. They can come in through the walk.

For each word `w`, the tool reads candidates with `find_nodes`: `field` `Any`, `mode` `Substring`, the symbol kinds, `exclude_langs` the data rows (`query::data_rows`), and `limit` `CAND_MAX + 1` (`CAND_MAX` = 2,000). It runs one read for each case variant of `w`: `w`, `w` with an upper-case first letter, and `w` in upper case, without repeats. The union of the reads by node id is the candidate set of `w`. A read that returns more than `CAND_MAX` nodes sets `truncated`. Such a word is a cut word (D5).

The seed kinds stay these four kinds. A later change that adds a node kind (for example `Table` or `Section`) decides in its own design whether that kind is a seed kind, and names `query` in its Impact section.

Discarded: one read of every symbol node, then a match in memory. On a large fold that read decodes every node row on each call. Measure it against the variant reads if the variant reads are slow (Risks).

The tier of a node `n` for a word `w` is the best of these that holds. The comparison is on lower-case text.

| Tier | Weight | Rule |
|---|---|---|
| exact name | 8 | the lower-case `name` of `n` equals `w` |
| name prefix | 4 | the lower-case `name` of `n` starts with `w` |
| qualified-name segment | 2 | `w` is a word (D2) of a `.` segment of the QN of `n` |
| substring | 1 | the lower-case QN of `n` contains `w` |

A word part of a name, such as `delta` in `write_delta`, is a QN segment word, because the last QN segment holds the name.

### D5. IDF weight and the score

`N` is `counts().nodes`. `df(w)` is the size of the candidate set of `w`. The weight is an integer:

`idf(w) = ilog2((N + 1) / (df(w) + 1)) + 1`

For a cut word (D4), `df(w)` is capped near `3 × (CAND_MAX + 1)`, so the formula gives a weight that is too high. Thus a cut word gets `idf(w) = 1`, the minimum. A common word then cannot outrank a rare word.

The raw score of `n` is the sum over the words of `weight(tier) × idf(w)`. A word that reaches no tier adds 0.

The test-path rule (D7) is one halving rule. The function `test_half(n, s)` gives `max(1, s / 2)` when `n` is in a test path and no word of the question is `test` or `tests`. It gives `s` otherwise. The score of a seed candidate is `test_half(n, raw)` when `raw` is above 0. D6 uses the same function. No other factor applies.

All arithmetic is on `u64`. Thus the scores are the same bytes on every platform. Discarded: floating-point IDF with `ln`. The last bits of `ln` can differ between math libraries, and the score is part of the output.

The seeds are the `SEED_MAX` (5) nodes with the highest score above 0, by score (high first), then node id. With `extra` ids (D8), the tool adds each extra id that is not a seed yet, in the order of `extra`, up to 3 more seeds. An extra seed gets the score of the lowest lexical seed, or 1 when no lexical seed exists.

### D6. Walk

The walk starts at the seeds and goes to `depth` steps. `depth` defaults to 2 and is clamped to `1..=DEPTH_MAX` (8).

The walk kinds are `CALLS`, `READS`, `INHERITS`, and `IMPLEMENTS`, in both directions, to node targets only. These are the edges whose target the extractor resolved. `USAGE` (unproven) and `TYPE_REF` (name-only) are not walked. `IMPORTS` and `CONTAINS` are not walked, because one file node then reaches every node of the files that it imports.

Each level runs two reads: `edges_from(frontier, kinds, WALK_EDGES + 1)` and `edges_to(frontier targets, kinds, WALK_EDGES + 1)`, with `WALK_EDGES` = 2,000. The reads cut in the canonical edge order, so the cut is deterministic. A cut sets `truncated`. The walk reaches at most `WALK_NODES` (500) nodes, seeds included. More sets `truncated`.

A walked node `n` gets the score `test_half(n, max(1, max(score(p)) / 2))`, over the nodes `p` of the level before that reach it. `test_half` is the function of D5. Thus each walk step halves the score, and a test path halves it once more. The score is at least 1.

The parent of a walked node is the node `p` of the level before with the highest score, then the lowest node id. The parents form the BFS parent forest. Each walked node has one parent and one depth. D9 `dfs` uses this forest.

### D7. Test-path rule

A node is in a test path when its `file` has a `/` segment equal to `test`, `tests`, `testing`, `testdata`, `__tests__`, `spec`, or `specs`. A node is in a test path also when the file stem (the name without the last extension) starts with `test_` or ends with `_test`, `.test`, `_spec`, `.spec`, `Test`, or `Tests`. The rule reads the path only.

### D8. Meaning seeds

With the feature `embed`, `call_once` handles the name `query` before it calls `tools`. When `self.semantic` is set, it calls the semantic tool with `text` = `question` and `k` = 3 over the same overlay. It takes the `node.id` of each hit as `extra`. `call_once` computes the working delta of the semantic tool (`applied`) only for the name `semantic_search` today. This change extends that condition to the name `query`. Thus the meaning seeds and the lexical seeds see the same working delta.

When add-multi-repo-graph lands, `query` becomes an `on_view` closure, and the `applied` condition moves with it. A semantic error does not fail `query`: the server logs it and sends `extra = []`. Without `embed`, `extra` is always empty.

Cost (pre-merge review): `call_once` parses the arguments with `tools::query_ask` before the semantic step. A bad argument or a question with no search words then costs no semantic call. `call_once` calls the semantic tool only when `semantic::Tool::ready` is true, that is, when the model and the vector store are loaded. Otherwise it calls `Tool::warm` and sends `extra = []`. `warm` starts one background load and returns at once. Thus `query` never waits for the model load (up to 8 GB) or for a retry of a cold vector store. Trade-off: the first `query` calls of a session have no meaning seeds. Discarded: a `tokio::time::timeout` around the semantic step. A cancel can drop a `sqlx` read of the overlay transaction mid-statement, and `ranked::run` then reads the same transaction. A vector store that fails after a load still costs one pool acquire timeout (5 s) per call, inside the 60 s deadline.

With meaning seeds, the result also depends on the vector store and on the model load. The determinism rule of D11 holds only for a build without `embed`, or for an unchanged vector store with a loaded model.

### D9. Order and budget

`budget` defaults to 2,000 tokens and is clamped to `1..=8000`. The byte budget is `4 × budget`.

The candidate order is this:

1. The seeds, by score (high first), then node id.
2. With `mode` `bfs` (default): the walked nodes by depth (low first), then score (high first), then node id.
3. With `mode` `dfs`: the walked nodes in the pre-order of the BFS parent forest (D6), from each seed in seed order. The children of a node are the walked nodes whose parent it is. They come by score (high first), then node id. Thus `bfs` and `dfs` select the same node set, and each node appears once, at its BFS depth. Only the order differs.

After the walk, one `edges_from(candidates, walk kinds, None)` read gives the walk-kind edges of the candidates. The read has no limit. The tool keeps only the edges whose target is a candidate. The tool then adds the candidates in candidate order. Each candidate costs the bytes of its node item plus 1, and the bytes of each new edge item to a node that it already added (the candidate itself included, for a self-edge), plus 1. The tool stops at the first candidate that does not fit. It does not skip a candidate to add a smaller one later. A stop sets `truncated`.

Thus the serialized `nodes` and `edges` arrays together are at most `4 × budget` bytes plus 4 (the brackets). The tool measures each item with `serde_json::to_vec`, the serializer of the result.

### D10. Result shape

```json
{
  "seeds": [[0, 52]],
  "nodes": [{"id": "…", "name": "stop", "kind": "Method", "file": "src/watch.rs", "span": [10, 30]}],
  "edges": [[0, 3, "CALLS"]],
  "truncated": false,
  "view": {"source_head": "…", "exact": true, "working": "applied", "engine_match": true}
}
```

- `seeds` lists every seed as `[index into nodes, score]`. The fill adds the seeds first, so a seed that fits is in the head of `nodes`. A seed that the budget cut is `{id, name, score}`. Such seeds are the last items, and `truncated` is true. `seeds` is outside the byte budget. It has at most 8 items.
- Pre-merge review: the first shape `{id, name, score}` repeated the 32-character id and the name of each seed, which `nodes` already holds. The index pair removes that repeat before the shape becomes a client contract.
- `nodes` lists the selected nodes in candidate order.
- `edges` lists each selected edge as `[from index, to index, kind]`, with indexes into `nodes`, sorted by `(from, to, kind)`. An index pair costs less than two 32-character ids.
- `nodes` and `edges` are plain arrays and not `{items, truncated}` pages. Thus `tools::cap` never cuts them, and no index points past the list. The byte budget is far below `MAX_RESULT`.

### D11. Determinism

Every read that cuts uses the canonical order of `read.rs`. Every sort ends with the node id. The scores are integers. The stopword list and the test-path rule are constants. Thus the same question at the same view gives byte-identical results.

### D12. Errors

| Case | Result |
|---|---|
| `question` is absent or not a string | tool error `missing argument question` or `question must be a string` |
| no word after the split | tool error `question has no search words` |
| `mode` is not `bfs` or `dfs` | tool error `mode must be bfs or dfs: <v>` |
| no node scores above 0 | `seeds`, `nodes`, and `edges` are empty; `truncated` is false; no error |
| a read fails | the read error, as for every tool |

### D13. Fingerprint and persisted formats

The change reads the graph only. It changes no extraction output, no delta format, and no store schema. The engine fingerprint does not change.

### D14. Benchmark recipe

The giraph backend in `bench/run.py` sets `has_embed` from the MCP tool list: `has_embed` is true when `self.client.tools` holds `semantic_search`. The server lists that tool only with the feature `embed` and a vector store, which the `giraph search` recipe also needs. Discarded: a match on the log text `embedding support not built`. A log text is not a contract. Without `embed`, the recipe of the question type `semantic` is one MCP call: `query` with `question` set to `a["text"]`. With `embed`, the recipe stays the `giraph search` shell call. The spec said "the `semantic_search` call". The current recipe is the shell call, so the spec now names it.

Task 4.2 runs the benchmark without `embed` and compares the hits of `query` with the hits of the `giraph search` recipe of the last result directory with `embed`. `findings.md` records the hit rate and the tokens per question. Tune `SEED_MAX`, the tier weights, and `CAND_MAX` from that run only. Record each changed constant in `findings.md`.

### D15. Test plan

Unit tests in `query/ranked.rs`, over `&Graph`:

- The word split: `"how does the Watcher stop"`, `HTTPServer`, `write_delta`, `utf8Decode`, a question of stopwords only.
- The tiers: one node for each tier, and the best tier wins.
- The IDF weight: a rare word outweighs a common word.
- Ties: two nodes with the same score come by node id.
- The test path: `src/watch.rs` and `tests/watch.rs` both define `stop`. The `src` node has the higher score. With the word `test`, the scores are equal.
- The walked score: a seed with score 40 has a `src` child with score 20 and a `tests` child with score 10. A score of 1 stays 1.
- A cut word: a word with more than `CAND_MAX` candidates gets `idf` 1.
- `dfs`: a node that a deep route reaches first comes at its BFS depth, under its BFS parent.
- A self-edge of a selected candidate is in `edges`.
- The walk: `depth` 1 and 2, the `WALK_NODES` limit sets `truncated`.
- `bfs` and `dfs` give different orders on a fixture with two chains.
- The budget: `budget` 500 on a large fixture gives at most 2,004 bytes for `nodes` and `edges`, and `truncated` true.
- Determinism: two runs give the same bytes.

`tests/serve.rs`: the scenario "Question with no exact name" over the server, and the empty result for a question with no match.

## Composition

The five changes of the group share these parts. Each change owns the rows that it adds. No change copies the logic of another.

| Shared part | Owner | Used by |
|---|---|---|
| `tools::list()` rows and `tools::call` arms | `serve/tools.rs` | each change adds one row and one arm, next to the rows of the other tools |
| `call_once` (view, overlay, `view` block) | `serve/mod.rs` | `query`, `path`, `findings`, `record_finding` |
| "run apart" tools in `Server::call` (no view, fold cache) | `serve/mod.rs` | `commit_changes`, `history`, `branch_impact` |
| `query::impact` walk | `query/mod.rs` | `impact`, `branch_impact` (multi-start form) |
| `name_hit`, `last_name`, `unproven_to` | `query/mod.rs` | `callers`, `impact`, `path` |
| `Session::call`, `check_args` | `serve/mod.rs` | the MCP protocol, `giraph q` |

`query` adds no shared part. `giraph q` runs `query` with no extra code.


## Risks / Trade-offs

- [The variant reads scan the node table up to 24 times per call on SQLite] → Measure the time on the largest benchmark corpus in task 4.2. If the 95th percentile is above 500 ms, measure one read of all symbol nodes, and keep the faster rule.
- [`counts()` runs three `count(*)` scans on SQLite (nodes, edges, deps), and `query` needs only the node count] → Accept, and measure it in task 4.2 with the variant reads. If it is slow, read `N` with one `count_nodes` (`Substring` on the empty text, limit `u64::MAX`).
- [A substring candidate inflates `df(w)`, for example `stop` in `stopwatch`] → The weight is a ranking aid, not a count. The tier keeps a substring hit low.
- [A word in mixed case, such as `WAtcher`, matches no case variant] → Accept. Names in this form are rare.
- [`dfs` can fill the budget with one long chain] → The client chooses `dfs`. The default stays `bfs`.
- [The constants come from one benchmark] → `findings.md` records them, so a later change can tune them on evidence.

## Deviations

The implementation follows this design with these changes. Each row gives the reason.

| Deviation | Reason |
|---|---|
| `ranked.rs` owns the item shapes `node_item` and `edge_item` of D10, and `tools.rs` uses them. D1 gave all JSON to `tools.rs`. | The budget fill of D9 measures the serialized bytes of each item. One owner of the shape and of its size keeps the bound of D9 true. |
| `query::Error` has a new variant `Arg`. `ranked::run` returns `question has no search words` with it. | The word split of D2 lives in `ranked.rs`, so only `ranked.rs` can see a question with no search words. |
| When a walk level has more new nodes than the room under `WALK_NODES`, the walk keeps the nodes of that level by score (high first), then node id. | D6 sets the limit but not which nodes stay. This rule is deterministic and keeps the best nodes. |
| `query` is the last row of `tools::list()`. | D1 does not name a place. The last row changes no position of an existing tool. |
| `call_once` parses the arguments with `tools::query_ask` first, and asks for meaning hits only for a question with search words and a loaded semantic tool. | A bad call then gives the tool error of D12 and costs no semantic step (D8). |
| Task 4.2 measures the time of the variant reads and of `counts()` through the wall time of the MCP calls. `query` holds both. `graph_status` holds the same `counts()`. | `GraphRead` has no timer. The wall time of the whole call is an upper bound of each part. |

## Review outcome

Design review: no TLA+ model. `query` is a pure function of one read snapshot inside the existing `call_once` pipeline. It has no state across calls, no concurrency, no retry, and no write. TLC: not run (no state machine).

| Finding | Severity | Outcome |
|---|---|---|
| The test-path factor of D5 and D6 has two formulas | major | Fixed. D5 defines one function `test_half`, D6 uses it, the spec says "half the score". D15 pins the walked score. |
| D9 `dfs` does not define the children | minor | Fixed. D6 defines the BFS parent forest, and D9 `dfs` is its pre-order. D15 adds a test. |
| A cut candidate read caps `df(w)`, so `idf(w)` is too high | minor | Fixed. A cut word gets `idf` 1 (D5). D15 adds a test. |
| `counts()` runs three scans per call on SQLite | minor | Accepted. Task 4.2 measures it. Risks names the fallback read. |
| The `applied` gate of `call_once` excludes `query` | minor | Fixed. D8 extends the gate to `query`. |
| The edge read of D9 has no limit, and the cost rule does not name a self-edge | minor | Fixed. D9 keeps the unlimited read, keeps candidate targets only, and names the self-edge. |
| D14 detects the build by a log text | minor | Fixed. D14 reads `semantic_search` in `tools/list`. The spec delta follows. |
| The review result is not recorded | minor | Fixed. This section records it. |

Cross-change outcomes:

- New node kinds (add-schema-and-package-nodes, add-rationale-and-section-nodes): the seed kinds stay `Function`, `Method`, `Class`, and `Variable` (D4). The later change decides about its kinds and names `query` in its Impact section.
- add-multi-repo-graph D5: `query` becomes an `on_view` closure, and the `applied` gate moves with it (D8). The change that lands second does the merge. Merged by add-multi-repo-graph: `query` runs in the `op` of `on_view`, and reads the applied records from `ViewCtx`.
- add-http-mcp-transport `assets/tools.md`: if that change lands first, task 5.1 adds the `query` line there.
- Merge order: no change must merge before this change.

## Pre-merge review

The pre-merge review read `git diff main...gf/add-ranked-query`.

| Finding | Severity | Outcome |
|---|---|---|
| Task 4.2 is open, and `findings.md` does not exist. The 500 ms trigger evidence is only in a hand-off. | major | Fixed. `findings.md` records the run, the hits, the tokens, and the timing. It states that no constant changed and that the Rust corpus does not test the walk. Task 4.2 is done. |
| The meaning-seed step runs before the argument check, and a cold or down vector store makes each `query` wait for the model load or the acquire timeout. | minor | Fixed. `tools::query_ask` parses the arguments first. `call_once` uses meaning seeds only from a loaded tool, and `Tool::warm` starts the load in the background (D8). The timeout is discarded: a cancel can drop a `sqlx` read of the shared overlay transaction (D8). |
| No test covers the embed glue in `call_once`, and CI does not build `embed`. | minor | Fixed for the tests: `tests/embed.rs` `mcp_query_meaning_seeds` covers a down store, a cold tool, and the meaning seeds of a loaded tool. The CI gap is recorded, not fixed: an `embed` job downloads the ONNX (Open Neural Network Exchange) runtime and belongs to a CI change. The gates of this change ran `clippy` and `tests/embed.rs` with `--features embed` on the local machine. |
| `seeds` repeats the id and the name that `nodes` already holds. | minor | Fixed. `seeds` is `[index into nodes, score]`, and only a seed that the budget cut is `{id, name, score}` (D10). The spec, `docs/mcp-server.md`, the tool description, and `tests/serve.rs` follow. |
| The test-path assert in `ranked_query_tool` passes when the node is absent, and the `dfs` check compares only lengths. | minor | Fixed. The assert uses `expect("tests stop is a seed")`. The `dfs` check compares the id sets. A new check covers a seed that the budget cut. |
