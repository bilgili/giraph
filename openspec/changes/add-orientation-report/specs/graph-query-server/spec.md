## ADDED Requirements

### Requirement: Report tool
The server SHALL list the tool `graph_report` with no required argument. It SHALL return the page of `giraph report` for the committed graph of the view as `text`, with a `view` block whose `working` is `ignored`.

#### Scenario: Same page as the command
- **WHEN** a client calls `graph_report`, and a user runs `giraph report` at the same source commit
- **THEN** `text` equals the output of the command
