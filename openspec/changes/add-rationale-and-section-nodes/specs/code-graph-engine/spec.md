## ADDED Requirements

### Requirement: Section nodes
The Markdown and RST rows SHALL emit one `Section` node per heading with a name. The name of a section SHALL be its heading text. The qualified name of a section inside its file SHALL be the names of its parent headings and its own name, each with whitespace runs replaced by `-`, joined by `.`. The level of a Markdown heading SHALL be its ATX or setext level. The level of an RST heading SHALL be the order of the first appearance of its adornment style in the file. The span SHALL run from the heading line to the line before the next named heading of the same or a higher level, or to the last line of the file. A heading with an empty name SHALL give no section, SHALL end no span, and SHALL be no parent. Two sections with one qualified name SHALL stay two nodes, in document order. A section SHALL `CONTAINS` each direct sub-section. The Module node of the file SHALL `DEFINES` each top-level section.

#### Scenario: Nested headings
- **WHEN** `README.md` has the heading `## Install` and below it `### With uv`
- **THEN** the delta has the `Section` nodes `Install` and `With uv`, with the qualified names inside the file `Install` and `Install.With-uv`, and a `CONTAINS` edge from the first to the second

#### Scenario: Repeated heading
- **WHEN** a Markdown file has two `## Usage` headings below one `# Tool` heading
- **THEN** the delta has two `Section` nodes named `Usage`

#### Scenario: Empty heading
- **WHEN** a Markdown file has `# A`, then `## B`, then an empty `#` heading, then `### C`
- **THEN** the delta has no `Section` node for the empty heading, the span of `B` runs past the empty heading, and `B` `CONTAINS` `C`

### Requirement: Rationale notes
The engine SHALL scan the comment nodes of each file for the markers `NOTE:`, `WHY:`, `SAFETY:`, and `HACK:` at the start of a comment line, after the comment opener, and for `ADR-` followed by digits anywhere in a comment. A comment node SHALL be a node that the grammar marks as an extra and whose kind contains `comment`. A comment group SHALL be a run of comment nodes on adjacent lines, each at the start of its line, or one comment that does not start its line. Each comment group SHALL give at most one `Note` node per marker name. The name of a note SHALL be the marker without its colon, or the whole `ADR-` reference. The span of a note SHALL be the span of its comment group. The engine SHALL NOT treat `TODO:` as a marker. An `ANNOTATES` edge SHALL go from the note to one target definition, by the first rule that gives one:
1. When the comment group starts its line, and the next statement starts on the line after the group, the definition that begins that statement, after attributes, decorators, and annotations. A definition nested inside that statement SHALL NOT be a target of this rule. A blank line between the group and the next statement SHALL disable this rule. A Rust inner doc comment (`//!`, `/*!`) SHALL NOT use this rule.
2. The innermost definition whose span holds the comment group.

When neither rule gives a definition, the note SHALL have no `ANNOTATES` edge. The Module node of the file SHALL `DEFINES` each note. The node SHALL NOT store the comment text.

#### Scenario: Safety comment
- **WHEN** a Rust function `read_raw` has the comment `// SAFETY: the buffer outlives the call` on its own line inside its body
- **THEN** the delta has a `Note` node `SAFETY` and an `ANNOTATES` edge to `read_raw`

#### Scenario: Multi-line safety comment
- **WHEN** a Rust function body has three adjacent `//` lines, the first of which starts with `// SAFETY:`
- **THEN** the delta has one `Note` node `SAFETY` whose span covers all three lines

#### Scenario: Comment above a statement that holds a definition
- **WHEN** the comment `// NOTE: generated` is on the line above a multi-line `impl Foo` block, and the block holds the method `a` on a later line
- **THEN** the `ANNOTATES` edge of the note does not go to `a`

#### Scenario: Comment above a function
- **WHEN** the comment `# WHY: retries hide flaky disks` is on the line above `def fetch`
- **THEN** the `ANNOTATES` edge of the note goes to `fetch`

#### Scenario: Comment above a method
- **WHEN** a Python class `Store` has the comment `# NOTE: callers hold the lock` on the line above its method `put`
- **THEN** the `ANNOTATES` edge of the note goes to `put`, not to `Store`

#### Scenario: File header note
- **WHEN** a file starts with `// NOTE: a`, then a blank line, then `// WHY: b` on the line above `fn f`
- **THEN** the `NOTE` note has no `ANNOTATES` edge, and the `WHY` note `ANNOTATES` `f`

#### Scenario: Inner doc comment
- **WHEN** a Rust file starts with `//! NOTE: module rationale` on the line above `fn f`
- **THEN** the note has no `ANNOTATES` edge

#### Scenario: Task marker
- **WHEN** a function has the comment `// TODO: remove this`
- **THEN** the delta has no `Note` node for that comment

### Requirement: Section and note kinds change the fingerprint
Adding `Section`, `Note`, and `ANNOTATES` SHALL change the engine fingerprint. The fold of all deltas along the history of a commit SHALL equal a full index of that commit with the new kinds.

#### Scenario: Fold after an edit of a comment
- **WHEN** a commit adds a `NOTE:` comment to a function
- **THEN** the fold at that commit equals `giraph index` of that commit
