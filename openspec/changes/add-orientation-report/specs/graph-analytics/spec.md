## ADDED Requirements

### Requirement: Orientation report
`giraph report [--rev <rev>] [-o <file>]` SHALL write one Markdown page for the fold of the accepted tag of `<rev>` (default `HEAD`). The command SHALL NOT write the graph repository. The page SHALL name the source commit, the graph commit, and the giraph version. The page SHALL have the sections Summary, Hubs, Cycles, Communities, Bridges, and Suggested questions, in this order. A section with no data SHALL hold the line `None.` The Summary SHALL give the node and edge counts per kind, the `CALLS` share of all `CALLS` and `USAGE` edges, and the languages with file counts. Hubs SHALL hold at most 10 nodes by the hub score with direction `in`. Cycles SHALL hold at most 5 file-level cycles. Communities SHALL hold at most 10 communities. Bridges SHALL hold at most 5 bridges. Suggested questions SHALL come from fixed templates over the other sections, SHALL name the tool to call, and SHALL be at most 7. The same fold and the same giraph version SHALL give byte-identical pages. The page SHALL be at most 16,000 bytes.

#### Scenario: Empty graph
- **WHEN** the fold has no proven edge, and a user runs `giraph report`
- **THEN** the page has all six sections, and Hubs, Cycles, Communities, and Bridges each hold `None.`

#### Scenario: Size limit
- **WHEN** the fold has 200,000 nodes
- **THEN** the page is at most 16,000 bytes

#### Scenario: No graph commit
- **WHEN** a user runs `giraph report --rev <rev>` and `<rev>` has no accepted tag
- **THEN** the command exits with status 1 and names `giraph backfill`
