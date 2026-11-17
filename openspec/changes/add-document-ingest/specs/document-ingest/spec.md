## ADDED Requirements

### Requirement: Document store apart from the graph
giraph SHALL keep document entries in a document store. The document store SHALL NOT write to the graph repository, the deltas, the tags, or the notes. A document entry SHALL NOT change the engine fingerprint or any delta byte. The document store SHALL be a cache: a user SHALL be able to delete it at any time.

#### Scenario: Deltas stay the same
- **WHEN** a user runs `giraph index` on a commit before and after `giraph docs` filled the document store
- **THEN** the two outputs are byte-identical

### Requirement: Document domain
A document SHALL be a blob with mode `100644` or `100755` in the committed tree whose extension is one of `.md`, `.mdx`, `.rst`, `.txt`, `.pdf`, `.png`, `.jpg`, or `.svg`. The key of a document entry SHALL be the blob hash and the extractor fingerprint. The extractor fingerprint SHALL be a hash of the configured extractor command line and the version string that the extractor reports.

#### Scenario: Same blob in two commits
- **WHEN** a document blob does not change between two commits, and a user runs `giraph docs` for both commits
- **THEN** the extractor runs once for that blob

### Requirement: Extractor command
giraph SHALL read the extractor command from the git config key `giraph.docExtractor` of the source repository. giraph SHALL send one JSON request per document on standard input. The request SHALL hold the path, the blob hash, the media type, and the bytes of the document. giraph SHALL accept an answer that is a JSON list of concepts with `name`, `summary`, `span`, and `mentions`. giraph SHALL stop an extractor run after 120 seconds and SHALL refuse an answer over 1 MiB. A failed run SHALL write no entry and SHALL log one line.

#### Scenario: No extractor configured
- **WHEN** `giraph.docExtractor` is not set and a user runs `giraph docs`
- **THEN** the command prints that no extractor is configured and exits with status 1

#### Scenario: Extractor fails
- **WHEN** the extractor exits with a non-zero status for one document
- **THEN** the store has no entry for that document, and a later run tries it again

### Requirement: Unproven document links
giraph SHALL compute the link from a concept to a code node at query time from the fold that answers the query. A mention SHALL match a node when the mention equals the node name or ends with `.` and the node name. Each link SHALL carry `strength` `unproven`. The document store SHALL NOT store node ids.

#### Scenario: Code rename
- **WHEN** a concept mentions `parse_config`, and a later commit renames the function to `load_config`
- **THEN** `doc_links` at the later commit returns no node for that mention
