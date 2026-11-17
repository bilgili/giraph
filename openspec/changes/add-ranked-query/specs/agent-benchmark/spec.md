## ADDED Requirements

### Requirement: Semantic questions without embeddings
When the giraph binary has no feature `embed`, the giraph backend SHALL answer the question type `semantic` with one call of the MCP tool `query` with `question` set to the text of the question. The recipe SHALL make no shell call. The backend SHALL treat the binary as one without `embed` when the MCP tool list of the server has no `semantic_search`. With the feature `embed`, the recipe SHALL stay the `giraph search` call.

#### Scenario: Release binary
- **WHEN** the giraph backend runs a release binary without `embed` and gets a question of type `semantic`
- **THEN** it calls `query` once, and the row has `calls: 1`
