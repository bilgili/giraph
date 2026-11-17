## ADDED Requirements

### Requirement: Document tools
The server SHALL list the tools `doc_search` and `doc_links`. `doc_search` SHALL take `query` and `limit` and SHALL return the concepts of the documents of the view whose `name` or `summary` contains `query`. `doc_links` SHALL take either `node` (a node id) or `concept` (a concept key). With `node`, it SHALL return the concepts that mention the node. With `concept`, it SHALL return the nodes that the concept mentions. When the document store has no entry for the view, each tool SHALL return an empty list and a `reason` field.

#### Scenario: Concepts of a node
- **WHEN** the document `docs/design.md` has a concept that mentions `FoldCache`, and a client calls `doc_links` with the id of the class `FoldCache`
- **THEN** the result holds that concept with its document path and span

#### Scenario: Empty store
- **WHEN** no extractor ran for the view, and a client calls `doc_search`
- **THEN** the result holds no concept and has a `reason` field
