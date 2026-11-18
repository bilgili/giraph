## Context

`serve/mod.rs` owns `Server::call`. It checks the tool name against `self.tools()`, handles `commit_changes`, `history`, `graph_status`, and `semantic_search` itself, and passes the other tools to `serve/tools.rs`. `tools.rs` owns the schemas of those tools, the argument readers (`arg`, `str_arg`, `need`, `bool_arg`), and the answer shapes. The readers look up the names they know and ignore every other key of the argument object. `query/mod.rs` owns the graph reads that the tools share.

`read.rs` owns `GraphRead` and `NodeQuery`. `find_nodes` sorts and cuts in the backend: exact matches first, then the bytes of the QN, then the id. The stores have a name key for an exact name match. They have no count read, and a node row has no language.

`repo::read::walk_order` runs `git rev-list --date-order --reverse --parents` for the `history` tool. It reads no commit object.

The archived changes `compact-answers`, `impact-shapes`, and `file-graph-outline` added the shapes `names`, `files`, `edges`, and `outline`. Each `names` item still carries a node id, because the next call needs it.

## Goals / Non-Goals

**Goals:**
- One call answers "who calls X" when the agent knows a name.
- An answer holds what an agent reads: the file, the name inside the file, and the line.
- A wrong argument fails.
- `limit`, `truncated`, and `total` stay exact when a filter by language applies. The store owns that filter.
- Every existing shape stays, so a client that reads ids keeps working.

**Non-Goals:**
- Shorter node ids. The `brief` shape has no ids, and the other shapes keep the full id.
- The line of a call site. The extractor does not store call spans.
- A change of the default shape of a tool.
- A change of `commit_changes`. The `history` scenario "Same answer as commit_changes" stays true.

## Decisions

### D1. Strict arguments, checked in `Server::call`

`Server::call` checks the keys of the argument object against the `properties` of the input schema of the tool in `self.tools()`, before any tool runs. This is the place that already checks the tool name, so the rule covers `commit_changes`, `history`, `graph_status`, and `semantic_search` too. A key that is not in the schema gives the tool error `unknown argument <key>; valid arguments: <names>`, with the names in alphabetical order. A known key with the value `null` counts as absent, as today. The MCP field `_meta` is not in the argument object, so the rule does not touch it.

Each input schema gets `additionalProperties: false`.

Discarded: the check in `tools::call`. Four tools never reach it.

### D2. Node reference

`callers`, `callees`, and `impact` take one of three reference forms. `id` is no longer a required key of their schemas.

1. `id`.
2. `qn`, with the optional `file`, `kind` (a node kind), and `line` (the first line of the node).
3. `file` and `kind` `Module` or `File`, with no `qn`: the file module or the File node of that path.

Any other mix is a tool error. One function `query::node_ref` owns form 2:

1. The nodes whose QN equals the text, kept only when they pass `file`, `kind`, and `line`.
2. If step 1 keeps no node: the nodes whose QN ends with `.` and the text, kept by the same filters. The read is `find_nodes` on the QN with a new match mode `Suffix` and the text `.<text>`; both backends implement it, so the store returns only the nodes whose QN ends with it, and other nodes that only contain the text do not fill the read. The read stops at 10,001 nodes, and more is the tool error `too many matches for <text>; add file`.

With `file`, both steps read the partition of that file one time (`nodes_in_files`), and step 1 also accepts a node whose name inside the file (the `short_qn` rule of the `brief` shape, with the file module of the same read) equals the text. `file` matches the file of a node and the partition `<dir>/` of a Folder node. So the name, the file, and the line of each `brief` hit name that node again.
3. With no `file` and no `kind`, a node of a data row (D7) is no candidate.

One node is the target. No node gives the tool error `no node for qn <text>`. More than one gives the tool error `qn <text> matches <n> nodes`, with the first 10 as `{qn, kind, file, line}`, in QN order.

`get_node` with `qn` uses steps 1 to 3 too, accepts `line`, and returns every match, as today.

The filters apply inside each step. So `qn: "f"` with `file: "pkg/__init__.py"` finds the `f` of that file also when another file has a node with the QN `f`. The suffix step makes the import path of a symbol work (`skinny.gfx.resources.Buffer` for `src.skinny.gfx.resources.Buffer`). `line` separates two nodes of one QN in one file, such as a property getter and its setter.

`kind` is validated as a node kind. An edge kind such as `CALLS` gives a tool error that names the argument `kinds`.

Discarded: read the source roots of `pyproject.toml` in the server. The rule would hold for one language and one layout. Also discarded: step 2 through the name key of the store. The name of a Module node is its path and the name of a File node is its file name, so the last segment of a QN does not find them.

### D3. Search field default

`search_nodes` with no `field` matches the query against the QN and against the name: `exact` when either equals the query, `prefix` when either starts with it, `substring` when the QN contains it. With `field`, only that field matches, as today. The schema of `field` loses its default.

### D4. The shape `brief`

`search_nodes`, `callers`, `callees`, and `impact` accept `shape: "brief"`. The result has `groups` in place of `items`, and every other top-level field of the tool. Each group is `{file, hits}`. The file of a Folder node is `<dir>/`. The groups are in the byte order of `file`. The hits of a group are in the order of line, then name, then node id.

| Tool | A hit |
|---|---|
| `search_nodes` | `[name, line, kind]` |
| `callers` | `[name, line]` for a `CALLS` edge; `[name, line, "?"]` for a `USAGE` edge |
| `callees` | the same, for a target that is a node; the result also has `names`: the sorted, distinct `to_name` values of the name-targeted edges |
| `impact` | `[name, line, depth]` |

`name` is the name inside the file, by the `qn` rule of `commit_changes`. A hit that is the file module has the name `<module>`, and a hit that is the File node has the name `<file>`. The 1 MiB cap applies: the server removes whole hits from the end of the answer until it fits, removes empty groups, and sets `truncated`. `line` is the first line of the node.

`limit` counts hits in `search_nodes`, `callers`, and `callees`. `impact` has no `limit`; its limit of 1,000 nodes applies before the grouping, as in its other shapes.

A follow-up call names a hit with `qn: <name>`, `file: <file>`, and, when two hits of the group have one name, `line` (D2 form 2). A `<module>` hit uses D2 form 3.

The projection needs the QN of the file module of each file, which is one `nodes_in_files` read. So `query/mod.rs` owns the projection, not the JSON code of `tools.rs`.

Discarded: remove `id` from the `names` shape. The benchmark recipes and other clients read it.

### D5. Dependency counts and edge files

In the shapes `names`, `edges`, and `outline` of `file_graph`, `deps` is `{count}`: the number of dependency rows, with no path. The `full` shape is unchanged.

In the `edges` shape, an item of `out_edges` whose target is a node carries `to_file`, the file of that node. An item of `in_edges` carries `from_file`. One `nodes` read gives the files. So `edge_kinds: ["IMPORTS"]` with `shape: "edges"` answers "what does this file import" with paths: `to_file` for a proven import, `to_name` for an unproven one.

Discarded: list the dependency paths that are files of the view. The check needs one more read, and the `IMPORTS` edges already name each imported file.

### D6. Search order and total

`NodeQuery::order_key` gets a rank before the QN: 0 when the name equals the query text, 1 when the name starts with it, 2 for every other match. The order is the rank, then the bytes of the QN, then the id. Both backends sort and cut by that key, so the request filters (`kinds`, `file_prefix`, `field`, `mode`) apply before the rank, and one read is enough.

`GraphRead` gets `count_nodes(query)`, which counts the matches of a `NodeQuery` and stops at the `limit` of that query. The tool asks with a limit of 10,000. When `limit` cuts the result, it carries `total`.

Discarded: three reads (exact name, name prefix, the rest) and a merge. Each read must repeat the request filters, and the merge is a second owner of the order.

### D7. Data rows and the language filter of the store

`gg-extract` gets a table of data rows in `plugin.rs`, keyed by row name, next to `COMPOUND_EXTENSIONS`: `json`, `json5`, `yaml`, `toml`, `ini`, `csv`, `xml`, `properties`, `dotenv`, `markdown`, `rst`, `po`, `kdl`, `ron`, `requirements`, `gitignore`, `gitattributes`, `sshconfig`, `diff`, `bibtex`, `hyprlang`, and `kconfig`. `LanguagePlugin::is_data` reads it. A unit test checks that each name is a row of the registry.

A node row of the index store carries `lang`: the name of the language row of its file path, or the empty text. One owner computes it: `Node::lang()` in the graph model reads the registry with the path. The sqlite store writes it into a column when it writes the row. The memory store computes it from the path when a filter needs it. Its rows are the graph itself, and a field there would change the graph format. The result is the same, because the language is a function of the path. The store schema version goes up from 1 to 2, so the server builds each sqlite store again. The store is a cache.

`count_nodes` stops at the `limit` of its query. The tool passes 10,000. A fixed stop inside the store would make the count of the overlay wrong when the count of the base store stopped; with the limit as the stop, the overlay widens it by the number of removed nodes, as `find_nodes` does.

The `lang` column depends on the row table of the binary that wrote it. A row can be behind a cargo feature, and a plugin can claim other extensions in another version. So the sqlite slot records a digest of the row table: the plugin names, their extensions, and the routing probe. The routing probe gives the row of a fixed list of paths. So it covers the path rules (`.env.*`, Dockerfile variants, known and compound extensions). When a binary opens a slot with another digest, the slot has no revision, and the server builds it again. The schema version alone does not catch this, because it is a constant of the code.

The memory store computes the language of a file one time for each read call, not one time for each node.

`NodeQuery` gets `exclude_langs`. `find_nodes` and `count_nodes` leave out the nodes with one of those languages, except File and Folder nodes, before the cut. `edges_to_last` gets, for each name, an optional set of languages that the source node of the edge must have. The change `unproven-match-scope` uses that argument; it is part of this change so that the store contract changes once. The working overlay applies the same filters, with the language of the path of each working node.

`search_nodes` sets `exclude_langs` to the data rows when the request has no `kinds` and no `file_prefix`, and `include_data` is not true.

Discarded: a rule that derives a data row from its specification (no function and no class node type). `vue`, `svelte`, `astro`, and `janet` have none and give functions; `toml`, `xml`, and `markdown` have a class node type and are data. Also discarded: the filter in the query layer after a cut read. Data nodes can then empty a page while other matches exist, and `total` is wrong.

### D8. Commit subjects in `history`

`walk_order` adds `--format=%H%x00%P%x00%cs%x00%s` to its `git rev-list` call and returns the committer date (`%cs`, `YYYY-MM-DD`) and the subject of each commit. The `history` result gets `commits`: an object that maps the sha of each commit of the page to `{subject, date}`. The subject is cut at 72 characters. An item does not repeat them.

### D9. Tests and documents

- `crates/giraph/tests/serve.rs`: an unknown argument for each tool, the three tools of `Server::call` included; `id` and `qn` together; no reference; `kind: "CALLS"`.
- `crates/giraph/tests/query.rs`: each rule of D2 to D8, against the `memory` and the `sqlite` backends, with byte-equal results. D2 pins a root file with a QN that another file has, a Module reference, two nodes of one QN in one file, and a JSON key of the same name.
- `crates/giraph/tests/store_conformance.rs`: `count_nodes`, `exclude_langs`, and the language sets of `edges_to_last`, on both backends and through the overlay.
- `docs/mcp-server.md` describes each new argument, the `brief` shape, and the breaking changes. `CHANGELOG.md` lists the breaking changes.

## No TLA+ model

No TLA+ model: this change adds argument checks, projections, and filters to read-only queries over one read transaction. It has no state machine, no concurrency, and no ordering between steps. The design review confirmed this.

## Risks / Trade-offs

- [A client that sends an extra argument now gets an error] → The error names the argument. `CHANGELOG.md` lists the change.
- [The suffix rule of D2 can match more than one node] → The error lists the candidates, and `file`, `kind`, or `line` selects one.
- [Step 2 of D2 is a scan of the QN column] → A substring search is the same scan today. The exact step runs first.
- [The language of a row comes from the row table of the binary that wrote the store] → The slot records a digest of the row table, and a binary with another row table builds the slot again (D7).
- [An older binary and a newer binary that share one state directory build the store again at each open] → The store is a cache. The cost is one rebuild for each switch of binary.
- [The data rule hides a JSON key that an agent wants] → `include_data: true`, a `kinds` list, or a `file_prefix` shows it.
- [A `brief` hit has no id] → D2 makes the name, the file, and the line a reference.
