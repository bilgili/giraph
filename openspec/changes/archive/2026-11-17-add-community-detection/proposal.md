## Why

An agent that opens a large repository first asks "what are the parts of this code". giraph answers with folders and files only. graphify groups nodes into communities with the Leiden algorithm, names each community, and scores its cohesion. It also lists "surprising connections": edges that join two far communities.

graphify runs Leiden with a random start, so its communities change between runs. giraph must give the same answer for the same graph.

## Order

Order 3 of 17. This change adds a graph algorithm that must be deterministic, a cache of derived data per graph commit, and three tools. It needs a `design.md`. The algorithm is a pure function, so the design review can record "no TLA+ model" for the algorithm. The cache write needs a check against the existing slot rule.

## What Changes

- A pure function `graph::community::detect(graph, params)` runs Leiden with a fixed seed over the nodes in id order. (Changed by `design.md` D2 and D3: the input has no `IMPORTS` edge and has `READS` edges, and the algorithm makes no random choice.) The input edges are proven `CALLS`, `IMPORTS`, `INHERITS`, and `IMPLEMENTS` edges, folded to the level of one symbol. `File`, `Folder`, and `Module` nodes are not members.
- The label of a community is deterministic: the longest common qualified-name prefix of its members, else the name of its member with the highest degree. No LLM (large language model) names a community.
- The cohesion of a community is its internal edge count divided by its possible internal edge count.
- A bridge is an edge between two communities. The tool ranks bridges by the product of the two community sizes, then by edge ids. A large score marks an edge that joins two large, far parts. `design.md` can replace this score, but the score must stay deterministic.
- The server computes the communities of a graph commit once and keeps them in the index store, keyed by the graph commit and the algorithm version. The graph repository does not change. (Changed by `design.md` D7: the server keeps them in memory, keyed by the graph commit, until a measurement shows that a store table is necessary.)
- Three MCP (Model Context Protocol) tools: `communities` (list with label, size, and cohesion), `get_community` (members and top internal edges), and `bridges` (cross-community edges).

## Capabilities

### New Capabilities

None. `add-hub-and-cycle-analysis` lands first and creates `graph-analytics`.

### Modified Capabilities

- `graph-analytics`: the community algorithm, its determinism, the label rule, the cohesion score, and the bridge rule.
- `graph-query-server`: the tools `communities`, `get_community`, and `bridges`, and the `working` value `ignored`.

## Impact

- `crates/giraph/src/graph/community.rs` (new): the pure algorithm.
- `crates/giraph/src/store/`: a derived table keyed by graph commit and algorithm version.
- `crates/giraph/src/serve/tools.rs`, `crates/giraph/src/serve/mod.rs`: three tools.
- `docs/mcp-server.md`.

## Open questions

- Implement Leiden in giraph, or use a crate? A crate must be deterministic for a fixed seed on all three targets.
- Does the working overlay change the communities? This proposal says no: communities come from the committed graph only, and the result says so.

## Non-goals

- Community names from an LLM.
- Communities in the deltas.
