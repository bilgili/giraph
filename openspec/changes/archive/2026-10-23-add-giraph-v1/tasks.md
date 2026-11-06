Each group is a vertical slice. Each slice ends with a passing test that shows the result. Definition of Done for each slice: `cargo test` passes, `cargo clippy -- -D warnings` passes, and the listed acceptance test passes.

## 1. Model and delta codec

- [x] 1.1 Create the Cargo workspace with the crates `gg-extract` and `giraph`. Add `THIRD_PARTY_NOTICES` with the codebase-memory MIT notice.
- [x] 1.2 Add the plugin contract types to `gg-extract`: `NodeKey`, `Kind`, the label-to-kind map, and signature normalisation (design D1, D2).
- [x] 1.3 Add `graph::model` (`Node`, `Edge`, `Target`, `Dep`, `NodeId`). `NodeId` hashes a `NodeKey` with length-prefixed blake3 (design D2).
- [x] 1.4 Add the delta JSONL codec with the fixed key order, the canonical record order, and the `fingerprint` header field (design D3). Test: encode, decode, and encode again give equal bytes.
- [x] 1.5 Add `graph::fold` and `graph::diff` over partitions. Keep lineage records apart. Use sorted maps for every decision (design D2 order rule). Test: diff then fold gives the target graph.

## 2. Python extraction and `giraph index`

- [x] 2.1 Port the extractor core and the Python `LangSpec` row and `LangHooks` (design D4). Pass the project prefix through `QnCtx`.
- [x] 2.2 Write `gg-extract/PORTING.md` with upstream citations. List the dropped language-server pass and the dropped environment and global reads (design D4).
- [x] 2.3 Add `trait TreeView` in `graph` with `files()` and `blob()` (design D15). Implement it in `repo` over `git cat-file --batch`. Remove all `GIT_*` variables from the child environment.
- [x] 2.4 Add `graph::build` and the `giraph index` command. Use the empty project prefix. Add the 1 MiB size cap. Merge colliding node keys and assert unique keys (design D2).
- [x] 2.5 Test AC-1 (Python) and AC-2 (two runs and two clones give equal bytes). Test a Python conditional redefinition, a symbolic link, a gitlink, and a non-UTF-8 path.

## 3. TypeScript and TSX extraction

- [x] 3.1 Port the TypeScript and TSX rows and hooks.
- [x] 3.2 Test AC-1 (TypeScript, including IMPLEMENTS). Test an interface and class merge with one key.

## 4. Plugin registry and LangSpec table

- [x] 4.1 Add the `LanguagePlugin` trait with `version()`, the `linkme` slice `PLUGINS`, `TablePlugin`, the `resolver` field on `LangSpec`, and the duplicate-extension check.
- [x] 4.2 Copy all upstream `LangSpec` rows as data with `grammar: None` for unlinked grammars.
- [x] 4.3 Add the engine fingerprint (semver, grammar crate versions from `Cargo.lock`, plugin and resolver versions) (design D3).
- [x] 4.4 Test AC-3 with a toy `.toy` plugin in a test crate. Test AC-17 by iteration over the linked rows. Test that a plugin `version()` change changes the fingerprint.

## 5. Resolver

- [x] 5.1 Add the `Resolver` and `ModuleView` traits in `gg-extract`. The view records every probe as a dep, present or absent (design D5). The resolver returns `NodeKey` targets (design D6).
- [x] 5.2 Add the Python resolver (absolute, relative, re-export, `__all__`, `pyproject.toml`). Try `m/__init__.py` before `m.py`.
- [x] 5.3 Add the TypeScript resolver (relative candidates, `tsconfig.json` paths, re-exports). Parse `tsconfig.json` as JSONC. Follow `extends` through the view. Treat an invalid manifest as empty.
- [x] 5.4 Test AC-15 for Python and TypeScript. Test that adding a file at a probed absent path re-resolves the importer.

## 6. Upstream parity (AC-18)

- [x] 6.1 Make the parity inventory from the pinned upstream tests: all TypeScript, TSX, and Python cases in `tests/test_extraction*.c`, `tests/test_grammar_imports.c`, and `tests/test_grammar_regression.c` (about 98 TEST blocks plus 6 table rows). Record the count.
- [x] 6.2 Port each case to a table-driven Rust test with the upstream snippet and the expected definitions, calls, and imports. Run the port with the project prefix `t`.
- [x] 6.3 Mark a case N/A only for reason (a) dropped fields, (b) the upstream `lsp/` pass, or (c) C memory or IO internals and environment test seams (design D4). Record the reason letter.
- [x] 6.4 Test: the inventory count equals the ported count plus the N/A count, each N/A row has a reason letter, and all ported cases pass.

## 7. Graph repository and init

- [x] 7.1 Add `repo` writes: delta blob, `mktree`, machine-independent `commit-tree`, create-only tag, note with exact bytes through `notes add -F -`, graph `HEAD` move with `checkout -f`, skip-when-equal checks, graph lock (design D8, D11).
- [x] 7.2 Add the repository marker and the `giraph.graphRepo` source config key. Make every command refuse a graph path without the marker (design D8).
- [x] 7.3 Add `giraph init` and `giraph install`: shell-shebang check, absolute binary path with `PATH` fallback, `|| true`, scope check for `core.hooksPath` (design D13).
- [x] 7.4 Test AC-12 on a fixture with 100 commits. Test that `install` refuses a Python hook and a global `core.hooksPath`.

## 8. Incremental deltas

- [x] 8.1 Add `graph::affected` with the dep rule, the manifest rule, the ancestor-folder rule, and the fingerprint rule (design D7).
- [x] 8.2 Add `sync::ensure_tag` with the nearest tagged ancestor, the empty-delta alias, and the header-only delta after an engine change (design D3, D10).
- [x] 8.3 Add the per-process fold cache keyed by graph commit id (design D14).
- [x] 8.4 Add rename lineage with the (qn suffix, kind, sig) key. Skip ambiguous pairs (design D9).
- [x] 8.5 Test AC-5 (fold equals index), AC-10, AC-11, and AC-16 (AC-16 done in slice 5: `ac16_dependency_rename_replaces_calls_with_usage` in `tests/sync.rs`). Add a property test over random commit sequences that compares fold and full index. Test an engine fingerprint change.
- [x] 8.6 Measure fold time for chains of 100, 1,000, and 10,000 commits and the post-commit time for 50 changed files. Record the results in `design.md`.

## 9. Hooks

- [x] 9.1 Add `giraph hook` with the target table, the stale WORKING delete at the start and at the end, the note repair, the graph `HEAD` move, `catch_unwind`, the log, one stderr line, and exit 0 (design D10).
- [x] 9.2 Add the E3 gate for bisect and rebase checkouts (design D10).
- [x] 9.3 Test AC-4, AC-6 (amend and rebase), AC-7, and AC-8 (tagged, missing tag, no tagged ancestor, bisect step with no tag).
- [x] 9.4 Add crash injection with `GIRAPH_CRASH_AT=object|tag|note`. Test that the next invocation repairs the state (findings F1, F4). Test repair after `git reset --hard` (finding F5).
- [x] 9.5 Test the amend case with `notes.rewriteRef` set (finding F3) and the `post-checkout` exit status on an engine error.

## 10. Backfill

- [x] 10.1 Add `giraph backfill [--since <rev>]` on top of `ensure_tag`. Release the lock between targets. Carry the fold forward.
- [x] 10.2 Test AC-13.

## 11. Watcher

- [x] 11.1 Add the watch loop with debounce, the overlay `TreeView`, the `git status` flags, the sync repair, and the validate-then-write step (design D12, finding F2).
- [x] 11.2 Add `watch -d`, the pidfile lock, `--stop` with the lock check, and the WORKING delete on stop.
- [x] 11.3 Test AC-9 and AC-14. Test that a result computed before a commit is discarded. Test `--stop` with a stale pidfile.

## 12. Linked worktrees (E1)

- [x] 12.1 Add the graph worktree mapping, lazy creation, and lazy cleanup under the lock (design D16).
- [x] 12.2 Resolve watcher and state paths with `--git-path` and the common directory.
- [x] 12.3 Test: `git worktree add` creates a graph worktree; a commit in one worktree leaves the WORKING file and graph `HEAD` of the other unchanged; `git worktree remove` and the next invocation remove the graph worktree.

## 13. Sharing across machines (E2)

- [x] 13.1 Add `giraph fetch`: tracking refspec, create-only adoption, conflict report, notes merge with `-s ours`, verify pass (design D17).
- [x] 13.2 Add `giraph push`: fetch first, then push tags without force, then a notes commit that holds only notes of remote tags (AC-20 amended).
- [x] 13.3 Test with two clones and one bare remote: equal graph commit ids for equal inputs, a tag conflict keeps the local tag, and notes match local tags after fetch.

## 14. Codex pre-merge findings

- [x] 14.1 Move `WORKING.jsonl` to `deltas/WORKING.jsonl` (AC-9).
- [x] 14.2 Supervise hooks and watcher cycles with a hard deadline (D10, D12).
- [x] 14.3 Push notes of graph commits that the remote holds (D17).
- [x] 14.4 Prove the tip tree truthful before the chain read (D8, Codex B5).
- [x] 14.5 Verify each adopted tag against a full index; check edge `from` nodes in the codec and the fold (D17).
- [x] 14.6 Set `GIT_NO_REPLACE_OBJECTS=1` in the git runner (D8).
- [x] 14.7 Make the graph-repo mutation primitives crate-private (D8).
- [x] 14.8 Test AC-20 as amended: two clones with different init points converge, and folds per source sha are byte-identical.

## 15. Codex re-review findings

- [x] 15.1 Stop the watcher through an authenticated Unix socket. Report readiness through an inherited pipe. Never signal a pid read from a file (B1).
- [x] 15.2 Check object sizes from the `cat-file` header before allocation. Stream oversized source blobs into the content hash. Fold remote chains one delta at a time inside the byte budgets (B2).
- [x] 15.3 Add the process group guard, the signal handlers of the hook supervisor, and the parent watch of each worker (M1).
- [x] 15.4 Terminate a worker group with SIGTERM, a grace period, then SIGKILL (M2). Revision 6 removes the stale git lock removal (task 15a.1).
- [x] 15.5 Adopt fetched tags in short locked batches with `update-ref --stdin` transactions (M3).
- [x] 15.6 Charge every token text replacement of `gg-simplecpp` against the byte budget (M4).
- [x] 15.7 Prune the tracking namespace on fetch (m1). Report a failed `WORKING.jsonl` cleanup from `watch --stop` (m2).
- [x] 15.8 Model the phased push, remote tag edits, and the batched fetch in `design.tla` (revision 5). Run TLC and the mutants M18, M19, and M20.

## 15a. Codex third review: simplification (revision 6)

- [x] 15a.1 Delete the age-based git lock removal. Run each lock-taking git command in a supervisor write section; kill outside a section at the deadline, inside only at the write deadline. Report an existing git lock file with its `rm` command (B3).
- [x] 15a.2 Move the watcher lock, socket, and log, and the hook log, to `<git dir>/giraph` (mode 0700, `O_NOFOLLOW`). Keep `watch.lock` permanent. Remove the `.giraph/` exclude line from `init` (B1, B2).
- [x] 15a.3 Send SIGKILL to the own group at once when the supervisor is gone (B4). Read `GIRAPH_READY_FD` only in `watch --child`, and only for an open pipe.
- [x] 15a.4 `--stop` deletes `WORKING.jsonl` and reports a failure also with no watcher and no lock file (m2).
- [x] 15a.5 Reconcile notes over the union of local tags and notes; adoption writes tags only. Test a crash right after an adoption batch (M1).
- [x] 15a.6 Bound each fetch section by 64 tags or notes, not by time (M2).
- [x] 15a.7 Stream the chain `git log`, `ls-tree`, and raw log with link, entry, and record caps (M3).
- [x] 15a.8 Check committed-delta limits in `write_commit` and working-delta limits in `Working::write_atomic` only (M4).
- [x] 15a.9 Update the watcher spec to the socket protocol and the state directory (M5). Model the left git lock file and the union reconcile; run TLC and the mutants M22, M23, and M24.

## 16. Close

- [x] 16.1 Run `sany` and `tlc` on `design.tla` with `design.cfg`, `remote.cfg`, and `worktrees.cfg` again if the design changed. Update `design.tlc.log`.
- [x] 16.2 Run `openspec validate add-giraph-v1 --strict`.
