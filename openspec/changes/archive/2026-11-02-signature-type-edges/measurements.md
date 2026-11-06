## Measurements

Source: this repository at commit `5f39670` (first-parent history of 48 commits). Binaries: `giraph 0.6.0` release builds, before and after this change, on macOS (Apple Silicon). Method: `giraph index` for the root delta; `giraph init` and `giraph backfill --since <root commit>` into a new graph repository for the full backfill; the sum of the unique delta blobs of the graph repository.

### Root delta of `HEAD`

| Metric | Before | After | Growth |
|---|---|---|---|
| Delta bytes | 6,392,587 | 6,721,308 | +328,721 (+5.1 %) |
| `add_edge` records | 34,858 | 38,235 | +3,377 (+9.7 %) |
| `TYPE_REF` edges | 0 | 3,377 | |
| `add_node` records | 7,724 | 7,724 | 0 |

### Full backfill (48 deltas)

| Metric | Before | After | Growth |
|---|---|---|---|
| Delta bytes, all deltas | 14,779,481 | 15,442,901 | +663,420 (+4.5 %) |
| `add_edge` records | 73,060 | 79,844 | +6,784 (+9.3 %) |
| `remove_edge` records | 2,102 | 2,132 | +30 |
| Graph repository `.git` size | 3,876 KiB | 3,992 KiB | +116 KiB (+3.0 %) |

The other edge kinds have the same counts before and after.

### Query: "which functions take `GraphRepo`"

The query is `impact` of the Class node `crates.giraph.src.repo.marker.GraphRepo`, with `depth: 1`.

| Call | Before | After |
|---|---|---|
| `kinds: ["TYPE_REF"]`, `include_unproven: true` | tool error (unknown edge kind) | 58 nodes: 55 functions and methods, 3 fields |
| `kinds: ["TYPE_REF"]`, `include_unproven: false` | tool error (unknown edge kind) | 0 nodes |
| `kinds` absent, `include_unproven: true` | 0 nodes | 0 nodes |

A text search for one-line signatures that name `GraphRepo` in `crates/giraph` finds 55 functions. The 3 fields are `Drainer.repo`, `Tool.repo`, and `Server.repo`.

### Note for release 0.8.0

The size figures above come from a build without `rust-method-chain-callees`. That change removes source text from Rust USAGE names and merges duplicate method callees. The merged build was not measured again. The net size effect is probably smaller than the figures above.
