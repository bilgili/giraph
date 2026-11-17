## 1. Design

- [ ] 1.1 Write `design.md`: the pattern syntax, the source of the file per tree, and the full domain diff.
- [ ] 1.2 Run the design review subagent. Record "no TLA+ model" with a reason. Fold its findings into `design.md`.

## 2. Engine

- [ ] 2.1 Read `.giraphignore` from the indexed tree and filter the domain.
- [ ] 2.2 Run a full domain diff for a commit that changes `.giraphignore`.
- [ ] 2.3 Add tests: excluded path, re-included path, commit that only edits the file, "fold equals full index" over that commit.

## 3. Watcher

- [ ] 3.1 Read the working copy of `.giraphignore` in the watcher.
- [ ] 3.2 Add a test: an uncommitted edit of the file changes `WORKING.jsonl`.

## 4. Docs

- [ ] 4.1 Describe `.giraphignore` in `README.md` and `docs/cli.md`.

## 5. Verify

- [ ] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- [ ] 5.2 Run `openspec validate add-index-exclude-file --strict`.
