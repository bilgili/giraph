## ADDED Requirements

### Requirement: Node text tool
The server SHALL list the tool `get_text` with the required argument `id` and the optional argument `max_chars` (default 8,000, at least 1, at most 64,000). The tool SHALL read the working tree file when the applied working delta adds the `File` node of the node file, else the blob of the node file at the source commit of the graph commit of the view. A rejected working delta SHALL count as no working delta. The tool SHALL read a working tree file through the same clean rule as the watcher. When the hash of the bytes differs from the body hash of the `File` node of the node file in the view, the tool SHALL return the error `file of node <id> changed since the last watcher cycle; retry` and SHALL NOT return the bytes. It SHALL return the lines of the node span as `text`, with `id`, `file`, and `span`. A text over `max_chars` characters SHALL be cut after the last whole line that fits, or inside the first line when no whole line fits, and SHALL set `truncated` true. The tool SHALL return an error for a node without a span, for a file path that is not a relative path inside the tree or that holds an ASCII control character, and for a file over 1 MiB. The tool SHALL read only regular files and SHALL NOT write. The result SHALL carry a `view` block.

#### Scenario: Section text
- **WHEN** a client calls `get_text` with the id of the section `With uv` inside `Install`
- **THEN** `text` holds the lines from the heading `### With uv` to the line before the next heading of the same or a higher level

#### Scenario: Long function
- **WHEN** a client calls `get_text` with `max_chars` 100 on a function of 40 lines
- **THEN** `text` has at most 100 characters and `truncated` is true

#### Scenario: Edit after the last watcher cycle
- **WHEN** a user edits a file of the working delta, and a client calls `get_text` on a node of that file before the next watcher cycle
- **THEN** the tool returns the error `file of node <id> changed since the last watcher cycle; retry`
- **AND** the result holds no text of the file

#### Scenario: Unsafe path
- **WHEN** the node of the given id has the file `../secret.txt`
- **THEN** the tool returns an error and reads no file
