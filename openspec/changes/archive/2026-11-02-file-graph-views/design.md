## Context

`query::file_graph` (`crates/giraph/src/query/mod.rs`) reads the nodes of a partition with `nodes_in_files`, their outgoing edges with `edges_from`, the incoming edges with `edges_to` filtered to other partitions, and the deps with `deps_of`. Both edge reads take a `kinds` slice, and an empty slice means every kind. The function returns a `FileGraph` of four `Page` values. Each page holds at most `LIMIT_MAX` (500) items and a `truncated` flag. This document calls that rule "the 500-item limit".

`serve::tools` (`crates/giraph/src/serve/tools.rs`) owns the tool schemas, the argument parsing, and the JSON shape. `file_json` writes each page as `{"items": [...], "truncated": bool}`, with `node_json` for a node (nine fields) and `edge_json` for an edge. `cap` cuts a result to 1 MiB. It drops whole items from the end of each object that has an `items` array, longest list first. This document calls that rule "the 1 MiB cap".

The MCP layer (`serve/mod.rs`) passes the tool name and its arguments in. It adds the `view` block of the graph view to each result, then runs `cap`. It does not read the result shape.

## Goals / Non-Goals

**Goals:**
- An agent can ask `file_graph` for a small answer: the names of a file, or the edges of a few kinds.
- A client that sends no new argument gets a byte-identical answer.
- One owner per rule: the query layer owns the edge-kind filter, the JSON layer owns the projection.
- The 500-item limit and the 1 MiB cap keep working in both shapes.

**Non-Goals:**
- A `names` shape for the other tools. `search_nodes`, `callers`, `callees`, and `impact` have a `limit`, and their node objects are the answer. The benchmark did not measure them as a cost.
- A new read primitive. The `kinds` parameter of `edges_from` and `edges_to` is the filter.
- A change to the benchmark harness.
- Exact edge counts from `count_edges`. See D3.

## Decisions

### D1. The query layer filters by edge kind

`query::file_graph(r, path, kinds: &[EdgeKind])` passes `kinds` to `edges_from` and to `edges_to`. An empty slice reads every kind, the convention of `GraphRead`. The partition filter of the incoming edges and the 500-item limit stay as they are, after the kind filter. The deps are not edges, and the filter does not touch them.

The filter lives in the query layer because the 500-item limit applies at the read. The edge order is kind first. A file with 500 CALLS edges before its first USAGE edge would give an empty list for `["USAGE"]` from a filter after the limit. A filter in the read gives the first 500 edges of the asked kinds.

The design does not add a `kinds` field to `FileGraph` or a new primitive. The reads already take the slice.

### D2. The JSON layer owns the shape

`serve::tools` parses `shape` with `str_arg`, as it parses `field` and `mode`, into a private enum `Shape { Full, Names }`. An absent or `"full"` value gives `Full`. `"names"` gives `Names`. Any other string gives the tool error `shape must be full or names: <value>`. A non-string gives `shape must be a string`. `file_json(f, shape)` writes:

- `Full`: today's shape, unchanged.
- `Names`: `nodes` as `{"items": [{id, kind, name, qn, span}, ...], "truncated": bool}`; `out_edges` and `in_edges` as `{"count": n, "truncated": bool}`, where `n` is the length of the page; `deps` as today.

The argument is named `shape`, not `view`. Every result already carries a `view` block that names the source commit and the graph commit (pre-merge review finding 1). One word has one meaning: `view` is the graph that answered, `shape` is the form of the answer.

A `names` node keeps `qn` beside `name` (design review finding 1). Two methods `count` in two types of one file have one `name` and two `qn` values, and the DEFINES edges that show the owner are a count in this shape. The `qn` costs about 30 bytes per node. The node stays about ten times smaller than a full node.

The query layer does not know the shape. It returns the full `FileGraph`, and the JSON layer projects it. So `query::file_graph` stays one function with one result type, and the backend parity test (`tools_agree_on_every_backend`) stays a test of one function.

The design does not pass the shape into the query layer to skip the edge reads. The index reads are not the measured cost; the serialized bytes are. A skip would also need `count_edges` for the counts, and D3 shows that those counts differ.

### D3. The `names` shape carries the edge counts, not a summary object

The `names` shape replaces each edge list by `{"count": n, "truncated": bool}` under the same key. `n` is the number of edges of the asked kinds that the read returned under the 500-item limit, so `n` is at most 500. `truncated` is true when that limit cut the list. The `full` shape lists the same `n` edges before the 1 MiB cap; after that cap it can list fewer. An agent that reads the `names` answer sees how many edges of the asked kinds a `full` call would read, and whether there are more. The `nodes` list keeps its `items` key, so `cap` still cuts it. An object with `count` has no `items` key, so `cap` skips it.

The counts come from the pages that `query::file_graph` reads, not from `count_edges`. `count_edges` with `Dir::In` counts the edges from the same partition too, and `in_edges` leaves those out. A count that disagrees with the full shape would mislead the agent. The page length agrees by construction.

The design does not add a separate `summary` object `{nodes, out_edges, in_edges}`. It would add a key, repeat the node count that the `items` length gives, and need a second rule for `cap`. The count under the list key says the same thing in place.

The design does not drop the counts. An agent that asks for names and then wants the edges must know whether a second call is worth it.

### D4. Deps stay in the `names` shape

A dep is `{file, path}`, about 60 bytes, and a file has few of them. The deps answer "what does this file import", a question the benchmark asks with the same tool call. The `names` shape keeps them in full. An agent that wants the deps sends `shape: names`. `edge_kinds` does not change `deps`.

### D5. The schema declares both arguments

The `file_graph` entry of `tools::list` gets `shape` (`enum: ["full", "names"]`, `default: "full"`) and `edge_kinds`. `edge_kinds` uses the array schema with the enum of `EdgeKind::ALL` that `impact.kinds` uses, plus the description "absent or empty: every kind". The description of the tool says what each shape returns, that `names` keeps the deps, and that `edge_kinds` applies before the 500-item limit and does not filter `deps`. `list_arg` with `EdgeKind::parse` parses `edge_kinds`. A bad item gives the error `bad edge_kinds item <value>`. An absent list and an empty list both mean every kind, the convention of `search_nodes.kinds` and of the `GraphRead` reads. `impact.kinds` differs: absent means `IMPACT_KINDS`, empty means every kind.

### D6. The default is an equality

A call with only `path` SHALL equal a call with `shape: "full"` and `edge_kinds: []`. The rule is testable after the merge, where "the answer before this change" is not. `Shape::Full` calls today's `file_json` unchanged. An absent `edge_kinds` becomes the empty slice the reads got before. `serve/mod.rs` adds the `view` block after `file_json` as before. So the bytes of the default answer do not change.

### D7. Tests

- `crates/giraph/tests/query.rs`: the parity helper `tools` calls `file_graph` with an empty slice and once with `[CALLS]`, so every backend agrees under the filter. A new test builds a graph with a file that has 501 CALLS out-edges and one USAGE out-edge, plus CALLS and USAGE in-edges from another file. It checks: the unfiltered out list is truncated and holds no USAGE edge; `[USAGE]` returns the one USAGE edge, not truncated; `[CALLS]` returns only CALLS edges in both lists; the deps are the same in every call.
- `crates/giraph/tests/serve.rs`: through `Server::call`, a call with only `path` equals a call with `shape: "full"` and `edge_kinds: []`, and its nodes have the nine keys of `node_json`; `shape: names` returns nodes with the keys `id`, `kind`, `name`, `qn`, `span`, edge objects with the keys `count` and `truncated`, `count` equal to the length of the `full` list and `truncated` equal to its flag under the same `edge_kinds`, and the same `deps`; `shape: names` with `edge_kinds: ["CALLS"]` counts only CALLS edges; `shape: "other"`, `shape: 3`, and `edge_kinds: ["NOPE"]` are tool errors with their own messages.
- `crates/giraph/src/serve/tools.rs`: the `cap` test gets a `names` result with a `count` object, and checks that `cap` leaves the `count` object alone and cuts the `nodes` list.

## No TLA+ model

No TLA+ model: this change is a response projection with one owner per rule, no state, no concurrency, and no ordering between steps. The invariants are properties of pure functions: the default equals the explicit full call, the filter runs before the limit, the count equals the page length, and every backend agrees. D7 tests each one.

## Measurement

Task 5.3 in `tasks.md` records the size of both shapes for two files of this repository.

## Risks / Trade-offs

- [A `names` node has no `sig`, so two overloads with one `qn` look the same] → The node has `id`, and every tool takes `id`. The agent that needs the signature calls `get_node` with the `id`.
- [The edge count of the `names` shape is at most 500] → The same limit as the full shape, and `truncated` says so. An exact count is a `get_node` call per node.
- [The `names` shape still reads the edges from the index] → The index read is local and fast; the measured cost is the serialized answer. If a profile shows the read, D2 names the next step.
- [`edge_kinds: []` reads every kind] → The convention of `search_nodes.kinds` and of the `GraphRead` reads. The schema description says so.
