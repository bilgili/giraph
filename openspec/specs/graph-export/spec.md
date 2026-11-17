# graph-export Specification

## Purpose
TBD - created by archiving change add-graph-exports. Update Purpose after archive.
## Requirements
### Requirement: Export command
`giraph export <format> [--rev <rev>] [-o <file>] [--path <prefix>] [--kinds <list>] [--node <id>]` SHALL fold the accepted tag of `<rev>` (default `HEAD`) and SHALL write the graph in `<format>` to `<file>` or to standard output. For every format but `mermaid`, `--path` SHALL keep only the nodes whose file starts with `<prefix>`, and a `Name` node SHALL ignore `--path`. For `mermaid`, `--path` SHALL select only the seed nodes, and the callees of a seed SHALL stay when they are outside the prefix. `--kinds` SHALL keep only the nodes of the listed kinds. The command SHALL keep an edge only when both of its endpoints stay. The command SHALL NOT write to the graph repository or to the index store. It SHALL refuse an `-o` path inside the graph repository or its graph worktrees. A failed write SHALL NOT leave a partial `<file>`. A `<rev>` with no accepted tag SHALL be an error that names `giraph backfill`.

#### Scenario: Unknown format
- **WHEN** a user runs `giraph export dot`
- **THEN** the command exits with status 2 and lists the formats

### Requirement: Export formats
The formats SHALL be `json`, `graphml`, `cypher`, `mermaid`, and `html`. Each node of every format but `mermaid` SHALL carry `id`, `kind`, `name`, `qn`, `file`, and `span`. A `mermaid` node SHALL carry only an id and the `qn` label. Each edge SHALL carry its kind. An edge of kind `CALLS` or `READS` SHALL carry `strength` `proven`, an edge of kind `USAGE` SHALL carry `strength` `unproven`, and an edge of another kind SHALL carry no `strength`. An edge with a `to_name` and no target node SHALL be a node of kind `Name` in the output. `mermaid` SHALL need exactly one of `--path` and `--node <id>`. `--node` with another format SHALL be a usage error with status 2. The same fold and the same options SHALL give byte-identical output.

#### Scenario: Deterministic GraphML
- **WHEN** a user runs `giraph export graphml` twice on the same commit
- **THEN** the two files are byte-identical

#### Scenario: Strength in Cypher
- **WHEN** the fold has one `CALLS` edge and one `USAGE` edge, and a user runs `giraph export cypher`
- **THEN** the output sets `strength: 'proven'` on the first relation and `strength: 'unproven'` on the second

#### Scenario: No strength for a structural edge
- **WHEN** the fold has one `DEFINES` edge, and a user runs `giraph export json`
- **THEN** the edge of kind `DEFINES` has no `strength` key

### Requirement: Offline HTML page
The `html` format SHALL write one file that loads no resource from the network. The page SHALL have a search box and a node panel with the node fields and its edges. When the output has more than 5,000 nodes, the page SHALL show one node per folder with the count of its nodes, and SHALL open a folder on a click. A folder with more than 5,000 nodes SHALL show that the page draws only the first 5,000.

#### Scenario: Large graph
- **WHEN** the export has 12,000 nodes
- **THEN** the first view of the page shows folder nodes, not symbol nodes

