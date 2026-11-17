## ADDED Requirements

### Requirement: Ranked query tool
The server SHALL list the tool `query` with the required argument `question` and the optional arguments `budget`, `depth`, and `mode`. `budget` SHALL default to 2,000 and SHALL NOT exceed 8,000. `depth` SHALL default to 2 and SHALL NOT exceed the depth limit. `mode` SHALL be `bfs` (default) or `dfs`.

The tool SHALL split `question` into lower-case words on non-letters and on camel-case boundaries, and SHALL drop stopwords. It SHALL score each symbol node by the best tier that a word reaches: exact name, then name prefix, then qualified-name segment, then substring. Each word SHALL carry an IDF weight over the names of the fold. The seeds SHALL be the nodes with the highest scores, with ties by node id. When the build has the feature `embed` and a vector store is set, the top `semantic_search` hits SHALL also be seeds.

The tool SHALL walk proven edges from the seeds up to `depth`. It SHALL add nodes in score order until the estimated size reaches `budget`, where the estimate is the serialized bytes divided by 4. The result SHALL hold `seeds` with scores, `nodes` as `{id, name, kind, file, span}`, `edges` between those nodes, `truncated`, and a `view` block. The same question at the same view SHALL give byte-identical results.

#### Scenario: Question with no exact name
- **WHEN** the fold has the method `Watcher.stop`, and a client calls `query` with `question` "how does the watcher stop"
- **THEN** `seeds` holds `Watcher.stop`

#### Scenario: Budget
- **WHEN** a client calls `query` with `budget` 500 on a large fold
- **THEN** the serialized `nodes` and `edges` are at most about 2,000 bytes, and `truncated` is true

#### Scenario: Test paths
- **WHEN** both `src/watch.rs` and `tests/watch.rs` define a function `stop`, and the question has no word "test"
- **THEN** the node of `src/watch.rs` has a higher score than the node of `tests/watch.rs`
