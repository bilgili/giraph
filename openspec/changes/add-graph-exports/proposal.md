## Why

The graph of giraph lives in JSONL (JSON Lines) deltas. A person cannot look at it, and other tools cannot read it without a fold. graphify writes an interactive HTML (Hypertext Markup Language) view, a Mermaid call-flow page, SVG (Scalable Vector Graphics), GraphML, Cypher for Neo4j and FalkorDB, an Obsidian vault, and a wiki.

## Order

Order 7 of 17. This change adds several output formats, but each one is a pure function of one fold. No state machine. The HTML view is the largest part: layout, a size limit, and an offline page. The design review can record "no TLA+ model".

## What Changes

- A new command `giraph export <format> [--rev <rev>] [-o <file>] [--path <prefix>] [--kinds <list>]`. It folds the accepted tag of `<rev>` (default `HEAD`) and writes one file. It reads the graph repository and never writes it.
- Formats:
  - `json`: node-link JSON (JavaScript Object Notation), one object with `nodes` and `edges`, for scripts and for NetworkX.
  - `graphml`: GraphML for Gephi, yEd, and NetworkX.
  - `cypher`: `CREATE` statements for Neo4j and FalkorDB. giraph does not connect to a database.
  - `mermaid`: a Mermaid flowchart of one file or one node and its callees, for Markdown pages. It needs `--path` or `--node`.
  - `html`: one offline page with the graph, search, and a node panel. The page loads no script from the network. Above 5,000 nodes it shows one node per folder.
- The output is deterministic: the same fold and the same options give the same bytes.
- Every format keeps the edge strength, so a reader can tell `CALLS` from `USAGE`.

## Capabilities

### New Capabilities

- `graph-export`: the command, the formats, the filters, and the size rule of the HTML page.

### Modified Capabilities

None.

## Impact

- `crates/giraph/src/export/` (new): one module per format.
- `crates/giraph/src/main.rs`: the command.
- `crates/giraph/assets/export.html` (new): the page template and its inline script.
- `README.md`, `docs/cli.md`.

## Non-goals

- SVG and the Obsidian vault. A user can make SVG from GraphML or Mermaid.
- A push to a running database.
- A wiki per community. It waits for `add-community-detection`.
