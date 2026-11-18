# Design: add-multi-repo-graph

## Context

`giraph mcp` serves one source worktree. One `serve::Server` owns the pipeline of one tool call: the view (`view::resolve`), the slot advance (`serve::advance::read_at`), the working overlay (`view::working`, `query::overlay::Overlay`), and the tool (`serve::tools::call`). One `Server` holds one `GraphRepo`, one index store, one `SlotKey`, and its view, working, and fold caches.

This change adds a workspace: a set of named source repositories that one server process reads. It also adds an unproven link rule between the graphs of two repositories.

Source snapshot: branch `graphify-features`, base commit `f6df25f`. Serena was not loaded for this agent, so the code reads used Read and Grep.

## Goals and non-goals

Goals:

- One server process answers queries over many source repositories.
- Each repository keeps its own graph repository, tags, view, store slot, and working overlay.
- `callers` and `impact` find unproven uses of a node in the repositories that depend on its repository.
- A server without `--workspace` gives the same bytes as before this change.

Non-goals:

- A shared graph repository for many source repositories.
- Proven links between repositories. They need package resolution (`add-schema-and-package-nodes`).
- Outgoing links in `callees`. `callees` already gives the `to_name` of each name target.
- A merged fold of many repositories. The fold stays per repository.
- Workspace knowledge in hooks, `giraph push`, `giraph fetch`, `giraph q`, or the watcher.

## Decisions

### D1. Composition: a workspace of whole servers

The workspace runtime holds one complete `Server` for each repository. It does not split a `Server` into per-repository parts.

```text
main.rs  mcp --workspace <file> [--store] [--vectors] [--model]
   |
   v
workspace::load(file) ----------------> Workspace file model (pure; D2)
   |
   v
serve::multi::Multi::open(cwd, model, flags)            (D3, D4)
   |   for each entry, in name order:
   |     repo::marker::open(path) -> GraphRepo
   |     Server::open_flags(repo, flags) -> Arc<Server>
   |   serve::store_location(...) for each Server; refuse equal locations
   v
Session { mode: Workspace(Arc<Multi>) }
   |
   | tools/call(name, args)
   v
Multi::call  1. check args against the workspace schema   (D6)
             2. apply the repo, "*", and dependents rules
             3. remove the keys repo and dependents
             -- route -->  Server::call                    (one repository)
             -- fan out -> Server::on_view, per repository,
                           then Multi assembles the parts  (D6, D7)
```

Ownership:

| Module | Owns |
|---|---|
| `crates/giraph/src/workspace.rs` (new) | The TOML (Tom's Obvious Minimal Language) parse, the name rules, the dependency rules, the cycle check, and the topological order. Pure: no git, no store. |
| `crates/giraph/src/serve/multi.rs` (new) | The map from name to `Arc<Server>`, the default repository, the open checks that need git and the store (D3, D4), and the workspace tool schemas (`repo`, `dependents`, the union for `semantic_search`, the workspace text of the `impact` budget). It also owns the argument check against those schemas, the `repo` rules, the routing, the fan-out, the parts, the view map, the size cut of an assembled result, and `Multi::close`. |
| `crates/giraph/src/serve/mod.rs` | `Session` gets a second mode. `Server` gets `on_view` (D5). `view_block` stays the one owner of one view block. `store_location` (D4) sits beside `store_args`, and the HTTP multi-project start uses it too. |
| `crates/giraph/src/serve/tools.rs` | The part renderers for the link hits of `callers` and `impact`, in the shape of the request. `tools::list` and `check_args` do not change. |
| `crates/giraph/src/query/mod.rs` | The link read (`links_to`) and the bucketed seeded walk (`impact_seeded`, D7). Query semantics stay in `query`. |
| `crates/giraph/src/main.rs` | The `--workspace` option. |

`view.rs` and `store/` do not change. Each `Server` already has its own `ViewCache`, `WorkingCache`, `FoldCache`, store, slot, and advance lock. Thus "one view per repository" comes from the composition. "One slot per repository" comes from the composition and the location check of D4.

`serve::multi` is the one owner of the workspace arguments, as the HTTP `Registry` is the one owner of `project` (`add-http-mcp-transport` D5). The single-repository modules never see `repo` or `dependents`. Thus the single-mode bytes cannot change.

Trade-off: a `Server` per repository costs one store connection and one fold cache per repository. Discarded alternative: one `Server` with maps of caches by repository. That alternative changes every field of `Server` and every call path of the single-repository mode.

### D2. The workspace file

The file is TOML. It holds only `[[repo]]` tables:

```toml
[[repo]]
name = "core"
path = "../core"

[[repo]]
name = "app"
path = "/home/u/src/app"
depends_on = ["core"]
```

`workspace::load` applies these rules. Each broken rule stops the start with exit status 1. The message has the form `workspace <file>: <rule>`, and it names the repository and the value.

| Rule | Message example |
|---|---|
| The file is valid TOML. | `workspace w.toml: not valid TOML: <cause>` |
| The top level holds only `repo`, and `repo` is an array of tables. | `workspace w.toml: unknown key "repos"` |
| A table holds only `name`, `path`, and `depends_on`. | `workspace w.toml: repo "app": unknown key "depend_on"` |
| `name` and `path` are strings, and `depends_on` is an array of strings. | `workspace w.toml: repo 2: name is not a string` |
| A name matches `[a-z0-9][a-z0-9_-]{0,31}`. | `workspace w.toml: repo "App": name must match [a-z0-9][a-z0-9_-]{0,31}` |
| A name is unique. | `workspace w.toml: repo "app" is listed twice` |
| A `depends_on` entry names a repository of the file. | `workspace w.toml: repo "app": depends_on names unknown repo "core"` |
| A repository does not list itself or one name twice. | `workspace w.toml: repo "app": depends_on lists "app"` |
| The dependencies have no cycle. | `workspace w.toml: dependency cycle app -> core -> app` |
| The file lists 1 to 32 repositories. | `workspace w.toml: 0 repositories; list 1 to 32` |

Path resolution has two steps. First, the server resolves the workspace file path against the working directory. Then it resolves each relative `path` against the directory of the workspace file. Thus one file gives the same repositories from each directory.

The name pattern excludes `*`, so `*` is never a repository name. The limit of 32 bounds the open stores and fold caches of one process (see "Resource budgets").

The cycle check finds the cycle by a depth-first walk in name order, and the message gives the first cycle that the walk finds. Thus the message is deterministic.

`workspace::order(names)` gives the topological order of a set of repositories: dependencies first, ties in byte order of the name (Kahn's algorithm with a sorted ready set). D7 uses it.

The parser is `toml_edit` with only its `parse` feature. `Cargo.lock` holds `toml_edit` only through `proc-macro-crate`, and no build with the default features links it (`cargo tree -i toml_edit` prints nothing). Thus the direct dependency adds four crates to the default build: `toml_edit`, `toml_parser`, `toml_datetime`, and `winnow`. Their licenses are on the accepted list. The repository has no `THIRD_PARTY_LICENSES.md`. `cargo about generate` writes their notices at release time.

Discarded alternative 1: a hand parser like the one-key parser of `.giraph.toml` in `init.rs`. Arrays of tables and string escapes are not a one-line rule. Discarded alternative 2: a JSON workspace file. It uses `serde_json`, which is already linked, so it adds no crate. The proposal names a TOML file, and a person writes this file by hand, so the design keeps TOML. The proposal owner can change to JSON before implementation; only `workspace.rs` and the docs change then.

The server does not refuse a workspace file inside a listed repository. The user names the file on the command line, so the file is not repository content that the server finds by itself. `docs/workspace.md` recommends a place outside the repositories, because the file names paths of one machine.

### D3. The open checks and the default repository

`Multi::open` runs after `workspace::load`. It opens the repositories in name order and applies these rules. Each broken rule stops the start with exit status 1.

1. `repo::marker::open(path)` gives a `GraphRepo`. No graph repository, a git error, or a path that does not exist stops the start: `workspace w.toml: repo "core": no graph repository at <path>: run "giraph init" there (<cause>)`.
2. No two entries have the same canonical source git common directory. Two names for one repository would give each answer two times: `workspace w.toml: repo "a" and repo "b" are one repository`.
3. No two entries have the same canonical graph repository path. This is a non-goal guard: `workspace w.toml: repo "a" and repo "b" share the graph repository <path>`.
4. No two entries have the same store location (D4).

Rules 2 and 3 and the default repository compare canonical paths (`std::fs::canonicalize`), as `marker::check` does. On macOS, `/tmp` and `/private/tmp` name one directory with two strings, and a string compare misses that.

The workspace mode has no closed state of `mcp-serve-without-graph`. Each repository opens at the start, or the start fails. Trade-off: a workspace with one repository before `giraph init` does not start. Discarded alternative: a late open per repository. It adds a per-repository state machine for a set that the user writes by hand.

Effect of that trade-off: a missing `giraph init` in one listed repository, or a `giraph uninstall` there (`add-uninstall-command`), makes each start of the workspace server exit 1 with the message of rule 1. The MCP client then shows a server that does not start. `docs/workspace.md` documents this effect with the exact message.

The default repository: the server runs `marker::open(cwd)`. When that call fails, the workspace has no default repository, and the start does not fail. When it gives a repository whose canonical source git common directory equals the common directory of entry `E`, then `E` is the default repository. `E` then uses the `GraphRepo` of the working directory, so the view of `E` follows the `HEAD` of the worktree that started the server. This keeps "the repository of the current worktree, as today" for a linked worktree, such as `.claude/worktrees/x` of `app`. When no entry matches, the workspace has no default repository. Then each tool call without `repo` fails with `repo is required: <cwd> is in no repository of the workspace; valid: app, core`.

The start log has one line for the workspace and one line for each open repository:

```text
giraph mcp: serving workspace <file>: app, core (default app)
giraph mcp: opened <graph repository>
```

`Multi::close` closes the store of each `Server` in name order. `Session::close` calls it in the workspace mode.

### D4. Stores: one location per repository, with a check, without a new layout

Each `Server::open_flags` resolves its store URL by the rule of today: `--store`, then `GIRAPH_INDEX_URL`, then `giraph.indexUrl` of that repository, then `sqlite:`. The `--store`, `--vectors`, and `--model` options apply to each repository.

The check compares store locations, not slots. A store location is the place that holds the slots of one namespace:

| Backend | Store location |
|---|---|
| SQLite | The canonical resolved directory. |
| Network store (Postgres) | The URL without its password, and the namespace. |
| `memory:` | None. Each `Server` has its own memory store. |

The worktree id is not part of the location. `serve::store_location(url, opts, dir)` computes the location from the output of `store_args`. `Multi::open` refuses two equal locations: `workspace w.toml: repo "app" and repo "core" use one store location <location>; give each repository its own store`. When `GIRAPH_INDEX_NAMESPACE` is set and two network locations are equal, the message adds `(GIRAPH_INDEX_NAMESPACE gives every repository one namespace)`.

Why the location and not the slot: `Server::open` runs `prune_slots` (`serve/mod.rs`). It drops each slot of its namespace that is not `main` and not a live linked worktree of its own graph repository. Every SQLite slot has the namespace `local` (`store/url.rs`), and `slot_files` lists every file of the directory (`store/sqlite.rs`). Example: `--store sqlite:/x`, `app` serves slot `main`, and `core` is the default repository in its linked worktree `w1`. The slot keys `(/x, main)` and `(/x, w1)` differ. But the open of `app` drops `/x/w1.sqlite`, because `w1` is not a worktree of `app`. The TLA+ counterexample `design-d4.cfg` shows this violation of `Isolation` in 3 states. A network store with one namespace for two repositories has the same failure.

The default `sqlite:` puts the files in `<graph repo common dir>/giraph/index/`, so two repositories never share a location. The default namespace of a network store is `<host>:<graph repo>/.git`, so it also differs for each repository. Two cases can share a location:

- `sqlite:<absolute directory>` for two repositories.
- A network store with one `GIRAPH_INDEX_NAMESPACE` for each repository.

The HTTP multi-project start (`add-http-mcp-transport` D6) calls the same `store_location` for each project after `store_args`. That rule today reads only `--store` and `GIRAPH_INDEX_URL`. It thus misses the `giraph.indexUrl` of each project and one `GIRAPH_INDEX_NAMESPACE` on Postgres. One function gives both starts one rule.

Trade-off: `--store sqlite:/x` with two or more repositories always fails. Discarded alternative: a subdirectory per repository name, such as `/x/app/`. It gives the same repository a different slot file in single mode and in workspace mode, and the name is a workspace property, not a repository property. Single mode keeps the shared-directory risk of today. This change does not fix that risk.

### D5. `Server::on_view`: one owner of the per-repository pipeline

`Server::call_once` today runs the view, the advance, the working overlay, the validator, the tool, and the view block in one function. This change splits it:

```rust
// Contract (the implementation can differ in detail).
pub struct ViewOpts {
    pub full_view: bool,      // the eight-key view block of graph_status
    pub committed_only: bool, // no WORKING.jsonl read (add-community-detection D6)
}
pub struct ViewCtx<'a> {
    pub base: &'a Base,                // graph_rev, source_head, exact, ...
    pub fold_fp: Option<[u8; 16]>,
    pub working: &'a str,              // the state of view.working
    pub applied: Option<&'a Records>,  // the applied working records
    pub fallback: Option<&'a str>,     // the store fallback reason
}
async fn on_view<T>(
    &self,
    opts: ViewOpts,
    // The guard: see "The guard argument" below.
    op: impl AsyncFn(&mut Overlay<'_, Txn>, &ViewCtx<'_>, Option<OwnedMutexGuard<()>>)
        -> Result<T, ToolError>,
) -> Result<(T, Value /* view block */), ToolError>;
```

`on_view` owns the view resolution, the advance, the working overlay, the validator, the retry after a `CORRUPT` store error, and the view block. `graph_status` reads `fold_fp` and `fallback` from `ViewCtx`. `semantic_search` reads `base.graph_rev` and the applied records from `ViewCtx`. `call_once` becomes `on_view(opts, |o, ctx, guard| tools::call(o, ctx, guard, name, args))`, and it then adds the view block and runs `tools::cap` as today. The fan-out of D6 and D7 calls `on_view` with other operations. Thus each per-repository phase gets the same pipeline, the same working rule, and the same corrupt-slot retry. No caller copies them.

With `committed_only: true`, `on_view` does not read `WORKING.jsonl`, and `view.working` gets the value that `add-community-detection` D6 defines. `add-community-detection` lands first and has the caller with `committed_only: true` (`communities`, `get_community`, `bridges`).

**The gate step of `committed_only`** (`add-community-detection` D6 and D7, `design_gate.cfg`). When `committed_only` is true, `on_view` runs these steps for each attempt:

1. `self.base()` gives `base`. The memo key is `base.graph_rev`, captured once for the attempt.
2. When the memo holds the key, the attempt takes no gate.
3. Else the attempt takes an owned guard with `gate.clone().lock_owned()`, then reads the memo again. A hit drops the guard.
4. Then `read_at`. The gate step comes before `read_at`, so an attempt that waits for the gate holds no reader connection.

The corrupt-slot retry runs all four steps again, because the first `op` call can consume the guard. Without this step, a move of the route into `on_view` brings back the duplicate `detect` (`NoDuplicateCompute`) or the pool pressure of a gate after `read_at`.

**The memo argument.** The signature of `op` with the result of the gate step is:

```rust
op: impl AsyncFn(&mut Overlay<'_, Txn>, &ViewCtx<'_>, Option<Known>)
    -> Result<T, ToolError>,
```

`Known` is `Hit(Arc<Communities>)` or `Miss(OwnedMutexGuard<()>)`. `on_view` passes it by value for each attempt, because `op` moves the guard into `spawn_blocking`. It is `None` when `committed_only` is false. A hit gives the value of the memo at the pinned key, so the op never reads the memo again and never takes the gate after `read_at`. A later replacement of the one-entry memo does not change that value. `ViewCtx::base` gives the op the key that `read_at` pinned, so the op does not call `self.base()` again (`design_keybug.cfg`).

`op` is `AsyncFn`, not `AsyncFnOnce`, because the corrupt-slot retry runs it a second time. The workspace edition is 2024 with `rust-version` 1.99, so async closures are available.

The `op` contract: `op` does not change state that it captures. It gives its result only as the return value. The caller merges that value after `on_view` returns. Thus the retry cannot apply a part two times.

One `on_view` call holds one read transaction of one repository. The fan-out never holds two transactions at the same time (D7).

`add-work-memory`, `add-ranked-query`, and `add-community-detection` add match arms to `call_once`. Those arms move into the `op` of `on_view`. Task 3.1 lands the split first, so those changes can rebase onto it.

### D6. Tool arguments and result shape

Without `--workspace`, no `Multi` exists, and `tools::list` and `check_args` do not change. A `repo` or `dependents` argument then gives the existing error `unknown argument repo; valid arguments: ...`. No new code path exists for that case.

With `--workspace`, `Multi` builds the workspace schemas. The base is the tool list of the first repository in name order. `semantic_search` is in the list when one repository or more has a vector store. `Multi` adds to each schema:

| Argument | Tools | Values |
|---|---|---|
| `repo` | every tool | A repository name. `*` is also valid for `graph_status` and `search_nodes`. The schema gives the names as an `enum`, in byte order, with `*` last where valid. |
| `dependents` | `callers`, `impact` | Boolean, default `false`. It needs `include_unproven: true`. |

In the workspace schema of `impact`, `Multi` changes the sentence "One call reads at most 8,000 of these name edges" to "One call reads at most 8,000 of these name edges in each repository". The single-mode text does not change.

`Multi::call` runs these steps:

1. It finds the tool in the workspace schemas, or it gives `unknown tool <name>`.
2. It runs `check_args` against the workspace schema.
3. It applies the rules of `repo`, `*`, and `dependents` (this section and "Error cases").
4. It removes `repo` and `dependents` from the arguments.
5. For a routed call, it runs `Server::call`. That function checks the arguments against the single-repository schema, and they pass, because step 4 removed both keys.
6. For a fan-out, it runs `Server::on_view` for each part (D7).

Routing:

| Call | Result |
|---|---|
| No `repo`, or `repo: "<name>"`, no `dependents` | `Server::call` of that repository. The result is the single-repository result, but `view` is the map `{<name>: <view block>}`. |
| `repo: "*"` (`graph_status`, `search_nodes`) | One part per repository (D7). |
| `dependents: true` | The node reference resolves in `repo`, the home repository. The parts are in the next table (D7). |
| `commit_changes`, `history`, `branch_impact` (`add-branch-impact-tool`) | Routed by `repo`. `*` is not valid. No `view` block, as today. |
| `semantic_search` | Routed by `repo`. `*` is not valid. A repository without a vector store gives `no semantic_search for repo <name>`. |
| `record_finding` (`add-work-memory`) | Routed by `repo`. `*` is not valid for this write tool. It writes `<git dir>/giraph/findings.jsonl` of the source worktree of the routed `Server`. For the default repository, that is the worktree of the working directory. |
| `doc_search`, `doc_links` (`add-document-ingest`) | Routed by `repo`. `*` is not valid. Each graph repository has its own document store. Links from a concept to code in another repository are out of scope. |
| Every other tool, also the tools of later changes | Routed by `repo`. `*` is not valid. A later change that wants `*` or `dependents` for its tool makes its own decision. |

The set of parts is known before any walk starts:

| Call | Parts |
|---|---|
| `repo: "*"` | Each repository of the workspace. |
| `callers` with `dependents: true` | The home repository `h`, and each repository whose `depends_on` lists `h`. |
| `impact` with `dependents: true` | Each repository of `R` (D7). |

A part with no hit is an empty page in the shape of the request, for example `{"items": [], "truncated": false}`.

`dependents: true` without `include_unproven: true` is the tool error `dependents needs include_unproven: links between repositories are unproven`. A link is always unproven, so the call would give no link, and a silent empty answer misleads an agent.

The fan-out result:

```json
{"repos": {
   "app":  {"items": [...], "truncated": false},
   "core": {"items": [...], "truncated": false}},
 "view": {"app": {...}, "core": {...}}}
```

Each part is the result of the single-repository tool for that repository, without `view`. Every shape (`full`, `names`, `files`, `brief`) keeps its form inside the part. `Multi` inserts the keys of `repos` and `view` in name order from a `BTreeMap`. Thus the bytes are the same with either `serde_json` map type. Today `serde_json` has no `preserve_order` at run time: the build dependency of `tree-sitter` enables it, and resolver 3 keeps that feature off the runtime `serde_json`. The design does not depend on that detail.

A repository other than the home repository can fail, for example with `no graph for this worktree`. Its part is then `{"error": "<text>"}`, and `view` has no entry for it. The call is not a tool error. A failure of the home repository, or of `repo` in a routed call, is a tool error. In the walk of `impact`, a failed part also makes each later part that lists it a lower bound (D7 "Budgets").

Trade-off: parts by repository in place of one flat list with `repo` on each item. Discarded alternative: a flat merged list. It needs a merge key for each tool and each shape, and two `brief` groups of one path (`src/lib.rs` in two repositories) collide. With parts, each part has the exact bytes of a single-repository answer, and one test can compare them.

`limit` applies to each part. One repository thus does not hide the others. `total` of `search_nodes` stays per part. `same_name` is only in the home part of `callers` and `impact`, because it counts the nodes of the home view that share the name of the start node.

The 1 MiB result limit applies to the whole result:

1. `Multi` runs each part without a size cut, and it keeps the view block of each part.
2. It builds the view map.
3. It measures `wrapper`: the bytes of the assembled result with each part replaced by `{}`.
4. The budget of each part is `floor((MAX_RESULT - wrapper) / parts)`. The wrapper holds the view map.
5. `tools::cap(part, budget)` cuts each part by its own rule, before assembly. Thus a `brief` part gets the `groups` cut, and `truncated` stays correct in each part.

For a routed call, `Server::call` cuts the result with its single `view` block. `Multi` then replaces `view` with the map and runs `tools::cap(result, MAX_RESULT)` one more time. A result under the limit does not change.

A part equals a single-repository answer only when no size cut touches the part or that answer.

### D7. The link rule and the fan-out walks

A link goes from an edge `e` of repository `a` to a node `n` of repository `b` when all of these hold:

- `a` lists `b` in `depends_on`. The rule is not transitive: `c -> app -> core` gives no link from `c` to `core`.
- `e` targets a name (`Target::Name`), and its kind is one of the kinds of the request (below).
- The name matches `n` by the `callers` rule (`query::name_hit`): equal to the name of `n`, or it ends with `.` and the name of `n`.
- The source node of `e` is in a file of the language family of `n`, unless `cross_language` is true.

A link is unproven. In shape `full`, the edge of a link has `strength` `unproven` when its kind is `USAGE`, as today. In shape `brief`, a `callers` link hit has the marker `"?"`.

`query::links_to(r, targets, kinds, cross_language, budget)` reads the links in one repository. `targets` is a list of `(Node, depth)` of another repository. It runs one `edges_to_last` read for the `last_name` keys of the targets, filters by `name_hit` and the family, reads the source nodes, and gives each source node with `1 + the smallest depth of a target that it matches`. It is the same read as the name step of `query::impact`, so the two rules cannot drift. The implementer extracts the shared step into one function.

The kinds of a link:

| Tool | Link kinds |
|---|---|
| `callers` | `USAGE` |
| `impact` | The name kinds of the request (`USAGE`, `INHERITS`, `IMPLEMENTS`, `TYPE_REF`, by the rule of today), and also `IMPORTS` when `kinds` names `IMPORTS`, is empty, or is absent. |

`IMPORTS` joins only between repositories. Inside one repository, the resolver turns an import of a local file into a node edge. Across repositories, the resolver of `app` never sees the files of `core`, so an import of `core` is always a name target. Single-repository `impact` does not change.

Limit of `IMPORTS` links: the name target of an `IMPORTS` edge is its `module_path`, and its source is always the `Module` node of the importing file (`graph/build.rs`). `name_hit` and `last_segment` split on `.`. Thus an `IMPORTS` link matches only module paths with `.` separators. Python (`from core.parser import parse` gives `core.parser.parse`) and Java give links. Rust paths (joined by `::`), Go import paths, and JavaScript or TypeScript specifiers give no `IMPORTS` link. `add-schema-and-package-nodes` owns the normalization of the other import forms. `docs/workspace.md` states this limit.

`callers` with `dependents: true`:

1. In the home repository `h`, `on_view` resolves the node reference to node `n` and runs `callers` as today. That is the home part.
2. For each repository `a` whose `depends_on` lists `h`, in name order, `on_view` runs `links_to(a, [(n, 0)], [USAGE], ...)` with the budget `limit + 1`. The renderer of `callers` turns the hits into the part of `a`, in the shape of the request.

`impact` with `dependents: true`:

1. `R` is `h` with each repository that depends on `h`, directly or through other repositories. `workspace::order(R)` sorts it: dependencies first, ties by name.
2. For `h`, the seeds are the start set of today (the start node, or each node of its partition for a `File` or `Module` start), at depth 0.
3. For each later repository `a` of the order, the seeds are the `links_to` hits in `a` for the reached nodes of each repository `b` that `a` lists, where `b` is in `R`. Only reached nodes with a depth below the `depth` limit are targets. A node that two targets reach keeps its smallest depth.
4. `query::impact_seeded(r, seeds, kinds, include_unproven, cross_language, depth)` walks inside `a` by the bucketed rule below.
5. The reached nodes of `a` are the part of `a`, and they are the targets for the repositories after `a`.

The bucketed rule of `impact_seeded`. `seeds` is a `BTreeMap` from node id to depth.

- `level(0)` is the seeds at depth 0.
- For `d` in `1..=depth`, `level(d)` is the seeds at depth `d`, plus the reverse neighbours of `level(d-1)`, minus each node that an earlier level holds.
- Each node keeps the first `d` at which it appears. That `d` is its smallest depth.
- A seed at depth 0 is a start. It is never a hit.
- Every other node of a level is a hit, and it counts toward `IMPACT_MAX`. Thus a seed at depth 1 or more is a hit.
- The walk expands only the levels below `depth`.

`impact` of today is `impact_seeded` with the start set at depth 0. Its results do not change.

Why buckets: a direct port of `query::impact` puts all seeds in the seen set at the start, and it numbers each level by the loop index (`query/mod.rs`). `walk-naive.cfg` gives a counterexample at depth 3: the graph `{c2->c1, c3->c2, a1->c1, a2->c3, a2->a1}`, where `x->y` means that `x` reaches `y`. `a2` is a link seed at depth 3, through `c3` at depth 2. `a1` is a seed at depth 1, and it reaches `a2` at depth 2. The direct port keeps 3, but the correct depth is 2. A literal port is worse: it numbers every expansion from level 1. `walk.cfg` and `walk-both.cfg` show that the bucketed rule equals one breadth-first search over the union of the graphs, for each of 8,192 graphs.

The walk visits each repository one time, in one `on_view` call. The depth of a node is exact: a link goes only from a dependent to a dependency, and the dependencies have no cycle (D2). Thus each path into `a` comes from a repository before `a` in the order, or from inside `a`. When a repository is processed, the depths of all repositories before it are final, and the bucketed rule merges the two kinds of path.

One owner of the walk: `add-branch-impact-tool` adds `query::impact_from(r, starts, ...)`, with each start at depth 0. That function is `impact_seeded` with each seed at depth 0, and `impact` is a wrapper of it. The change that lands first adds `impact_seeded` with the bucketed rule. The second change calls it and adds no second walk. The unit tests of both changes merge into one list (see "Test plan").

Budgets: each repository has its own budget of 1,000 nodes (`IMPACT_MAX`) and 8,000 name edges (`IMPACT_NAME_EDGES`). The link reads count against the budget of the repository that they read. A repository that reaches its budget sets `truncated` in its part, and its cut nodes are no targets for later repositories. A repository `a` of the walk that lists a repository of `R` whose part failed or has `truncated` true gets `truncated: true` in its part, because its targets are a lower bound. The rule applies again to each repository after `a`. Without it, a part after a failed repository is an empty page with `truncated: false`, and that page says the repository is not affected.

Trade-off: one budget for each repository, not one budget for the call. Discarded alternative: one shared budget. The home repository is first in the order, so it would use the budget before a dependent gets a node, and the dependents are the purpose of the call.

`search_nodes` and `graph_status` with `repo: "*"` run `on_view` for each repository in name order. Each part is the result of the single-repository tool.

The fan-out runs the repositories one after the other. `ponytail:` sequential fan-out; the latency is the sum of the repositories. Run the independent parts of `repo: "*"` in parallel when a measurement shows that the sum is near the deadline. The `impact` walk stays in order, because each repository needs the targets of the repositories before it.

### D8. Consistency between repositories

Each part comes from one read transaction of one repository at one view. The view map reports that view. The server does not give one moment for all repositories. A commit in `core` while a fan-out reads `app` can give a `core` part from before the commit and an `app` part from after it. This is the same for two single-repository calls, and the view map tells the agent which commit answered each part.

The links of `impact` come from the targets of the earlier parts of the same call. A later move of the home view does not change them, because the walk holds the targets as values, not as a transaction.

A hook in repository `a` writes only the graph repository of `a`. The server reads the view of `b` only from the `HEAD`, the tags, and the slot of `b`. Thus a hook in `a` never changes the view or the slot of `b`. The location check of D4 makes sure that the `prune_slots` of `a` never drops the slot of `b` on a SQLite store or in one namespace. The advance lock stays per `Server`, so an advance in `a` does not wait for an advance in `b`.

One known exception exists on a network store. Each `Server` open also drops the slots of other namespaces that nobody used in 30 days (the garbage collection of `graph-index-store`). Thus the open of `app` can drop a stale slot of `core` before `core` opens. The cost is one rebuild of that slot. No answer is wrong. The design adds no prune exception. The TLA+ model leaves this rule out.

### D9. The watcher overlay applies to every repository

This resolves the first open question. Each `Server` applies the `WORKING.jsonl` of its own graph worktree, by the rule of the requirement "Working overlay" of today. The server probes the watcher of each repository in the state directory of that repository's worktree. `view.<name>.working` reports the state for each repository. A repository without a `WORKING.jsonl` gives `absent`, and a `WORKING.jsonl` without a live watcher gives `no_watcher`, as today.

No new code exists for this: `view::working` already takes the `GraphRepo` of the `Server`. Discarded alternative: the overlay only for the default repository. It needs a special case, and it hides the edits in a library while an agent changes the library and its client together.

### D10. `giraph push` does not know the workspace

This resolves the second open question. The workspace is a read configuration of one server process. `giraph push`, `giraph fetch`, the hooks, and the watcher each act on one repository and its graph repository. They do not read the workspace file. A user who wants to push each repository runs `giraph push` in each repository.

### D11. Persisted formats and the engine fingerprint

- The graph format, the delta format, the codec, the tags, and the store schema do not change.
- The engine fingerprint does not change, because extraction does not change. "Fold equals full index" stays true, because the fold stays per repository.
- The new persisted input is the workspace file. It has no version key. Unknown keys are refused, so a later key needs a newer binary and an old binary refuses the file with a named key. This prevents a silent misread.
- The server stays read-only on each graph repository. It writes only the index store of each repository.

### D12. Security and trust boundaries

- The workspace file is user input from the command line. The server reads it one time at the start.
- The server reads each listed path as a source repository with `marker::open`, so the refusal rules of `marker::open` apply to each path.
- The store URL of each repository comes from the common git config of that repository, never from `.giraph.toml`. The password refusal of `giraph.indexUrl` applies to each repository.
- No graph content of one repository goes into the graph or the store of another repository. A link is a value in an answer only.
- The store location in an error message has no password (D4).

### D13. Determinism rules

- The open order, the fan-out order, the `enum` of `repo`, and the parts are in byte order of the repository name.
- `Multi` inserts the keys of `repos` and `view` from a `BTreeMap` (D6).
- The `impact` order is the topological order of D2, with ties in byte order of the name.
- A part has the bytes of the single-repository result of that repository, without `view`, before the size cut.
- A seed keeps its smallest depth. Each seed set is a `BTreeMap` by node id.
- Without `--workspace`, `tools/list` and each result are byte-identical to the binary before this change.

## Composition with other changes

- `add-http-mcp-transport`: its D5 `serve::registry::Registry` holds opaque sessions and owns `project`. This change adopts that composition: `project` selects a session, and `repo` selects a repository inside a workspace session. `Multi` is not the HTTP registry, and the two arguments stay separate.
  - `--workspace` with `--project` is a usage error (status 2) until a user needs both.
  - `--http --workspace` serves `Registry::single(<workspace session>)`.
  - In a workspace session, the resource `giraph://status` gives the `graph_status` result with `repo: "*"`. A resource has no arguments, and it must not fail when the workspace has no default repository. `Session::status_args()` gives `{}` in single mode and `{"repo": "*"}` in workspace mode. The registry passes it to `Session::call`.
  - Both starts share `serve::store_location` (D4).
  - Both changes modify the requirement "MCP server command". The change that archives second writes its delta on top of the archived text of the first.
- `add-branch-impact-tool`: one walk function, `impact_seeded` (D7). `branch_impact` is routed by `repo` without a `view` block (D6).
- `add-community-detection` D6 uses `ViewOpts::committed_only` (D5). `add-work-memory`, `add-ranked-query`, and `add-community-detection` move their `call_once` match arms into the `op` of `on_view`.
- `add-cli-queries`: `giraph q` builds a single-repository `Session` with `Session::start`, and it has no `--workspace` option. Thus `giraph q` serves one repository. Its exit status 3 depends on a top-level `items` or `groups` list, and a `repos` result has neither. A later `giraph q --workspace` needs an exit rule for `repos`, for example 3 when every part is empty.
- `add-work-memory`: `record_finding` is routed by `repo`, and `*` is not valid (D6).
- `add-document-ingest`: `doc_search` and `doc_links` are routed by `repo`, and `*` is not valid (D6). Its note "a later change can add `repo`" is resolved by D6.
- `add-schema-and-package-nodes`: a `DEPENDS_ON` name target `core` in the manifest of `app` matches the `Package` node of `core` exactly. When that change lands, `DEPENDS_ON` joins the link kinds of `impact` in D7. That change can also warn when `depends_on` of the workspace file disagrees with the manifests. The link rule of this change then stays the unproven fallback.
- `add-ranked-query` (`query`), `add-shortest-path-tool` (`path`), `add-hub-and-cycle-analysis` (`hubs`, `cycles`), `add-orientation-report` (`graph_report`), `add-rationale-and-section-nodes` (`get_text`), and `add-community-detection` add single-repository tools. Under D6, each of them gets `repo` without `*`. Each of their new spec requirements states that the workspace rule of D6 applies.
- `add-agent-install` writes `mcpServers.giraph` without `--workspace`. A second run of that command must keep an argument that a user added by hand. Else a rewrite turns a workspace server into a single-repository server without a message. That change owns the check.
- `add-uninstall-command`: an uninstall in one listed repository makes each start of the workspace exit 1 (D3). `docs/workspace.md` documents this.
- `add-index-exclude-file`, `add-rationale-and-section-nodes`, and `add-schema-and-package-nodes` change the engine fingerprint of each repository. `engine_match` stays a field of each view block, so they do not conflict with this change.

## Error cases

| Case | Result |
|---|---|
| A broken rule of the workspace file (D2) | Exit 1 at the start; the message names the rule, the repository, and the value. |
| A path without a graph repository (D3) | Exit 1 at the start; the message names the repository and `giraph init`. |
| Two entries for one repository, one graph repository, or one store location (D3, D4) | Exit 1 at the start; the message names both repositories, and `GIRAPH_INDEX_NAMESPACE` when that variable causes the clash. |
| `--workspace` with `--project` | Usage error, status 2. |
| A bad `--store`, `GIRAPH_INDEX_URL`, or `--vectors` value | Exit 1 at the start, as today. |
| A store that does not open for one repository | That repository uses `memory:`; `graph_status` gives `store_fallback` in its part, as today. |
| An unknown name in `repo` | Tool error `unknown repo <name>; valid: app, core`. |
| `repo: "*"` on a tool other than `graph_status` and `search_nodes` | Tool error `repo "*" is valid only for graph_status and search_nodes; use dependents for callers and impact`. |
| No `repo` and no default repository | Tool error `repo is required: ...` (D3). |
| `dependents` without `include_unproven` | Tool error (D6). |
| `semantic_search` for a repository without a vector store | Tool error `no semantic_search for repo <name>`. |
| `repo` or `dependents` without `--workspace` | Tool error `unknown argument ...`, as today. |
| A non-home repository fails in a fan-out | Part `{"error": ...}`; the call succeeds. |
| The home repository fails | Tool error with the text of the single-repository error. |
| The deadline ends a fan-out | `timed out`, as today. A slot advance that the cancel stops keeps its old revision. |

## Resource budgets

- Repositories: at most 32 for each workspace.
- Memory: one fold cache for each repository. The fold cache keeps one fold (`keep_only`), so the server holds at most 32 folds. The implementer measures the peak memory of a workspace of the test fixtures. The design makes no other memory claim.
- Read transactions: at most one at a time for each call (D5).
- `impact`: 1,000 nodes and 8,000 name edges for each repository of the walk.
- Result size: 1 MiB for the whole result, with the view map and the wrapper first, and the rest divided across the parts (D6).

## Test plan

Integration tests in `crates/giraph/tests/workspace.rs`, with two fixture repositories `app` and `core` and a third repository `cli` for the transitive cases. The fixtures are Python, because the `IMPORTS` links need `.` module paths (D7). Each test makes its repositories with the helpers of `tests/common`.

1. Parse: each rule of D2 has one test. The test checks exit status 1 and the rule text. Unknown key, unknown dependency, self dependency, cycle (the message names the cycle), bad name, duplicate name, 0 repositories, 33 repositories.
2. Paths: a relative workspace file path resolves against the working directory. A relative entry path resolves against the file directory when the server starts in another directory.
3. Open checks: a path without `giraph init` (the test checks the exact message of D3 rule 1); two names for one repository; `--store sqlite:<dir>` with two repositories; `--store sqlite:<dir>` with `app` on slot `main` and `core` as the default repository in a linked worktree (refused by the location rule).
4. Default repository: the server starts in a linked worktree of `app`, and the view of `app` names the `HEAD` of that worktree. The server starts outside each repository, and a call without `repo` fails with the names.
5. Single-repository bytes: for `search_nodes` and `graph_status` with `repo: "*"`, each part equals the result of a single-mode server in that repository without `view`. The test uses results that no size cut touches.
6. No workspace: `tools/list` equals the list before this change. `repo: "*"` gives `unknown argument repo`.
7. Routed call: `search_nodes` with `repo: "core"` succeeds (the argument check of D6). `semantic_search` with `repo` of a repository without a vector store gives `no semantic_search for repo <name>`.
8. Isolation: a commit in `app` with its hook. `graph_status` with `repo: "*"` then names the new commit for `app` and the old commit for `core`. The slot file of `core` is unchanged.
9. Links: `callers` of `core.parse` with `dependents: true` and `include_unproven: true` gives the `app` function in the `app` part with an unproven edge. `core` names `app.run`, and `impact` of `app.run` with `dependents: true` gives no `core` part, because `core` does not depend on `app`. A dependent with no hit gives an empty page.
10. `IMPORTS` link: `from core.parser import parse` in `app` puts the `Module` node of that file in the `app` part of `impact` of `core.parser.parse` with `kinds` absent.
11. Transitive `impact`: `cli` depends on `app`, and `app` depends on `core`. `impact` of `core.parse` gives the `app` node at depth 1 and the `cli` node at depth 2. A `cli` node that names `core.parse` and lists only `app` gets no link.
12. Language family: a link from a file of another family is absent, and `cross_language: true` keeps it.
13. Working overlay: a live watcher in `core` applies its edit in the `core` part, and `view.app.working` is `absent`.
14. Partial failure: a repository whose graph has no tag gives `{"error": ...}` in its part, and the call succeeds. With `core -> bad -> app`, `callers` and `impact` with `dependents: true` give the error part for `bad`, and the `app` part of `impact` has `truncated` true. An unknown node in the home repository is a tool error.
15. Size: a fan-out with `brief` parts over 1 MiB in total gives a result of at most 1 MiB, and each cut part has `truncated` true.
16. Determinism: the same fan-out call twice gives the same bytes.

Unit tests in `workspace.rs` for the parse, the cycle message, and `order`. Unit tests in `serve` for `store_location`: `/tmp` and `/private/tmp` on macOS give one location, a password is absent, and two network URLs with one namespace give one location.

Unit tests in `query` for `impact_seeded`, merged with the list of `add-branch-impact-tool`:

- The counterexample of `walk-naive.cfg` inside one repository: seeds `{a1: 1, a2: 3}`, the edge `a2 -> a1`, and `depth` 3 give `a2` at depth 2.
- Seeds at two depths give each node its smallest depth.
- A seed at depth 0 is never a hit. A seed at depth 1 or more is a hit, and it counts toward `IMPACT_MAX`.
- `impact` equals `impact_seeded` with one seed at depth 0.

## Model plan (task 1.2)

The design-review agent wrote two TLA+ (Temporal Logic of Actions) modules beside this file. The TLC model checker ran on 2026-11-17. SANY parses both modules with no error.

`design.tla` models the pipeline:

- State: for each of two repositories, `head`, the set of tagged commits, and the slot. For each of two concurrent calls (one `dependents` call and one `repo: "*"` call), the phase, the home repository, and the view and part of each repository. A shared store location and a linked worktree are scenario constants.
- Actions: `Start` (the location check), `Open` (with `prune_slots`), `Commit(r)`, `Tag(r)`, `Resolve`, `Advance` (it can fail with busy), `Read`, `Answer`, and a cancel.
- Safety invariants: `TypeOK`, `Isolation`, `PartMatchesView`, `ViewIsAccepted`, `LinksFromReportedHome`, and `SlotValid`.
- Liveness: `Termination`. Each call ends with an answer, `index busy; retry`, an error, or `timed out`.

`walk.tla` models the `impact` walk of D7 over each graph of a fixed node set (8,192 graphs), with the invariant `WalkExact`: the walk equals one breadth-first search over the union of the graphs, with links only along declared dependencies.

Results (the `.tlc.log` file beside each `.cfg`):

| Config | Setup | Result |
|---|---|---|
| `design.cfg` | Separate store locations, the fixed D4 rule, `MaxC` = 3 | No error. 258,632 states, 81,691 distinct, depth 30. All invariants and `Termination` hold. |
| `design-d4.cfg` | The first D4 rule (worktree id in the identity), one SQLite directory, `core` default in linked worktree `w1` | `Isolation` is violated after 3 states: `Start` accepts, then `Open(app)` drops the slot of `core`. This counterexample gave the location rule of D4. |
| `design-d4-fix.cfg` | The same setup with the location rule | No error. 43 states, 18 distinct. The start is refused. |
| `walk.cfg` | `cli` lists `app` | No error. `WalkExact` holds for each of 8,192 graphs. |
| `walk-both.cfg` | `cli` lists `app` and `core` | No error. `WalkExact` holds for each of 8,192 graphs. |
| `walk-naive.cfg` | The direct port of `query::impact` | `WalkExact` is violated by `{c2->c1, c3->c2, a1->c1, a2->c3, a2->a1}` at depth 3. This counterexample gave the bucketed rule of D7. |

Model limits: no `IMPACT_MAX` or name-edge budgets, no writer in another process, no 30-day namespace garbage collection (D8), and linear history.

## Migration and rollback

No migration exists. Without `--workspace` the server does not change. To roll back, remove `--workspace` from the MCP client configuration. The index stores stay valid, because the slots do not change.

## Assumptions and unknowns

- Assumption: the `name` field of a node is its last segment, as `query::last_segment` and `name_hit` use it today. The link rule depends on it.
- Unknown: the peak memory of 32 repositories. The test plan measures a small workspace only.
- Unknown: the latency of a sequential fan-out over many repositories on a first call that folds long chains. The ceiling note of D7 names the upgrade.

## Sources

- `crates/giraph/src/serve/mod.rs`: `Server`, `Session`, `store_args`, `slot_of`, `prune_slots`, `call`, `call_once`, `view_block`.
- `crates/giraph/src/serve/advance.rs`: `ensure`, `read_at`.
- `crates/giraph/src/view.rs`: `resolve`, `working`, `ViewCache`.
- `crates/giraph/src/query/mod.rs`: `name_hit`, `last_name`, `unproven_to`, `callers`, `impact`, `IMPACT_MAX`, `IMPACT_NAME_EDGES`.
- `crates/giraph/src/serve/tools.rs`: `list`, `call`, `cap`, `MAX_RESULT`.
- `crates/giraph/src/store/sqlite.rs`: one file `<dir>/<worktree>.sqlite` for each slot; `slot_files`.
- `crates/giraph/src/store/url.rs`: the default namespace `local`.
- `crates/giraph/src/graph/build.rs`: the `IMPORTS` name target.
- `crates/giraph/src/init.rs`: the one-key parser of `.giraph.toml`.
- `openspec/specs/graph-query-server/spec.md`, `openspec/specs/graph-index-store/spec.md`.
- `openspec/changes/add-http-mcp-transport/design.md` (D5, D6), `openspec/changes/add-branch-impact-tool/design.md`.
- `docs/mcp-server.md`.

## Review outcome

The design review (2026-11-17) used TLA+. Models: `design.tla` with `design.cfg`, `design-d4.cfg`, and `design-d4-fix.cfg`, and `walk.tla` with `walk.cfg`, `walk-both.cfg`, and `walk-naive.cfg`. TLC result: `design.cfg`, `design-d4-fix.cfg`, `walk.cfg`, and `walk-both.cfg` give no error. `design-d4.cfg` and `walk-naive.cfg` give the expected counterexamples of the rules before this review. See "Model plan" for the numbers.

Findings of this change:

| Severity | Finding | Outcome |
|---|---|---|
| Blocker | The D4 identity holds the worktree id, so `prune_slots` of one repository drops the slot of another. | Fixed. D4 compares store locations; the spec says "store location"; test 3 and `design-d4-fix.cfg` cover the linked-worktree case. |
| Blocker | D7 step 4 is the direct port of `query::impact` and gives wrong depths. | Fixed. D7 gives the bucketed rule; a unit test holds the counterexample graph; the spec has the scenario "Shorter path inside a dependent". |
| Major | `Server::call` refuses `repo`, and `tools.rs` gets workspace knowledge. | Fixed. `serve::multi` owns the workspace schemas, the check, and the key removal (D1, D6). |
| Major | The `on_view` contract cannot express `call_once` or a committed-only view, and the retry can apply a part two times. | Fixed. D5 gives `ViewOpts`, `ViewCtx`, and the `op` contract. |
| Major | The added requirement contradicts "View resolution", "Result limits", and "MCP server command". | Fixed. The `graph-query-server` delta modifies the three requirements. |
| Minor | The result can exceed 1 MiB. | Fixed. D6 gives the budget after the view map and the wrapper; test 5 and the equality scenario exclude cut results; test 15 checks the limit. |
| Minor | The set of parts is ambiguous. | Fixed. D6 gives one table of parts and the empty page. |
| Minor | `IMPORTS` links match only `.` module paths. | Fixed. D7 states the limit; test 10 uses the Python fixture; task 4.1 puts it in `docs/workspace.md`. |
| Minor | The key order depends on a feature detail of `serde_json`. | Fixed. D6 and D13 insert the keys from a `BTreeMap`. |
| Minor | The `toml_edit` claim is false. | Fixed. D2 names the four crates, accepts them, and records the JSON alternative for the proposal owner. |
| Minor | D8 ignores the 30-day garbage collection on a network store. | Fixed. D8 names it as a cost with no wrong answer; no prune exception. |
| Minor | D3 compares paths without canonical forms and leaves the resolution order and a failed `marker::open(cwd)` open. | Fixed. D2 and D3 give canonical compares, the resolution order, and no default repository on failure. |
| Minor | No `Multi::close`, the budget text of `impact`, and the stale model plan. | Fixed. D3 adds `Multi::close`; D6 changes the text only in the workspace schemas; "Model plan" records the results; task 1.2 is done. |
| Minor | A workspace has no closed state, so one missing `giraph init` stops each start. | Kept by decision. D3 names the effect; task 4.1 documents the message. |

Cross-change findings:

| Change | Outcome |
|---|---|
| `add-http-mcp-transport` | Fixed here. "Composition" adopts the registry composition, removes the reuse paragraph, makes `--workspace` with `--project` a usage error, defines `giraph://status`, and shares `store_location`. That change must call `store_location` in its D6 check and `Session::status_args()` for its status resource. |
| `add-branch-impact-tool` | Fixed here. D7 gives one walk function and the merged tests; D6 routes `branch_impact`. That change must use the bucketed rule if it lands first. |
| `add-community-detection`, `add-work-memory`, `add-ranked-query` | Fixed here. D5 gives `committed_only`; task 3.1 lands the `on_view` split first. |
| `add-cli-queries` | Fixed here. "Composition" states that `giraph q` serves one repository and names the later exit rule. |
| `add-work-memory` (`record_finding`) | Fixed here. D6 routes it and refuses `*`. |
| `add-document-ingest` | Fixed here. D6 routes the doc tools and refuses `*`; links between repositories are out of scope. |
| `add-schema-and-package-nodes` | Recorded in "Composition": `DEPENDS_ON` joins the `impact` link kinds when that change lands. |
| Single-repository tool changes | Recorded in D6 and "Composition": each gets `repo` without `*`; each of those changes states this in its spec. |
| `add-agent-install` | Recorded in "Composition"; that change owns the check that a second run keeps a user argument. |
| `add-uninstall-command` | Recorded in D3; task 4.1 documents the effect. |
| Fingerprint changes | Dismissed: no conflict, because `engine_match` stays in each view block. |

## Implementation notes

The implementation (branch `gf/add-multi-repo-graph`) has these deviations from the text above. Each one keeps the contract of its decision.

| Decision | Deviation | Reason |
|---|---|---|
| D5 | The `op` of `on_view` is a trait `ViewOp` (`serve/mod.rs`) with `prep` and `run` methods whose futures are `Send`. It is not an `impl AsyncFn` closure. | rustc 1.99 cannot prove `Send` for the future of a generic async closure at the rmcp handler (error E0477). The trait states `Send` in its signature. The contract does not change: `run` gives its result only as its return value, and the corrupt-slot retry runs every step again. |
| D5 | `ViewOp::prep` runs after the gate step and before `read_at`. `ViewCtx::prep` gives its value to `run`. `ViewCtx` has no `working` field: the state is in the view block. | `doc_links` reads the document side before the read transaction (`add-document-ingest` D9). Without the step, that tool needs a second resolution of the view. |
| D5, D6 | `commit_changes`, `history`, `branch_impact`, and `doc_search` stay outside `on_view`. `Multi` routes them by `repo`. | Their designs read no index transaction. `query`, `path`, `findings`, `record_finding`, and `doc_links` go through `on_view` as each tool of `tools::call` does. |
| D6 | `Multi` gives `no <tool> for repo <name>` for a routed tool that the server of that repository does not list. | `semantic_search` is the only such tool today. The default build has no feature `embed`, so test 7b does not run in the default build. |
| D6 | The doc tools are routed and have no fan-out. | The rule of `add-document-ingest` ("keep `repo` on each item and remove duplicates only within one repository") applies to a fan-out of `doc_search`. This change adds no such fan-out, so a routed result keeps the single-repository bytes. |
| D6 | The `impact` description of the workspace schema is a leaked `String`, one time for each start. | The tool list holds `&'static str`. |
| D2, task 2.3 | No `THIRD_PARTY_LICENSES.md` exists. `toml_edit` (MIT OR Apache-2.0), `toml_parser` (MIT OR Apache-2.0), `toml_datetime` (MIT OR Apache-2.0), and `winnow` (MIT) are on the accepted list of `about.toml`. `cargo about generate` writes their notices at release time. | `Cargo.lock` held all four crates already: `toml_edit` was a dev-dependency of `giraph`. |
| Spec | The scenario "Watcher in one repository" says `view.app.working` is `absent`, not `no_watcher`. | `no_watcher` is the state of a `WORKING.jsonl` without a live watcher. A repository with no `WORKING.jsonl` gives `absent`, by the rule of "Working overlay". |
| D7 | `query::callers_links` reads the `callers` part of a dependent with `unproven_to`, the read of `callers`. `query::links_to` (the `impact` links) reuses `unproven_into`, the name step of `impact`. `query::impact_linked` runs `links_to` and the bucketed walk with one name budget. | Each link read is the read of the single-repository tool, so the rules cannot drift. |
| D7 | `impact_seeded` (owned by `add-branch-impact-tool`) now takes `BTreeMap<NodeId, usize>` seeds and the bucketed rule. `impact` and `branch_impact` give seeds at depth 0, so their results do not change. | One walk function, as D7 asks. |
| Composition | `add-orientation-report` (`graph_report`, `giraph://report`) merges after this base. `Multi` routes every tool that is not in `FAN_OUT` by `repo`, so `graph_report` needs no code in `serve/multi.rs`. `Registry::read` has a comment where `giraph://report` must take `repo` in a workspace session. Merged: `graph_report` runs in the committed-only `op` of `on_view`. In a workspace, `Registry::read` passes `repo` for `giraph://report/<repo>`, and `giraph://report` reads the default repository. | The seam of the parallel change. |

Test plan coverage (`crates/giraph/tests/workspace.rs`): tests 1 to 6, 7a, 8 to 16. Test 7b needs the feature `embed`. The peak memory of a workspace ("Resource budgets") is not measured.

## Pre-merge review

A Claude review of `git diff main...gf/add-multi-repo-graph` gave seven minor findings. This table records the outcome of each one.

| # | Finding | Outcome |
|---|---|---|
| 1 | `ViewOp::run` lost the hit value of the gate step. `run_tool` read the memo again and could take the gate after `read_at`, while it held a reader connection. | Fixed. `run` takes `Option<Known>`: the hit value, or the guard of a miss. `run_tool` never reads the memo again. D5 "The memo argument" states the contract. The deviation row of the implementation notes is removed. |
| 2 | In the `impact` walk, a part after a failed part was an empty page with `truncated: false`. | Fixed, test first. A repository that lists a failed or cut repository of the walk gets `truncated: true` (D7 "Budgets", spec scenario "Failed repository in the walk"). Test: `repositories_stay_apart` with `core -> bad -> app`. |
| 3 | Single-mode `impact` read `include_unproven`, `cross_language`, and `depth` before the node reference. | Fixed, test first. `impact_home` reads `shape` and `kinds`, then the node, then the other arguments, as before the change. Test: `parts_equal_single_repository_answers` compares the errors. |
| 4 | `impact_dependents` assumed that the home repository is first in `walk_order`, with no check. | Fixed. A `debug_assert_eq!` checks it, the loop filters the home repository, and the doc comment of `walk_order` states the reason. |
| 5 | Some spec rules and error paths had no test. | Fixed for these cases: a home failure with `dependents` is a tool error; a failed dependent is an error part; `Registry::read("giraph://status")` on a workspace session; the overlay edit `added` in the `core` part; the single-mode tool list equals `tools::list`. Dismissed: a test of the budget of each repository. It needs a fixture with more than 8,000 name edges in one repository, and `query::impact_linked` owns the budget. Test 7b, HTTP with `--workspace`, and peak memory stay out of scope, as the implementation notes state. |
| 6 | Task 2.3, D2, D9, and test plan item 13 disagreed with the code. | Fixed. The text now names `about.toml` and `absent`. |
| 7 | `Multi` read `include_unproven` and `dependents` from raw JSON, and each `ViewOp` repeated an empty `prep`. | Fixed. `Multi` reads both with `tools::bool_arg`, so `bool_arg` owns the error text. `ViewOp::prep` has a default with `Prep: Default`. |
