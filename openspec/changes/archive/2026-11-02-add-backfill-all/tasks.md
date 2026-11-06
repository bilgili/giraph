## 1. Read

- [x] 1.1 Add `topo_order(source, rev)` to `repo/read.rs`: `git rev-list --topo-order --reverse <rev> --` (design D1).

## 2. Command

- [x] 2.1 Add `Scope` to `backfill.rs`, select the targets by scope, run the `HEAD` repair after the loop for `--all`, print one line per rejected tag, and return the created tags (design D1, D2).
- [x] 2.2 Parse `--all` in `main.rs`; `--all` with `--since` is a usage error. Update the usage line.

## 3. Test

- [x] 3.1 Add a test in `tests/backfill.rs`: a history with a merged branch whose commits have older dates than the fork point, one alias commit on the branch, `backfill --all` tags every commit, each delta has its first parent as `base_source_sha`, the alias points at the graph commit of its parent, a rerun tags nothing, `--all --since` exits 2.

## 4. Docs

- [x] 4.1 Update the command table and the setup step of `README.md`.

## 5. Verify

- [x] 5.1 `cargo test --workspace --locked`.
- [x] 5.2 `openspec validate add-backfill-all --strict`.
