## Context

`query/mod.rs` owns the graph semantics of the tools, generic over `GraphRead` (`read.rs`). The read order rule of `read.rs`: a read with a `limit` cuts in the canonical order of the model, so the cut is the same on every backend.

The name rule of `callers` lives in `query/mod.rs`. `name_hit(to, name)` holds when the name target equals the node name, or ends with `.` and the node name. `last_name(n, cross_language)` gives the last name segment of `n` with the language rows of its family. `unproven_to(r, n, cross_language, kinds, limit)` reads the name-targeted edges whose name matches `n`, from a source node of the family of `n`. `read::langs_admit` is the family test.

`query::Strength::of` gives `proven` for `CALLS` and `READS`, `unproven` for `USAGE`, and no strength for other kinds.

## Goals / Non-Goals

**Goals:**
- One call answers "how does `A` reach `B`" with the hops and their strength.
- The same graph gives the same path on every call and every backend.
- A path through proven edges wins over a path of the same length with an unproven hop.

**Non-Goals:**
- All paths, or the k shortest paths.
- A weighted shortest path. Each hop costs 1.
- A node reference by QN (qualified name). The tool takes node ids, as the spec says. `search_nodes` or `get_node` gives the ids.

## Decisions

### D1. Ownership and seams

| Behaviour | Owner | Seam |
|---|---|---|
| The search, the tie rule, the unproven step, the limits | `query/path.rs` (new) | `path::shortest(r: &mut impl GraphRead, q: &PathQuery) -> Result<Path>` |
| The name rule of `callers` | `query/mod.rs` | `name_hit`, `last_name`, and `unproven_to` become `pub(crate)`; no copy |
| Schema, arguments, JSON shape | `serve/tools.rs` | one `list()` row and one `call` arm, `"path"` |
| View, overlay, `view` block | `serve/mod.rs` (`call_once`) | no change |

`PathQuery` holds `from`, `to`, `kinds`, `directed`, `include_unproven`, and `max_hops`. `Path` holds `found`, the node list in path order, the hop list, and `truncated`.

### D2. The search

The search is a breadth-first search from `from`, one level per hop:

1. Read `from` and `to` with one `nodes` read. A missing id is the tool error `unknown node <id>`.
2. When `from` equals `to`, the result is `found` true, `length` 0, and no hop.
3. For each level, read the forward edges: `edges_from(frontier, kinds, PATH_EDGES + 1)`. When `directed` is false, also read `edges_to(frontier targets, kinds, PATH_EDGES + 1)`. `PATH_EDGES` is 50,000. A cut sets `truncated`.
4. With `include_unproven`, add the unproven steps of D4.
5. Pick one parent for each new node by the tie rule of D3. Admit the new nodes in node id order.
6. Stop when `to` is admitted, when the level is empty, after `max_hops` levels, or at the visit limit (D5).
7. Walk the parents back from `to` to build the path.

An empty `kinds` list means every kind, as in `impact`. An absent `kinds` means `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS`. The search follows edges to node targets only. A name target is a step only through D4.

Discarded: a bidirectional search. It visits fewer nodes, but the tie rule must then join two trees in one fixed way, and the proof that it gives the same path as the one-way search is harder.

### D3. Tie rule

Each node of the frontier has a count `u` of the unproven hops on its path. For a new node `v`, each step to it from the frontier is a candidate. The search keeps the candidate with the smallest key:

`(u(parent) + unproven(step), parent id, edge kind, reverse)`

- `unproven(step)` is 1 for a step of D4, else 0. It already orders an unproven step after a proven step, so the key needs no strength rank.
- The edge kind compares in the order of `EdgeKind`.
- `reverse` is false for a step along the edge and true for a step against it.

Thus a shortest path with the fewest unproven hops wins. Each node picks its parent by the key, so the rule works from the end of the path: walk back from `to`, and at each node take the parent with the fewest unproven hops, then the lowest node id. The result is not the lexicographically smallest path from `from`. Example: `a->b->d->t` and `a->c->e->t`, with `b < c` and `e < d`. `t` takes `e`, so the path is `a, c, e, t`. The scenario "Equal paths" holds: `b` has a lower id than `c`, so `d` takes `b` as its parent.

The spec said only "neighbours in node id order". That order alone can pick an unproven path when a proven path of the same length exists. The spec now states the full key.

### D4. Unproven step

With `include_unproven`, the search also steps over `USAGE` edges by the name rule of `callers`, in the default family scope (no `cross_language`):

- Forward, from a frontier node `u`: read `edges_from(frontier, [USAGE], PATH_EDGES + 1)`. `name_hit(to_name, v.name)` holds when `v.name` is a dot-suffix of `to_name`: `to_name` itself, or a part of it after a `.`. For each distinct dot-suffix of a `to_name`, read `find_nodes` with `field` `Name`, `mode` `Exact`, and `limit` 101. Thus a node name with a `.` is found too. A read that returns 101 rows sets `truncated`. A node `v` is a step target when `name_hit(to_name, v.name)` holds and the family of `v` admits the language of `u`. This is the rule by which `callers` of `v` lists the edge.
- Backward, when `directed` is false: one batched read for the whole frontier, `query::unproven_into`. `impact` uses the same function. The read has a budget of `PATH_NAME_EDGES` edges (`IMPACT_NAME_EDGES`, 8,000) for the whole search. A cut sets `truncated`.

A forward call does at most `PATH_NAME_READS` (1,000) name reads. Each dot-suffix read counts as one read. Past that, the search makes no more forward unproven steps and sets `truncated`. The backward steps have their own edge budget, so a backward read cannot stop the forward steps. A name read is keyed by the name and by the family of `u`, and it excludes the other families in the store, as `same_name` does.

An unproven hop carries `to_name`, the name of its `USAGE` edge.

### D5. Limits

`max_hops` defaults to 6 and is clamped to `1..=8`. The search admits at most `PATH_VISIT_MAX` (10,000) nodes, `from` included. When the limit stops the search before it admits `to`, `found` is false and `truncated` is true. A `truncated` true with `found` false means "no path found within the limits", not "no path". A read cut at `PATH_EDGES` or `PATH_NAME_READS` can drop an edge of the shortest path, so the search can find a longer path at a later level. Thus with `truncated` true, a found path is not proven shortest. The tool text says so.

### D6. Result shape

```json
{
  "found": true,
  "length": 2,
  "weakest": "proven",
  "nodes": [{"id": "…", "name": "main", "kind": "Function", "file": "src/main.rs", "line": 1}],
  "hops": [{"from": "…", "to": "…", "kind": "CALLS", "strength": "proven"}],
  "truncated": false,
  "view": {"source_head": "…", "exact": true, "working": "applied", "engine_match": true}
}
```

- `hops` are in path order. Each hop goes from `nodes[i]` to `nodes[i + 1]`.
- A hop against the stored edge direction carries `reverse: true`. Its `kind` is the kind of the stored edge.
- `strength` comes from `Strength::of(kind)`, as in `edge_json`: `proven` for `CALLS` and `READS`, `unproven` for a step of D4. A hop of another kind (for example `INHERITS`, `IMPORTS`, or `CONTAINS`) has no `strength` field. Thus the project rule "`CALLS` is proven, `USAGE` is unproven" stays the only rule. A later edge kind gets its strength from `Strength::of` and from no rule of this tool.
- `weakest` is `unproven` when one hop is unproven, and `proven` when every hop is proven. Otherwise `weakest` is absent. With `found` false, `weakest` is absent.
- `nodes` holds `{id, name, kind, file, line}` for each node of the path, with `line` the first line of the span. With `found` false, `nodes` is empty. The spec did not have `nodes`. Without it, a client needs one `get_node` call per hop to read the path.
- `nodes` and `hops` are plain arrays and not pages, so `tools::cap` never cuts them. A path has at most 9 nodes.

### D7. Determinism

The frontier is a `BTreeSet` of node ids. Each read that cuts uses the canonical order. The tie key of D3 is a total order. Thus the same graph and the same arguments give byte-identical results.

### D8. Errors

| Case | Result |
|---|---|
| `from` or `to` absent, or not 32 lowercase hex | tool error, as `id` of the other tools |
| `from` or `to` names no node of the view | tool error `unknown node <id>` |
| a bad item in `kinds` | tool error `bad kinds item <v>` |
| no path within the limits | `found` false, empty `hops` and `nodes`, no error |

### D9. Fingerprint and persisted formats

The change reads the graph only. It changes no extraction output, no delta format, and no store schema. The engine fingerprint does not change.

### D10. Test plan

Unit tests in `query/path.rs`, over `&Graph`:

- The scenario "Call chain": `length` 2 and `weakest` `proven`.
- The scenario "Equal paths": through `b` on 100 calls.
- The two-level tie of D3: `a->b->d->t` and `a->c->e->t`, with `b < c` and `e < d`, gives `a, c, e, t`.
- A path with an `IMPORTS` hop: that hop has no `strength`, and `weakest` is absent.
- The forward unproven step to a node whose name has a `.`.
- A proven path and an unproven path of the same length: the proven path wins.
- The scenario "No path", and `max_hops` 1 on a chain of 2.
- The scenario "Unproven hop", forward and with `directed` false.
- `directed` false: a hop with `reverse: true`.
- The visit limit: a star of 10,001 leaves gives `truncated` true.
- `from` equal to `to`: `length` 0.

`tests/serve.rs`: one `path` call over the server, with the `view` block, and the error of an unknown id.

## Composition

`path` makes the name rule of `callers` crate-visible. It adds no other shared part. `giraph q path from=<id> to=<id>` works with no extra code (`add-cli-queries`).


## Implementation notes

- A path with no hop (`from` equals `to`) has no `weakest`: no hop is proven, so the field stays absent.
- A tie key also compares the `to_name` of an unproven step, so two `USAGE` steps between the same nodes give the same path on every call.
- `assets/tools.md` does not exist in the base, so this change adds no line there.
- The name read of D4 stops at the first spent budget. After that the search makes no unproven step at all, also from the name reads that it cached.

## Risks / Trade-offs

- [The forward unproven step does one name read per distinct name] → `PATH_NAME_READS` bounds the reads. The store has a name key, so each read is an index lookup.
- [A hub level reads many edges] → `PATH_EDGES` and `PATH_VISIT_MAX` bound the reads and the memory.
- [`IMPORTS` edges join a file to a module, so a path can pass through file nodes] → The client sets `kinds`. The default follows the spec.
- [A cut read can make a found path longer than the shortest path] → `truncated` is true, and D5 and the tool text say that the path is then not proven shortest.

## Review outcome

Design review: no TLA+ model. The search is a pure function of one read snapshot. It has no state across calls, no concurrency, and no retry. The tie rule is a total order, and unit tests check it. TLC: not run (no state machine).

| Finding | Severity | Outcome |
|---|---|---|
| D6 calls every node-targeted hop proven | major | Fixed. D6 takes `strength` from `Strength::of`, and `weakest` is absent when a hop has no strength. D3 drops the strength rank. The spec delta follows. |
| The tie rule does not say its direction | minor | Fixed. D3 and the spec say "walking back from `to`". D10 adds the two-level example. |
| A cut read can drop an edge of the shortest path | minor | Fixed. D5 and the tool text say that a found path with `truncated` true is not proven shortest. |
| The forward unproven step does not set `truncated` at 101 rows and misses a dotted name | minor | Fixed. D4 reads each dot-suffix of `to_name` and sets `truncated` at 101 rows. D10 adds a test. |

Cross-change outcomes:

- New edge kinds (add-schema-and-package-nodes, add-rationale-and-section-nodes): `strength` comes from `Strength::of`, so this tool needs no change for them. With `kinds: []`, a hop of a new kind has no `strength`.
- The name rule of `callers` (`name_hit`, `last_name`, `unproven_to`): one owner in `query/mod.rs`. add-multi-repo-graph and add-document-ingest use the same `pub(crate)` functions and copy nothing.
- add-multi-repo-graph D5: `path` becomes an `on_view` closure. The change that lands second does the merge. Merged by add-multi-repo-graph: `path` runs in the `op` of `on_view`.
- add-http-mcp-transport `assets/tools.md`: if that change lands first, task 3.1 adds the `path` line there.
- Merge order: no change must merge before this change.


## Pre-merge review

| Finding | Outcome |
|---|---|
| A node-target edge end can name a node that the view does not hold | Fixed. One `nodes` read for each level drops the absent candidates before the search admits them. The search keeps the admitted nodes in a map, so the final path build reads no node and the `UnknownNode(to)` fallback is gone. Test: `dangling_edge_end_is_no_hop`. |
| The backward unproven step makes one read for each frontier node and has no edge budget | Fixed. `query::unproven_into` is one batched read for a frontier, with an edge budget. `impact` and `path` both call it. `path` has its own edge budget (`PATH_NAME_EDGES`), so backward reads cannot set `spent` for the forward steps. D4 records this. |
| `dot_suffixes` and the family test live outside the owner of `name_hit` | Fixed. `dot_suffixes`, `family_admits`, and `exclude_langs` are `pub(crate)` in `query/mod.rs`. Test: `dot_suffixes_invert_name_hit`. |
| The forward name read cuts at 101 rows before the family filter | Fixed. The read excludes the other families in the store, and its cache key has the family of the source node. Test: `name_cut_counts_only_the_family`. |
| Test gaps | Fixed. New unit tests cover the `PATH_EDGES` cut, the `PATH_NAME_READS` budget, and the 101-row cut. `tests/serve.rs::path_tool` checks a bad `kinds` item, `kinds: []`, and `max_hops: 99`. `path_is_equal_on_both_stores` compares the `memory:` and sqlite answers. |
| `Hop::strength` has a second source besides `Strength::of` | Fixed. `strength()` returns `Strength::of(self.kind)`. |
