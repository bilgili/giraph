## Context

`serve::tools` (`crates/giraph/src/serve/tools.rs`) owns the schemas, the argument parsing, and the JSON shape of each tool. `file_graph` has a private enum `Shape` with the values `Full`, `Names`, and `Edges`, and `file_json` writes the answer of each shape. The query function `query::file_graph` gives the nodes of the partition, the two edge lists, and the deps. Each list has the 500-item limit. After the projection, `cap` cuts the result to 1 MiB. `cap` cuts only the lists of the form `{"items": [...], "truncated": _}`.

OpenSpec change `add-commit-changes-tool` defines the name of a node inside its file: `history::short_qn` removes the qualified name of the file module and the dot from `qn`. `commit_changes` and `history` use this name. `graph::changes` and `graph::lineage` each pick the file module as the first `Module` node of a file, and `graph::lineage` has its own copy of the prefix rule.

## Goals / Non-Goals

**Goals:**
- An agent can list the symbols of a file with about one seventh of the tokens of the `names` shape.
- One owner for the name inside the file and for the file module: `graph::model`. The outline, `commit_changes`, `history`, and the rename lineage use it.
- One owner for the shape: `serve::tools`.

**Non-Goals:**
- A change to a primitive read or to the delta format.
- Name-based arguments (`name` plus `file` instead of `id`) for `callers`, `callees`, and `impact`. They remove the lookup call of every two-step question, but they need a rule for an ambiguous name. A later change can add them.
- Shorter ids in the other `names` shapes.
- A filter for test functions. It changes the answer, not its size.

## Decisions

A reference "finding N" in this document names a finding of the design review of this change.

### D1. The `outline` shape

`Shape` gets a fourth value `Outline`. `file_json` writes `nodes` as `{"outline": {...}, "truncated": t}`. `t` is `nodes.truncated` of the query result, so `truncated` means the same as in the other shapes. `out_edges` and `in_edges` are `count_json`, and `deps` is `page(&f.deps, dep_json)`, as in the `names` shape.

`outline` maps the kind name (`Kind::as_str`) to an object. That object maps the name inside the file of each listed node (D2) to its first line, `span[0]`. When two or more listed nodes have the same kind and the same name inside the file, the value is the list of their first lines in ascending order. A list always has two or more entries. The node key includes the signature, and the graph builder merges two definitions with the same key into one node (finding 5). So a list comes from overloads or from two methods of one type with different signatures, such as `From<A>::from` and `From<B>::from`. A kind with no listed nodes is absent.

The value is a number or a list. A list for every name costs about one token per entry, about 20 percent on q14 (finding 8). The description names both forms.

The error message becomes `shape must be full, names, edges, or outline: <value>`.

### D2. One owner for the name inside the file

`graph::model` gets two methods on `Node`:
- `is_file_module()`: true for the `Module` node whose `name` is its `file`. The extractor gives the file module the path as its name (`gg-extract/src/defs.rs`). A TypeScript namespace or a Chialisp `mod` is a `Module` node with another name, so it is not the file module (finding 3).
- `short_qn(module)`: the `qn` without the file module qn and the dot. When the last segment of the module qn is `__init__` or `index`, the prefix is the module qn without that segment, because the extractor drops that segment from the qns of the definitions (`gg-extract/src/helpers.rs`, finding 1). A `qn` without the prefix stays whole (finding 4).

`history::short_qn` moves to `Node::short_qn`. `graph::changes` and `graph::lineage` select the file module with `is_file_module`, and `graph::lineage` uses `short_qn` for its suffix. This fixes two existing defects: the short name of every node of a package or barrel file, and the choice of a namespace as the file module.

### D3. The file module comes before the limit

`FileGraph` gets `module_qn: Option<String>`. `query::file_graph` sets it from the nodes of the partition before the 500-item limit. Nodes are in id order, which is a hash order, so the limit can cut the file module of a large file (finding 2). This is an additive field: the other shapes do not read it.

### D4. The nodes that the outline does not list

The outline does not list the `File` node, the `Folder` node, or the file module. Their name is the path that the call names. A folder partition holds only its `Folder` node, with span `[0, 0]` (finding 6), so its outline is `{}`. Other `Module` nodes, such as namespaces, are listed under `Module`. A folder partition has no members to list; its `CONTAINS` edges point to node ids, so the `edges` shape is no short folder listing either. A folder listing is not a goal of this change.

### D5. No ids

The outline has no ids. A follow-up `callers`, `callees`, or `impact` call needs an id, so it needs one `search_nodes` lookup with `shape` `names`. In the benchmark a lookup costs 116 to 125 tokens. The outline saves about 1,460 tokens on q14, so an agent must follow up on about 12 symbols of one file before the outline costs more than the `names` shape.

Discarded alternatives:
- A map from name to id: it keeps about 34 bytes per node.
- Rows with one header (`{"cols": [...], "rows": [...]}`): 437 tokens on q14 instead of 214.
- Short id prefixes: every tool must resolve a prefix and handle a collision.

### D6. Order and the 1 MiB cap

`serde_json` in this workspace does not enable `preserve_order`, so the keys of each object are in byte order. The description does not promise an order of keys. `cap` walks into every object without an `items` key, so a symbol named `items` with a list value looks like a page to it (finding 7). That cannot cut the outline in practice: at most 500 names and 500 deps are far below 1 MiB, so `cap` never needs to cut this answer.

### D7. Descriptions

The `names` description loses "Use it to list the members of a file", and the `outline` description gets it (finding 10). The schema enum of `shape` gets `outline`.

### D8. Tests

- Unit tests in `graph::model` for `short_qn` and `is_file_module`: a plain module, `pkg/__init__.py`, `index.ts`, a qn without the prefix, and a namespace `Module` node.
- A unit test in `serve::tools` for the projection: a method gets its type prefix, two nodes with the same kind and name give a list in ascending order, and the `File` node, the `Folder` node, and the file module are not listed, while a namespace is.
- Integration tests in `crates/giraph/tests/serve.rs`: the outline of a Python fixture file equals the expected object, the edge lists are counts, and `deps` equals the `full` shape; a folder outline is `{}`. The two tests that assert the old error message (`tests/serve.rs`, near lines 264 and 900) get the new message.
- A unit test in `serve::tools` for the `commit_changes` name inside `pkg/__init__.py`, a unit test in `graph::changes` for a namespace that sorts before the file module, and a unit test in `graph::lineage` for the rename of a package with a body change.
- An integration test of a file with 2,000 functions, whose file module falls past the 500-item limit: `nodes.truncated` is true and no name keeps the module prefix (D3).

### D9. No TLA+ model

No TLA+ model: the shape is a pure projection of one query result, with no state, no ordering between calls, and no concurrency. The design review agrees.

## Risks / Trade-offs

- [An agent needs an id after the outline] → One `search_nodes` lookup, about 120 tokens (D5).
- [Two nodes with the same kind and name] → A list of lines tells the agent that there are two (D1).
- [The value is a number or a list] → The description names both forms (D1).
- [A type named `index` inside `index.ts` loses its own name: `index.m` shows as `m`] → A known ceiling, marked in the code. The fix is one rule in `gg-extract` that knows which languages use the folder as the module; the pre-merge review names it as a follow-up.
- [`commit_changes` and `history` answers change for package and barrel files] → The change is a fix: the old answer gave the full qn as `qn` (D2).
