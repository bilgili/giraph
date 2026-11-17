## ADDED Requirements

### Requirement: Workspace file
`giraph mcp --workspace <file>` SHALL read a TOML (Tom's Obvious Minimal Language) file with one `[[repo]]` table per source repository. Each table SHALL have `name`, `path`, and an optional `depends_on` list of other names. A name SHALL be unique. A `depends_on` entry SHALL name a repository of the file. A path SHALL be a source repository with a graph repository. The server SHALL refuse a file that breaks a rule and SHALL name the rule.

#### Scenario: Unknown dependency
- **WHEN** the workspace file has `depends_on = ["core"]` and no repository has the name `core`
- **THEN** `giraph mcp --workspace` exits with status 1 and names `core`

### Requirement: One view per repository
The server SHALL resolve the view of each repository of the workspace by the view resolution rule of `graph-query-server`, against the source `HEAD` of that repository. Each repository SHALL have its own store slot. A hook in one repository SHALL NOT change the view of another repository.

#### Scenario: Commit in one repository
- **WHEN** a user makes a commit in repository `app`, and a client calls `graph_status`
- **THEN** the view of `app` names the new commit, and the view of `core` does not change

### Requirement: Cross-repository links
A cross-repository link SHALL go from an edge with a `to_name` in repository `a` to a node of repository `b` only when `a` lists `b` in `depends_on`. The name SHALL match by the `callers` name rule. Each such link SHALL carry `strength` `unproven` and `repo` of the target.

#### Scenario: Call into a dependency
- **WHEN** `app` depends on `core`, a function in `app` has a `USAGE` edge with `to_name` `core.parse`, and a client calls `callers` of `core.parse` in `core` with `include_unproven` true and `repo: "*"`
- **THEN** the result holds the function of `app` with `repo` `app` and `strength` `unproven`

#### Scenario: Undeclared dependency
- **WHEN** `core` does not depend on `app`, and a node of `core` names `app.run`
- **THEN** no link goes from `core` to `app`
