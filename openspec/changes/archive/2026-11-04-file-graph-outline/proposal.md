## Why

After the 0.10.0 release, the agent benchmark (`bench/results/giraph-2026-11-04-history/`) uses 20,775 giraph tokens over 49 questions. The two `members` questions (q14, q15) use 3,031 tokens, the second largest cost of all question types. Each answer is one `file_graph` call with `shape` `names`. That shape gives each node as `{id, kind, name, qn, span}`:

- `id` is a 32-digit hex string, about 34 bytes per node.
- `qn` repeats the module path and the name, about 60 bytes per node.
- The key names repeat for each node.

The symbol names are about 10 bytes per node. A projection of the raw answers of that run gives these sizes for the node list:

| encoding | q14 (44 nodes) | q15 (33 nodes) |
|---|---:|---:|
| `names` shape | 1,675 tokens | 1,177 tokens |
| names grouped by kind, with the first line | 214 tokens | 118 tokens |

## What Changes

- `file_graph` gets a fourth shape `outline`. In the `outline` shape `nodes` is `{outline, truncated}`. `outline` maps each node kind to an object. That object maps the name of each node inside its file to the first line of the node. Two or more nodes with the same kind and name map to the list of their first lines.
- The `outline` shape does not list the `File` node, the `Folder` node, or the file module. They name the path that the call names. A namespace `Module` node is listed.
- `graph::model` owns the name inside the file and the choice of the file module. `commit_changes`, `history`, and the rename lineage use it too. This fixes the names in `__init__.py` and `index.*` files, and the choice of a TypeScript namespace as the file module.
- In the `outline` shape `out_edges` and `in_edges` are `{count, truncated}`, and `deps` is as in the `full` shape, as in the `names` shape.
- The benchmark recipe `members` sends `shape: "outline"`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: "File graph arguments" (the `outline` shape) and "Commit changes tool" (the `qn` rule for package and barrel modules).

## Impact

- `crates/giraph/src/graph/model.rs`: `Node::is_file_module` and `Node::short_qn`.
- `crates/giraph/src/history.rs`, `crates/giraph/src/graph/changes.rs`, `crates/giraph/src/graph/lineage.rs`: use them.
- `crates/giraph/src/query/mod.rs`: `FileGraph.module_qn`.
- `crates/giraph/src/serve/tools.rs`: the schema and the description of `file_graph`, the `shape` parsing, and the projection.
- `crates/giraph/tests/serve.rs`: tests of the shape.
- `README.md`, `docs/mcp-server.md`: the `file_graph` rows.
- `bench/run.py`, `bench/README.md`: the `members` recipe.
- `bench/results/giraph-2026-11-04-outline/`: a rerun of the queries with `findings.md`.
