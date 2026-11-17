## 1. Design

- [ ] 1.1 Write `design.md`: the kinds, the codec bytes, the SQL rule, the manifest rule, and the migration of old graphs.
- [ ] 1.2 Run the Opus design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`.

## 2. Model

- [ ] 2.1 Add `Table`, `View`, `Package`, `REFERENCES`, and `DEPENDS_ON` to the model and the codec.
- [ ] 2.2 Add the kinds to both index store backends and the conformance suite.

## 3. Extraction

- [ ] 3.1 Emit tables, views, and foreign keys from the SQL row.
- [ ] 3.2 Add the manifest pass for `Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, and `pom.xml`.
- [ ] 3.3 Resolve a dependency on a package of the same tree.
- [ ] 3.4 Add fixtures and a "fold equals full index" test over a commit that adds a dependency.

## 4. Query

- [ ] 4.1 Accept the new kinds in `kinds` and `edge_kinds`.

## 5. Docs

- [ ] 5.1 Update `README.md`, `docs/port-status.md`, and `docs/mcp-server.md`.

## 6. Verify

- [ ] 6.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked --features all-languages`.
- [ ] 6.2 Run `openspec validate add-schema-and-package-nodes --strict`.
