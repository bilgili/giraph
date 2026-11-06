## Context

`query::impact` (`crates/giraph/src/query/mod.rs`) walks the reverse edges of the given kinds from a start node, breadth first, for at most `depth` steps. It stops at `IMPACT_MAX` (1,000) reached nodes. It returns an `Impact` with `hits: Vec<(Node, usize)>` in order of depth, then id, and a `truncated` flag. This document calls the 1,000-node rule "the walk limit". `truncated` is true when the walk limit or the cap of an edge read cut the walk.

`serve::tools` (`crates/giraph/src/serve/tools.rs`) owns the tool schemas, the argument parsing, and the JSON shape. `impact_json` writes `{"items": [{"depth": d, "node": node_json(n)}, ...], "truncated": bool}`. `node_json` writes nine fields. `cap` cuts a result to 1 MiB: it drops whole items from the end of each object that has an `items` array. This document calls that rule "the 1 MiB cap".

OpenSpec change `file-graph-views` added `shape: "full" | "names"` to `file_graph`. It put the projection in `serve::tools`, in a private enum `Shape`, and kept the query function unchanged where it could. This change follows that precedent.

## Goals / Non-Goals

**Goals:**
- An agent can ask `impact` for a small answer: the affected files, or the affected symbols.
- A client that sends no `shape` gets a byte-identical answer.
- The walk limit and `truncated` have one meaning in every shape.
- One owner for the projection: the JSON layer.

**Non-Goals:**
- A change to the walk, to the walk limit, or to the edge kinds that `impact` follows.
- A `files` shape for `callers` or `callees`. Their lists have a limit of 500 and the benchmark did not measure them as a cost.
- A `limit` argument for `impact`.

## Decisions

A reference "finding N" in this document names a finding of the design review of this change, unless it names another change.

### D1. The JSON layer owns the projection

`serve::tools` parses `shape` with `str_arg` into a private enum `ImpactShape { Full, Names, Files }`. An absent or `"full"` value gives `Full`. `"names"` gives `Names`. `"files"` gives `Files`. Any other string gives the tool error `shape must be full, names, or files: <value>`. A non-string gives `shape must be a string`. `impact_json(i, shape)` writes the result. `query::impact` does not change.

The design does not pass the shape into `query::impact`. The walk reads the same edges and nodes for every shape: the grouping needs the `file` of each node, and the names need the `name` and the `kind`. The measured cost is the serialized answer, not the reads. One query function with one result type keeps the backend parity test a test of one function.

The design does not reuse the enum `Shape` of `file_graph`. That enum has no `Files` value, and a `Files` value has no meaning for `file_graph`. A second private enum keeps each tool's error message exact. The cost is four lines.

### D2. The `names` shape

Each item is `{"id", "name", "kind", "file", "depth"}`, flat, in the order of `hits` (depth, then id). `id` lets the agent call `get_node` or `impact` again. `file` and `name` answer "which symbols". `kind` tells a method from a field or a type. `file` is `node.file`, as in `node_json`.

The item has no `qn`. This decision overrules, for `impact` only, finding 1 of the design review of `file-graph-views` (its D2 keeps `qn` in the `names` shape of `file_graph`). A `qn` is the dotted path of the file plus the owner plus the name, for example `crates.giraph.src.store.url.SecretUrl.new`. In the raw answers of the 0.8.0 benchmark run, a `qn` is 41 to 51 bytes on average, about 35 percent of a `names` item.

The `qn` names the owner type, and the `names` item loses it. The loss is small in practice: q23 has 2 duplicate (file, name) pairs in 1,000 hits, and q13 and q49 have none. The `id` values of such a pair differ, and `get_node` with the `id` returns the `qn`. In `file_graph` the agent lists the members of one file, so the owner is the main fact; in `impact` the agent asks which symbols are affected, and the name and the file answer that.

### D3. The `files` shape, and the walk limit before the grouping

The server groups `hits` by `node.partition_key()`: the file of the node, and `<dir>/` for a Folder node, the path that `file_graph` takes (finding 6). So a reached Folder does not look like a file. Each item is `{"file", "depth", "count"}`: `depth` is the minimum depth over the hits of that file, and `count` is the number of hits in that file. The key `count` is the word that the `names` shape of `file_graph` uses for a number of items (finding 7). The server sorts the items by `depth`, then by the byte order of `file`, both ascending. The sort is explicit: the order of `hits` within one depth is the order of the node id, a hash, so the first-seen order of the files is not the byte order (finding 3).

The walk limit applies before the grouping, in `query::impact` as today. So:
- Before the 1 MiB cap, `truncated` is the same in every shape: the walk stopped before it reached every node, at the walk limit or at the cap of an edge read. The 1 MiB cap runs after the projection and can set `truncated` in one shape and not in another (finding 1).
- Before the 1 MiB cap, the sum of `count` over the items equals the number of items of the `names` shape of the same call. The test checks this.
- When `truncated` is true, `count` is a lower bound and a file can be absent.

The discarded alternative is a limit of 1,000 files after the grouping. That needs a walk without a node budget, or a second budget in the query layer, so the grouping moves into the query layer and the reads grow without bound. It also gives `truncated` a second meaning ("more than 1,000 files"). The walk limit is a read budget, and a read budget belongs before any projection.

The start node and, for a File or Module start, the nodes of its partition are not hits. So the file of the start is in the `files` answer only when a reached node is in it. That is today's rule for `full`.

When the 1 MiB cap cuts a `files` answer, it drops the deepest files first, and the sum of `count` can be less than the `names` count. The walk limit makes this case theoretical (D4).

### D4. The 1 MiB cap

`names` and `files` keep the `items` array, so `cap` works on them unchanged. The walk limit bounds both: 1,000 `names` items are about 150 KB, and 1,000 `files` items are about 90 KB. So the cap does not cut them in practice. When it does cut, it drops whole items from the end and sets `truncated`, as for `full`.

### D5. The schema and the description

The `impact` entry of `tools::list` gets `shape` (`enum: ["full", "names", "files"]`, `default: "full"`). The description adds: shape `full` (default) gives each node with every field; `names` gives each node as `{id, name, kind, file, depth}`; `files` gives one item `{file, depth, count}` per file of the reached nodes, with the smallest depth and the node count, in order of depth then file. A folder is `<dir>/`. When `truncated` is true, a `count` is a lower bound. For the paths of the affected files or tests, use `files`. For the symbols, use `names`. The limit of 1,000 nodes applies before the grouping. The tool schema grows by about 150 tokens.

### D6. The default is an equality

A call without `shape` SHALL equal a call with `shape: "full"`. `ImpactShape::Full` writes today's `impact_json` output unchanged. `serve/mod.rs` adds the `view` block after the projection as before.

The discarded alternative is the default `names` (finding 5). giraph is at 0.8.0, before 1.0, so a change of default is allowed. But a client that reads `item.node` today would break without an error, and `file_graph` keeps `full` as its default too. So the savings need a client that sends `shape`: the agent reads the description, or the recipe sends it. The benchmark measures the recipes, which send `shape`; `findings.md` says so and reports the added schema tokens.

### D7. Tests

- `crates/giraph/src/serve/tools.rs`: a unit test builds an `Impact` by hand. Its hits lie in three files and a Folder, at depths 1 and 2. Two files share depth 1, and their id order is the reverse of their byte order. It checks the `files` items, their order, `depth` as a minimum, `count`, the `<dir>/` key of the Folder, and the `names` keys. It checks that `truncated` is the same in each shape, for `true` and for `false`.
- `crates/giraph/tests/query.rs`: the fixture with 1,100 callers of one hub, all in `c.py`, through `serve::tools::call` in each shape. `full` and `names` have 1,000 items. `files` is exactly `[{file: c.py, depth: 1, count: 1000}]`. `truncated` is true in all three. A limit after the grouping would give `count` 1,100 and `truncated` false (finding 2).
- `crates/giraph/tests/serve.rs`: through `Server::call` on a small repository, a call without `shape` equals a call with `shape: "full"`; the `names` items have exactly the five keys and the same ids in the same order as `full`; the `files` items have exactly the three keys, the sum of `count` equals the `names` item count, and the set of files equals the `names` files; `shape: "other"` and `shape: 3` are tool errors with their own messages.

## No TLA+ model

No TLA+ model: this change is a pure projection of one query result in one owner. It has no state, no concurrency, and no ordering between steps. Its invariants are properties of a pure function: the default equals `full`; before the 1 MiB cap, the `files` counts sum to the `names` count and `truncated` is the same in every shape; the `files` order is a total order on (`depth`, `file`). D7 tests each one. The design review of this change accepted this waiver.

## Measurement

Task 6 in `tasks.md` reruns the benchmark queries with the new recipes and records the tokens per question in `bench/results/giraph-2026-11-03-shapes/findings.md`.

## Risks / Trade-offs

- [The `files` shape hides which symbol of a file is affected] → The agent asks `names` for that. The description says which shape answers which question.
- [A truncated `files` answer can miss a file] → The same as `full`: the walk stopped. `truncated` says so, and the agent can lower `depth` or narrow `kinds`.
- [The `names` item has no `qn`, so it loses the owner type, and two symbols with one name in one file look the same] → The `id` differs, and `get_node` with the `id` returns the `qn`. The benchmark answers have 2 such pairs in 1,000 hits.
- [The default stays `full`, so a client that sends no `shape` saves nothing] → The description tells the agent which shape to send. D6 names the discarded default.
