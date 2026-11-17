## ADDED Requirements

### Requirement: Document drain supervision
The watcher daemon SHALL run a document drain loop on a thread of its own in every build. The loop SHALL follow the rules of the embed drain loop with these changes: it SHALL poll the document queue files, it SHALL run `giraph docs --queue` as the child, and the deadline SHALL be `GIRAPH_DOCS_DEADLINE_SECS` (1800 seconds by default). The daemon SHALL NOT run the extractor in its own process. The document drain child and the embed drain child SHALL be able to run at the same time. When a watcher cycle creates graph commits and `giraph.docExtractor` is set, the cycle SHALL append one trigger line to the document queue. When the watcher kills a document drain child, no extractor process of that child SHALL stay.

#### Scenario: Watcher drains after a commit
- **WHEN** the watcher runs with `giraph.docExtractor` set and a user commits a new Markdown file
- **THEN** within 10 seconds of the commit a document drain child starts, and after it ends the document store has an entry for the file

#### Scenario: Drain killed at the deadline
- **WHEN** the deadline kills a document drain child after it wrote some entries
- **THEN** the entries stay, the queue line stays, no extractor process stays, and the next drain child extracts only the documents with no entry and no fresh failure marker

#### Scenario: Head moved with no commit hook
- **WHEN** `giraph.docExtractor` is set and a user runs `git reset --hard` to a commit that has no graph commit
- **THEN** the next watcher cycle appends a trigger line to the document queue
