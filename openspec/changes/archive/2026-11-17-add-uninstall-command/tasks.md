## 1. Design

- [x] 1.1 Write `design.md`: the order of the steps, the line match, the record of created hook files, and the graph repository check.
- [x] 1.2 Run the design review subagent. Record the TLA+ model (design D11). Fold its findings into `design.md`.

## 2. Command

- [x] 2.1 Record each hook file that `install` creates in `<common git dir>/giraph/installed-hooks` (design D4).
- [x] 2.2 Add `giraph uninstall` with the three default steps.
- [x] 2.3 Add `--delete-graph` with the graph repository check, the graph lock span, the pending record, the tombstone rename, and the resume (design D2, D5).
- [x] 2.4 Add `--delete-notes`.
- [x] 2.5 Add tests: a hook file with user lines, a hook file that `install` created, a second run, a directory that is not a graph repository, a hook worker in flight, a failed delete and its resume.
- [x] 2.6 Make `sync::run` read `giraph.graphRepo` again under the graph lock (design D5).
- [x] 2.7 Plan the watcher stop and the hook step for each worktree (design D2).

## 3. Docs

- [x] 3.1 Update the section "Remove giraph" of `README.md` and add the command to `docs/cli.md`. List the state files of D5 and the Non-Goals, and the files `installed-hooks` and `uninstall-pending`.

## 4. Verify

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [x] 4.2 Run `openspec validate add-uninstall-command --strict`.
