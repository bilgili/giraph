## ADDED Requirements

### Requirement: Ranked query tool
The server SHALL list the tool `query` with the required argument `question` and the optional arguments `budget`, `depth`, and `mode`. `budget` SHALL default to 2,000 and SHALL NOT exceed 8,000. `depth` SHALL default to 2 and SHALL NOT exceed the depth limit. `mode` SHALL be `bfs` (default) or `dfs`.

The tool SHALL split `question` into lower-case words on non-alphanumeric characters and on camel-case boundaries, SHALL drop stopwords and words of one character, and SHALL keep at most 8 words. A question with no word left SHALL be a tool error. The tool SHALL score each node of kind `Function`, `Method`, `Class`, or `Variable` by the best tier that each word reaches: exact name, then name prefix, then a word of a qualified-name segment, then substring of the qualified name, compared in lower case. Each word SHALL carry an integer IDF weight from the number of candidate nodes of the word and the node count of the view. A word with more than the candidate limit of candidate nodes SHALL get the lowest weight. A node in a test path SHALL get half the score, and at least 1, when no word of the question is `test` or `tests`. The scores SHALL be integers. The seeds SHALL be at most 5 nodes with the highest scores above 0, with ties by node id. When the build has the feature `embed`, a vector store is set, and the semantic model is loaded, up to 3 top `semantic_search` hits SHALL also be seeds. A call SHALL check its arguments before the semantic step, and SHALL NOT wait for the model to load.

The tool SHALL walk node-targeted `CALLS`, `READS`, `INHERITS`, and `IMPLEMENTS` edges in both directions from the seeds up to `depth`. A walked node SHALL get half the highest score of its nodes of the level before, at least 1, and then the test-path halving. Each walked node SHALL have one parent: the node of the level before with the highest score, then the lowest node id. It SHALL add the seeds by score, then the walked nodes in the order of `mode` (`bfs`: by depth, then score; `dfs`: pre-order of the parent forest from each seed), with ties by node id, until the next node does not fit the budget. The serialized `nodes` and `edges` arrays together SHALL be at most 4 bytes per budget token, plus their brackets. The result SHALL hold `seeds` as `[index into nodes, score]`, or as `{id, name, score}` for a seed that the budget cut, `nodes` as `{id, name, kind, file, span}`, `edges` between those nodes as `[from index, to index, kind]` with indexes into `nodes`, `truncated`, and a `view` block. The same question at the same view SHALL give byte-identical results.

#### Scenario: Question with no exact name
- **WHEN** the fold has the method `Watcher.stop`, and a client calls `query` with `question` "how does the watcher stop"
- **THEN** `seeds` holds `Watcher.stop`

#### Scenario: Budget
- **WHEN** a client calls `query` with `budget` 500 on a large fold
- **THEN** the serialized `nodes` and `edges` are at most 2,004 bytes, and `truncated` is true

#### Scenario: Test paths
- **WHEN** both `src/watch.rs` and `tests/watch.rs` define a function `stop`, and the question has no word "test"
- **THEN** the node of `src/watch.rs` has a higher score than the node of `tests/watch.rs`

#### Scenario: No search words
- **WHEN** a client calls `query` with `question` "how is it"
- **THEN** the result has `isError` true
