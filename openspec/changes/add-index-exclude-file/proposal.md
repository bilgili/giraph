## Why

giraph indexes every tracked blob whose extension a plugin registers. A repository often tracks code that an agent never needs in the graph: vendored libraries, generated bindings, fixtures, and large test data. These files add nodes, slow the hooks, and add noise to `search_nodes` and `impact`. graphify reads `.graphifyignore` and `--exclude` patterns. giraph has no way to exclude a path.

## Order

Order 13 of 17. The rule is small, but it touches the tree domain of the engine. The exclude file must come from the committed tree, so that the fold still equals a full index and `giraph fetch` still verifies a tag. A commit that changes only the exclude file changes the domain of the whole tree, so the incremental delta needs a full domain diff for that commit. No new state machine, so the design review can record "no TLA+ model".

## What Changes

- A file `.giraphignore` at the root of the source tree holds patterns in the gitignore syntax. Lines that start with `#` are comments. A `!` pattern re-includes a path.
- The engine reads `.giraphignore` from the tree that it indexes: the committed tree for a commit, and the working tree for the watcher. It never reads the file from another commit.
- A path that a pattern matches is outside the tree domain. It gets no node, and no Folder node exists only for it.
- A commit that changes `.giraphignore` gets a delta that removes the nodes of newly excluded paths and adds the nodes of newly included paths.
- No command-line `--exclude` option. An option would make the graph depend on the person who ran the command, and two clones could then disagree.
- The content of the exclude file is not an input of the engine fingerprint: the file is content of the tree. The exclude rule is one engine pass, so the fingerprint changes once with this change (`design.md` D5).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: the exclude file in the tree domain.
- `working-tree-watcher`: the watcher reads the working copy of the exclude file.

## Impact

- `crates/giraph/src/repo/tree.rs`: the domain filter.
- `crates/giraph/src/graph/build.rs`, `crates/giraph/src/graph/diff.rs`: the full domain diff when the exclude file changes.
- `crates/giraph/src/watch/`: the working copy of the file.
- A gitignore pattern crate. `design.md` D1 picks `ignore` and adds the git parent-folder rule.
- `README.md`, `docs/cli.md`.

## Non-goals

- A per-user exclude file.
- Exclusion by file size.
