## ADDED Requirements

### Requirement: Orientation report
`giraph report [--rev <rev>] [-o <file>]` SHALL write one Markdown page for the fold of the accepted tag of `<rev>` (default `HEAD`). The page SHALL have the sections Summary, Hubs, Cycles, Communities, Bridges, and Suggested questions, in this order. A section whose analysis is not in the build SHALL be absent, and the Summary SHALL name each absent section. Suggested questions SHALL come from fixed templates over the other sections and SHALL be at most 7. The same fold and the same giraph version SHALL give byte-identical pages. The page SHALL be at most 16,000 bytes.

#### Scenario: Summary only
- **WHEN** the build has neither the hub analysis nor the community analysis, and a user runs `giraph report`
- **THEN** the page has a Summary section that names the four absent sections, and a Suggested questions section

#### Scenario: Size limit
- **WHEN** the fold has 200,000 nodes
- **THEN** the page is at most 16,000 bytes
