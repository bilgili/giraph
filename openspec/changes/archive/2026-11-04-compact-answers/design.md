## Context

`serve::Server::call_once` (`crates/giraph/src/serve/mod.rs`) resolves the view, opens the read transaction, runs the tool, adds the `view` block from `view_block`, and then runs `cap`. `view_block` writes eight fields for every tool. `serve::tools` (`crates/giraph/src/serve/tools.rs`) owns the schemas, the argument parsing, and the JSON shape of each tool. OpenSpec changes `file-graph-views` and `impact-shapes` added `shape` arguments to `file_graph` and `impact`. Each tool has a private enum for its shapes, and the default `full` keeps the old answer.

This document calls the limit of 500 items per list "the 500-item limit" and the cut of a result to 1 MiB "the 1 MiB cap", as `file-graph-views` does.

## Goals / Non-Goals

**Goals:**
- An agent can ask `file_graph`, `search_nodes`, `callers`, and `callees` for an answer without the fields that it does not read.
- Every tool but `graph_status` sends a smaller `view` block.
- One owner for each rule: `serve::tools` owns the shapes, `serve::Server` owns the `view` block.

**Non-Goals:**
- A change to a query function in `crates/giraph/src/query/mod.rs`, or to a primitive read.
- A `shape` for `get_node` or `semantic_search`. The benchmark does not measure them as a cost.
- Name-based arguments (`name` plus `file` instead of `id`) for `impact`, `callers`, and `callees`. They would remove the lookup call, but they need a rule for an ambiguous name. The `names` shape of `search_nodes` makes the lookup small.
- The `commit_changes` tool (OpenSpec change `add-commit-changes-tool`) and a history tool (a later change).

## Decisions

A reference "finding N" in this document names a finding of the design review of this change. A reference "pre-merge review finding N" names a finding of its pre-merge review.

### D1. The `edges` shape of `file_graph`

`Shape` of `file_graph` gets a third value `Edges`. `file_json` writes `nodes` as `count_json(&f.nodes)`, which is `{count, truncated}`, and `out_edges`, `in_edges`, and `deps` with `page`, as in the `full` shape. An edge keeps every field of `edge_json`, `from` included. A `from` id without the nodes needs a `get_node` call to name it. The answer to "what does this file import" is in `to_name` and in `deps`. An unresolved import is an edge with `to_name`. A resolved import is an edge with `to`, an id, and its file is in `deps` (finding 6). In this repository every Rust import is an edge with `to_name`, so the benchmark keys of q19 to q21 stay in the answer. The benchmark does not measure a Python file.

The design does not drop `from` in this shape. It saves about 1,400 bytes over the benchmark, and an edge without its source changes the meaning of an edge object between shapes.

The error message becomes `shape must be full, names, or edges: <value>`.

### D2. The `names` shape of `search_nodes`

`search_nodes` gets `shape`: `full` (the default) or `names`. In the `names` shape each node is `{id, kind, name, qn, file, span}`: the `names_json` item of `file_graph` plus `file`. The projection calls `names_json` and adds `file`, so the two field sets cannot drift apart (finding 5). The item drops `label`, `sig`, and `exported`. It keeps `qn`, because a search by name returns nodes of one name in many owners, and the `qn` tells them apart. It keeps `file` and `span`, because "where is X defined" is the main question of `search_nodes`.

### D3. The `names` shape of `callers` and `callees`

`callers` and `callees` get `shape`: `full` (the default) or `names`. In the `names` shape each hit holds `kind`, the kind of its edge (`CALLS` or `USAGE`), as at the top level of a `full` hit. This differs from the `kind` of a node in the other `names` shapes, and the tool descriptions say so (finding 5). Then it holds the other end of the edge:
- `id`, `name`, and `file` of the node of the hit, when the hit has a node. For `callers` that is the calling node. For `callees` that is the target node.
- `from`, the id of the caller, for a `callers` hit without a node (finding 3). `query::callers` reads the node at `e.from`, so a hit without a node lost its caller, not its target.
- `to`, the id of the target, for a `callees` hit without a node whose edge targets a node.

When the edge targets a name, the hit also holds `to_name` (finding 4). For a `USAGE` caller, `to_name` is the only evidence for the match, because the `callers` rule also accepts a name that ends with `.` and the node name. For a `callees` hit with a name target, `to_name` is the target.

The item has no `qn`, unlike the `names` node of `search_nodes` (pre-merge review finding 3). A `search_nodes` call returns nodes of one name across owners, and the agent picks one of them, so it needs the owner. A hit names the other end of one edge to a known node; two callers with one `name` in one file are rare, their `id` values differ, and `get_node` gives the `qn`. `impact-shapes` D2 drops `qn` from the `names` items of `impact` for the same reason.

The item drops `strength`. Only `CALLS` and `USAGE` edges reach `callers` and `callees`, so the kind gives it: `CALLS` is proven and `USAGE` is unproven. The tool description says so. The item drops the edge `from` and `to` when a node is present, because the node is the other end of the edge.

### D4. The compact `view` block

`view_block(base, working, fold_fp, full: bool)` writes:
- `full` true (for `graph_status`): the eight fields of today.
- `full` false (for every other tool but `commit_changes`, which has no `view` block, add-commit-changes-tool D5): `source_head`, `exact`, `working`, and `engine_match`, and `graph_source` only when `exact` is false.

`source_head` is the commit that the agent compares with `git rev-parse HEAD`, so it stays. `graph_source` can differ from `source_head` also when `exact` is true: a commit that changes no graph content gets a tag that names the graph commit of its ancestor (`sync::ensure_tag`, the alias rule of `sync::tag_mismatch`), and the view then sets `graph_source` to that ancestor (finding 1). With `exact` true, the answer holds for `source_head`, so `graph_source` adds nothing for the agent. When `exact` is false, the agent must see both commits. `graph_rev` is the graph commit, `store` is the backend, and `slot` is the worktree slot: they are diagnostics, and `graph_status` gives them. The block is about 100 bytes instead of 254.

The discarded alternative is a `view` argument or a server flag that turns the compact block on. A flag that the agent must set saves nothing by default and adds schema tokens. The compact block is a breaking change of the field set for clients that read `view.graph_rev`, `view.store`, `view.slot`, or `view.source_head` from a tool other than `graph_status`. giraph is at 0.9.0, before 1.0, and this change ships after 0.9.0. The release notes of the next release and `docs/mcp-server.md` name the change.

`semantic_search` gets the compact block too (pre-merge review finding 5). Its `coverage` value `gap` says that the graph commit of the view is not embedded yet. On an alias tag, `exact` is true and the compact block does not name that graph commit; `graph_status` gives `graph_rev` and `graph_source`.

### D5. Defaults and errors

Each new `shape` argument defaults to `full`, and a call without `shape` equals a call with `shape: "full"`. `search_nodes`, `callers`, and `callees` have the same two shapes, so one private parse function `names_shape` serves all three, with the error message `shape must be full or names: <value>`. `file_graph` keeps its enum `Shape` with the new value `Edges`. A non-string gives `shape must be a string`.

### D6. Limits and the 1 MiB cap

The shapes are projections after the query. The 500-item limit and `truncated` do not change. Every shape keeps its `items` arrays, so `cap` works as before. The `{count, truncated}` object of D1 has no `items` key, so `cap` leaves it alone, as in `file-graph-views` D3.

### D7. Tests

- `crates/giraph/tests/serve.rs`:
  - `file_graph` with `shape: "edges"` and `edge_kinds: ["IMPORTS"]` on a fixture where `a.py` imports `g` from `b.py` and the module `os`: `nodes` has exactly `count` and `truncated`, `count` equals the length of the `full` node list, `out_edges`, `in_edges`, and `deps` equal those of the `full` shape, and `deps` names `b.py` (finding 6).
  - `search_nodes`, `callers`, and `callees` without `shape` equal the same call with `shape: "full"`; with `shape: "names"` each item has exactly the keys of D2 or D3, and the ids and the order equal those of the `full` shape.
  - The fixture gets `c.py`, which calls `f()` with no import (pre-merge review finding 2). The `callers` of `f` with `include_unproven` then hold a `USAGE` hit with a node, whose `names` item is `{kind, id, name, file, to_name}`. The `callees` of the caller in `c.py` hold a `USAGE` hit with a name target and no node, whose `names` item is `{kind, to_name}`.
  - A tool other than `graph_status` has a `view` with exactly `source_head`, `exact`, `working`, and `engine_match` when `exact` is true; `graph_status` has the eight fields.
  - A commit that changes no graph content (a README edit): the `view` of `search_nodes` has `exact` true, `source_head` equal to that commit, and no `graph_source`; `graph_status` shows `graph_source` equal to the parent (finding 1).
  - Each bad `shape` is a tool error with its own message.
  - The tests that read `view.store`, `view.slot`, or `view.source_head` read them from `graph_status`.
- `crates/giraph/tests/embed.rs`: the `semantic_search` test keeps its read of `view.source_head`.
- A test of the untagged `HEAD`: a tool other than `graph_status` has `exact` false and both `graph_source` and `source_head`.
- `crates/giraph/src/serve/tools.rs`: a unit test builds a `Hit` without a node for `callers` and for `callees`, with a node target and with a name target, and checks the `names` items of D3 (finding 3). The fixture cannot build a dangling caller.

## No TLA+ model

No TLA+ model: this change is a set of pure projections of query results and of the view, each with one owner. It has no state, no concurrency, and no ordering between steps. Its invariants are properties of pure functions: each default equals `full`, each `names` item keeps the ids and the order of the `full` items, the `edges` shape keeps the edge lists and the deps, and the compact view always holds `source_head` and holds `graph_source` exactly when `exact` is false. The design review of this change accepted the waiver. D7 tests each one.

## Measurement

Task 6 in `tasks.md` reruns the benchmark queries and records the tokens per question in `bench/results/giraph-2026-11-04-compact/findings.md`.

## Risks / Trade-offs

- [rmcp sends each result twice, as text and as `structuredContent` (`CallToolResult::structured`)] → The benchmark reads the text only. The savings per copy hold for a client that reads one copy; `findings.md` says so (finding 7).
- [Three new `shape` arguments make the tool schema larger] → `findings.md` reports the schema tokens next to the savings per question (finding 8).

- [A client reads `view.graph_rev` from a tool other than `graph_status`] → The client breaks. giraph is before 1.0, the docs name the change, and `graph_status` keeps the full block.
- [An `edges` answer has edge `from` ids that the agent cannot name] → `get_node` names an id; the `full` and `names` shapes list the nodes.
- [A `names` hit drops `strength`] → The kind gives it, and the tool description says so.
