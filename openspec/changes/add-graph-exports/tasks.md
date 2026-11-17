## 1. Design

- [x] 1.1 Write `design.md`: the command, the filters, the schema of each format, and the HTML layout and size rule.
- [x] 1.2 Run the design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`.

## 2. Formats

- [ ] 2.1 Add `giraph export` with `--rev`, `-o`, `--path`, and `--kinds`.
- [ ] 2.2 Add `json` and `graphml`.
- [ ] 2.3 Add `cypher` with escaped strings.
- [ ] 2.4 Add `mermaid` with `--path` and `--node`.
- [ ] 2.5 Add `html` with the offline page and the folder view above 5,000 nodes.
- [ ] 2.6 Add a byte test per format: two runs give the same bytes.
- [ ] 2.7 Make the `match` of `query::Strength::of` exhaustive (design D3). Add the test over `Kind::ALL` and `EdgeKind::ALL`.
- [ ] 2.8 Write `-o` through `platform::write_atomic`, and refuse a path in the graph repository (design D6).

## 3. Docs

- [ ] 3.1 Add the command to `README.md` and `docs/cli.md`.

## 4. Verify

- [ ] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 4.2 Open one HTML export in a browser and check search and the node panel.
- [ ] 4.3 Run `openspec validate add-graph-exports --strict`.
