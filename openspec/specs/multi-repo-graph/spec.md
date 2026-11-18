# multi-repo-graph Specification

## Purpose
TBD - created by archiving change add-multi-repo-graph. Update Purpose after archive.
## Requirements
### Requirement: Workspace file
`giraph mcp --workspace <file>` SHALL read a TOML (Tom's Obvious Minimal Language) file with one `[[repo]]` table per source repository and no other top-level key. Each table SHALL have `name`, `path`, and an optional `depends_on` list of other names, and no other key. A name SHALL match `[a-z0-9][a-z0-9_-]{0,31}` and SHALL be unique. The server SHALL resolve the file path against its working directory, and SHALL resolve a relative `path` against the directory of the file. A `depends_on` entry SHALL name another repository of the file, once. The dependencies SHALL have no cycle. The file SHALL list 1 to 32 repositories. Each path SHALL be a source repository with a graph repository. No two entries SHALL have the same git common directory or the same graph repository. No two entries SHALL resolve to the same index store location (one SQLite directory, or one network store and namespace). The server SHALL refuse a file that breaks a rule with exit status 1 and SHALL name the rule and the repository.

#### Scenario: Unknown dependency
- **WHEN** the workspace file has `depends_on = ["core"]` and no repository has the name `core`
- **THEN** `giraph mcp --workspace` exits with status 1 and names `core`

#### Scenario: Dependency cycle
- **WHEN** `app` depends on `core` and `core` depends on `app`
- **THEN** `giraph mcp --workspace` exits with status 1 and names the cycle `app -> core -> app`

#### Scenario: Unknown key
- **WHEN** a table of the workspace file has the key `depend_on`
- **THEN** `giraph mcp --workspace` exits with status 1 and names `depend_on`

#### Scenario: Shared store slot
- **WHEN** the server starts with `--workspace` and `--store sqlite:<directory>` for two repositories
- **THEN** `giraph mcp --workspace` exits with status 1 and names both repositories

#### Scenario: Shared store directory and a linked worktree
- **WHEN** the server starts with `--store sqlite:<directory>` in a linked worktree of `core`, and `app` uses the slot `main`
- **THEN** `giraph mcp --workspace` exits with status 1, names both repositories, and does not drop a slot file of `<directory>`

#### Scenario: Relative path
- **WHEN** the file has `path = "../core"` and the server starts in another directory than the directory of the file
- **THEN** the repository `core` is the directory `core` next to the directory of the file

### Requirement: One view per repository
The server SHALL resolve the view of each repository of the workspace by the view resolution rule of `graph-query-server`, against the source `HEAD` of that repository. Each repository SHALL have its own store slot. Each repository SHALL apply its own working overlay by the working overlay rule of `graph-query-server`. A hook in one repository SHALL NOT change the view or the slot of another repository. Hooks, `giraph push`, `giraph fetch`, and the watcher SHALL NOT read the workspace file.

#### Scenario: Commit in one repository
- **WHEN** a user makes a commit in repository `app`, and a client calls `graph_status` with `repo: "*"`
- **THEN** the view of `app` names the new commit, and the view of `core` does not change

#### Scenario: Watcher in one repository
- **WHEN** a watcher runs in `core` and not in `app`, and a client calls `graph_status` with `repo: "*"`
- **THEN** `view.core.working` is `applied` after `WORKING.jsonl` of `core` holds an edit, and `view.app.working` is `absent`, because `app` has no `WORKING.jsonl`

### Requirement: Cross-repository links
A cross-repository link SHALL go from an edge with a `to_name` in repository `a` to a node of repository `b` only when `a` lists `b` in `depends_on`. The rule SHALL NOT be transitive. The name SHALL match by the `callers` name rule, and the source node SHALL be in a file of the language family of the node unless `cross_language` is true. Each link SHALL be unproven. For `callers` with `dependents: true`, the links SHALL be `USAGE` edges of each repository that lists the home repository. For `impact` with `dependents: true`, the walk SHALL follow the links into each repository that depends on the home repository, directly or through other repositories, with each link as one step of depth. The link kinds of `impact` SHALL be the name kinds of the request, and `IMPORTS` when `kinds` is absent, is empty, or names `IMPORTS`. Each node of the walk SHALL have its smallest depth over all paths, through links and through edges inside one repository. Each repository of the walk SHALL have its own budget of 1,000 nodes and 8,000 name edges. When a repository of the walk fails or has a cut part, the part of each repository of the walk that lists it SHALL have `truncated` true. The links of a repository SHALL be in the part of that repository. For `callers`, the result SHALL have a part for the home repository and for each repository that lists it. For `impact`, the result SHALL have a part for each repository of the walk. A part with no hit SHALL be an empty page in the shape of the request. An `IMPORTS` link SHALL match only a module path whose segments are joined by `.`.

#### Scenario: Call into a dependency
- **WHEN** `app` depends on `core`, a function in `app` has a `USAGE` edge with `to_name` `core.parse`, and a client calls `callers` of `core.parse` with `repo` `core`, `include_unproven` true, and `dependents` true
- **THEN** `repos.app` holds the function of `app` with `strength` `unproven`

#### Scenario: Undeclared dependency
- **WHEN** `core` does not depend on `app`, a node of `core` names `app.run`, and a client calls `impact` of `app.run` with `repo` `app`, `include_unproven` true, and `dependents` true
- **THEN** the result has no part for `core`

#### Scenario: Transitive impact
- **WHEN** `cli` depends on `app`, `app` depends on `core`, a function `run` in `app` names `core.parse`, and a function `main` in `cli` names `app.run`
- **THEN** `impact` of `core.parse` with `include_unproven` and `dependents` true gives `run` at depth 1 in `repos.app` and `main` at depth 2 in `repos.cli`

#### Scenario: No transitive link
- **WHEN** `cli` lists only `app`, and a function in `cli` names `core.parse`
- **THEN** `callers` of `core.parse` with `dependents` true has no part for `cli`

#### Scenario: Shorter path inside a dependent
- **WHEN** `app` depends on `core`, `c2` reaches `c1` and `c3` reaches `c2` in `core`, `a1` in `app` names `c1`, and `a2` in `app` names `c3` and reaches `a1`
- **THEN** `impact` of `c1` with `depth` 3, `include_unproven` true, and `dependents` true gives `a1` at depth 1 and `a2` at depth 2 in `repos.app`

#### Scenario: Failed repository in the walk
- **WHEN** `app` depends on `bad`, `bad` depends on `core`, and each call in `bad` fails
- **THEN** `impact` of `core.parse` with `include_unproven` and `dependents` true gives `{"error": <text>}` in `repos.bad` and `truncated` true in `repos.app`

#### Scenario: Dependent with no hit
- **WHEN** `app` depends on `core`, and no edge of `app` names `core.parse`
- **THEN** `callers` of `core.parse` with `include_unproven` and `dependents` true has the part `repos.app` with no item

