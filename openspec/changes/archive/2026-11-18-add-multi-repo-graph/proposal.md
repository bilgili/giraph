## Why

A product often spans more than one repository: a library, a service that uses it, and a client. giraph answers for one source worktree only. An agent cannot ask "which code in the service calls this library function". graphify has a global graph (`graphify global add`) and `merge-graphs` for this case.

## Order

Order 2 of 17. This change adds a second view axis (repository), one store slot per repository, a workspace file, and a cross-repository link rule. The views of the repositories move apart in time. It needs a `design.md` and a TLA+ (Temporal Logic of Actions) model of the multi-view resolution before implementation.

## What Changes

- A workspace file `giraph-workspace.toml` lists source repositories by path and gives each one a short name. The file lives outside the source repositories. `giraph mcp --workspace <file>` reads it.
- The server resolves one view per repository by the existing view rule. Each repository keeps its own graph repository, tags, and index store slot. No graph content of one repository goes into another.
- Each tool takes an optional `repo` argument. Without `repo`, the tool answers from the repository of the current worktree, as today. With `repo: "*"`, `graph_status` and `search_nodes` answer from all repositories. `callers` and `impact` take `dependents: true` to also answer from the repositories that depend on `repo` (design D6).
- A cross-repository link is always unproven. A `USAGE`, `IMPORTS`, `INHERITS`, `IMPLEMENTS`, or `TYPE_REF` edge with a `to_name` matches nodes of another repository by the `callers` name rule. The workspace file says which repository can depend on which, so a match only goes along a declared dependency.
- A result from many repositories holds `repos`, one part per repository name. The `view` block becomes a map from repository name to view (design D6).
- No merge of graphs into one file. The fold stays per repository.

## Capabilities

### New Capabilities

- `multi-repo-graph`: the workspace file, the per-repository views, and the cross-repository link rule.

### Modified Capabilities

- `graph-query-server`: the `repo` argument (added), and the requirements "MCP server command", "View resolution", and "Result limits" (modified for the `--workspace` option, the view map, and the size budget of each part).

## Impact

- `crates/giraph/src/workspace.rs` (new): workspace file parse and validation.
- `crates/giraph/src/serve/multi.rs` (new): the map from name to server, the fan-out, and the parts.
- `crates/giraph/src/query/mod.rs`: the link read and the seeded `impact` walk.
- `crates/giraph/src/main.rs`: the `--workspace` option.
- `crates/giraph/src/serve/multi.rs` also owns the `repo` and `dependents` arguments, their check, and the size cut of a result with many parts (design D6).
- `crates/giraph/src/serve/mod.rs`: `Server::on_view` (design D5) and `store_location` (design D4).
- `crates/giraph/src/serve/tools.rs`: the part renderers for link hits. `tools::list` does not change.
- `Cargo.toml`, `THIRD_PARTY_LICENSES.md`: `toml_edit` and three crates that it needs (design D2).
- `crates/giraph/src/view.rs` and `crates/giraph/src/store/` do not change: each repository has its own server, view cache, and slot (design D1, D4).
- `docs/mcp-server.md`, `docs/cli.md`, new `docs/workspace.md`.

## Open questions

- Does the watcher overlay apply to every repository of the workspace, or only to the current worktree? Resolved in design D9: every repository, by its own watcher.
- Does `giraph push` need to know the workspace? Resolved in design D10: no.

## Non-goals

- A shared graph repository for many source repositories.
- Proven cross-repository calls. They need package resolution (see `add-schema-and-package-nodes`).
