## Context

An agent asks "what are the parts of this code" first. graphify answers with Leiden communities, but its random start gives other communities on each run. giraph needs the same answer for the same graph, on Linux, macOS, and Windows.

`add-hub-and-cycle-analysis` adds the shared input of this group: `graph::analysis::Projection` and the async loader `query::analysis::load`. Its `design.md` (D2) holds the contract. This change consumes that contract and adds no second loader.

The server pipeline is in `serve/mod.rs` (`Server::call_once`). Today each tool gets the working overlay. The `view.working` values are fixed by the requirement "Working overlay" of `graph-query-server`.

## Goals / Non-Goals

**Goals:**
- A pure function `graph::community::detect(&Projection) -> Communities` with byte-identical output on every target.
- The tools `communities`, `get_community`, and `bridges`, from the committed graph of the view.
- A route in `call_once` for tools that ignore the working overlay. `add-orientation-report` uses the same route.

**Non-Goals:**
- Community names from an LLM (large language model).
- Communities in the deltas, the tags, or the graph repository.
- Communities of the working overlay.
- A persisted cache in the index store. See D7.

## Decisions

### D1. Ownership and data flow

```text
Server::call_once(name in COMMITTED_ONLY)
   | base = self.base(); key = base.graph_rev
   | memo hit for key? -- yes --> no gate
   | no: gate.lock_owned(), read the memo again
   v
advance::read_at(key) -> txn; overlay with empty records; working = "ignored"
   | memo hit --> Arc<Communities>
   | memo miss
   v
query::analysis::load(overlay) -> Arc<Projection>        (owned by add-hub-and-cycle-analysis)
   v
Server::communities(key, proj, guard)
   | spawn_blocking (the guard moves into the task)
   v
graph::community::detect(&Projection) -> Communities   (pure, crates/giraph/src/graph/community.rs)
   | memo put under key (inside the blocking task)
   v
serve::tools::community_call(r, &Communities, name, args) -> JSON
```

- `graph::community` owns the input graph rule, Leiden, the label rule, the cohesion score, and the bridge rule. It does no IO.
- `Server` owns the memo, the compute gate, and the committed-only route. It owns no rule of the result.
- `serve::tools` owns the schemas, the argument parse, and the JSON. It reads node rows for the page with `r.nodes(ids)`.

### D2. The input graph

`detect` builds an undirected, weighted graph from the `Projection`:

- A candidate is a node of `SYMBOL_KINDS` (`Class`, `Function`, `Method`, `Variable`).
- The input links are the links of `COMMUNITY_KINDS = [CALLS, IMPLEMENTS, INHERITS, READS]` whose two ends are candidates and are not the same node.
- The weight `w(u, v)` is the count of input links between `u` and `v`, in either direction, over all four kinds.
- A vertex is a candidate with at least one input link. The vertex order is the node id order.
- A candidate with no input link is not a member of any community.

`IMPORTS` is not an input kind. An `IMPORTS` edge always joins two `Module` nodes (`build.rs`), and a `Module` node is not a member. So the kind cannot join two members.

`READS` is an input kind. It is proven, and it is the only proven edge of a `Variable` node. Without it, the kind `Variable` has no member.

Discarded: keep isolated nodes as communities of one. A large repository has thousands of unused symbols, and the list then shows noise first.

### D3. The algorithm

The algorithm is Leiden (Traag, Waltman, van Eck, 2019) with the modularity quality function at resolution 1. Two choices make it deterministic:

- **No random choice.** The refinement step takes the best merge, not a random merge (the limit θ → 0 of the paper). A tie goes to the lowest community label. There is no seed, because there is no random number generator.
- **Integer gains.** Let `k_i` be the weighted degree of vertex `i`, `2m` the sum of all `k_i`, `k_i,C` the link weight from `i` to community `C`, and `Σ_C` the degree sum of `C` without `i`. The gain of a move of `i` into `C` is `2m * k_i,C - k_i * Σ_C`, in `i128`. Staying alone has the gain 0. No float enters a decision.
- **Self-loops.** At an aggregated level a vertex can have a self-loop. `k_i,C` and `w(v, S - v)` exclude the self-loop weight of `i` (of `v`). `k_i` includes it.

The spec names the observable rules only: modularity at resolution 1, connected communities, id order, ties by the lowest label, and no random choice. Leiden is the method of this design. The spec does not name it, because the deterministic variant differs from the paper.

The steps per level:

1. **Local moving.** A queue holds all vertices in index order. Pop `v`. Evaluate the communities of its neighbours in label order, its current community, and an empty community. Take the highest gain. On a tie, keep the current community, else take the lowest label. Move `v` only when the new gain is higher than the gain of the current community. After a move, push each neighbour of `v` in index order that is not in the queue and not in the new community. An empty community takes the lowest free label.
2. **Refinement.** For each community `S`, in the order of its lowest vertex, start from singletons. For each vertex `v` of `S` in index order that is still a singleton, and well connected (`2m * w(v, S - v) >= k_v * (Σ_S - k_v)`): consider each refined community `T` in `S` that is well connected (`2m * w(T, S - T) >= Σ_T * (Σ_S - Σ_T)`). Move `v` into the `T` with the highest gain, when that gain is 0 or more. On a tie, take the lowest label.
3. **Aggregation.** Each refined community becomes one vertex of the next level. The order of the new vertices is the order of their lowest member. Edge weights add up, and internal weight becomes a self-loop. A degree is the sum of the member degrees. The start partition of the next level is the partition of step 1.

A pass stops when step 1 leaves each community as one vertex, or after 32 levels. Each move raises an integer quality value that has an upper bound, so step 1 ends.

**Passes.** One pass does not make the result node-optimal. The paper gives that guarantee only for a run that iterates to a fixed point. So the run repeats the pass:

- The first pass starts at level 0 from singletons.
- Each next pass starts at level 0 from the final partition of the last pass. The run relabels that partition `0..k` in the order of the lowest vertex of each community.
- The run stops when a pass returns the same partition, or at the pass cap.
- The pass cap is `1,200,000 / links`, from 1 to 16, where `links` is the count of input links. One pass costs about 1 second per 600,000 links in a release build. So the cap keeps `detect` inside the D9 budget.

The cap is a pure function of the input, so the passes stay deterministic and integer-only. A graph without structure has no fixed point: the D9 graph still changed after 16 passes, at about 6.5 times the cost of one pass. Known limit: a graph above 600,000 links gets one pass, and a graph of 400,001 to 600,000 links gets two. Such a graph can keep an improving move. The upgrade path is a cheaper later pass that moves only the vertices of changed communities.

When the run reaches a fixed point, no single move of a level-0 vertex raises modularity (test `iterated_run_is_node_optimal`, 300 random planted partitions). The pre-merge review measured the same rule on 3,895 random graphs: one pass left an improving move in 35% of the results, and the iterated run left none, with at most 9 passes.

Discarded:
- A Leiden crate. No crate that we know of promises the same result on all three targets for one seed. Each one uses `f64` gains, and each one adds a dependency to a shipped binary. The algorithm is about 300 lines.
- Louvain. It can give communities that are not connected, which Leiden refinement prevents.
- Louvain, then a split of each community into its connected components (one BFS, about 20 lines). Each community is then connected by construction, and the code is shorter than the refinement step. But the split gives no well-connectedness guarantee: a community can hang on one weak link, and the split never merges small parts again. Leiden refinement gives both properties.
- Label propagation. It has no quality function, and a synchronous form can oscillate.

### D4. The result model

```rust
pub struct Communities {
    /// Sorted by size, largest first, then by id.
    pub list: Vec<Community>,
    /// Sorted by the bridge rule of D5.
    pub bridges: Vec<Bridge>,
}

pub struct Community {
    /// The lowest node id of the members.
    pub id: NodeId,
    pub label: String,
    /// By internal degree, highest first, then by id.
    pub members: Vec<NodeId>,
    /// The input links inside the community, in canonical edge order.
    pub internal_edges: Vec<Edge>,
    /// Rounded to 3 decimals.
    pub cohesion: f64,
}

pub struct Bridge {
    pub edge: Edge,
    pub from_community: NodeId,
    pub to_community: NodeId,
    /// Input links between the two communities, in either direction.
    pub pair_edges: u64,
    /// size(from_community) * size(to_community).
    pub score: u64,
}
```

- **Id.** The id of a community is its lowest member node id, as 32 hex digits. It is stable across commits while that member stays in the community.
- **Label.** Split each member `qn` at `.`. The label is the longest common prefix of whole segments, joined with `.`. When the prefix is empty, the label is the `name` of the member with the highest weighted degree, with the lowest id on a tie. Thus `store.sqlite.open` and `store.sqlite.read` give `store.sqlite`, and `store.sqlite_x.f` and `store.sqlite.g` give `store`.
- **Unique labels.** A `qn` is the path segments plus the definition names (`gg-extract` `helpers.rs`). So several communities in one module or folder can get the same label. After the rule computes all labels, it appends ` (<name>)` to each label that is not unique. `<name>` is the `name` of the member with the highest weighted degree, with the lowest id on a tie. The rule stays deterministic. Two labels can still be equal after the suffix. The `id` of each community then tells them apart.
- **Cohesion.** `internal_pairs` is the count of distinct ordered pairs `(u, v)`, `u` not `v`, with at least one input link from `u` to `v`. The cohesion is `internal_pairs / (n * (n - 1))`. A community of one node has the cohesion 0. The value is `(x * 1000.0).round() / 1000.0`. One IEEE 754 division and one rounding give the same bits on every target.
- **Internal degree.** The count of input links of the member inside its community, in both directions.

Discarded: a sequence number as the id (`c0`, `c1`). It changes when any community above it changes size.

Known limit of the label rule: one member from another module breaks the common prefix. For example, nine `graph.*` members and one `query.*` member get the fallback name of one function, not `graph`. The iterated run of D3 makes this case less frequent, but does not remove it. A follow-up change can use the longest prefix that at least half of the members share, with the name as the fallback.

### D5. The bridge rule

A bridge is an input link whose two ends are in two different communities. The order is:

1. `pair_edges`, lowest first. A single link between two communities is more surprising than one of forty.
2. `score`, highest first. A link between two large parts comes before a link between two small parts.
3. The edge in canonical order `(kind, from, to)`.

Discarded: the product of the two sizes alone (the proposal default). Two large, tightly coupled communities then fill the whole list with expected links.

### D6. The committed-only route

`serve::tools` adds `pub const COMMITTED_ONLY: [&str; N]`, with `communities`, `get_community`, and `bridges`. `add-orientation-report` adds `graph_report` to the same list.

In `call_once`, a tool of `COMMITTED_ONLY`:

- does not call `self.working`, and does not read `WORKING.jsonl`;
- gets an overlay with empty records;
- gets `view.working` = `ignored`.

The resolution of the view, the slot advance, the corrupt-store retry, and the deadline stay the same. The change modifies the requirement "Working overlay" to add the value `ignored`.

`add-multi-repo-graph` (its D5) moves the pipeline of `call_once` into `Server::on_view`. Its op type is `AsyncFn(&mut Overlay<'_, Txn>)`, so the op gets no `Base`. The community op needs the graph commit that the transaction holds, for the memo key. The report op needs `graph_source` and `graph_rev` for the page head. An op that calls `self.base()` again can get a newer `graph_rev` than the transaction holds. The TLA+ model shows the result: the memo stores the `Communities` of commit 1 under key 2 (`design_keybug.cfg`, `MemoSound` violated). So the merge extends `on_view` as follows:

- `on_view` takes `committed_only: bool`. When it is true, `on_view` skips `self.working`, uses empty records, and sets `working` to `ignored`.
- When it is true, `on_view` also runs the gate step of D7 between `self.base()` and `read_at`.
- `on_view` passes `(&Base, &mut Overlay<'_, Txn>, Option<OwnedMutexGuard<()>>)` to `op`. The guard is `None` for other tools and on a memo hit.
- On the corrupt-slot retry, `on_view` runs the gate step again, because the first `op` call can consume the guard.

`call_once` sets `committed_only` from `COMMITTED_ONLY`. The rule then stays in one owner. This change lands first. So this branch writes the contract into `add-multi-repo-graph` D5: the gate step, the second gate step on the retry, and the guard argument of `op`. `add-multi-repo-graph` implements that contract when it lands. Task 3.1a stays open until the route moves into `on_view`.

Other changes also add `match` arms to `call_once` (`add-work-memory`, `add-ranked-query`). Each arm keys on its own tool name, so the arms do not overlap.

Discarded: compute communities over the working overlay. Leiden would run again on each watcher cycle, and community ids would change while a user types.

### D7. The memo, and no store table

`Server` holds two fields:

```rust
/// One entry: (graph commit, value). add-orientation-report adds the page.
memo: std::sync::Mutex<Option<Memo>>,
/// The compute gate: at most one detect per Server at a time.
gate: Arc<tokio::sync::Mutex<()>>,

struct Memo { key: String, communities: Arc<Communities> }

/// The miss path. The guard moves into the blocking task, and the task
/// returns it with the value.
async fn communities(&self, key: &str, proj: Arc<Projection>, gate: OwnedMutexGuard<()>)
    -> Result<(Arc<Communities>, OwnedMutexGuard<()>), ToolError>;
```

One entry only, like the fold cache of the advance path.

**The key.** The key is the graph commit that `read_at` pinned: `base.graph_rev`, which equals `txn.rev().graph_rev`. The call captures the key once, after `self.base()`, and passes it into the blocking task. Nothing resolves the key again. A key from the view at write time is the bug of `design_keybug.cfg`.

**The steps of a committed-only call:**

1. `self.base()` gives `base`, and the key is `base.graph_rev`.
2. When the memo holds the key, the call takes no gate. Go to step 4.
3. Else the call takes an owned guard with `gate.clone().lock_owned()`. Then it reads the memo again. A hit drops the guard.
4. `read_at`, then an overlay with empty records. The call takes the gate before `read_at`, so a call that waits for the gate holds no reader connection.
5. On a hit, the tool uses the `Arc<Communities>` of the memo.
6. On a miss, the call loads the `Projection` into an `Arc`. Then `Server::communities` moves the guard and the `Arc` into `spawn_blocking`. The task runs `detect`, writes the memo under the key, and returns the value and the guard.

**What the gate gives** (`design_gate.cfg`):

- Two calls that miss at the same time compute once. The second call waits for the gate, then reads the memo hit.
- A deadline during `detect` does not open the gate, because the guard is in the blocking task. The task still writes the memo for the next call.
- A call that drops during the load drops its guard. The next call then takes the gate.

**The precondition of the fill.** The load runs in the call future (`serve/protocol.rs` wraps the call in `tokio::time::timeout`). The memo fills only when the load ends inside the deadline. If the load alone takes longer than the deadline, each call repeats the load and times out (`design_gate_slow.cfg`, `MemoFills` violated). The D9 acceptance line bounds the load for this reason.

**The upgrade path** (`design_moved.cfg`, no error). `AnyRead` is owned and `'static` (`store/any.rs`). So the call can move its read transaction into one `tokio::spawn` task. That task loads, runs `detect`, and writes the memo behind the gate. A deadline then cannot stop the fill. This upgrade needs `on_view` (`add-multi-repo-graph` D5) to give the op the transaction by value. Use it when a measurement of D9 fails the load line.

**Stale eviction** (`design_stale.cfg`, `NoStaleEviction` violated, with and without the gate). A call whose view predates a commit can write its older key after the newer key. Then the next call computes again. This costs one extra `detect`. The design accepts this cost and keeps the one-entry memo.

This decision changes the proposal. The proposal keeps communities in the index store. The design keeps them in memory, for these reasons:

- A graph commit changes on each source commit, so a persisted row helps only after a server restart.
- A store table adds a table to two backends, `AnyStore`, the conformance tests, and a prune rule. A graph commit is not a slot key, so the slot prune does not cover it.
- The cost of `detect` is not measured yet.

The spec requirement "Derived data stays out of the graph" allows both forms. Add the table when a measurement of D9 fails the budget. Then use the key `(graph commit, community::VERSION)` and an insert that ignores an existing row. The value is a pure function of the key, so no compare-and-set is necessary.

### D8. The tools

| Tool | Arguments | Result |
|---|---|---|
| `communities` | `limit` (default 50, at most 500) | `{communities: {items: [{id, label, size, cohesion}], truncated}, total}` |
| `get_community` | `id` (required), `limit` (default 50, at most 500, for each list) | `{id, label, size, cohesion, members: {items: [{id, name, kind, file}], truncated}, edges: {items: [{kind, from, to}], truncated}}` |
| `bridges` | `limit` (default 50, at most 500) | `{bridges: {items: [{kind, from: {id, name, file}, to: {id, name, file}, from_community, to_community, pair_edges, score}], truncated}}` |

Each result also has the `view` block. `total` is the count of communities. An `id` that names no community gives the tool error `unknown community <id>`. A graph with no input link gives empty lists.

### D9. Cost budget

`detect` is `O(E)` per pass of step 1, with few passes and few levels in practice. The budget is 3 seconds for the load and `detect` together, on a graph of 200,000 nodes, in a release build. A memo hit costs no load and no `detect`. Measure the budget on the benchmark corpus (`bench-python-corpus`) and on the giraph repository. Record the result in this file. The design state is `NEEDS_MEASUREMENT` for this budget only.

Acceptance lines:

- The load and `detect` together take at most 3 seconds.
- The load alone takes at most 1/10 of `DEADLINE` (6 seconds of 60) on the same graph. This is the precondition of the fill in D7. `GIRAPH_MCP_DEADLINE_SECS` can set a lower deadline. With a deadline below 10 times the load, the fill can fail. When this line fails, use the upgrade path of D7.
- Each `giraph q communities` process (`add-cli-queries`) starts with a cold memo and pays one load and one `detect`. Record that time too.

The gate holds at most one `detect` and its `Projection` per `Server`. So parallel cold calls do not multiply the CPU or the peak memory of `detect`.

### D10. Determinism rules

- `graph::community` uses `Vec`, `BTreeMap`, and `BTreeSet` only. It never iterates a `HashMap` or a `HashSet`.
- All gains and counts are integers. The only float is the cohesion of D4, from one division and one rounding.
- Every loop runs in index order, which is the node id order.
- The output does not depend on the backend, because `Projection::new` sorts its input.

### D11. Fingerprint, persisted formats, and the read-only rule

- No extraction output changes, so the engine fingerprint does not change.
- No persisted format changes: no delta record, no store table, no `SCHEMA` bump.
- The server writes nothing to the graph repository or to the index store.

### D12. Model checking

No TLA+ (Temporal Logic of Actions) model for `detect`: it is a pure function of one immutable input.

The memo, the gate, the deadline, and the key have a TLA+ model: `design.tla`, with one `.cfg` per variant beside it. The results are in "Review outcome". With no store write, the memo has no effect on the slot compare-and-set rule.

## Error cases

- A store read error: the tool error of the store, and the corrupt-store retry of `Server::call`.
- An unknown or malformed community `id`: `unknown community <id>`.
- A graph with more than `u32::MAX` nodes: the loader error of `add-hub-and-cycle-analysis`.
- The deadline: `timed out`. A deadline during `detect` still fills the memo when the blocking task ends. A deadline during the load does not (D7).

## Test plan

- Unit tests in `graph/community.rs`:
  - Two cliques of four functions with one link between them: two communities, each with cohesion above 0, and one bridge with `pair_edges` 1.
  - The label of `store.sqlite.open` and `store.sqlite.read` is `store.sqlite`. Members with no common segment get the name of the member with the highest degree.
  - Two communities with the same label get different labels by the suffix rule.
  - A level-2 graph with self-loops: `k_i,C` and `w(v, S - v)` leave out the self-loop, and the result equals a hand-computed partition.
  - The iterated run of D3: on random planted partitions, no single move of a level-0 vertex raises modularity, and each community is connected.
  - A community of one node has the cohesion 0.
  - An isolated function is not a member.
  - An `IMPORTS` link changes no community.
  - `detect` twice on one input gives equal values.
  - A golden test: a fixed fixture of about 60 nodes, and the expected `communities` JSON as a string in the test. CI runs it on each target, so a cross-target difference fails the build.
- Tests in `tests/serve.rs`:
  - The fixture of two groups: `communities` returns two communities, and `bridges` returns the link with both community ids.
  - `view.working` is `ignored` while a working delta exists.
  - `memory:` and `sqlite:` give byte-identical results.
  - Two `giraph mcp` processes on one fixture give byte-identical `communities` results.
  - `get_community` with an unknown id gives the tool error.
  - Three parallel cold calls (`communities`, `bridges`, `get_community`) run `detect` once. A test counter in `Server::communities` checks this.

## Migration and rollback

There is no migration. A rollback removes three tools, one module, the memo, and the `ignored` value. No stored data depends on them.

## Open questions of the proposal

- **Leiden in giraph, or a crate?** In giraph (D3).
- **Does the working overlay change the communities?** No. The tools use the committed graph, and `view.working` says `ignored` (D6).

## Sources

- V. A. Traag, L. Waltman, N. J. van Eck, "From Louvain to Leiden: guaranteeing well-connected communities", Scientific Reports 9, 5233, 2019.
- `openspec/changes/add-hub-and-cycle-analysis/design.md` (D2, the `Projection` contract).
- `crates/giraph/src/serve/mod.rs` (`Server::call_once`, `view_block`).
- `crates/giraph/src/graph/build.rs` (the sources and targets of `IMPORTS` and `READS`).
- `openspec/specs/graph-query-server/spec.md` (requirement "Working overlay").

## Review outcome

The design review ran on 2026-11-17.

**TLA+ result.** The model is `openspec/changes/add-community-detection/design.tla`. The review added the constant `LoadTimeout` and the configs `design_gate.cfg` and `design_gate_slow.cfg`. `sany` parses the module. The fold of the findings ran `design.cfg`, `design_gate.cfg`, and `design_gate_slow.cfg` again, with the same outcomes. The TLC results:

| Config | What it checks | TLC outcome |
|---|---|---|
| `design.cfg` | D7 as first written | No error, 16,804 distinct states (`MemoSound`, `ResultSound`, `TxnSound`) |
| `design_dup.cfg` | D7 as first written | `NoDuplicateCompute` violated: two misses run two detects |
| `design_keybug.cfg` | The put keys by the view at write time | `MemoSound` violated |
| `design_liveness.cfg` | D7 as first written | `MemoFills` violated: a deadline during the load repeats |
| `design_stale.cfg` | D7 as first written | `NoStaleEviction` violated: an old put evicts the new key |
| `design_moved.cfg` | Upgrade path: the txn moves into one task behind a gate | No error, 13,866 distinct states, `MemoFills` holds |
| `design_own.cfg` | The task calls `read_at` itself | No error, 53,491 distinct states; a newer call can get `index busy; retry` |
| `design_gate.cfg` | D7 now: gate, guard into `spawn_blocking`, load inside the deadline, 3 calls | No error, 1,105,580 distinct states, all safety properties, `NoDuplicateCompute`, and `MemoFills` |
| `design_gate_slow.cfg` | D7 now, with a load longer than the deadline | Safety holds; `MemoFills` violated (the D9 load line covers it) |

An ad-hoc run (scratchpad only) shows that `NoStaleEviction` stays violated with the gate. D7 accepts that cost.

**Findings fixed:**
- Duplicate compute (major). Fixed: D7 adds one compute gate per `Server`. The owned guard moves into `spawn_blocking`. `design_gate.cfg` verifies it. D9 and the test plan cover it.
- The liveness gap (major). Fixed: D7 states the precondition of the fill. D9 adds the load line (at most 1/10 of `DEADLINE`). D7 records the upgrade path of `design_moved.cfg` and its dependency on `on_view`.
- The `on_view` contract gap (major). Fixed: D6 extends `on_view` with `committed_only` and passes `&Base` and the guard to the op. D7 defines the key as the `graph_rev` that `read_at` pinned, captured once. The owner of `add-multi-repo-graph` must agree.
- Pool pressure (minor). Fixed: D7 step 4 takes the gate before `read_at`. A call that waits holds no reader connection. `on_view` runs the same step (D6).
- Stale eviction (minor). Fixed: D7 now says that an old put can evict the newer entry, at the cost of one extra `detect`.
- Duplicate labels (minor). Fixed: D4 adds the suffix rule. The spec and the test plan cover it.
- The name "Leiden" in the spec (minor). Fixed: the spec states the observable rules. D3 names Leiden, records "Louvain plus a component split" as discarded, and states the self-loop rule. The test plan adds a level-2 test.
- Documentation drift (minor). Fixed: D12 names the model. Task 1.2 is done by the model. The proposal lists `graph-analytics` under Modified Capabilities. The field is `internal_edges`, and the count is `internal_pairs`.

**Findings partly changed:**
- `add-orientation-report` asks for a memo hit of `graph_report` with no read. Its D7 keeps the read transaction on a hit, because the view block needs `engine_match` from `txn.rev()`. A hit costs no load and no `detect`.

**Findings dismissed:** none.

**Cross-change items.** `add-http-mcp-transport` shares one `Session` per project, so the gate is necessary. Whichever change lands second adds `communities`, `get_community`, and `bridges` to `crates/giraph/assets/tools.md`, and the SKILL.md row "parts of the code" of `add-agent-install`.

## Implementation notes

The implementation follows D1 to D12. These notes record the choices that the design did not fix, and one clarification.

- **The level cap (D3).** When the run reaches 32 levels, each aggregate of the last refinement is one community. The start partition of a next level can hold a community that is not connected. A refined aggregate is always connected, so the spec rule "connected communities" holds at the cap too.
- **The edge strength (D8).** An edge item of `get_community` and of `bridges` also has `strength` (`proven` for `CALLS` and `READS`), by `query::Strength::of`. The field is the same as in the other tools. No other field changes.
- **The route (D6).** `add-multi-repo-graph` has not landed, so `Server::on_view` does not exist. The committed-only route is in `Server::call_once`. `call_once` takes the key once from `self.base()`, runs the memo step and the gate step before `read_at`, and passes the key to `Server::communities`. The corrupt-store retry of `Server::call` runs `call_once` again, so the gate step runs again (D6). Task 3.1a applies when `add-multi-repo-graph` lands.
- **The test counter (D7).** `Server` counts the `detect` runs only with the feature `test-seams`. `Session::detect_runs` reads the count.
- **The skill map (task 4.2).** The skill of `add-agent-install` includes `crates/giraph/assets/tools.md`. So the lines of `communities`, `get_community`, and `bridges` in that file are also the rows of the skill. The `communities` line answers "what are the parts of the code?".
- **No store table (D7).** The server keeps the memo in memory only, as D7 says.

## D9 measurement

The corpus `bench-python-corpus` is not in this checkout. So the measurement uses the synthetic graph of `add-hub-and-cycle-analysis` (its D8): 200,000 `Function` nodes and 600,000 `CALLS` links. The ignored test `d9_measure` in `graph/community/tests.rs` runs `detect` on a release build (`cargo test --release -p giraph --lib d9_measure -- --ignored --nocapture`).

| Measurement | Result | Line |
|---|---|---|
| `detect`, 200,000 nodes, 600,000 links | 1.15 s (26 communities, 270,270 bridges) | — |
| `Projection::new` on the same graph (`add-hub-and-cycle-analysis` D8) | 0.41 s | — |
| Load and `detect` together, without the store read | about 1.6 s | at most 3 s: holds |
| Cold `giraph q communities`, a clone of this repository (13,606 nodes, 60,954 edges, `sqlite:`, warm slot) | 0.16 s for the whole process | — |
| Cold `giraph q bridges`, the same clone | 0.16 s for the whole process | — |

The synthetic graph has no structure, so `detect` makes many passes and gives many bridges. A real graph has fewer bridges. Two `giraph q communities` processes on the clone gave byte-identical output.

**Re-measure after the pre-merge review (the passes of D3).** The same command, on a machine with a load average of about 9 (other builds ran at the same time):

| Measurement | Result |
|---|---|
| 16 passes, no fixed point (no pass cap) | 31.4 s and 45.1 s in two runs; pass 1 took 6.9 s, the 15 later passes 0.23 to 0.77 times pass 1 |
| The pass cap of D3 (2 passes at 600,000 links), 20 communities, 226,558 bridges | 9.3 s |
| The cap, scaled to an idle machine by pass 1 (6.9 s loaded, 1.15 s idle) | about 1.6 to 2.0 s |
| Load and `detect` together, scaled, without the store read | about 2.0 to 2.4 s: holds, with less margin |

These numbers come from a loaded machine. Measure again on an idle machine with task 5.4. The design state of D9 is `NEEDS_MEASUREMENT` for the load line and for the idle time of the pass cap.

The store read of the loader is not in the numbers for 200,000 nodes. On the clone, the whole cold process takes 0.16 s, far below the load line (6 s, 1/10 of `DEADLINE`). The design state of D9 is measured for the synthetic graph and the giraph repository. Measure the store read again on `bench-python-corpus` when that corpus is in the checkout. Use the upgrade path of D7 when the load line fails there.

## Pre-merge review

The pre-merge review of the branch `gf/add-community-detection` ran on 2026-11-18. Each finding has an outcome below.

**Fixed:**

- One Leiden pass is not node-optimal (major). `leiden` now repeats the pass from the last partition until the partition stops changing (D3). A test-first case, `iterated_run_is_node_optimal`, failed on one pass and passes now. The golden fixture now gives the six planted modules with the labels `graph`, `query`, `serve`, `store`, `sync`, and `watch`. The labels `f5` and `f7` are gone. The D9 re-measure showed that a graph without structure runs all 16 passes, at about 6.5 times the cost of one pass. So D3 adds a pass cap of `1,200,000 / links`, from 1 to 16. D3 records this cap and its limit for large graphs.
- The `on_view` contract (major). This branch amends `add-multi-repo-graph` D5. The amendment adds the gate step before `read_at`, and runs it again on the corrupt-slot retry. It also passes `Option<OwnedMutexGuard<()>>` to `op` for each attempt. D6 records that this change lands first. Task 3.1a is open again until the route moves into `on_view`.
- The working-overlay test (minor). `community_tools` now writes the working delta first. Then a fresh server with a cold memo runs `communities`, and another fresh server runs `bridges`. Each result equals the result of a server without the delta, and `bridges` gives one bridge. `hubs` shows `applied`, so the delta is valid.
- The self-loop test (minor). `self_loops_count_in_the_degree_only` now builds a level 2 with `aggregate`. It checks that `adj` holds no self-loop and that `deg` is the member degree sum. It then runs `local_moving` and `refine` against a hand-computed result. A self-loop in `k_i,C` would give `[0, 0]`, not `[1, 1]`.
- The dead `Target::Name` arms (minor). `Bridge::to` gives the node end of the bridge edge. The `bridges` tool uses it and has no `Target::Name` arm.

**Recorded, not changed in this merge:**

- The label rule (minor). D4 records the known limit: one member from another module breaks the common prefix. A follow-up change can use the longest prefix that at least half of the members share.
- The D9 load line (minor). D9 stays partly `NEEDS_MEASUREMENT`. Task 5.4 measures the store read on `bench-python-corpus` with `sqlite:` and Postgres before the upgrade-path decision of D7 closes. The same task measures the pass cap again on an idle machine.

**Dismissed:** none.
