## Why

A product often spans more than one repository: a library, a service that uses it, and a client. giraph answers for one source worktree only. An agent cannot ask "which code in the service calls this library function". graphify has a global graph (`graphify global add`) and `merge-graphs` for this case.

## Order

Order 2 of 17. This change adds a second view axis (repository), one store slot per repository, a workspace file, and a cross-repository link rule. The views of the repositories move apart in time. It needs a `design.md` and a TLA+ (Temporal Logic of Actions) model of the multi-view resolution before implementation.

## What Changes

- A workspace file `giraph-workspace.toml` lists source repositories by path and gives each one a short name. The file lives outside the source repositories. `giraph mcp --workspace <file>` reads it.
- The server resolves one view per repository by the existing view rule. Each repository keeps its own graph repository, tags, and index store slot. No graph content of one repository goes into another.
- Each query tool takes an optional `repo` argument. Without `repo`, the tool answers from the repository of the current worktree, as today. With `repo: "*"`, `search_nodes` and `impact` answer from all repositories.
- A cross-repository link is always unproven. A `USAGE`, `IMPORTS`, `INHERITS`, `IMPLEMENTS`, or `TYPE_REF` edge with a `to_name` matches nodes of another repository by the `callers` name rule. The workspace file says which repository can depend on which, so a match only goes along a declared dependency.
- Each result item carries `repo`. The `view` block becomes a map from repository name to view.
- No merge of graphs into one file. The fold stays per repository.

## Capabilities

### New Capabilities

- `multi-repo-graph`: the workspace file, the per-repository views, and the cross-repository link rule.

### Modified Capabilities

- `graph-query-server`: the `repo` argument and the view map.

## Impact

- `crates/giraph/src/workspace.rs` (new): workspace file parse and validation.
- `crates/giraph/src/view.rs`: a view per repository.
- `crates/giraph/src/serve/mod.rs`, `crates/giraph/src/serve/tools.rs`: the `repo` argument, the fan-out, and the merge of results in a deterministic order.
- `crates/giraph/src/store/`: one slot per repository.
- `docs/mcp-server.md`, new `docs/workspace.md`.

## Open questions

- Does the watcher overlay apply to every repository of the workspace, or only to the current worktree?
- Does `giraph push` need to know the workspace? This proposal says no.

## Non-goals

- A shared graph repository for many source repositories.
- Proven cross-repository calls. They need package resolution (see `add-schema-and-package-nodes`).
