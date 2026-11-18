## 1. Design

- [x] 1.1 Write `design.md`: the command, the filters, the schema of each format, and the HTML layout and size rule.
- [x] 1.2 Run the design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`.

## 2. Formats

- [x] 2.1 Add `giraph export` with `--rev`, `-o`, `--path`, and `--kinds`.
- [x] 2.2 Add `json` and `graphml`.
- [x] 2.3 Add `cypher` with escaped strings.
- [x] 2.4 Add `mermaid` with `--path` and `--node`.
- [x] 2.5 Add `html` with the offline page and the folder view above 5,000 nodes.
- [x] 2.6 Add a byte test per format: two runs give the same bytes.
- [x] 2.7 Make the `match` of `query::Strength::of` exhaustive (design D3). Add the test over `Kind::ALL` and `EdgeKind::ALL`.
- [x] 2.8 Write `-o` through `platform::write_atomic`, and refuse a path in the graph repository (design D6).

## 3. Docs

- [x] 3.1 Add the command to `README.md` and `docs/cli.md`.

## 4. Verify

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 4.2 Open one HTML export in a browser and check search, the node panel, the folder view over 5,000 nodes, and the "5,000 of <n>" notice. Done on 2026-11-18 before the 2.0.0 release: the export of giraph at e1d8ea8 (29,664 nodes) showed 297 folders, search found `graph_of_rev`, the node panel listed its fields and edges, and the folder `(names)` showed "5,000 of 10,599; use --path".
- [x] 4.3 Run `openspec validate add-graph-exports --strict`.
