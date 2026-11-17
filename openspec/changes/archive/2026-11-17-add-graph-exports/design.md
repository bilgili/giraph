## Context

The graph of a source commit is the fold of its delta chain. `sync::accepted_tag` finds the accepted tag of a source commit, and `sync::fold_at` folds a graph commit through a `FoldCache`. `history::resolve` and `history::compare` use the two functions today, read-only and without the graph lock. The result is a `graph::fold::Folded`: a `Graph` of `BTreeMap<NodeId, Node>`, `BTreeSet<Edge>`, and `BTreeSet<Dep>`, plus the lineage and the fingerprint of the fold. `BTreeMap` and `BTreeSet` iterate in the canonical order of D3, so any writer that walks them in order is deterministic.

`query::Strength::of(kind)` is the one owner of the edge strength: `CALLS` and `READS` are `proven`, `USAGE` is `unproven`, and the other kinds have no strength. `serve::tools::edge_json` writes `strength` only for those kinds. Its `match` has a `_` arm today. `add-shortest-path-tool` D6 also takes its strength from `Strength::of`.

`main.rs` maps an error text that equals `USAGE` to status 2 and every other error to status 1.

## Goals / Non-Goals

**Goals:**

- One command, five formats, one data path: resolve, fold, select, write.
- Byte-identical output for the same fold and the same options.
- A reader of every format can tell a proven edge from an unproven edge, with the same meaning of `proven` as in the MCP answers.

**Non-Goals:**

- SVG (Scalable Vector Graphics), an Obsidian vault, a wiki, and a push to a database.
- The working overlay. The export reads committed graphs only.
- A layout computed in Rust. The HTML page lays out the graph in the browser.

## Decisions

### D1. Module layout and data flow

```
main.rs::export ─args─▶ export::run(repo, Options, out: &mut dyn Write)
  1. resolve   repo::resolve_commit(source, rev) → sha
               sync::accepted_tag(repo, tags, sha) → graph commit   (else: "no graph commit for <sha>; run giraph backfill")
  2. fold      sync::fold_at(repo, &mut FoldCache::default(), commit) → Folded
  3. select    export::select(&Folded.graph, &Filter) → Export { nodes, edges }
  4. write     export::{json, graphml, cypher, mermaid, html}::write(&Export, &Meta, out)
```

| Module | Owns |
|---|---|
| `export/mod.rs` | `Options`, `Filter`, `Export`, `Meta`, `select`, the format list, `run`. |
| `export/json.rs`, `graphml.rs`, `cypher.rs`, `mermaid.rs`, `html.rs` | One writer each, and the escape rule of that format. |
| `query::Strength` | The strength of an edge kind (D3). |
| `assets/export.html` | The page template and its inline script. |

The export reads the graph repository through `repo` and `sync` only. It opens no index store and takes no graph lock, like `history`. It writes only `-o <file>` or standard output (D6).

Discarded: a read through the index store (as `giraph q` of `add-cli-queries` does). The spec forbids a write to the index store, and a slot advance writes it. The fold is also the source of truth.

Discarded: the nearest tagged ancestor (the view rule of the MCP server). An export names the graph of one commit, so a missing tag is an error.

### D2. The selection

`select` gives one `Export` that every writer uses:

```
struct XNode { id: String, kind: &'static str, name, qn, file: String, span: [u32; 2] }
struct XEdge { from: usize, to: usize, kind: EdgeKind, strength: Strength }   // indexes into nodes
struct Export { nodes: Vec<XNode>, edges: Vec<XEdge> }
```

Rules, in this order:

1. A graph node stays when `--path` is absent or `node.file` starts with `<prefix>`, and `--kinds` is absent or names `node.kind`.
2. A `Name` node exists for each distinct `to_name` of an edge whose `from` node stays. Its `id` is `name:<to_name>`, `kind` is `Name`, `name` and `qn` are the text, `file` is `""`, and `span` is `[0, 0]`. It stays when `--kinds` is absent or names `Name`. `--path` does not apply to it, because it has no file.
3. An edge stays when both of its endpoints stay.
4. The node order is the graph nodes in `NodeId` order, then the `Name` nodes in byte order of the text. The edge order is the canonical `Edge` order of the `BTreeSet`.

The id of a graph node is its 32-character hex id. The prefix `name:` holds a `:`, so a `Name` id never equals a node id.

`--kinds` takes a comma list of node kinds (`Kind::ALL`) and `Name`. An unknown kind is a usage error that lists the kinds. The parse goes through `Kind::ALL`, so a kind that a later change adds parses with no change here. Lineage (`RENAMED_FROM` records) is not part of a `Graph`, so the export has no `RENAMED_FROM` edges.

### D3. The strength of an edge

The strength of an edge is `query::Strength::of(edge.kind)`. The export adds no rule:

- `CALLS` and `READS`: `proven`.
- `USAGE`: `unproven`.
- Every other kind: no strength. The edge carries its kind and no `strength` field.

This change makes the `match` of `Strength::of` exhaustive. It names each `EdgeKind` and has no `_` arm. Thus a kind that a later change adds does not compile until that change gives it a strength or `None`. `add-rationale-and-section-nodes` gives `ANNOTATES` no strength, and `add-schema-and-package-nodes` gives `DEPENDS_ON` and `REFERENCES` no strength.

Each format shows a missing strength (D4, D5). Thus a reader can tell `proven` from `unproven`, and `proven` means what it means in the MCP answers: a fact that the resolver proved.

Discarded: a rule "a node target is proven" for the other kinds (the first version of this design). It calls `DEFINES`, `CONTAINS`, and the heuristic `ANNOTATES` proven, and a Neo4j filter on `strength: 'proven'` then gets edges that giraph never proved. One word would have two meanings. Discarded: a third value `structural`. It adds a term that no other part of giraph uses.

### D4. The formats

Each writer streams through a `BufWriter`. No writer builds the whole output in memory, except `html` (D5). Each output ends with one `\n`. No output holds a time, a host name, a path of the machine, or the giraph version. The header fields are the source commit, the graph commit, and the fold fingerprint, which are part of the fold.

**`json`** (node-link):

```json
{"directed":true,"multigraph":true,
 "graph":{"fingerprint":"<hex16>","graph_commit":"<sha>","source":"<sha>"},
 "nodes":[{"file":"…","id":"…","kind":"Function","name":"…","qn":"…","span":[3,9]}],
 "edges":[{"key":"CALLS","kind":"CALLS","source":"…","strength":"proven","target":"…"},
          {"key":"DEFINES","kind":"DEFINES","source":"…","target":"…"}]}
```

The writer writes the top-level object by hand, in the fixed order `directed`, `multigraph`, `graph`, `nodes`, `edges`, so it can stream the arrays. `serde_json` writes `graph` and each item as a `serde_json::Map`, which sorts its keys. Thus a node has the key order `file`, `id`, `kind`, `name`, `qn`, `span`, and an edge has `key`, `kind`, `source`, `strength`, `target`. An edge with no strength (D3) has no `strength` key. NetworkX 3.4 reads the file with `nx.node_link_graph(data, edges="edges")`. `key` is the edge kind, so two edges of different kinds between one pair stay apart in a multigraph.

**`graphml`**: an XML (Extensible Markup Language) 1.0 file. The `<key>` elements are `kind`, `name`, `qn`, `file` (string) and `span_start`, `span_end` (int) for nodes, and `kind`, `strength` (string) for edges. An edge with no strength has no `strength` data element. The graph element is `<graph id="G" edgedefault="directed">`. Edges have no `id` attribute. The escape rule: `&`, `<`, `>`, `"`, and `'` become entities. A character that XML 1.0 forbids (a control character other than tab, line feed, and carriage return) becomes U+FFFD.

**`cypher`**: one statement per line, for an empty Neo4j or FalkorDB database.

```
CREATE INDEX FOR (n:GiraphNode) ON (n.id);
CREATE (:GiraphNode:Function {id: '…', kind: 'Function', name: '…', qn: '…', file: '…', span_start: 3, span_end: 9});
MATCH (a:GiraphNode {id: '…'}), (b:GiraphNode {id: '…'}) CREATE (a)-[:CALLS {strength: 'proven'}]->(b);
MATCH (a:GiraphNode {id: '…'}), (b:GiraphNode {id: '…'}) CREATE (a)-[:DEFINES]->(b);
```

Labels and relationship types come only from the fixed kind names. User text occurs only inside single-quoted strings. The escape rule: `\` becomes `\\`, `'` becomes `\'`, line feed becomes `\n`, carriage return becomes `\r`, tab becomes `\t`, and another control character becomes `\u00XX`. The index line makes the `MATCH` of each edge fast. Discarded: `UNWIND` batches. They are faster, but the syntax differs more between the two databases.

**`mermaid`**: needs `--path <prefix>` or `--node <id>`, not both. The seed set is the nodes of the selection (D2) under `--path`, or the one node `<id>`. The output is the seeds, the `CALLS` and `USAGE` edges from a seed, and the targets of those edges (nodes or names). This is the answer of `callees`, depth 1.

```
flowchart LR
  subgraph f0["src/a.py"]
    n0["a.parse"]
  end
  n1["b.load"]
  n0 -->|CALLS| n1
  n0 -.->|USAGE| n2
```

The ids are `n<i>` in node order (D2), and `f<i>` for the files of the seeds in byte order. A label is the `qn`. Mermaid reads `#…;` as an entity code and, with the default `htmlLabels`, renders `<` and `>` as HTML. The escape rule, in this order: `#` becomes `#35;`, `"` becomes `#quot;`, `<` becomes `#lt;`, `>` becomes `#gt;`, and a line break becomes a space. `#` goes first, so the later entities are not escaped again. A proven edge is a solid arrow and an unproven edge is a dotted arrow, so the strength is visible. At most 500 edges (the default `maxEdges` of Mermaid) go out, in edge order. A cut output ends with the line `%% truncated: <n> more edges`. An unknown `--node` id is an error (status 1). `--node` with another format is a usage error.

**`html`**: see D5.

### D5. The HTML page

`crates/giraph/assets/export.html` is one file with inline CSS (Cascading Style Sheets) and inline script. `html.rs` puts the data into it with `include_str!` and one placeholder in `<script id="giraph-data" type="application/json">`.

No network: the page has the meta tag `Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'`. Thus the browser blocks any fetch, also one that a later edit adds by mistake. The template has no `http:` or `https:` URL in a `src` or `href` attribute. A test checks both rules.

No script injection: `html.rs` serializes the data with `serde_json`, then replaces `<`, `>`, and `&` with `\u003c`, `\u003e`, and `\u0026`. These bytes occur only inside JSON strings, so the JSON value does not change. The script puts user text into the page only through `textContent`, never `innerHTML`.

The data object (compact arrays, to keep the file small):

```
{"source": sha, "view": "symbols" | "folders",
 "kinds": [...], "edge_kinds": [...],
 "nodes": [[id, kind_index, name, qn, file, span_start, span_end, folder_index], ...],
 "edges": [[from_index, to_index, edge_kind_index, proven 1 | unproven 0 | none 2], ...],
 "folder_cap": 5000,
 "folders": [[path, node_count], ...],
 "folder_edges": [[from_folder, to_folder, proven_count, unproven_count, other_count], ...]}
```

The size rule lives in Rust, so a unit test can check it: `view` is `folders` when the output has more than 5,000 nodes (the `Name` nodes count), else `symbols`. The folder of a node is the directory of its `file` (`.` for the root). The folder of a `Name` node is `(names)`. `folders` and `folder_edges` are in byte order of the path. `folder_cap` is the most nodes that an open folder draws. Rust writes it next to the 5,000-node view rule, so one place owns both numbers.

The script:

- In the `folders` view, it draws one circle per folder, with its node count, and the folder edges. A click opens a folder: it draws the nodes of that folder, at most `folder_cap` in node order, and the edges among them. A folder with more nodes shows the line `5,000 of <n>; use --path`. A back button goes back to the folders.
- In the `symbols` view, it draws all nodes.
- A force layout runs on a canvas. A seeded random generator (mulberry32, seed 1) places the nodes first, so each open gives the same picture.
- A search box matches a substring of `name` or `qn` and lists at most 50 hits. A click on a hit selects the node, and opens its folder in the `folders` view.
- The node panel shows `id`, `kind`, `name`, `qn`, `file`, `span`, and the incoming and outgoing edges with their kind and strength. A click on an edge selects the other node.
- A proven edge is a solid line, an unproven edge is a dashed line, and an edge with no strength is a thin grey line. The node panel writes `no strength` for it.

The budget: the first picture of a 5,000-node page in under 3 s on a laptop (task 4.2, manual check). The page has no hard size limit. A very large graph makes a large file; `--path` reduces it.

Discarded: a vendored graph library (for example, vis-network). It adds about 700 KB, a license notice, and an update burden. The page needs a small part of it. Discarded: one HTML file per folder. The spec asks for one file.

### D6. The command line

```
giraph export <format> [--rev <rev>] [-o <file>] [--path <prefix>] [--kinds <list>] [--node <id>]
```

| Case | Result |
|---|---|
| Unknown `<format>` | Status 2: `unknown format <x>; formats: json, graphml, cypher, mermaid, html`. |
| Unknown kind in `--kinds` | Status 2, lists the kinds. |
| `mermaid` without `--path` and `--node`, or with both; `--node` with another format | Status 2. |
| No graph repository | Status 1 (`open_repo`). |
| Unknown `<rev>` | Status 1. |
| No accepted tag | Status 1: `no graph commit for <sha>; run giraph backfill`. |
| `-o` inside the graph repository or its graph worktrees | Status 1. |
| Fold error, write error | Status 1. |

`main.rs` today gives status 2 only for the exact `USAGE` text. This change adds one rule: an error text that starts with `usage: ` also gives status 2. The format errors above start with `usage: `. `add-cli-queries`, `add-agent-install`, and `add-uninstall-command` change the same dispatch and use the same `usage: ` rule. Each change adds one match arm, so they conflict only as text. The first change that lands adds the rule.

`-o <file>` writes through `platform::write_atomic`: it writes `<file>.giraph-tmp` in the same directory, then renames it over `<file>`. A failed write leaves no partial `<file>`, and the status is 1. `add-agent-install` D6 uses the same helper, with its copy of the permission bits and its resolve of a symbolic link. The first change that lands of the two adds the helper.

The command refuses an `-o` path whose canonical parent directory is inside the graph repository or inside `<graph>.worktrees/` (status 1). Thus the command never writes the graph repository, and `add-uninstall-command` D5 finds no untracked export file in a graph worktree.

### D7. Determinism and fingerprint

The output is a pure function of the fold, the source sha, the graph commit, and the options. Each writer walks `Export` in its fixed order and uses no hash map. The engine fingerprint does not change, because the change does not touch extraction. A new giraph version can change the export bytes; the spec only ties the bytes to one fold and one set of options.

### D8. No TLA+ model

No TLA+ model: each format is a pure function of one fold, and the command has no state, no lock, and no concurrency.

### D9. Test plan

- Unit (`export::select`): `--path` and `--kinds` keep the right nodes; an edge with one dropped endpoint goes; `Name` nodes appear once per text; `--kinds Function` drops `Name` nodes.
- Unit (`query::Strength::of`): `CALLS` and `READS` proven, `USAGE` unproven, every other kind of `EdgeKind::ALL` no strength.
- Unit (kinds): each kind of `Kind::ALL` and `Name` parses in `--kinds`; each `Kind::ALL` and `EdgeKind::ALL` name is a valid Cypher label or relationship type (`[A-Za-z_][A-Za-z0-9_]*`).
- Unit (each writer): a small fixed `Export` gives a golden byte string; two runs give the same bytes.
- Unit (`cypher`): a name with `'`, `\`, and a line feed gives a valid escaped string; one `CALLS` and one `USAGE` edge give `strength: 'proven'` and `strength: 'unproven'`; a `DEFINES` edge has no `strength`.
- Unit (`mermaid`): the label `a#b;c<d>` gives the golden string `a#35;b;c#lt;d#gt;`.
- Unit (`json`): the golden string has the key order of D4.
- Unit (`graphml`): a name with `<` and a control character gives valid XML (parse it with a small check, or compare a golden string).
- Unit (`html`): an `Export` of 5,001 nodes gives `"view":"folders"` and `"folder_cap":5000`, and one of 5,000 nodes gives `"view":"symbols"`; the template holds the CSP meta tag and no network URL; a name `</script>` comes out as `\u003c/script\u003e`.
- Integration (`tests/export.rs`): `giraph export graphml` twice on a fixture repository gives the same bytes; `giraph export dot` exits with status 2; an untagged rev exits with status 1 and names `giraph backfill`; the graph repository has the same refs and the same `git status` after the command; `-o` inside the graph repository exits with status 1 and writes no file.
- Manual (task 4.2): open one HTML export in a browser, use search and the node panel.

## Risks / Trade-offs

- [A fold of a large repository needs memory] → The same fold runs for `commit_changes` today. `--path` does not reduce the fold, only the output.
- [Mermaid renderers fail on large flowcharts] → The 500-edge cap and the truncation line.
- [The browser layout is slow above a few thousand nodes] → The folder view above 5,000 nodes and the 5,000-node cap of an open folder.
- [NetworkX older than 3.4 expects `links`] → Docs name the `edges="edges"` argument.

## Migration Plan

A new command. No migration and no rollback step.

## Open Questions

None.

## Implementation notes

Deviations from the design, with the reason:

- D5 `folder_edges` has a fifth number per item: `[from_folder, to_folder, proven_count, unproven_count, other_count]`. A folder pair that only `IMPORTS` or `DEFINES` edges link would show no line in the folder view without it.
- D4 `mermaid` selects without `--path`. The seeds use the prefix, and the callees of a seed stay when they are outside the prefix. Rule 3 of D2 would drop them.
- `platform::write_atomic(dest, fill)` takes a closure that writes to the temporary file. It does not copy permission bits and does not resolve a symbolic link. `add-agent-install` adds those when it needs them.
- Task 4.2: a headless run of the page script (a stub of the page objects) built the view, ran the layout, and filled the node panel. A person must still open one page in a browser.

## Review outcome

The Opus design review (task 1.2) ran on 2026-11-17.

TLA+ result: no TLA+ model. Each format is a pure function of one fold of immutable git objects, read without the graph lock. There is no shared state, no ordering, and no lifecycle. The review agrees with D8.

| Finding | Severity | Outcome |
|---|---|---|
| `Strength::of_edge` rule 2 calls every node-targeted kind proven, also `DEFINES`, `CONTAINS`, and the heuristic `ANNOTATES` | major | Fixed in a different way. D3 drops `of_edge` and uses `Strength::of`, the owner that already exists. Its `match` becomes exhaustive with no `_` arm. Other kinds carry no strength, as in `edge_json`. Dismissed part: "make `ANNOTATES` unproven". `unproven` means an unresolved use (`USAGE`); `add-rationale-and-section-nodes` already gives `ANNOTATES` no strength. |
| `-o` writes in place and accepts a path in the graph repository | minor | Fixed. D6 writes through `platform::write_atomic` and refuses a path in the graph repository or its graph worktrees. |
| D4 key order contradicts the examples | minor | Fixed. D4 states the hand-written top-level order and the sorted item keys, and the example follows it. |
| Mermaid escaping misses `#`, `<`, and `>` | minor | Fixed. D4 escape rule and a golden test for `a#b;c<d>`. |
| The HTML page cuts an open folder at 5,000 nodes with no notice | minor | Fixed. D5 adds `folder_cap` to the data object and the notice line. |
| `--kinds` and the Cypher labels depend on enums that other changes extend | minor | Fixed. D2 parses through `Kind::ALL`; D9 adds the test over `Kind::ALL` and `EdgeKind::ALL`. The exhaustive `match` of D3 covers the strength. |

Cross-change findings:

| Finding | Outcome |
|---|---|
| Edge strength has no single owner | Fixed here: `Strength::of` is the one owner, and its `match` is exhaustive. `add-shortest-path-tool` D6 already uses it. `add-hub-and-cycle-analysis` calls resolved `IMPORTS` and `INHERITS` proven. That text is outside this change directory, and that change must take its strength from `Strength::of`. |
| The status-2 rule needs one owner | D6 owns the `usage: ` rule. The first change that lands adds it. |
| Atomic file writes | D6 uses `platform::write_atomic`, shared with `add-agent-install` D6. |

## Pre-merge review

| Finding | Severity | Outcome |
|---|---|---|
| `write_atomic` opens a predictable temporary path and follows a planted symlink; two runs share one inode | major | Fixed in the helper. It now creates `<dest>.giraph-tmp.<pid>.<n>` with `create_new` (O_EXCL) and retries on `AlreadyExists`. Two unit tests: a planted symlink leaves its target unchanged; two concurrent fills leave one whole output. |
| `run` buffers the whole output | minor | Fixed. `-o` streams through `write_atomic`; stdout streams through the locked handle. A failed fill (a bad `--node`) removes the temporary file, so no file remains. |
| The spec and the D5 block disagree with the code | minor | Fixed. The spec states the mermaid `--path` seed rule, the `Name` node rule, and the mermaid node fields. The D5 block shows five `folder_edges` numbers. |
| Strength is encoded by string matches with `_` arms | minor | Fixed. `html.rs` has one exhaustive `slot(Option<Strength>)`; mermaid compares `e.strength` to `Strength::Unproven`. |
| Missing CLI tests for the D6 and D4 rules | minor | Fixed. New CLI tests: refusal under `<graph>.worktrees/`, refusal through a symlinked parent, a successful `mermaid --node`, `--kinds Nope` and `--path` with `--node` give status 2, and no temporary file remains. The strength test uses an explicit table. |
| `WorkingDelta::write_atomic` is a second atomic-write owner | minor | Dismissed for this change (the reviewer marked it non-blocking). It has a fixed in-repo path, a size check, and a different failure contract. Route it through `platform::write_atomic` in a follow-up change. |
| Doc errors | minor | Fixed. "cut" wording, the mermaid `--path` text, the README `--node` option, and the CHANGELOG now names the `giraph search` status change. |
| Task 4.2 (browser check) is open | minor | Not done here: no real browser run in this review. Task 4.2 stays open and its text lists the checks. Run it before `openspec archive`. |
