## ADDED Requirements

### Requirement: Report tool
The server SHALL list the tool `graph_report` with no argument. It SHALL return the page of `giraph report` for the committed graph of the view as `text`, with a `view` block whose `working` is `ignored`.

#### Scenario: Same page as the command
- **WHEN** `view.exact` is true, a client calls `graph_report`, and a user runs `giraph report` at the same source commit
- **THEN** `text` equals the output of the command

#### Scenario: Working edits do not change the page
- **WHEN** the watcher applies a working delta, and a client calls `graph_report`
- **THEN** `text` equals the page without the working delta, and `view.working` is `ignored`

#### Scenario: Untagged source HEAD
- **WHEN** the source `HEAD` has no accepted tag, and a client calls `graph_report`
- **THEN** `view.exact` is false, and the head line of `text` names the graph commit of the nearest tagged ancestor
