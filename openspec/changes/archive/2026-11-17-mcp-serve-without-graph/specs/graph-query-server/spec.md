## ADDED Requirements

### Requirement: Start without a graph repository
The command `giraph mcp` SHALL start when it cannot find a graph repository for its working directory, also when the working directory is not a git worktree. It SHALL still end at the start for a bad option or a bad store URL. In that state it SHALL answer `initialize`, `ping`, and `tools/list`, and SHALL answer each `tools/call` with a result that has `isError` true and a text that names the directory and the command `giraph init`. In that state this error SHALL replace the check of the tool name and of the arguments. When the server finds the graph repository and the open fails, the text SHALL name the repository and the cause and SHALL NOT tell the client to run `giraph init`. A failure to write a log line SHALL NOT fail the open. For each `tools/call` in that state, the server SHALL look for the graph repository again. When it finds one, it SHALL open it, SHALL run the tool, and SHALL stay open until it stops. The server SHALL make at most one successful open. A failed open SHALL leave the state as it is, and the next `tools/call` SHALL try again. The server SHALL answer `ping` while an open runs. The server SHALL write one line to standard error at the start that names its state, and one line for each successful open.

#### Scenario: Directory with no graph repository
- **WHEN** a client starts `giraph mcp` in a git worktree with no graph repository, and sends `initialize`, `tools/list`, and a `graph_status` call
- **THEN** the server answers `initialize` and `tools/list`
- **AND** the `graph_status` result has `isError` true, and its text holds the directory and `giraph init`
- **AND** the process still runs

#### Scenario: Init during the session
- **WHEN** the server runs in a git worktree with no graph repository, a user runs `giraph init` there, and the client then calls `graph_status`
- **THEN** the result holds the view and the counts of the new graph repository

#### Scenario: Two calls at the same time
- **WHEN** the graph repository exists and two `tools/call` requests arrive before the server opens it
- **THEN** both tools run, and standard error has exactly one line for a successful open

#### Scenario: Failed open
- **WHEN** the first open fails and the cause goes away
- **THEN** the first `tools/call` has `isError` true, and the next `tools/call` runs the tool

#### Scenario: Not a git worktree
- **WHEN** a client starts `giraph mcp` in a directory that is not a git worktree and calls a tool
- **THEN** the result has `isError` true, and its text holds the directory and `giraph init`

#### Scenario: Bad store URL
- **WHEN** a client starts `giraph mcp --store bogus:` in a directory with no graph repository
- **THEN** the process ends at the start with an error that names the URL
