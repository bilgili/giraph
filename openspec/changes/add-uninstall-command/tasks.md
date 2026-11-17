## 1. Design

- [ ] 1.1 Write `design.md`: the order of the steps, the line match, the record of created hook files, and the graph repository check.
- [ ] 1.2 Run the design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`.

## 2. Command

- [ ] 2.1 Record each hook file that `install` creates in `<git dir>/giraph/installed-hooks`.
- [ ] 2.2 Add `giraph uninstall` with the three default steps.
- [ ] 2.3 Add `--delete-graph` with the graph repository check.
- [ ] 2.4 Add `--delete-notes`.
- [ ] 2.5 Add tests: a hook file with user lines, a hook file that `install` created, a second run, a directory that is not a graph repository.

## 3. Docs

- [ ] 3.1 Update the section "Remove giraph" of `README.md` and add the command to `docs/cli.md`.

## 4. Verify

- [ ] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 4.2 Run `openspec validate add-uninstall-command --strict`.
