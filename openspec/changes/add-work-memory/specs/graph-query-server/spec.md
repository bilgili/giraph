## ADDED Requirements

### Requirement: Local findings
The server SHALL list the tools `record_finding` and `findings`. `record_finding` SHALL take `question`, `node_ids`, `outcome` (`useful`, `dead_end`, or `corrected`), and an optional `note`. It SHALL append one JSON line with these fields and the source commit of the view to `<git dir>/giraph/findings.jsonl`, with one write call per line. This file SHALL be the only file that the server writes. The server SHALL NOT write to the graph repository or the index store for a finding. `giraph push` SHALL NOT send the file.

`findings` SHALL take an optional `node` and `limit`. It SHALL return the findings that name `node`, or all findings, newest first. A finding with a node id that the fold of the view does not have SHALL carry `stale: true`. `get_node` SHALL add a `findings` field with the count per outcome when the node has one or more findings.

#### Scenario: Record and read
- **WHEN** a client calls `record_finding` with `node_ids` `[X]` and `outcome` `dead_end`, and then calls `findings` with `node` `X`
- **THEN** the result holds that finding with `outcome` `dead_end`

#### Scenario: Stale finding
- **WHEN** a later commit removes the node `X`, and a client calls `findings`
- **THEN** the finding of `X` carries `stale: true`

#### Scenario: Deleted file
- **WHEN** a user deletes `findings.jsonl`, and a client calls `findings`
- **THEN** the result is an empty list and not an error
