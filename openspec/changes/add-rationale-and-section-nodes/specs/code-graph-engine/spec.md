## ADDED Requirements

### Requirement: Section nodes
The Markdown and RST rows SHALL emit one `Section` node per heading. The qualified name of a section SHALL be the names of its parent headings and its own name, joined by `.`. The span SHALL run from the heading line to the line before the next heading of the same or a higher level. A section SHALL `CONTAINS` each direct sub-section. The file SHALL `DEFINES` each top-level section.

#### Scenario: Nested headings
- **WHEN** `README.md` has the heading `## Install` and below it `### With uv`
- **THEN** the delta has the `Section` nodes `Install` and `Install.With uv`, and a `CONTAINS` edge from the first to the second

### Requirement: Rationale notes
The engine SHALL scan the comment nodes of each file for the markers `NOTE:`, `WHY:`, `SAFETY:`, `HACK:`, `TODO:`, and `ADR-` followed by digits. Each hit SHALL give one `Note` node whose name is the marker and whose span is the span of the comment. An `ANNOTATES` edge SHALL go from the note to the innermost definition whose span holds the comment. When no definition holds it, the edge SHALL go to the first definition that starts below the comment in the same scope. When neither exists, the note SHALL have no `ANNOTATES` edge. The node SHALL NOT store the comment text.

#### Scenario: Safety comment
- **WHEN** a Rust function `read_raw` has the comment `// SAFETY: the buffer outlives the call` inside its body
- **THEN** the delta has a `Note` node `SAFETY` and an `ANNOTATES` edge to `read_raw`

#### Scenario: Comment above a function
- **WHEN** the comment `# WHY: retries hide flaky disks` is on the line above `def fetch`
- **THEN** the `ANNOTATES` edge of the note goes to `fetch`

### Requirement: Section and note kinds change the fingerprint
Adding `Section`, `Note`, and `ANNOTATES` SHALL change the engine fingerprint. The fold of all deltas along the history of a commit SHALL equal a full index of that commit with the new kinds.

#### Scenario: Fold after an edit of a comment
- **WHEN** a commit adds a `NOTE:` comment to a function
- **THEN** the fold at that commit equals `giraph index` of that commit
