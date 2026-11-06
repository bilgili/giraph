## ADDED Requirements

### Requirement: Semantic search tool
`giraph mcp` SHALL accept `--vectors <url>` and `--model <name>`. When the binary has the cargo feature `embed` and a vector URL resolves from `--vectors <url>`, `GIRAPH_VECTOR_URL`, or `giraph.vectorUrl`, the server SHALL list the tool `semantic_search` with the arguments `text` and `k`. The tool SHALL embed `text` with the configured model and SHALL call `query::semantic_search` on the read transaction of the view, with the working overlay when the view applies it. The result SHALL carry the `view` block, the nodes with their distance, `exhausted`, `coverage`, and `unembedded_working_nodes` when `working` is `applied`. When no vector URL resolves, the server SHALL NOT list the tool. When the vector store cannot open or fails, the tool SHALL return a tool error and the other tools SHALL keep working.

#### Scenario: Tool listed with a vector store
- **WHEN** `giraph.vectorUrl` is `sqlite:` and a client sends `tools/list`
- **THEN** the tool list names `semantic_search` beside the seven structure tools

#### Scenario: Tool absent without a vector store
- **WHEN** no vector URL resolves and a client sends `tools/list`
- **THEN** the tool list does not name `semantic_search`

#### Scenario: Working nodes without vectors
- **WHEN** the watcher reports a working delta that adds two functions and a client calls `semantic_search`
- **THEN** the result has `working` `applied` and `unembedded_working_nodes` 2

#### Scenario: Vector store down
- **WHEN** the Postgres vector store is unreachable and a client calls `semantic_search` and then `callers`
- **THEN** `semantic_search` returns a tool error and `callers` returns its result
