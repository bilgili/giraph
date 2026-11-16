## ADDED Requirements

### Requirement: Node text tool
The server SHALL list the tool `get_text` with the required argument `id` and the optional argument `max_chars` (default 8,000, at most 64,000). The tool SHALL read the blob of the node file at the source commit of the view, or the working tree file when the working overlay holds the node. It SHALL return the lines of the node span as `text`, with `file` and `span`. A text over `max_chars` SHALL be cut at a line end and SHALL set `truncated` true. The result SHALL carry a `view` block.

#### Scenario: Section text
- **WHEN** a client calls `get_text` with the id of the section `Install.With uv`
- **THEN** `text` holds the lines from the heading `### With uv` to the line before the next heading of the same level

#### Scenario: Long function
- **WHEN** a client calls `get_text` with `max_chars` 100 on a function of 40 lines
- **THEN** `text` has at most 100 characters and `truncated` is true
