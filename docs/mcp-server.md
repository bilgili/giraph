# giraph MCP server

`giraph mcp` gives agents graph queries over the commit that a source worktree has checked out, plus the uncommitted edits that the watcher reports. It is a Model Context Protocol (MCP) server on standard input and output, or on Streamable HTTP (Hypertext Transfer Protocol) with `--http` (see "HTTP transport"). The design is `openspec/changes/add-mcp-query-server/design.md`.

## Start the server

Run the server from inside a source worktree that has a graph repository (`giraph init`):

```sh
giraph mcp
```

Add it to an MCP client. For Claude Code, add this entry to `.mcp.json` in the source repository:

```json
{
  "mcpServers": {
    "giraph": { "command": "giraph", "args": ["mcp"] }
  }
}
```

The server writes protocol messages to standard output only. It writes logs to standard error. It stops when standard input closes.

The server reads the graph repository and never writes it. It takes no graph lock, so a hook never waits for it. To see uncommitted edits, start the watcher (`giraph watch -d`) in the same worktree.

### Start without a graph repository

The server also starts in a directory that has no graph repository, and in a directory that is not a git worktree. Thus a user-level MCP configuration works in each repository. In that state, the server answers `initialize`, `ping`, and `tools/list`. It also serves the skill: `skills/list`, `skills/get`, and `resources/read` of `skill://giraph/SKILL.md` (see "Skill"). `tools/list` gives the tools that need no vector store.

For each tool call in that state, the server looks for the graph repository again. When it finds one, it opens it and runs the tool. You do not restart the client after `giraph init`. After the first successful open, the server stays open until it stops. When an open fails, the tool call gives a tool error, and the next tool call tries again. The error has one of two texts:

- No graph repository is found (no `giraph.graphRepo` key, or a git error, such as a directory that is not a git worktree):

  ```text
  no graph repository for <directory>: run "giraph init" there, then call the tool again (<cause>)
  ```

- The graph repository is found, but it or its index store does not open:

  ```text
  graph repository <path> did not open: <cause>; call the tool again
  ```

In that state, the repository error replaces the check of the tool name and of the arguments (see "Tool arguments"). The server does not know the tools and their input schemas before it opens. So a call with an unknown tool or an unknown argument also gets the repository error. After the open, the check applies as usual.

A deadline or a cancel ends the tool call, but not the open. The open runs to its end, and the next tool call uses the open server.

A bad `--store` value, a bad `GIRAPH_INDEX_URL` value, or a bad `--vectors` value still stops the server at the start. A `giraph.indexUrl` that holds a password stops the server at the start when the graph repository exists. After a late open, the same value gives the second error text, and the next tool call tries again.

An open after the start gives no `semantic_search` tool, also when a vector store URL is set. To get `semantic_search`, restart the server after `giraph init`.

At the start, the server writes one of these lines to standard error:

- `giraph mcp: serving <source worktree>`
- `giraph mcp: no graph repository for <directory>; tools return an error until "giraph init"`

For each successful open, also the open at the start, it writes `giraph mcp: opened <graph repository>`. A failed write to standard error, for example a closed pipe, does not stop the open.

## Workspace

`giraph mcp --workspace <file>` serves many source repositories from one server. A TOML file lists the repositories and their dependencies. Each tool then takes the argument `repo`. `graph_status` and `search_nodes` take `repo: "*"` for every repository. `callers` and `impact` take `dependents: true` with `include_unproven: true` for the unproven uses in the repositories that depend on `repo`. Without `--workspace`, the tools and results do not change. See `docs/workspace.md`.

## HTTP transport

`giraph mcp --http <ip:port>` serves the same tools over Streamable HTTP at the path `/mcp`. The results are the same bytes as on standard input and output. The design is `openspec/changes/add-http-mcp-transport/design.md`.

```sh
export GIRAPH_MCP_TOKEN="$(cat ~/.config/giraph/mcp-token)"
giraph mcp --http 127.0.0.1:8765
```

**Token.** Every start with `--http` needs a bearer token. The server reads it from the file of `--token-file`, else from `GIRAPH_MCP_TOKEN`. It removes trailing whitespace from the file content. The token has at least 16 bytes. The server never reads a token from git config or `.giraph.toml`. Without a token, the start stops with this text:

```text
refusing to serve http without a token: set --token-file or GIRAPH_MCP_TOKEN
```

Each request sends `Authorization: Bearer <token>`. A request without the right token gets status 401 and no tool result. On Unix, the server writes a warning when the group or others can read the token file. The server removes `GIRAPH_MCP_TOKEN` from its environment at the start, so no git child process gets it. The logs never show the token or a request header.

**Requests.** Each request is one `POST` to `/mcp` with one JSON-RPC message, and the answer is one JSON response. The server keeps no MCP session and has no event stream. A client that closes its request cancels the tool call. A `notifications/cancelled` message has no effect over HTTP. The body limit is 1 MiB (mebibyte). Another path gets status 404. A request with an `Origin` header (a browser page) gets status 403. Each 401, 403, and 404 response closes the connection.

**Connections.** The server holds at most 64 connections. A connection over the limit waits until one closes. A connection that sends no complete request head in 10 seconds closes. This also closes a keep-alive connection that is idle for 10 seconds.

**Host check.** On a loopback address, the server accepts the `Host` values `localhost`, `127.0.0.1`, and `::1`. This stops DNS (Domain Name System) rebinding. `--allowed-host <name>` adds a name, and it is repeatable. On an address that is not loopback and with no `--allowed-host`, the server accepts every `Host` value and writes a warning that it serves plain HTTP.

**TLS.** The server has no TLS (Transport Layer Security). Put a reverse proxy in front of it. This Caddy configuration forwards `mcp.example.com` to a loopback server:

```text
mcp.example.com {
    reverse_proxy 127.0.0.1:8765
}
```

Start the server with the public name, so that the forwarded `Host` passes:

```sh
giraph mcp --http 127.0.0.1:8765 --allowed-host mcp.example.com
```

**Projects.** `--project <name>=<path>` registers a source worktree under a name. The option is repeatable. Each tool then takes the argument `project`, a name from the list. With two or more projects, `project` is required. With one project, an absent `project` means that project. An absent `project` with two or more projects, and a name that is not registered, are tool errors. The server never reads a path that a client sends. Two names for one path are a usage error. The server opens a project at its first call.

```sh
giraph mcp --http 127.0.0.1:8765 --project app="$HOME/src/app" --project core="$HOME/src/core"
```

With two or more projects, the server checks the index store location of each project at start. Two projects of different graph repositories with one location stop the start, because each project would drop the slots of the other. For example, `--store sqlite:<directory>` for two repositories stops the start; use the default `sqlite:` or `memory:`. Two worktrees of one repository share the default `sqlite:` directory with different slots, and they serve together. The server does not check a project that has no graph repository at start. If you run `giraph init` in such a project later, give it a store location that no other project uses. `--vectors` with `--project` stops the start, because each project would load its own embedding model.

**Memory ceiling.** The server holds the views of at most 8 projects. It closes the least recently used one when a ninth project gets a call. A call that still runs keeps its project open until it ends. Thus each registered project has at most one live session. Each live session holds its view cache and its fold cache, with up to 3 folds per project at the peak of a call. Thus 8 large graphs need 8 sessions and up to 24 folds in memory. To use less memory, run a second server with fewer projects.

**Write tools.** An HTTP session lists no tool that writes.

**Start line.** `giraph mcp: serving http://<ip:port>/mcp (projects: <names>)`. Without `--project`, the line has no project list.

## Resources

The server lists MCP resources on both transports:

| URI | MIME type | Content |
|---|---|---|
| `giraph://status` | `application/json` | The `graph_status` result. With projects: of the first project. With `--workspace`: with `repo: "*"`. |
| `giraph://tools` | `text/markdown` | A short guide: one line for each tool and the question that it answers. |
| `giraph://report` | `text/markdown` | The `text` of the `graph_report` result. With projects: of the first project. With `--workspace`: of the default repository. |
| `giraph://status/<name>` | `application/json` | The `graph_status` result of project `<name>`. Only with `--project`. |
| `giraph://report/<name>` | `text/markdown` | The `text` of the `graph_report` result of project `<name>`. Only with `--project`. |
| `giraph://report/<repo>` | `text/markdown` | The `text` of the `graph_report` result with `repo: "<repo>"`. Only with `--workspace`. |

A read of an unknown URI gives the JSON-RPC error `-32002` at a protocol version before `2026-07-28`, and `-32602` at `2026-07-28` and later.

## Skill

The server serves the skill `giraph` through the MCP Skills extension (SEP-2640, identifier `io.modelcontextprotocol/skills`). The skill holds the same bytes as the `SKILL.md` that `giraph agent install` writes. Claude Code v2.1.331 and later loads it as `giraph:giraph`, where its MCP skills support is on.

- The capabilities of `initialize` and `server/discover` hold `extensions["io.modelcontextprotocol/skills"]: {}`. The server has no optional feature of the extension, so it has no `resources/directory/read`.
- `skills/list` gives one skill with the `uri` `skill://giraph/SKILL.md`, the `frontmatter` `{name, description}`, and one item in `resources`: the `digest` (`sha256:<hex>`) and the `size` in bytes of `SKILL.md`. `ttlMs` is `300000` and `cacheScope` is `public`.
- `skills/get` with that `uri` gives the same entry as `skill`. Any other `uri` gives the JSON-RPC error `-32602`.
- `resources/read` of `skill://giraph/SKILL.md` gives the text as `text/markdown`. `resources/list` does not list the URI.

A client that also has the installed file shows two skills with the same text: `giraph` and `giraph:giraph`.

## Tools

| Tool | What it returns |
|---|---|
| `graph_status` | The view, the node, edge, and dep counts, and the engine fingerprints. |
| `search_nodes` | Nodes whose qualified name (`qn`) or `name` matches `query` by `substring`, `prefix`, or `exact`. Matching is byte-exact and case-sensitive. With no `field`, `exact` and `prefix` match the `qn` or the `name`, and `substring` matches the `qn`. `field: qn` or `field: name` matches that field only. The order is: the nodes whose name equals `query`, then the nodes whose name starts with `query`, then the other matches; each part is in the byte order of the `qn`. A list that `limit` cut has `total`, the number of matches; the count stops at 10,000. With no `kinds` and no `file_prefix`, the result has no node of a data file (JSON, YAML, TOML, Markdown, and the other data rows of `gg-extract`), except a `File` or `Folder` node. `include_data: true` keeps them. `shape: names` gives each node as `{id, kind, name, qn, file, span}`. `shape: brief` gives hits of the form `[name, line, kind]` (see "The brief shape"). |
| `get_node` | One node by `id`, or every node that a `qn` names, by the candidate rule of "Node reference", with edge counts per kind. It accepts `file`, `kind`, and `line` with `qn`. |
| `get_text` | The source lines of the span of one node, by `id`, as `{id, file, span, text, truncated}`. See "Node text". |
| `callers` | `CALLS` edges to a node (proven). With `include_unproven`, also `USAGE` edges whose name matches (unproven) and whose source node is in a file of the language family of the node (see "Language families"). `cross_language: true` also keeps the `USAGE` edges from the other families. `limit` and `truncated` count the edges after the family rule. The node is a node reference (see "Node reference"). `shape: names` gives each hit as `{kind, id, name, file}` of the caller, plus `to_name` for a `USAGE` edge. There, `kind` is the edge kind: `CALLS` is proven and `USAGE` is unproven. `shape: brief` gives hits of the form `[name, line]`, and `[name, line, "?"]` for a `USAGE` edge. |
| `callees` | `CALLS` edges from a node with their targets, and `USAGE` edges with their names. The node is a node reference. `shape: names` gives each hit as `{kind, id, name, file}` of the target, or `{kind, to_name}` for a name target. There, `kind` is the edge kind. `shape: brief` gives the target nodes as in `callers`, and `names`: the sorted names of the edges that target a name. |
| `impact` | The nodes that reach a node through reverse edges, with their smallest depth. The node is a node reference: `kind` is a node kind there, and `kinds` is the list of edge kinds. If `kinds` is absent, the kinds are `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS`; `kinds: []` means every kind. With `include_unproven`, it also follows the `USAGE`, `INHERITS`, `IMPLEMENTS`, `TYPE_REF`, and `REFERENCES` edges that match the node name, for the kinds that `kinds` names. `USAGE` also joins when `kinds` names `CALLS`. A `DEPENDS_ON` edge with a name target matches a `Package` node only from a `Package` node of the same ecosystem (the label), and only when the package keys are equal. The package key of a Python name is its PEP 503 (Python Enhancement Proposal 503) normal form, so `Foo_Bar` matches `foo-bar`. The key of another ecosystem is the name as written. This rule has no dotted-suffix match, so `zope.interface` does not match a package `interface`. These edges follow the family rule of `callers` at each depth, with each node of that depth as the target. `cross_language: true` also keeps the edges from the other families. The implementors of a trait or an interface: `kinds: ["IMPLEMENTS"]` and `include_unproven: true`. The functions, methods, fields, and types that take, return, or hold a type: `kinds: ["TYPE_REF"]`, `include_unproven: true`, and `depth: 1`. A `TYPE_REF` edge always targets a name, so the same call without `include_unproven` is empty. The functions, methods, and classes that read a module-level Python variable: `kinds: ["READS"]` and `depth: 1`. The rationale notes of a definition: `kinds: ["ANNOTATES"]` and `depth: 1`. An `ANNOTATES` edge always targets a node, so the call needs no `include_unproven`. `get_text` then gives the text of each `Note` node. The packages that depend on a package: `kinds: ["DEPENDS_ON"]`; add `include_unproven: true` for a dependency by an ambiguous name. The tables that reference a table: `kinds: ["REFERENCES"]`; add `include_unproven: true` for a table of another file. The default kinds do not include `DEPENDS_ON` or `REFERENCES`. A `READS` edge always targets a node, and it has the strength `proven`. The default kinds do not include `READS`, so a call with no `kinds` does not follow it; `kinds: []` follows it. After an upgrade, a graph that an older binary wrote has no `TYPE_REF` edges until the next commit or the next watcher cycle; `graph_status` then shows `engine_match: false`. A declared implementation (an `implements` clause, an interface entry of Kotlin, Swift, or C#, a Scala `with`, a Ruby `include`) is an `IMPLEMENTS` edge, so `kinds: ["INHERITS"]` does not list it. In C#, the first base of a class is an `INHERITS` edge unless the same file defines that base as an interface, so name both kinds to list the implementors of a C# interface. `shape` sets the form of each item: `full` (the default) gives `{depth, node}` with every node field; `names` gives `{id, name, kind, file, depth}`; `files` groups the reached nodes by file (a folder as `<dir>/`) and gives `{file, depth, count}`, with the smallest depth and the number of nodes of that file, in order of depth, then file. `brief` gives hits of the form `[name, line, depth]`. Use `files` for the paths of the affected files or tests, and `names` or `brief` for the affected symbols. The limit of 1,000 nodes applies before the grouping, so `truncated` has the same value in every shape. When `truncated` is true, a `count` is a lower bound and a file can be absent. |
| `path` | The shortest path from the node `from` to the node `to`. Both are node ids (`search_nodes` or `get_node` gives them). The search is breadth first, so the path has the fewest hops. `kinds` is a list of edge kinds. If `kinds` is absent, the kinds are `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS`; `kinds: []` means every kind. `directed` is true by default. With `directed: false`, the search also follows an edge backward, and that hop has `reverse: true`. With `include_unproven`, the search also steps over a `USAGE` edge whose name matches a node, by the name rule and the family rule of `callers`. That hop has the strength `unproven` and the field `to_name`. `max_hops` is 6 by default and 8 at most. The result has `found`, `length`, `nodes` (`{id, name, kind, file, line}` in path order), `hops` (`{from, to, kind, strength, reverse, to_name}`), `weakest`, and `truncated`. A hop has the strength `proven` for `CALLS` and `READS`, `unproven` for a `USAGE` step, and no `strength` for another kind. `weakest` is `unproven` when one hop is unproven, `proven` when every hop is proven, and absent in other cases. Among the shortest paths, the tool picks the path with the fewest unproven hops. Then, walking back from `to`, each node takes the parent with the fewest unproven hops, and then the lowest node id. So the same graph always gives the same path. If no path exists within the limits, `found` is false, and `hops` and `nodes` are empty. |
| `file_graph` | The nodes of a file, their outgoing edges, the incoming edges from other files, and the deps of the file. `edge_kinds` (a list of edge kinds; absent or empty: every kind) keeps only those kinds in `out_edges` and `in_edges`, before the 500-item limit; it does not filter `deps`. `shape: names` gives each node as `{id, kind, name, qn, span}` and `out_edges` and `in_edges` as `{count, truncated}`. `shape: outline` gives `nodes` as `{outline, truncated}`: `outline` maps each kind to the name of each node inside the file (`Group.adopt` for a method) and its first line, or a list of two or more lines when a kind and a name repeat. It has no ids, and it does not list the `File` node, the `Folder` node, or the file module; the edges are as in `shape: names`. Use `shape: outline` to list the members of a file. `shape: edges` gives `nodes` as `{count, truncated}` and the edges in full. An item of `out_edges` whose target is a node also has `to_file`, the file of that node. An item of `in_edges` also has `from_file`, the file of its source node. With `edge_kinds: ["IMPORTS"]`, `shape: edges` answers what a file imports: `to_file` for a resolved import, `to_name` for an unresolved import. In the shapes `names`, `edges`, and `outline`, `deps` is `{count}`, the number of dependency rows. Only `shape: full` lists the dependency rows. A call with only `path` equals `shape: full` with every kind. `edge_kinds: ["TYPE_REF"]` lists the type names that the signature of each node of the file names. `edge_kinds: ["READS"]` lists the module-level variables that each function, method, and class of the file reads. `edge_kinds: ["DEPENDS_ON"]` lists the dependencies of the package of a manifest file. `edge_kinds: ["REFERENCES"]` lists the foreign keys of the tables of a SQL file. |
| `hubs` | The nodes that most others depend on. The score of a node is its number of `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS` edges that target a node, in `direction` `in` (default; edges to the node), `out`, or `both`. A `USAGE` edge, a `TYPE_REF` edge, and an edge from a node to itself do not count. Both ends of an `IMPORTS` edge are `Module` nodes, so `IMPORTS` counts only when `kinds` includes `Module`. `kinds` (node kinds; default `Class`, `Function`, `Method`) and `path` (a byte prefix of the file) choose the nodes. A node with score 0 is absent. The order is the score, highest first, then the node id. `limit` defaults to 10. Result: `hubs` as `{items: [{id, name, kind, file, score}], truncated}`. |
| `cycles` | The dependency cycles of the view: each strongly connected component with two or more members, largest first, then by lowest node id. `level: file` (default): `File` nodes, with an edge from file `a` to file `b` when a node of `a` has a resolved `IMPORTS` edge to a node of `b`. `level: symbol`: `Class`, `Function`, `Method`, and `Variable` nodes, with the resolved `CALLS` edges between them. A self-import and a recursion are no cycle. `limit` (default 50) counts cycles. Result: `cycles` as `{items: [{size, members: [{id, name, file}]}], truncated}`. `members` has at most 500 entries, in id order, and `size` is the full count; an item with a cut `members` list has `truncated` true. |
| `communities` | The parts of the code: groups of `Class`, `Function`, `Method`, and `Variable` nodes that link more inside the group than outside it (see "Communities"). The input edges are the resolved `CALLS`, `INHERITS`, `IMPLEMENTS`, and `READS` edges between two different nodes. A node with no input edge is in no community. `limit` (default 50) counts communities. Result: `communities` as `{items: [{id, label, size, cohesion}], truncated}`, largest first, then by `id`, and `total`, the number of communities. |
| `get_community` | One community by its `id`: `{id, label, size, cohesion, members, edges}`. `members` is `{items: [{id, name, kind, file}], truncated}`: the members with the most internal edges come first, then by id. `edges` is `{items: [{kind, from, to, strength}], truncated}`: the input edges inside the community, in edge order. `limit` (default 50) applies to each list. An `id` that names no community gives the tool error `unknown community <id>`. |
| `bridges` | The input edges that join two different communities. An item is `{kind, strength, from: {id, name, file}, to: {id, name, file}, from_community, to_community, pair_edges, score}`. `pair_edges` is the number of input edges between the same two communities, in either direction. `score` is the product of the two community sizes. The order is `pair_edges`, lowest first, then `score`, highest first, then the edge in edge order. A single edge between two large parts thus comes first. `limit` defaults to 50. |
| `graph_report` | One Markdown page that maps the repository: the source commit, the node and edge counts, the `CALLS` share of `CALLS` and `USAGE`, the languages, the top 10 hubs, the file import cycles, the communities, the bridges, and up to 7 suggested questions that each name the tool to call. It takes no argument and returns `{text}`. The page has at most 16,000 bytes, and the same graph commit gives the same page. It uses the committed graph only, so `view.working` is `ignored`. It equals the output of `giraph report` when `view.exact` is true. |
| `commit_changes` | What one commit changed, by name, grouped by file. `rev` is any revision, such as a short sha. The base is the nearest first-parent ancestor with a graph commit; for a merge commit it is the first parent, so the answer holds what the merged branch brought in. Each file entry has `added`, `changed`, and `removed` lists of `{name, kind, qn?, sig?}`, a `moved` count, and `status` (`added` or `removed`) for a new or deleted file. `qn` is the name inside the file (for example `Server.call`), present only when it differs from `name`; `sig` is present only to tell overloads apart. A node whose only change is its line span counts in `moved` and is in no list. `path` keeps only the files whose path starts with it; `limit` caps the number of file entries. The result has `commit`, `parents`, `base`, and `engine_changed: true` when the base and the commit were indexed by different engines. It has no `view` block, reads no index store, and ignores uncommitted edits. A commit with no graph commit is an error that names `giraph backfill`. |
| `history` | The commits that changed a symbol or a file, by the rules of `commit_changes`, over every commit that `rev` (default `HEAD`) reaches. Merge commits give no items; the commits of a merged branch do. With `name`, each item is `{commit, change, file, kind, qn?}` for a node of that name; a node that goes to another file in one commit is one item with `change: moved` and `from`. Without `name`, each item is `{commit, change, file}` for a file under `path`; a rename is one item with `change: renamed` and `from`. `change` keeps only `added`, `changed`, `removed`, `moved`, or `renamed`. `order` is `newest` (default) or `oldest`. The result is `{changes: {items, truncated}, untagged, commits}`. `commits` maps the full sha of each commit of the items to `{subject, date}`: the first line of the commit message, cut at 72 characters, and the committer date as `YYYY-MM-DD`. An item does not repeat them. An item whose base is not the first parent carries `base`; an item of a commit whose two folds come from different engines carries `engine_changed: true`; `sig` tells overloads apart. `untagged` counts the commits with no graph commit or no tagged first-parent ancestor. The tool reads no index store and has no `view` block. |
| `query` | A small subgraph for a question in plain words. `question` is required. The tool splits `question` into words: it splits on each character that is not a letter or a digit, and at each camel-case boundary (`HTTPServer` gives `http` and `server`). It writes each word in lower case. It drops words of one character, English stopwords such as `how`, `the`, and `does`, and repeated words, and keeps the first 8 words. A question with no word left is the tool error `question has no search words`. Each `Function`, `Method`, `Class`, and `Variable` node gets a score for each word by the best tier that holds, in lower case: the name equals the word (8), the name starts with the word (4), the word is a word of a `.` segment of the `qn` (2), or the `qn` contains the word (1). The tier weight is multiplied by an integer weight of the word, which is higher for a rare word: `ilog2((nodes + 1) / (candidates + 1)) + 1`. A word with more than 2,000 candidates in one read gets the weight 1 and sets `truncated`. A node in a test path gets half of its score (at least 1) when no word is `test` or `tests`. A test path has a `/` segment `test`, `tests`, `testing`, `testdata`, `__tests__`, `spec`, or `specs`, or a file stem that starts with `test_` or ends with `_test`, `.test`, `_spec`, `.spec`, `Test`, or `Tests`. The seeds are the 5 nodes with the highest score above 0, with ties by node id. With the feature `embed` and a vector store, the top 3 hits of `semantic_search` are also seeds when the model is loaded. A `query` call never waits for the model: a call with a model that is not loaded starts the load and uses no meaning seeds. Then the result also depends on the vector store and on the model load. The walk goes from the seeds along `CALLS`, `READS`, `INHERITS`, and `IMPLEMENTS` edges to nodes, in both directions, up to `depth` steps (default 2, at most 8), and at most 500 nodes. It does not follow `USAGE`, `TYPE_REF`, `IMPORTS`, or `CONTAINS`. Each step gives half of the highest score of the nodes before it, at least 1, and then the test-path half. The tool then adds the seeds by score, then the walked nodes in the order of `mode`: `bfs` (default) by depth, then score, then id; `dfs` depth first under each seed, along the parent of each node from the walk. It stops at the first node that does not fit `budget` (default 2,000, at most 8,000 tokens of 4 bytes each), and sets `truncated`. The serialized `nodes` and `edges` together are at most `4 × budget` bytes plus 4. The result is `{seeds, nodes, edges, truncated}`. `seeds` lists `[index into nodes, score]`. A seed that the budget cut is `{id, name, score}`; such seeds come last, and `truncated` is true. `nodes` lists `{id, name, kind, file, span}`. `edges` lists `[from index, to index, kind]`, with indexes into `nodes`, in order of the indexes. A question that matches no node gives empty lists and no error. The same question at the same view gives the same bytes. |
| `branch_impact` | What a branch changes, and what else can break. `base` (default `main`) and `head` (default `HEAD`) are any revisions of the source repository. The tool finds their merge base `m` with `git merge-base --all`; with two or more bases, `m` is the byte-smallest sha. `changes` holds the file entries from `m` to `head`, by the rules of `commit_changes`. `affected` holds the nodes that reach a changed or removed node of `m` through reverse `CALLS`, `INHERITS`, `IMPLEMENTS`, `IMPORTS`, and `READS` edges, to `depth` (default 3) steps, with their smallest depth. The walk runs in the graph of `base`, so a caller that `base` added after `m` is in `affected`; then the result has `base_moved: true`. A changed node with a new id (for example a new signature) starts the walk from its old node. Added nodes have no dependents, and a changed node is never in `affected`. The walk follows proven edges only; use `impact` with `include_unproven` for one node. `shape: files` (the default) gives `{file, depth, count}` per file, in order of depth, then file; `shape: names` gives `{id, name, kind, file, depth}`. `limit` is the size of each page; the 1,000-node limit of `impact` applies to the whole walk. The result has `base`, `head`, and `merge_base` as full shas, and `engine_changed: true` when the graphs of `m` and `head` come from different engines; then `affected` also holds the extraction differences. It has no `view` block, reads no index store, and ignores uncommitted edits. A commit with no graph commit is an error that names `giraph backfill`. Two commits with no common ancestor give the error `no merge base of <base> and <head>`; in a shallow clone the error tells you to fetch more history. |
| `semantic_search` | Only with the feature `embed` and a vector store URL: the nodes nearest in meaning to a text query. See `docs/embedding-store.md`. |
| `doc_search` | The concepts of the committed documents of `source_head` whose `name` or `summary` contains `query`, without ASCII case. `query` is required; `limit` works as in the other tools. The order: the concepts whose `name` contains `query`, then the first path, `span`, and concept key. Each item is `{concept, paths, name, summary, span, mentions}`. `concept` is the key `<fp>:<blob>:<index>`, and `paths` lists the paths of the blob in byte order. The tool opens no index read transaction. See "Document tools". |
| `doc_links` | Takes exactly one of `node` (a node id) and `concept` (a concept key). With `node`: the concepts whose mentions name the node, in the order of `doc_search` without the name rule, each with `strength: "unproven"`. A node of a kind that is not a link target gives an empty list and `reason`. With `concept`: `{concept, mentions}`, where each mention is `{mention, nodes, truncated}` with at most `limit` nodes `{id, kind, name, qn, file, line, strength}`. A key whose blob is not in the view has empty `paths`. A malformed key, or a key with no entry, is a tool error. See "Document tools". |
| `findings` | The findings that agents recorded in this source worktree, newest first (see "Findings"). `node` keeps the findings that name that node id. `limit` and `truncated` work as in the other tools. An item is `{at, commit, node_ids, note?, outcome, question, v}`, plus `stale: true` when a node id of the finding names no node of the view. |
| `record_finding` | Records the outcome of a lead: `question`, `node_ids` (1 to 20 distinct node ids of the view), `outcome` (`useful`, `dead_end`, or `corrected`), and an optional `note`. The result is `{finding}` with the `view` block. Only `giraph mcp` on standard input and output lists this tool (see "Findings"). |

## Node text

`get_text` takes `id` (required) and `max_chars` (an integer from 1 to 64,000, default 8,000). It works for every node kind with a span. A `Folder` node and a node with the span `[0, 0]` give the error `node <id> has no text span`.

The tool reads the file of the node in one of two places:

- When the applied working delta adds the `File` node of the file, the tool reads the working tree file. It reads only a regular file, through the clean rule of the watcher (CRLF to LF under `text`, `eol`, or `text=auto`).
- Else, the tool reads the blob of the file at the source commit of the graph commit of the view (`graph_source`). A rejected working delta counts as no working delta.

The tool then compares the hash of the bytes with the body hash of the `File` node in the view. On a difference, it returns the error `file of node <id> changed since the last watcher cycle; retry`, and it returns no text. This occurs after an edit and before the next watcher cycle. Retry after the cycle.

`text` holds the lines of the span with their line ends, as UTF-8 (an invalid byte becomes U+FFFD). The tool keeps whole lines while the count of characters is at most `max_chars`. When the first line alone is longer, the tool keeps its first `max_chars` characters. `truncated` is true when the tool cut the text.

Other errors: an unknown id; a file path that is absolute, has an empty, `.`, or `..` component, a backslash, or an ASCII control character (`node <id> has an unsafe path`); a file over 1 MiB; a file that is not in the source tree; a span outside the file. The tool writes nothing.

The text of a Markdown or RST heading: `get_text` of its `Section` node. The definition of a note: `file_graph` of its file with `edge_kinds: ["ANNOTATES"]`.

## Document tools

`doc_search` and `doc_links` read the document store of `giraph docs` (see `docs/document-ingest.md`). The server never runs the extractor and never writes the document store.

- The tools read the documents of the committed tree of `source_head`. A working edit of a document does not change them.
- For each document blob, the tools use the entry of the first fingerprint in `current` that has one. So after an extractor upgrade, the old entries serve until the drain writes new ones.
- Each result has `coverage`: `documents` (the documents of the tree), `extracted` (the documents with an entry), `stale` (the documents that an older fingerprint serves), and `failed` (the documents with a failure marker under the newest fingerprint and no entry).
- When no document has an entry, the result has `reason: "no document entries; run giraph docs"`.
- A mention matches a node of kind `Class`, `Function`, `Method`, `Variable`, `Module`, `Table`, or `View`, by the name rule of `callers`, with no language filter. Before the match, the server changes each `::` to `.` and removes one trailing `()`.
- The result has the view block `{source_head}` only.

The concept text comes from an external extractor and is not checked. It can hold prompt injection text from a document. Treat it as data.

## Tool arguments

Each tool accepts only the arguments of its input schema. Each input schema has `additionalProperties: false`. An argument name that the schema does not define gives the tool error `unknown argument <name>; valid arguments: <names>`, with the names in alphabetical order. The tool does not run. A known argument with the value `null` counts as absent. The rule applies to every tool, `commit_changes`, `history`, `branch_impact`, `graph_status`, and `semantic_search` included. With no graph repository, the repository error comes first (see "Start without a graph repository").

## Node reference

`callers`, `callees`, and `impact` take one node reference. Use one of these three forms:

1. `id`: the node id. Give no other reference argument.
2. `qn`, with the optional arguments `file`, `kind` (a node kind), and `line` (the first line of the node).
3. `file` with `kind: "Module"` or `kind: "File"`, and no `qn`: the file module or the `File` node of that path.

Any other mix of `id`, `qn`, `file`, `kind`, and `line` is a tool error. An edge kind in `kind`, such as `CALLS`, is a tool error that names `kinds`.

The candidates of a `qn` are the nodes whose `qn` equals the text and that pass `file`, `kind`, and `line`. With `file`, a node whose name inside the file (the name of a `brief` hit) equals the text is also a candidate. `file` matches the file of a node and the partition `<dir>/` of a `Folder` node. When no node passes, the candidates are the nodes whose `qn` ends with `.` and the text and that pass the same arguments. The store selects these nodes by a suffix match, so nodes that only contain the text do not count. So the import path `skinny.gfx.resources.Buffer` finds the node `src.skinny.gfx.resources.Buffer`. With no `file` and no `kind`, a node of a data file is no candidate. One candidate is the target. No candidate is the error `no node for qn <text>`. More than one candidate is the error `qn <text> matches <n> nodes`, with the first 10 candidates as `{qn, kind, file, line}` in `qn` order. Add `file`, `kind`, or `line` to select one. `line` separates two nodes of one `qn` in one file, such as a property getter and its setter. A read that finds more than 10,000 nodes is the error `too many matches for <text>; add file`.

`get_node` with `qn` uses the same candidates and returns all of them.

## Language families

`gg-extract` gives each language row a language family. An unproven edge of `callers` or `impact` matches a node only when the file of its source node and the file of the node are in the same family. These rows share a family:

| Family | Rows |
|---|---|
| `c` | `c`, `cpp`, `cuda` |
| `ecmascript` | `javascript`, `typescript`, `tsx`, `arkts`, `vue`, `svelte`, `astro`, `html`, `qml` |
| `jvm` | `java`, `kotlin`, `scala`, `groovy` |
| `dotnet` | `csharp`, `fsharp` |
| `shader` | `glsl`, `hlsl`, `slang`, `wgsl` |
| `rust` | `rust`, `rustai` |
| `go` | `go`, `templ` |
| `php` | `php`, `blade` |
| `lua` | `lua`, `luau`, `teal`, `fennel` |
| `beam` | `erlang`, `elixir`, `gleam` |
| `cfml` | `cfml`, `cfscript` |
| `objectscript` | `objectscript_routine`, `objectscript_udl` |
| `verilog` | `verilog`, `systemverilog` |

Each other row is a family of its own, with the name of the row. A file with no language row is in the family `""`, which matches only itself. The rule hides a real call between two families, for example a call from Swift to C or through a foreign function interface. Set `cross_language: true` to see such calls.

## Shared names

With `include_unproven`, the result of `callers` and of `impact` has the top-level field `same_name` in each shape, `brief` included. `same_name` is the number of other nodes of the view that have the name of the node, a kind of the same class, and a file of the same language family. The kind classes are `Function` with `Method`, `Class`, `Variable`, `Table` with `View`, `Package`, and `Section`. A `Note` node has no class, so it has no `same_name`. For `impact`, the node is the start node. The count stops at 100. The field is absent when the count is 0, and when the node is a `File`, `Folder`, or `Module` node. A `same_name` value tells the agent that the unproven matches can belong to another node of the same name.

## The brief shape

`shape: brief` of `search_nodes`, `callers`, `callees`, and `impact` gives `groups` in place of `items`. The other top-level fields of the tool stay. Each group is `{file, hits}`; the file of a `Folder` node is `<dir>/`. The groups are in the byte order of `file`. The hits of a group are in the order of line, then name. A hit is a list: the name of the node inside its file (the `qn` rule of `commit_changes`, for example `HeadlessRenderer.__init__`), the first line of the node, and then the value of the tool. The file module has the name `<module>`, and the `File` node has the name `<file>`. A `brief` result holds no node id. `limit` counts hits. The 1 MiB limit of a result applies: the server removes whole hits from the end of the answer until it fits, removes empty groups, and sets `truncated: true`.

Example: `callers` with `include_unproven: true` and `shape: brief`:

```json
{"groups": [
  {"file": "src/skinny/headless.py", "hits": [["HeadlessRenderer.__init__", 156]]},
  {"file": "src/skinny/pbrt/parity.py", "hits": [["render_linear", 90, "?"]]}
], "truncated": false}
```

To ask about a hit, give its name as `qn`, its group as `file`, and its line as `line`. For example, call `callees` with `qn: "HeadlessRenderer.__init__"`, `file: "src/skinny/headless.py"`, and `line: 156`. Always give `line`: two nodes of one file can have the same name, also when only one of them is in the group. For a `<module>` hit, give `file` and `kind: "Module"`. For a `<file>` hit, give `file` and `kind: "File"`. Only two nodes with the same name on the same line of one file stay ambiguous; the error lists both.

## Hubs and cycles

`hubs` and `cycles` read the whole view on each call: every node and every edge of the kinds `CALLS`, `IMPLEMENTS`, `IMPORTS`, `INHERITS`, and `READS`. The cost grows with the size of the graph. The server keeps no cache of this read, because the working overlay changes it. Both tools see uncommitted edits, and the `view` block says so. The server writes nothing for these tools.

## Communities

`communities`, `get_community`, `bridges`, and `graph_report` use the committed graph of the view only. They do not read `WORKING.jsonl`, and their `view` block has `working: ignored`. So uncommitted edits do not change the communities, and an id stays the same while a user types.

The server finds the communities with a local search for high modularity at resolution 1. It visits the nodes in id order, it makes no random choice, and it breaks each tie by the lowest label. So the same graph commit gives the same bytes on every platform, in every process. Each community is connected by its input edges.

- The `id` of a community is the lowest node id of its members. It stays the same across commits while that member stays in the community.
- The `label` is the longest common prefix of whole `.` segments of the member qualified names. For example, `store.sqlite.open` and `store.sqlite.read` give `store.sqlite`. When that prefix is empty, the label is the `name` of the member with the most input edges, with the lowest id on a tie.
- When two communities have the same label, each of these labels gets the suffix ` (<name>)`, with the `name` of the member with the most input edges.
- The `cohesion` is the number of ordered member pairs `(u, v)` with an input edge from `u` to `v`, divided by `n * (n - 1)`, rounded to 3 decimals. A community of one node has the cohesion 0.

The server computes the communities of a graph commit once, on the first call, and keeps them in memory for the next calls. At most one computation runs at a time. A new graph commit replaces the value. The server writes nothing to the graph repository or to the index store for these tools. Each `giraph q communities` process computes the communities again.

## Limits

Limits: `limit` is 50 by default and 500 at most. `depth` is 3 by default and 8 at most. `impact` visits at most 1,000 nodes. With `include_unproven`, one `impact` call reads at most 8,000 edges that target a name; then the walk stops and `truncated` is true. A list that a limit cut has `truncated: true`. `path` admits at most 10,000 nodes, reads at most 50,000 edges in one read, and does at most 1,000 name reads for the unproven steps. When one of these limits cuts the search, `truncated` is true. Then `found: false` means that the search found no path within the limits, and a found path is not proven to be the shortest. A tool call that runs longer than 60 seconds ends with the error `timed out`. Set `GIRAPH_MCP_DEADLINE_SECS` to change that deadline.

## The view block

Each result except a `commit_changes`, `history`, or `branch_impact` result has a `view` object. It tells the agent which graph answered. `graph_status` gives every field. The other tools, `semantic_search` included, give a compact block: `source_head`, `exact`, `working`, and `engine_match`, and `graph_source` only when `exact` is false. Before OpenSpec change `compact-answers`, every tool gave every field.

| Field | Meaning |
|---|---|
| `source_head` | The commit that the source worktree has checked out. |
| `graph_rev` | The graph commit that answered. Only in `graph_status`. |
| `graph_source` | The source commit of `graph_rev`. It can be an ancestor of `source_head` also when `exact` is true: a commit that changes no graph content shares the graph commit of its ancestor. `graph_status` gives it. The other tools give it only when `exact` is false. |
| `exact` | `true` when `graph_rev` is the graph of `source_head`. `false` when the tag of `source_head` is missing; the server then uses the nearest tagged first-parent ancestor. The next hook run or watcher cycle makes the tag. |
| `working` | `applied` when the uncommitted edits are part of the answer. Else `absent`, `no_watcher`, `probe_error`, `stale_base`, or `invalid`. `ignored` for a tool that uses the committed graph only (`communities`, `get_community`, `bridges`, and `graph_report`): that tool does not read the uncommitted edits. |
| `engine_match` | `false` when the graph was made by another engine version. The graph is still correct for that engine. |
| `store`, `slot` | The index store backend and the slot of this worktree. Only in `graph_status`. |

## Findings

An agent can record the outcome of a lead with `record_finding`. A later session sees it with `findings`, and `get_node` adds a `findings` field to each node that has findings, for example `"findings": {"dead_end": 2}`. The field has one count per outcome and leaves out an outcome with no findings.

The server writes each finding as one JSON (JavaScript Object Notation) line to `<git dir>/giraph/findings.jsonl`. This is the state directory of the source worktree, so each source worktree has its own file. The line has the fields of the `findings` item and `v: 1`. `at` is the time in Unix seconds. `commit` is the `source_head` of the view.

Rules:

- The file is local. `giraph push` does not send it, and no graph commit holds it. The findings never change a graph answer.
- The server writes `findings.jsonl` and its index store, and nothing else. `record_finding` changes no ref, no object, no note, and no file of a graph worktree.
- Only `giraph mcp` on standard input and output lists and accepts `record_finding`. Another transport lists `findings` only. A call of `record_finding` there gives the error `unknown tool record_finding`.
- An id that names no node of the view gives the error `unknown node <id>`. The file then gets no line.
- One line is 4,096 bytes at most. A longer finding gives the error `finding too large: <n> bytes; the limit is 4096`.
- When the file is 8 MiB or larger, `record_finding` gives the error `findings.jsonl is full; delete it or move it`.
- Each append is one write call, so two servers can append at the same time. A line that does not parse is skipped.
- The append is at least once. After the error `timed out`, after a cancel, or after a write error, the finding can still be in the file. Call `findings` before you record the finding again.
- A rename, a move to another file, or a signature change gives a node a new id. The old findings then carry `stale: true`.

To remove all findings, delete `findings.jsonl`. `findings` then gives an empty list.

## Index store

The server keeps the graph of each worktree in an index store. The store is a cache: the graph repository stays the only source of truth, and you can delete the store at any time. No giraph command commits or pushes it.

One URL selects the store. Change the store with one line of configuration:

| Value | Store |
|---|---|
| `sqlite:` (default) | One SQLite file per worktree in `<graph repo>/.git/giraph/index/`. |
| `sqlite:<absolute directory>` | The same, in that directory. |
| `memory:` | No file. Each server start builds the graph again. |
| `postgres://…` | Reserved for a later change. Today it fails with `postgres index backend not built`. |

The server reads the URL from the first of these that is set:

1. The command option `giraph mcp --store <url>`.
2. The environment variable `GIRAPH_INDEX_URL`.
3. The git config key `giraph.indexUrl` in the source repository, for example:

   ```sh
   git config giraph.indexUrl memory:
   ```

4. The default, `sqlite:`.

Do not put a password in the git config key, because `.git/config` is a plain text file. The server refuses such a URL. A Postgres store takes its password from `PGPASSWORD` or `~/.pgpass`. The server never reads a store URL from `.giraph.toml`, because that file is repository content. Logs never show a password.

When the selected store does not open, the server logs the reason and uses `memory:` for that session. `graph_status` then shows `store_fallback`.

To remove the store, stop the servers and delete `<graph repo>/.git/giraph/index/`. Delete all `*.sqlite*` files of a worktree together.

## Environment variables

| Variable | Use |
|---|---|
| `GIRAPH_INDEX_URL` | The index store URL. |
| `GIRAPH_INDEX_NAMESPACE` | The namespace of the slots in a shared store. The default is `<host name>:<graph common directory>`. SQLite stores do not use it. |
| `GIRAPH_MCP_DEADLINE_SECS` | The deadline of one tool call, in seconds. The default is 60. |
| `GIRAPH_MCP_TOKEN` | The bearer token of `--http`, when `--token-file` is absent. |
