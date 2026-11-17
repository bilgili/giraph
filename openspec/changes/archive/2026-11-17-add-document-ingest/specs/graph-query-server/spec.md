## ADDED Requirements

### Requirement: Document tools
The server SHALL always list the tools `doc_search` and `doc_links`. Both tools SHALL read the documents of the committed tree of `source_head` of the view and the file `current` of the document store. For each document blob, the tools SHALL use the entry of the first fingerprint in `current` that has one. The server SHALL NOT run the extractor and SHALL NOT write to the document store. `doc_search` SHALL NOT open the index read transaction. `doc_search` SHALL take `query` and `limit` and SHALL return the concepts whose `name` or `summary` contains `query`, without ASCII case: first the concepts whose `name` contains it, then by first path, `span`, and concept key. `doc_links` SHALL take either `node` (a node id) or `concept` (a concept key `<fingerprint>:<blob>:<index>`). With `node`, it SHALL return the concepts that mention the node, in the same order. With `node` of a kind that is not a link target, it SHALL return an empty list and a `reason` field. With `concept`, it SHALL return each mention of the concept with the nodes that match it, at most `limit` nodes for each mention. Each concept item SHALL hold `concept`, `paths` in byte order, `name`, `summary`, `span`, and `mentions`. Each link SHALL carry `strength` `unproven`. Each result SHALL hold `coverage` with the counts `documents`, `extracted`, `stale` (entries not under the newest fingerprint), and `failed` (documents with a failure marker under the newest fingerprint and no entry). When the document store has no entry for the view, each tool SHALL return an empty list and a `reason` field. The caches of the tools SHALL hold only the fingerprints of `current` and the blobs of one tree.

#### Scenario: Concepts of a node
- **WHEN** the document `docs/design.md` has a concept that mentions `FoldCache`, and a client calls `doc_links` with the id of the class `FoldCache`
- **THEN** the result holds that concept with its document path and span

#### Scenario: Node of a file
- **WHEN** a client calls `doc_links` with the id of a `File` node
- **THEN** the result holds no concept and has a `reason` field

#### Scenario: Empty store
- **WHEN** no extractor ran for the view, and a client calls `doc_search`
- **THEN** the result holds no concept and has a `reason` field

#### Scenario: Uncommitted document edit
- **WHEN** a user edits `docs/design.md` and does not commit it, and a client calls `doc_search`
- **THEN** the result holds the concepts of the committed blob of `docs/design.md`

#### Scenario: Extractor upgrade
- **WHEN** the extractor reports a new version and no document has an entry under the new fingerprint yet
- **THEN** `doc_search` returns the concepts of the old entries, and `coverage.stale` counts them
