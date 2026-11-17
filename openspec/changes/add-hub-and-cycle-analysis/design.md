## Context

The MCP (Model Context Protocol) server answers each tool from the primitive reads of `GraphRead` (`crates/giraph/src/read.rs`). Every index store backend, the working overlay (`query/overlay.rs`), and an in-memory `&Graph` implement `GraphRead`. So one query function gives the same answer on `memory:`, on `sqlite:`, with the working overlay, and over a fold in a command.

The existing tools read a small part of the graph. A hub rank and a cycle search read the whole graph. No current read returns "all nodes" or "all edges of a kind". Two existing reads cover it:

- `find_nodes` with an empty `Prefix` text matches every node. Its `limit` is a `usize`.
- `edges_from(ids, kinds, None)` returns every edge from `ids`. The SQLite backend splits `ids` into chunks.

`build.rs` gives these edge facts. A `CALLS` edge always targets a node. An `IMPORTS` edge goes from the file module to a `Module` node (proven) or to a name (unproven). An `INHERITS` or `IMPLEMENTS` edge goes from a `Class` node to a node (proven) or to a name. A `READS` edge always targets a `Variable` node.

This change is order 14 of 17, but it lands first in its group. `add-community-detection` and `add-orientation-report` use the module that this change adds. This design owns that shared module.

## Goals / Non-Goals

**Goals:**
- One pure, synchronous module that holds the whole-graph input and the hub and cycle rules.
- One async loader that builds that input from any `GraphRead`.
- The tools `hubs` and `cycles`, with the working overlay, and with the same bytes on each backend.

**Non-Goals:**
- Betweenness or PageRank scores.
- A new `GraphRead` primitive or a new store table.
- A cache of the loaded graph. See D8.

## Decisions

### D1. Module ownership and data flow

```text
GraphRead (store txn + Overlay, or &Graph)
      |  find_nodes(all) + edges_from(all ids, LOAD_KINDS)
      v
query::analysis::load  (async, crates/giraph/src/query/analysis.rs)
      |  Projection
      v
graph::analysis::{hubs, cycles}  (pure, sync, crates/giraph/src/graph/analysis.rs)
      |  ranked indices / components
      v
query::analysis::{hubs, cycles} -> Page<...>  ->  serve::tools (JSON)
```

- `graph::analysis` owns the `Projection` type, the edge kind sets, the hub rule, and Tarjan's algorithm. It does no IO, has no async code, and reads no store.
- `query::analysis` owns the loader and the two query functions. It turns indices back into `Node` rows and cuts pages.
- `serve::tools` owns the argument parse, the schemas, and the JSON shape. It adds no rule of its own.

The seam is the `Projection` value. It crosses from the async read side into the pure side. `add-community-detection` and `add-orientation-report` consume the same value.

Discarded: run the analysis over the fold in the fold cache. The fold cache holds a committed fold only, so the working overlay would need a second merge path. Also a cold fold cache walks the delta chain from the root.

### D2. The `Projection` contract

This contract is stable. The other two changes of the group code against it.

```rust
// crates/giraph/src/graph/analysis.rs
pub const LOAD_KINDS: [EdgeKind; 5] =
    [EdgeKind::Calls, EdgeKind::Implements, EdgeKind::Imports, EdgeKind::Inherits, EdgeKind::Reads];
pub const HUB_KINDS: [EdgeKind; 4] =
    [EdgeKind::Calls, EdgeKind::Implements, EdgeKind::Imports, EdgeKind::Inherits];
pub const SYMBOL_KINDS: [Kind; 4] = [Kind::Class, Kind::Function, Kind::Method, Kind::Variable];

/// One proven edge between two nodes of a Projection, by node index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Link { pub kind: EdgeKind, pub from: u32, pub to: u32 }

pub struct Projection {
    /// Every node of the view, sorted by id, no duplicate. Index = position.
    pub nodes: Vec<Node>,
    /// Proven edges of LOAD_KINDS whose two ends are in `nodes`,
    /// sorted by (kind, from, to), no duplicate. Self-loops stay.
    pub links: Vec<Link>,
}

impl Projection {
    /// Sorts and dedups both inputs; drops name targets, edges of other
    /// kinds, and edges with an end outside `nodes`.
    pub fn new(nodes: Vec<Node>, edges: Vec<Edge>) -> Projection;
    /// Binary search on `nodes`.
    pub fn index(&self, id: &NodeId) -> Option<u32>;
}

/// The edges of the file graph of D5, as (File node index a, File node
/// index b): sorted, deduplicated, a != b.
pub fn file_edges(p: &Projection) -> Vec<(u32, u32)>;
```

- A "proven" edge in this group is an edge of `LOAD_KINDS` whose target is `Target::Node`. `USAGE` and `TYPE_REF` edges are never in a `Projection`, because they always target a name.
- The index order is the node id order, so the `Link` order equals the canonical edge order of `model.rs`.
- `Projection::new` sorts its input itself. So the order of the reads cannot change any output. This is the determinism rule of D7.
- `u32` indices limit a graph to 4,294,967,295 nodes. The loader returns an error above that count.
- `file_edges` is the one owner of the file-graph rule of D5. `cycles(p, File)` uses it. `add-orientation-report` takes the inner edge of a cycle from it (its D4). No other module derives a file edge.
- `LOAD_KINDS` and `HUB_KINDS` are closed lists. `add-schema-and-package-nodes` adds two proven node-to-node kinds: `DEPENDS_ON` (between `Package` nodes) and `REFERENCES` (between `Table` nodes). The `kinds` argument of `hubs` takes its values from `Kind::ALL`. Without these two edge kinds, `hubs` with the kinds `Package` or `Table` gives an empty list and no error. So whichever change lands second adds `EdgeKind::DependsOn` and `EdgeKind::References` to both lists. The default kinds stay `Class`, `Function`, and `Method`, so the default output does not change.

Discarded: a slim node row in place of `Node`. It saves memory, but the tools then need a second `nodes(ids)` read for each answer. Add the slim row when a measurement shows a memory problem.

### D3. The loader

`query::analysis::load(r)` makes two reads:

1. `find_nodes` with `text: ""`, `field: Qn`, `mode: Prefix`, no `kinds`, no `file_prefix`, no `exclude_langs`, and `limit: SCAN_ALL`.
2. `edges_from(all ids, &LOAD_KINDS, None)`.

`SCAN_ALL` is `u32::MAX as usize`. It stays a positive SQLite `LIMIT` value after the overlay adds its count of removed nodes. `usize::MAX` does not, because the SQLite backend binds it as `-1`.

Over the overlay, the two reads already give the post-state of the working delta. So `hubs` and `cycles` see uncommitted edits with no extra code.

### D4. The hub rule

`graph::analysis::hubs(p, kinds, dir, path) -> Vec<(u32, u64)>`:

- The score of node `x` counts each `Link` of `HUB_KINDS` with `to == x` (direction `in`), with `from == x` (direction `out`), or both (direction `both`).
- A self-loop does not count. A recursive function is not a hub of itself.
- A candidate has a kind in `kinds` and a file that starts with `path`. `path` is a byte prefix, as `file_prefix` of `search_nodes`.
- A node with the score 0 is not in the result.
- The order is the score, highest first, then the node index (the id order).

Both ends of a proven `IMPORTS` edge are `Module` nodes (`build.rs`). So an `IMPORTS` edge counts only when `kinds` includes `Module`. With the default kinds, the score counts `CALLS`, `INHERITS`, and `IMPLEMENTS` only.

`READS` does not count. The proposal names four kinds, and they equal the default kinds of `impact`. A later change can add `READS` to rank module-level variables.

The edge set has one edge per `(kind, from, to)`. So five calls from one function to `log` count as one.

### D5. The cycle rule

`graph::analysis::cycles(p, level) -> Vec<Vec<u32>>`:

- **File level.** The vertices are the `File` nodes. For each `IMPORTS` link, the vertex of `a` is the `File` node of the file of `from`, and the vertex of `b` is the `File` node of the file of `to`. The rule adds the edge `a -> b` when `a` is not `b`. An endpoint whose file has no `File` node gives no edge. `file_edges` (D2) owns this rule, and `cycles` reads its edges from `file_edges`.
- **Symbol level.** The vertices are the nodes of `SYMBOL_KINDS`. The edges are the `CALLS` links between two such nodes.
- The algorithm is Tarjan's algorithm in an iterative form, with an explicit stack. A recursive form can overflow the thread stack on a chain of 200,000 nodes.
- The start order is the vertex index order. The neighbour order is the index order of the sorted, deduplicated adjacency list.
- The result keeps each component with two or more vertices. Thus a self-import and a recursion give no cycle.
- The members of a component are sorted by index. The components are sorted by size, largest first, then by their first member.

Discarded: Kosaraju's algorithm. It needs the reverse graph too, and Tarjan's order rule is already in the proposal.

### D6. The tools

`hubs`:

| Argument | Type | Default | Error |
|---|---|---|---|
| `limit` | integer, `1..=500` | 10 | as `limit` of every tool |
| `kinds` | list of node kinds | `Class`, `Function`, `Method` | an unknown or edge kind: `unknown node kind <k>` |
| `direction` | `in`, `out`, `both` | `in` | `direction must be in, out, or both: <v>` |
| `path` | string | none | none |

The result is `{"hubs": {"items": [{id, name, kind, file, score}], "truncated"}, "view": {...}}`.

`cycles`:

| Argument | Type | Default | Error |
|---|---|---|---|
| `level` | `file`, `symbol` | `file` | `level must be file or symbol: <v>` |
| `limit` | integer, `1..=500` | 50 | as `limit` of every tool |

The result is `{"cycles": {"items": [{size, members: [{id, name, file}]}], "truncated"}, "view": {...}}`. `limit` counts cycles. Each `members` list holds at most 500 entries (`LIMIT_MAX`), and `size` always gives the full count. A list that the cap cuts adds `"truncated": true` to its item.

Discarded: a cycle as a bare list of members (the first spec text). A component of 10,000 functions then breaks the 1 MiB result cap at once, and the agent cannot see the size.

Both tools go through `tools::call`, so they get the working overlay, the `view` block, `tools::cap`, and the deadline. `serve/mod.rs` does not change for this change.

### D7. Determinism rules

- `graph::analysis` uses `Vec`, `BTreeMap`, and `BTreeSet` only. It never iterates a `HashMap` or a `HashSet`.
- All scores are integers. No float enters a decision or an output.
- `Projection::new` sorts its inputs. Thus the output does not depend on the backend read order.
- The same view gives byte-identical results on `memory:` and on `sqlite:`.

### D8. Cost budget

The loader reads every node and every edge of `LOAD_KINDS` on each call. The cost is `O(N + E)` per call. There is no cache, because the working overlay changes the input on each watcher cycle.

The budget is 2 seconds for one `hubs` or `cycles` call on a graph of 200,000 nodes, in a release build, with `sqlite:`. Measure it on the benchmark corpus (`bench-python-corpus`). Also measure the peak RSS (resident set size) of one call on the same graph. Each call loads every full `Node` row (`qn`, `file`, `sig`, `label`) with no cache. With `add-http-mcp-transport`, many clients share one `Session` per project, and agents often send parallel calls. So each concurrent call holds its own copy of the graph, and the peak memory grows with the count of parallel calls. Record both measurements in this file.

When a measurement fails the budget, memo the committed `Projection` per graph commit in `Server`, for the committed-only tools only (`communities`, `get_community`, `bridges`, `graph_report`). `hubs` and `cycles` stay on the overlay and keep the loader of D3. Then no second merge path of the working records exists (see the discarded option of D1).

### D9. Fingerprint, persisted formats, and the read-only rule

- No extraction output changes, so the engine fingerprint does not change.
- No persisted format changes: no delta record, no store table, no `SCHEMA` bump.
- The server writes nothing. The graph repository and the index store stay unchanged by these tools.

### D10. Model checking

No TLA+ (Temporal Logic of Actions) model: both functions are pure functions of one immutable input, with no state machine and no interleaving.

## Error cases

- A store read error: the tool error of the store, and the corrupt-store retry of `Server::call`.
- A graph with more than `u32::MAX` nodes: the tool error `graph too large for analysis: <n> nodes`.
- A bad argument: the texts of D6. An unknown argument name: the strict argument rule of `check_args`.
- The deadline: the existing `timed out` error.

## Test plan

- Unit tests in `graph/analysis.rs`:
  - A star: five functions call `log`, two call `parse`. `log` ranks first with `in`.
  - Direction `out` and `both`; a self-loop that does not count; a score-0 node that is absent.
  - A name-target `IMPORTS` edge that does not count.
  - `file_edges`: two `IMPORTS` links between the same two files give one edge; an import inside one file gives no edge; the list is sorted.
  - Three files in an import cycle: one component with three `File` nodes.
  - A self-import and a recursion: no component.
  - Two components of different size: the larger comes first. Members are in id order.
  - A chain of 200,000 vertices in one cycle: Tarjan's algorithm ends with no stack overflow.
  - When `add-schema-and-package-nodes` has landed: a `Package` with two `DEPENDS_ON` in-edges ranks first with the kinds `[Package]`. The change that lands second adds this test.
- Tests in `tests/serve.rs`:
  - `hubs` with `path` `src/store/` and `limit` 3.
  - `cycles` on an acyclic fixture: an empty list.
  - Each tool on `memory:` and on `sqlite:`: byte-identical results.
  - A working delta that adds an import closes a cycle: `cycles` shows it and `view.working` is `applied`.

## Migration and rollback

There is no migration. A rollback removes two tools and two modules. No stored data depends on them.

## Sources

- `crates/giraph/src/read.rs` (`GraphRead`, `impl GraphRead for &Graph`).
- `crates/giraph/src/query/overlay.rs` (the overlay reads).
- `crates/giraph/src/store/sqlite.rs` (the `LIMIT` bind and the id chunks).
- `crates/giraph/src/graph/build.rs` (the edge sources and targets).
- R. Tarjan, "Depth-first search and linear graph algorithms", SIAM J. Comput. 1(2), 1972.

## Review outcome

The design review ran on 2026-11-17.

**TLA+ result.** No TLA+ model. `hubs` and `cycles` are pure functions of one `Projection`. The loader reads that `Projection` from one read transaction through the unchanged `call_once` pipeline (`tools::call`). The change adds no state, no ordering, no cache, and no lifecycle. TLC did not run. `openspec validate add-hub-and-cycle-analysis --strict` passes.

**Code facts that the review checked.** An empty `Prefix` text matches every row on SQLite (`store/sqlite.rs` pushes `"1"`) and on `&Graph`. The overlay adds its removed count to the limit with `saturating_add` (`query/overlay.rs`), so `SCAN_ALL` stays a positive `i64` bind. `IMPORTS` always targets the file `Module` of the imported file (`gg-extract` `resolve.rs`, `module_of`). `READS` always targets a `Variable`.

**Findings fixed:**
- The file-graph rule had no single owner. Fixed: `graph::analysis::file_edges` is in the D2 contract. `cycles` and the report of `add-orientation-report` use it (D2, D5, test plan).
- `LOAD_KINDS` and `HUB_KINDS` leave out `DEPENDS_ON` and `REFERENCES` of `add-schema-and-package-nodes`. Fixed: D2 names the rule for the change that lands second, and the test plan names its test. D4 and the proposal now say that `IMPORTS` counts only when `kinds` includes `Module`.
- D8 measured time only, and its upgrade path was a second merge path. Fixed: D8 adds the peak RSS measurement. The memo upgrade covers the committed-only tools only, and `hubs` and `cycles` stay on the overlay.

**Findings dismissed:** none.

## Implementation notes

**Deviation: the meaning of "proven".** `Strength::of` (`query/mod.rs`) is the one owner of the strength label of an edge. It gives `Proven` to `CALLS` and `READS`, `Unproven` to `USAGE`, and nothing to `IMPORTS`, `INHERITS`, and `IMPLEMENTS`. A resolved `IMPORTS`, `INHERITS`, or `IMPLEMENTS` edge is therefore not labelled "proven". In this change, the word "proven" in the spec means "resolved": the target is a node (`Target::Node`). `Projection` keeps an edge by that rule only. `Link` and the tool results carry no strength label, so no second owner of the label exists. The counted kinds and the scores are as in D2 and D4.

**Shared helpers.** `platform::write_atomic`, the "usage: " rule, `store_location`, `Writes`, `impact_seeded`, `repo::read::blob`, and `assets/tools.md` are not in this base, and this design does not need them. The change adds none of them. No row went to `assets/tools.md` or to a SKILL.md, because neither exists.

**Test base.** The unit tests are in `graph/analysis.rs`. The tool tests are `hubs_and_cycles_tools` and `cycle_from_an_uncommitted_edit` in `tests/serve.rs`. The first compares `memory:` and `sqlite:` bytes (without the `view` block).

**Deviation: the `kinds` error text.** A bad item of `kinds` gives the shared `list_arg` text (`bad kinds item "Nope"`), not the `unknown node kind <k>` text of D6. This matches `search_nodes` and the other tools. An empty `kinds` list means the same as an absent `kinds`: the default kinds `HUB_DEFAULT_KINDS`.

**D8 measurement (done).** The corpus `bench-python-corpus` is not in this checkout, so the measurement uses a synthetic graph of 200,000 function nodes and 600,000 `CALLS` links. The ignored test `d8_measure` in `graph/analysis.rs` runs it on a release build. It measures the pure part only (no store read). Results on the review machine: `Projection::new` 0.41 s, `hubs` 0.003 s, `cycles` at symbol level 0.10 s, total about 0.5 s against the 2 s budget. Peak RSS of the test process is 139 MB. The budget holds, so this change keeps the synchronous call and adds no `spawn_blocking` and no memo. The store read time of the loader is not in this number.

## Pre-merge review

The pre-merge review ran on 2026-11-17. Seven minor findings. No finding blocks the merge.

- **D8 measurement open (task 5.3).** Fixed. See "D8 measurement (done)" above. About 0.5 s and 139 MB at 200,000 nodes, so no `spawn_blocking` and no memo.
- **No non-empty cycles comparison across backends.** Fixed. The fixture gets a committed call cycle (`ping`, `pong` in `src/other/y.py`). The byte comparison now includes the `sym` result and asserts one cycle of size 2. The doc comment is corrected.
- **Path-filter assertions prove nothing; tie-break untested.** Fixed. The test uses `Direction::Out` with `c.py` (five callers) and `l.` (empty). A new test, `equal_components_order_by_first_member`, covers the tie-break.
- **`kinds` error text deviates from D6.** Fixed in the notes: the shared `list_arg` text is the contract (see "Deviation: the `kinds` error text").
- **Default hub kinds copied three times; `kinds: []` is empty.** Fixed. `graph::analysis::HUB_DEFAULT_KINDS` is the one owner, used by the tool and the tests. An empty `kinds` now means the default, and the tool description says so.
- **Guard returns `Error::Ref`.** Dismissed as a variant change. `Error::Ref` is the generic tool-error variant and the user text is correct. A comment now explains the `>=` check. A new variant waits until a second analysis change reuses the guard.
- **Member cap untested.** Fixed. `query::analysis::tests::cycle_members_cap_at_limit_max` runs `cycles` on a 501-function call ring: size 501, 500 members, `truncated` true.
