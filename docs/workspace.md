# giraph workspaces

A product can span more than one repository, for example a library `core`, a service `app` that uses it, and a client `cli`. One `giraph mcp` server can answer queries over all of them. A workspace file lists the repositories and their dependencies. The design is `openspec/changes/add-multi-repo-graph/design.md`.

Each repository keeps its own graph repository, tags, index store slot, view, and working overlay. No graph content of one repository goes into another. A link between two repositories is a value in an answer only, and it is always unproven.

## The workspace file

The file is TOML (Tom's Obvious Minimal Language). It holds one `[[repo]]` table for each source repository:

```toml
[[repo]]
name = "core"
path = "../core"

[[repo]]
name = "app"
path = "/home/u/src/app"
depends_on = ["core"]

[[repo]]
name = "cli"
path = "../cli"
depends_on = ["app"]
```

Rules:

- The file holds only `[[repo]]` tables. A table holds only `name`, `path`, and `depends_on`.
- `name` and `path` are strings. `depends_on` is an array of strings.
- A name matches `[a-z0-9][a-z0-9_-]{0,31}`, and each name is unique.
- A `depends_on` entry names another repository of the file, one time. A repository does not list itself.
- The dependencies have no cycle.
- The file lists 1 to 32 repositories.
- Each path is a source repository with a graph repository (`giraph init`).
- No two entries name one repository (one git common directory) or one graph repository.
- No two entries use one index store location (see "Index stores").

The server resolves the file path against its working directory. It resolves a relative `path` against the directory of the file, so one file gives the same repositories from each directory.

Put the file outside the repositories, because it names paths of one machine. The server reads the file one time at the start. Hooks, `giraph push`, `giraph fetch`, `giraph q`, and the watcher do not read it.

## Start the server

```sh
giraph mcp --workspace ~/work/product.toml
```

`--store`, `--vectors`, and `--model` apply to each repository. `--workspace` with `--project` is a usage error (exit status 2). `--http` with `--workspace` serves the workspace over HTTP.

At the start, the server writes these lines to standard error:

```text
giraph mcp: serving workspace <file>: app, cli, core (default app)
giraph mcp: opened <graph repository>
```

The second line comes one time for each repository. `(no default)` replaces `(default <name>)` when the working directory is in no repository of the workspace.

Each broken rule stops the start with exit status 1. The message has the form `workspace <file>: <rule>`, and it names the repository and the value. Examples:

```text
workspace w.toml: repo "app": unknown key "depend_on"
workspace w.toml: repo "app": depends_on names unknown repo "core"
workspace w.toml: dependency cycle app -> core -> app
workspace w.toml: repo "a" and repo "b" are one repository
```

### A repository without a graph repository

Each listed repository must have a graph repository at the start. The workspace has no late open. When one listed repository has no `giraph init`, each start of the server stops with exit status 1 and this message:

```text
workspace <file>: repo "<name>": no graph repository at <path>: run "giraph init" there (<cause>)
```

The MCP client then shows a server that does not start. A `giraph uninstall` in one listed repository has the same effect. Run `giraph init` in that repository, or remove it from the workspace file.

## The default repository

The server runs in a working directory. When that directory is in a worktree of a listed repository, that repository is the default repository. The default repository serves the worktree of the working directory, also a linked worktree. Thus its view follows the `HEAD` of that worktree.

A tool call without `repo` uses the default repository. When the workspace has no default repository, a call without `repo` fails:

```text
repo is required: <directory> is in no repository of the workspace; valid: app, cli, core
```

## The repo argument

With a workspace, each tool takes the optional argument `repo`, a name of the workspace. The schema lists the names as an `enum`.

| Call | Result |
|---|---|
| No `repo`, or `repo: "<name>"` | The result of that repository. `view` is the map `{<name>: <view block>}`. |
| `repo: "*"` | Only for `graph_status` and `search_nodes`. One part for each repository. |
| `callers` or `impact` with `dependents: true` | One part for each repository of the links (see "Links between repositories"). |

Every other tool is routed by `repo`, and `"*"` is not valid for it. `commit_changes`, `history`, and `branch_impact` have no `view` block, as without a workspace. `record_finding` writes the findings file of the worktree of the routed repository. `doc_search` and `doc_links` read the document store of the routed repository. `semantic_search` is in the tool list when one repository or more has a vector store. For a repository without one, it gives the tool error `no semantic_search for repo <name>`.

A result with parts has this form:

```json
{"repos": {
   "app":  {"items": [], "truncated": false},
   "core": {"items": [], "truncated": false}},
 "view": {"app": {}, "core": {}}}
```

Each part is the result of the tool for that repository, without `view`. `limit` applies to each part. The keys of `repos` and `view` are in byte order of the name. When a part of a repository other than the home repository fails, the part is `{"error": "<text>"}`, `view` has no entry for it, and the call succeeds. A failure of the home repository is a tool error.

The result of a call with parts is at most 1 MiB. The server cuts each part at its last whole item to an equal share of 1 MiB less the bytes of the view map and the wrapper. A cut part has `truncated` true.

Each part comes from one read transaction of one repository. The server does not give one moment for all repositories: a commit in `core` during a call can give a `core` part from before the commit. The view map tells which commit answered each part.

The resource `giraph://status` gives the `graph_status` result with `repo: "*"`.

The resource `giraph://report/<repo>` gives the `graph_report` page of repository `<repo>`. The resource `giraph://report` gives the page of the default repository. Without a default repository, a read of `giraph://report` fails.

## Links between repositories

A link goes from an edge of repository `a` to a node of repository `b` when all of these conditions are true:

- `a` lists `b` in `depends_on`. The rule is not transitive: `cli -> app -> core` gives no link from `cli` to `core`.
- The edge targets a name, and its kind is a link kind of the tool.
- The name matches the node by the rule of `callers`: it equals the name of the node, or it ends with `.` and the name.
- The source node is in a file of the language family of the node, unless `cross_language` is true.

A link is unproven. `dependents: true` needs `include_unproven: true`, else the call fails with `dependents needs include_unproven: links between repositories are unproven`.

`callers` with `dependents: true` reads `USAGE` links. The result has the part of the home repository `repo`, and one part for each repository that lists it. `same_name` is only in the home part.

`impact` with `dependents: true` walks from the home repository into each repository that depends on it, directly or through other repositories. The link kinds are the name kinds of the request, and `IMPORTS` when `kinds` is absent, is empty, or names `IMPORTS`. Each link is one step of depth. Each node has its smallest depth over all paths, through links and through edges inside one repository. Each repository has its own budget of 1,000 nodes and 8,000 name edges.

### The limit of IMPORTS links

The name target of an `IMPORTS` edge is its module path, and the source is the `Module` node of the importing file. The name rule splits on `.`. Thus an `IMPORTS` link matches only a module path whose segments are joined by `.`:

- Python (`from core.parser import parse` gives `core.parser.parse`) and Java give links.
- Rust paths (joined by `::`), Go import paths, and JavaScript or TypeScript specifiers give no `IMPORTS` link.

## Index stores

The server opens one index store for each repository by the rule of today: `--store`, then `GIRAPH_INDEX_URL`, then `giraph.indexUrl` of that repository, then `sqlite:`. The default `sqlite:` puts the files of each repository in its own graph repository, so the default is safe.

Two repositories must not use one store location: one SQLite directory, or one network store with one namespace. Each server open drops the slots of its location that are not its own, so a shared location would drop the slots of another repository. The server checks the locations before it opens a store:

```text
workspace w.toml: repo "app" and repo "core" use one store location <location>; give each repository its own store
```

Thus `--store sqlite:<directory>` with two or more repositories always stops the start. A network store with one `GIRAPH_INDEX_NAMESPACE` for each repository also stops the start, and the message names that variable.

## Watcher

Each repository applies the `WORKING.jsonl` of its own graph worktree. `view.<name>.working` gives the state for each repository. Start the watcher in each repository whose uncommitted edits you want to see.
