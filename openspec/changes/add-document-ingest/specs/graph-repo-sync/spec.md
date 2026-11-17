## ADDED Requirements

### Requirement: Document queue hand-off
When `giraph.docExtractor` is set, the `post-commit`, `post-merge`, and `post-rewrite` hooks SHALL append one line per new source commit to the document queue in `<git dir>/giraph`. The hooks SHALL NOT run the extractor. A hook SHALL NOT fail when the append fails.

#### Scenario: Commit with an extractor
- **WHEN** `giraph.docExtractor` is set and a user makes a commit
- **THEN** the document queue holds a line for that commit, and the hook ends within its deadline
