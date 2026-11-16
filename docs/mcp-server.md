# giraph MCP server

`giraph mcp` gives agents graph queries over the commit that a source worktree has checked out, plus the uncommitted edits that the watcher reports. It is a Model Context Protocol (MCP) server on standard input and output. The design is `openspec/changes/add-mcp-query-server/design.md`.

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

## Tools

| Tool | What it returns |
|---|---|
| `graph_status` | The view, the node, edge, and dep counts, and the engine fingerprints. |
| `search_nodes` | Nodes whose qualified name (`qn`) or `name` matches `query` by `substring`, `prefix`, or `exact`. Matching is byte-exact and case-sensitive. `shape: names` gives each node as `{id, kind, name, qn, file, span}`; use it to find a node and its `id`. |
| `get_node` | One node by `id`, or the nodes of a `qn`, with edge counts per kind. |
| `callers` | `CALLS` edges to a node (proven). With `include_unproven`, also `USAGE` edges whose name matches (unproven). `shape: names` gives each hit as `{kind, id, name, file}` of the caller, plus `to_name` for a `USAGE` edge. There, `kind` is the edge kind: `CALLS` is proven and `USAGE` is unproven. |
| `callees` | `CALLS` edges from a node with their targets, and `USAGE` edges with their names. `shape: names` gives each hit as `{kind, id, name, file}` of the target, or `{kind, to_name}` for a name target. There, `kind` is the edge kind. |
| `impact` | The nodes that reach a node through reverse edges, with their smallest depth. If `kinds` is absent, the kinds are `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS`; `kinds: []` means every kind. With `include_unproven`, it also follows the `USAGE`, `INHERITS`, `IMPLEMENTS`, and `TYPE_REF` edges that match the node name, for the kinds that `kinds` names. `USAGE` also joins when `kinds` names `CALLS`. The implementors of a trait or an interface: `kinds: ["IMPLEMENTS"]` and `include_unproven: true`. The functions, methods, fields, and types that take, return, or hold a type: `kinds: ["TYPE_REF"]`, `include_unproven: true`, and `depth: 1`. A `TYPE_REF` edge always targets a name, so the same call without `include_unproven` is empty. After an upgrade, a graph that an older binary wrote has no `TYPE_REF` edges until the next commit or the next watcher cycle; `graph_status` then shows `engine_match: false`. A declared implementation (an `implements` clause, an interface entry of Kotlin, Swift, or C#, a Scala `with`, a Ruby `include`) is an `IMPLEMENTS` edge, so `kinds: ["INHERITS"]` does not list it. In C#, the first base of a class is an `INHERITS` edge unless the same file defines that base as an interface, so name both kinds to list the implementors of a C# interface. `shape` sets the form of each item: `full` (the default) gives `{depth, node}` with every node field; `names` gives `{id, name, kind, file, depth}`; `files` groups the reached nodes by file (a folder as `<dir>/`) and gives `{file, depth, count}`, with the smallest depth and the number of nodes of that file, in order of depth, then file. Use `files` for the paths of the affected files or tests, and `names` for the affected symbols. The limit of 1,000 nodes applies before the grouping, so `truncated` has the same value in every shape. When `truncated` is true, a `count` is a lower bound and a file can be absent. |
| `file_graph` | The nodes of a file, their outgoing edges, the incoming edges from other files, and the deps of the file. `edge_kinds` (a list of edge kinds; absent or empty: every kind) keeps only those kinds in `out_edges` and `in_edges`, before the 500-item limit; it does not filter `deps`. `shape: names` gives each node as `{id, kind, name, qn, span}` and `out_edges` and `in_edges` as `{count, truncated}`; `deps` stay. `shape: outline` gives `nodes` as `{outline, truncated}`: `outline` maps each kind to the name of each node inside the file (`Group.adopt` for a method) and its first line, or a list of two or more lines when a kind and a name repeat. It has no ids, and it does not list the `File` node, the `Folder` node, or the file module; the edges and `deps` are as in `shape: names`. Use `shape: outline` to list the members of a file. `shape: edges` gives `nodes` as `{count, truncated}` and the edges and `deps` in full: with `edge_kinds: ["IMPORTS"]` it answers what a file depends on. An unresolved import has `to_name`; a resolved import has a node id in `to`, and its file is in `deps`. A call with only `path` equals `shape: full` with every kind. `edge_kinds: ["TYPE_REF"]` lists the type names that the signature of each node of the file names. |
| `commit_changes` | What one commit changed, by name, grouped by file. `rev` is any revision, such as a short sha. The base is the nearest first-parent ancestor with a graph commit; for a merge commit it is the first parent, so the answer holds what the merged branch brought in. Each file entry has `added`, `changed`, and `removed` lists of `{name, kind, qn?, sig?}`, a `moved` count, and `status` (`added` or `removed`) for a new or deleted file. `qn` is the name inside the file (for example `Server.call`), present only when it differs from `name`; `sig` is present only to tell overloads apart. A node whose only change is its line span counts in `moved` and is in no list. `path` keeps only the files whose path starts with it; `limit` caps the number of file entries. The result has `commit`, `parents`, `base`, and `engine_changed: true` when the base and the commit were indexed by different engines. It has no `view` block, reads no index store, and ignores uncommitted edits. A commit with no graph commit is an error that names `giraph backfill`. |
| `history` | The commits that changed a symbol or a file, by the rules of `commit_changes`, over every commit that `rev` (default `HEAD`) reaches. Merge commits give no items; the commits of a merged branch do. With `name`, each item is `{commit, change, file, kind, qn?}` for a node of that name; a node that goes to another file in one commit is one item with `change: moved` and `from`. Without `name`, each item is `{commit, change, file}` for a file under `path`; a rename is one item with `change: renamed` and `from`. `change` keeps only `added`, `changed`, `removed`, `moved`, or `renamed`. `order` is `newest` (default) or `oldest`. The result is `{changes: {items, truncated}, untagged}`. An item whose base is not the first parent carries `base`; an item of a commit whose two folds come from different engines carries `engine_changed: true`; `sig` tells overloads apart. `untagged` counts the commits with no graph commit or no tagged first-parent ancestor. The tool reads no index store and has no `view` block. |
| `semantic_search` | Only with the feature `embed` and a vector store URL: the nodes nearest in meaning to a text query. See `docs/embedding-store.md`. |

Limits: `limit` is 50 by default and 500 at most. `depth` is 3 by default and 8 at most. `impact` visits at most 1,000 nodes. A list that a limit cut has `truncated: true`. A tool call that runs longer than 60 seconds ends with the error `timed out`. Set `GIRAPH_MCP_DEADLINE_SECS` to change that deadline.

## The view block

Each result except a `commit_changes` or `history` result has a `view` object. It tells the agent which graph answered. `graph_status` gives every field. The other tools, `semantic_search` included, give a compact block: `source_head`, `exact`, `working`, and `engine_match`, and `graph_source` only when `exact` is false. Before OpenSpec change `compact-answers`, every tool gave every field.

| Field | Meaning |
|---|---|
| `source_head` | The commit that the source worktree has checked out. |
| `graph_rev` | The graph commit that answered. Only in `graph_status`. |
| `graph_source` | The source commit of `graph_rev`. It can be an ancestor of `source_head` also when `exact` is true: a commit that changes no graph content shares the graph commit of its ancestor. `graph_status` gives it. The other tools give it only when `exact` is false. |
| `exact` | `true` when `graph_rev` is the graph of `source_head`. `false` when the tag of `source_head` is missing; the server then uses the nearest tagged first-parent ancestor. The next hook run or watcher cycle makes the tag. |
| `working` | `applied` when the uncommitted edits are part of the answer. Else `absent`, `no_watcher`, `probe_error`, `stale_base`, or `invalid`. |
| `engine_match` | `false` when the graph was made by another engine version. The graph is still correct for that engine. |
| `store`, `slot` | The index store backend and the slot of this worktree. Only in `graph_status`. |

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
