## Context

The tree domain (code-graph-engine "Tree domain") is every regular blob with a UTF-8 path whose extension a plugin registers. Two `TreeView` implementations produce it: `GitTree` (`repo/tree.rs`, a commit tree) and `Overlay` (`watch/overlay.rs`, the `HEAD` tree with the disk bytes of the paths that `git status` lists). Both filter with `gg_extract::is_indexable` in `files()`. Test doubles (`MemTree` in `incremental_tests.rs`, `Mem` in `embed/key.rs`) repeat the filter.

Facts that constrain the design (source of this snapshot: `crates/giraph/src/graph/{build,affected,diff}.rs`, `crates/giraph/src/repo/{tree,read}.rs`, `crates/giraph/src/watch/{mod,overlay}.rs`, `crates/giraph/src/sync/mod.rs`):

- `build`, `build_partitions`, and `incremental` each call `tree.files()` once. No other production code reads the domain.
- `Ctx::indexable` is the domain. `Ctx::facts` serves facts only for a domain path, so a resolver cannot prove an edge into a path outside the domain. `ModuleView::manifest` reads any regular blob.
- `TreeView::blob` returns any regular blob, also one that no plugin claims. `GitTree::blob` reads the committed blob. `Overlay::blob` reads the disk file for a dirty path, else the `HEAD` blob.
- `repo::read::changes` (commits) and `Overlay::changes` (watcher) list every changed path, also a path outside the domain. `status_paths` lists untracked files and skips files that `.gitignore` ignores.
- `affected` rebuilds the changed paths, the dependents of a changed path (dep rule), the ancestor folders of an added or deleted path (folder rule), and the files of a language whose manifest changed (manifest rule).
- The fold of a tagged commit equals the full index of that commit. So the File nodes of the base fold are the domain of the base tree: `file_part` gives a File node for each domain path, or the build fails.

This change comes after `add-schema-and-package-nodes` (order 4), which adds the engine pass list `graph::build::PASSES` (its D8) and the package rule (its D5).

## Goals / Non-Goals

**Goals:**
- A committed `.giraphignore` removes vendored, generated, and fixture paths from the graph.
- The graph stays a function of the committed tree: two clones and `giraph fetch` agree, and the fold equals a full index.
- One owner of the domain filter, so no `TreeView` implementation repeats it.
- An uncommitted edit of `.giraphignore` shows in `WORKING.jsonl` with no watcher code.

**Non-Goals:**
- A per-user exclude file and a command-line `--exclude` option (proposal).
- Exclusion by file size.
- A `.giraphignore` below the root, and the `.gitignore` files of the tree.
- Hiding an excluded blob from the resolvers' manifest reads (D2).

## Decisions

### D1. The file and the pattern syntax

- The engine reads `.giraphignore` at the root of the indexed tree only. A `.giraphignore` in a folder is an ordinary file with no effect.
- The syntax is the gitignore syntax: `#` comments, blank lines, `!` negation, a trailing `/` for a folder, a leading or inner `/` to anchor, `*`, `?`, `[...]`, and `**`.
- A `{` and a `}` are literal characters, as in git: git's wildmatch has no `{a,b}` alternation, but `ignore` turns it on in `globset`. Before `add_line`, `parse` escapes each `{` and `}` outside a `[...]` class with a `\`. A class stays as it is, because `globset` reads a `\` in a class as a member.
- The parser is the `ignore` crate, `ignore::gitignore::GitignoreBuilder`, pinned `=0.4.33`. Its dependencies `globset` and `bstr` are new to `Cargo.lock`. `regex-automata`, `memchr`, `walkdir`, `same-file`, `crossbeam-deque`, and `log` are already in it.
- The builder has the root `""`, and each path is relative and uses `/`. The match is case-sensitive on every host. It does not read `core.ignorecase`, so two hosts agree.
- The engine removes a leading UTF-8 BOM (byte order mark, the bytes `EF BB BF`), as git does (`skip_utf8_bom` in `dir.c`). A Windows editor can write the mark, and without this step the first pattern does not match.
- The engine splits the file at `\n` and removes one trailing `\r` from each line. It decodes each line as lossy UTF-8. A line that the builder refuses (an invalid glob) is skipped, with one log line per build: `giraph: .giraphignore line <n> skipped: <error>`.
- git's parent rule is giraph code, not crate code: "a file cannot be re-included when a parent folder is excluded". `Gitignore::matched_path_or_any_parents` checks the path first, so a `!` pattern of the file would win there, and git differs. The rule: a path is excluded when an ancestor folder, checked with `matched(folder, true)`, gives `Ignore`, or when the path, checked with `matched(path, false)`, gives `Ignore`. Each check is the last-match-wins result of one path, as in git.

So `gen/` with `!gen/api.py` excludes `gen/api.py`, as git does. `gen/*` with `!gen/api.py` keeps `gen/api.py`. The spec delta has both scenarios.

Discarded: `globset` alone. The anchoring, the folder suffix, and the negation of gitignore need about 100 lines of own code and their own tests.

Discarded: `gix-ignore`. It follows git closely, but it brings `gix-glob`, `gix-path`, and `gix-trace`, and the patterns that the tests use behave the same in `ignore`.

### D2. One owner: `graph::domain`

A new module `crates/giraph/src/graph/domain.rs` owns the domain:

```rust
pub const EXCLUDE_FILE: &str = ".giraphignore";
pub const VERSION: u32 = 1;
/// The exclude predicate of one tree.
pub struct Exclude { /* the built Gitignore, or none */ }
impl Exclude {
    /// Reads `.giraphignore` of `tree`: the BOM and CRLF handling of D1,
    /// and one log line per skipped pattern line.
    pub fn load(tree: &dyn TreeView) -> io::Result<Exclude>;
    /// The parent rule of D1 for one relative `/` path.
    pub fn matches(&self, path: &str) -> bool;
}
/// The domain of `tree`: `tree.files()` without the paths that
/// `Exclude::load(tree)` excludes. Sorted, as `files()` is.
pub fn files(tree: &dyn TreeView) -> io::Result<Vec<String>>;
/// `changes` plus each path whose membership in the domain differs
/// between the File nodes of `base` and `files`, in `changed` and
/// `added_deleted`.
pub(crate) fn widen(base: &Graph, files: &[String], changes: &Changes) -> Changes;
```

`Exclude` is the one owner of the exclude rule. `domain::files` is `tree.files()` filtered by `Exclude::load(tree)`. The document domain of `add-document-ingest` (its D2) calls `Exclude::load(&git_tree)` and `matches` for its document paths. A `.pdf` or `.docx` path is not indexable, so it cannot use `domain::files`. With one predicate, a path such as a `.md` file that is both a Section source and a document is excluded from both domains or from neither.

`build` and `incremental` call `domain::files(tree)` once, in place of `tree.files()`. `build_partitions` gets the signature `build_partitions(tree, files: &[String], keys)`, and its caller passes the domain. So `incremental` reads and parses `.giraphignore` once per delta, and an invalid line logs once per build. `TreeView::files` keeps its contract: the indexable regular blobs. The test doubles do not change.

`Exclude::load` reads the patterns through `tree.blob(EXCLUDE_FILE)`. `Ok(None)` (no file, or a symbolic link) gives no filter. `Blob::Large` (over 1 MiB) gives no filter and one log line. An I/O error fails the build, as every other blob error does.

The exclusion acts on the domain only: partitions, Folder nodes, and `Ctx::indexable`. So an excluded file has no node, and no resolver can prove an edge into it. `ModuleView::manifest` still reads an excluded blob: a `package.json` or `pyproject.toml` is configuration of the tree, and the manifest rule of `affected` already fires on each change of it.

Discarded: the filter in `GitTree::files` and `Overlay::files`. Two production implementations and two test doubles would each repeat it. A test double without it would hide a bug in an incremental test.

Discarded: hide an excluded blob from `TreeView::blob`. A resolver then changes its answer for `tsconfig.json` or `pyproject.toml` below an excluded folder. That is a second effect with no request behind it.

### D3. The source of the file per tree

`domain::files` reads `.giraphignore` from the `TreeView` that it filters, so the source follows the tree:

- `giraph index --rev <rev>`, `sync`, `backfill`, and the tag check of `fetch` build on a `GitTree`: the committed blob of that commit. No command reads the file from another commit or from the disk.
- The watcher builds on an `Overlay`. When `git status` lists `.giraphignore` (modified, added, deleted, or untracked), `Overlay::blob` reads the disk file. Otherwise it reads the `HEAD` blob. The watcher gets the working copy with no code change.
- A `.giraphignore` that `.gitignore` ignores and that is not tracked is in neither tree. Both the commit and the watcher then have no filter.

### D4. The domain diff of a commit that edits the file

A `.giraphignore` edit changes the domain of paths that the commit does not touch. The rebuild set of D7 then misses them. `incremental` widens the changes first:

```rust
let files = domain::files(tree)?;
let widened;
let changes = if changes.changed.contains(domain::EXCLUDE_FILE) {
    widened = domain::widen(&base.graph, &files, changes);
    &widened
} else {
    changes
};
// affected(..., changes, ..., &files) and the rebuild as today
```

`widen` takes the old domain from the File nodes of `base.graph`, and the new domain from `files`. Each path of their symmetric difference goes into `changed` and `added_deleted`. The existing rules then do the rest:

- a newly excluded path: its partition is rebuilt to the empty graph, so `diff_partitions` removes its nodes and edges;
- a newly included path: its partition is built and added;
- the folder rule refreshes each ancestor folder, so a Folder node exists only for an ancestor of an indexed file;
- the dep rule re-resolves each file that probed the path, so an edge that a resolver proved into a newly excluded file becomes a name edge;
- the package rule of `add-schema-and-package-nodes` D5 fires on a manifest path that moves in or out of the domain.

Two preconditions carry the gate. Tests pin both, so a later optimization fails a test and does not silently break re-inclusion:

- (a) `Probe` records a probe of a path that is absent or outside the domain. `Probe::facts` in `build.rs` inserts the `Dep` before the lookup. So a re-included path reaches its importers through the dep rule. A unit test checks that a miss gives a `Dep`. The model control `ProbeMisses = FALSE` fails without this fact.
- (b) `repo::read::changes` and `Overlay::changes` list paths outside the domain. `.giraphignore` itself is not indexable, so the gate sees it only through this fact. A test checks that `changes()` lists `.giraphignore`.

Why the gate is complete: the domain is a function of the indexable blob set and of the `.giraphignore` bytes. When `.giraphignore` is unchanged, the domain differs only at added, deleted, or mode-changed paths, and `changes.added_deleted` already holds them. A fingerprint change gives `Affected::All`, and `build` applies the domain. The old domain equals the File-node set of the base because the base fold equals a full index.

The watcher needs no own rule: `Overlay::changes` lists a dirty `.giraphignore`, so the same gate fires. Each cycle computes the working delta against the fold of the `HEAD` tag, so a reverted edit gives an empty delta.

Discarded: `Affected::All` for a commit that edits the file. It is correct, but it parses the whole tree for a one-line edit.

Discarded: widen on every delta without the gate. It scans every node of the base fold on every hook and every watcher cycle.

### D5. The fingerprint

The fingerprint does not depend on the content of `.giraphignore`. The file is content of the tree, so the delta of each commit records its effect.

The domain rule itself is engine behaviour. An older binary indexes a tree that has a `.giraphignore` without the filter. So `graph::build::PASSES` gets `("domain", domain::VERSION)`, and the fingerprint changes once with this change. An existing graph repository rebuilds every partition at its next delta, so a `.giraphignore` that was committed before the upgrade takes effect. The glob semantics live in `globset`, which is also new. A unit test compares the constants `IGNORE_VERSION = "0.4.33"` and `GLOBSET_VERSION` with the `ignore` and `globset` entries of `Cargo.lock`. It fails on an update of either crate and asks for a `domain::VERSION` bump.

The proposal said "the engine fingerprint does not change". The proposal now says that the content is not an input and the rule is one input.

Discarded: no fingerprint input. A repository with a committed `.giraphignore` then keeps nodes of excluded paths in every partition that no later delta rebuilds, and the fold differs from a full index.

### D6. Commands

No command gets an option. `giraph index` reads the `.giraphignore` of the indexed commit. `README.md` and `docs/cli.md` describe the file, the git parent rule, case sensitivity, the root-only rule, and the one-time rebuild after the upgrade.

The docs also state the cost of a dirty file. While `.giraphignore` has uncommitted edits, each watcher cycle passes the gate of D4. `widen` then scans every node of the base fold, and the dep rule re-resolves the dependents of each moved path. So the instruction is: commit the file, or expect a slower watcher cycle while it is dirty. No code handles this case until a measurement shows a cost.

## Seams

| Seam | Producer → consumer | What crosses | Owner of the rule |
|---|---|---|---|
| `TreeView::files` | `repo`, `watch` → `graph::domain` | indexable regular blobs | unchanged |
| `TreeView::blob(".giraphignore")` | `repo`, `watch` → `graph::domain` | the bytes of the tree that is indexed | `graph::domain` |
| `domain::Exclude` | `graph::domain` → `domain::files`, `docs::domain::documents` (`add-document-ingest`) | `Exclude::load(tree)`, `matches(path)` | `graph::domain` |
| `domain::files` | `graph::domain` → `build`, `incremental` (then `build_partitions(tree, files, keys)`) | the domain | `graph::domain` |
| `domain::widen` | `graph::domain` → `affected` | changes plus the domain diff | `graph::domain` |
| fingerprint | `graph::build::PASSES` → header | `pass domain v1` | `graph::domain` |

## Error cases

- No `.giraphignore`, or a symbolic link: no filter.
- `.giraphignore` over 1 MiB: no filter, one log line per build. The rule is a function of the blob, so a full and an incremental build agree.
- An invalid pattern line: the line is skipped, with one log line.
- A set of valid lines that `GitignoreBuilder::build` refuses, for example over the regex size limit: no filter, one log line `giraph: .giraphignore not used: <error>`.
- A read error of the blob: the build fails, as for every blob.
- A pattern that excludes every file: the delta removes every node. The graph is empty, and the tools answer with empty results.

## Test plan

- `graph/domain.rs` unit tests over a `MemTree`: no file; `vendor/` (the folder and its files go); `gen/*` with `!gen/api.py` (the file stays); `gen/` with `!gen/api.py` (the file goes, git parent rule); `/build` anchored at the root and `build` at any depth; `**/fixtures/**`; `#` comments, blank lines, and CRLF lines; a leading UTF-8 BOM (the first pattern still matches); a `.giraphignore` in a folder (no effect); an invalid glob line (skipped, one log line for one `incremental` call); upper case (no match for a lower-case path); `Exclude::matches` for a non-indexable path such as `vendor/spec.pdf`.
- A golden check against git: a temporary repository with the same patterns in `.gitignore`, `git ls-files --others --ignored --exclude-standard` for the test paths, and the same answer from `domain::files`. The check has a case with a leading BOM.
- `build.rs` unit test: a `Probe` miss of an absent path gives a `Dep` (D4 precondition a).
- `repo/read.rs` and `watch/overlay.rs` tests: `changes()` lists `.giraphignore` (D4 precondition b).
- `incremental_tests.rs`: a commit that only adds `tests/` to `.giraphignore` removes every node of `tests/` (spec scenario); a commit that removes the line adds them back; a commit that excludes a file another file imports turns the proven edge into a name edge; a commit that excludes a manifest turns its `DEPENDS_ON` targets into names. Each with fold equals full index.
- `affected.rs` or `domain.rs`: `widen` adds the symmetric difference to `changed` and `added_deleted`.
- Watcher test (`tests/watch.rs`): an uncommitted `scripts/` line in `.giraphignore` makes `WORKING.jsonl` remove the nodes under `scripts/`; reverting the edit removes `WORKING.jsonl`.
- `Cargo.lock` version test of D5, for `ignore` and `globset`.

## TLA+ model

The design review models the commit sequence and the watcher in `design.tla` with `design.cfg` (TLA+ is the Temporal Logic of Actions). The invariants are `TypeOK`, `FoldEqualsIndex`, `WorkingEqualsIndex`, `RevertIsEmpty`, `NoEmptyFolder`, and `IncrementalIsFull`. `IncrementalIsFull` checks all pairs of 32 trees, so it covers commits, a multi-commit sync, checkout, fetch, and the watcher. Three controls show that each mechanism of D4 carries the result:

- `Gate = FALSE`: `WorkingEqualsIndex` fails. A new pattern `b` leaves the node of `b` and its Folder node.
- `WidenAddedDeleted = FALSE`: the Folder node keeps an excluded child.
- `ProbeMisses = FALSE`: a new pattern leaves an `IMPORTS` edge as a proven edge into an excluded file (precondition a).

The upgrade path is the fingerprint state machine of the archived `signature-type-edges` model.

## Risks / Trade-offs

- [The `ignore` crate and git can differ on a rare pattern form] → The golden check pins the tested forms, braces included. The parent rule and the literal braces are giraph code. `docs/cli.md` lists the three known differences: trailing tabs, a reversed range such as `[z-a]`, and a `\` in a class.
- [Case-sensitive matching differs from git on a case-insensitive host] → Two hosts must agree. The docs say so.
- [A resolver still reads an excluded manifest] → The manifest rule fires on each change of it. The behaviour is the same in a full and in an incremental build.
- [The fingerprint changes once] → One full rebuild per graph repository on upgrade, shared with the other format changes of the release.
- [Two new crates in `Cargo.lock`] → Both are small and come from the same author as `regex-automata`, which is already in the lock file.

## Composition with the other changes of this group

- `add-schema-and-package-nodes` must merge first. It lands the fingerprint mechanism of its D8 (the `pass` line format and `graph::build::PASSES`) as the first commit of the group. This change adds only `("domain", 1)`. The three format changes ship in one release, so each user rebuilds every partition once.
- `add-document-ingest` calls `domain::Exclude` for its document domain (D2). It must merge after this change.
- The package index of `add-schema-and-package-nodes` D5 reads `Ctx::indexable`, which `domain::files` now feeds. `widen` puts a manifest that moves in or out of the domain into `changed`, which fires the package rule. No code of that change needs to know about `.giraphignore`.
- `add-rationale-and-section-nodes` acts per partition. An excluded file has no partition, so it has no notes and no sections.

## Sources

- `crates/giraph/src/graph/build.rs` (`build`, `build_partitions`, `Ctx::indexable`, `Probe::facts`, `Probe::manifest`), `crates/giraph/src/graph/affected.rs` (`affected`, `incremental`), `crates/giraph/src/graph/diff.rs`.
- `crates/giraph/src/repo/tree.rs` (`GitTree::files`, `GitTree::blob`), `crates/giraph/src/watch/overlay.rs` (`Overlay::files`, `Overlay::blob`, `Overlay::changes`), `crates/giraph/src/repo/read.rs` (`changes`, `status_paths`).
- `ignore` 0.4.33 `src/gitignore.rs` (`GitignoreBuilder::add_line`, `Gitignore::matched`, `matched_path_or_any_parents`).
- git documentation, `gitignore(5)`: "It is not possible to re-include a file if a parent directory of that file is excluded."

## Review outcome

TLA+ result: `design.tla` with `design.cfg` (`Gate`, `WidenAddedDeleted`, and `ProbeMisses` set to TRUE). SANY (the TLA+ parser) gives no error. TLC gives no error: 64,512 states generated, 1,024 distinct. `TypeOK`, `FoldEqualsIndex`, `WorkingEqualsIndex`, `RevertIsEmpty`, `NoEmptyFolder`, and `IncrementalIsFull` hold. Each control fails: `Gate = FALSE` fails `WorkingEqualsIndex` in 2 states, `WidenAddedDeleted = FALSE` fails it, and `ProbeMisses = FALSE` fails it in 2 states. So the D4 gate is complete, and all three mechanisms carry it.

Findings:

1. Seam conflict with `add-document-ingest`: the design exports only the filtered list of indexable files (major). Fixed: D2 makes `graph::domain::Exclude` (`load`, `matches`) the one owner of the rule. `domain::files` and `docs::domain::documents` both use it. The Seams table lists it.
2. D4 depends on two unstated facts (minor). Fixed: D4 names the `Probe` miss rule and the `changes()` listing as preconditions (a) and (b). The test plan pins both.
3. `.giraphignore` is read and parsed twice per delta (minor). Fixed: `build_partitions` takes `files: &[String]`, and `incremental` passes its domain. Its only caller is `incremental`. Task 2.3 records it.
4. A leading UTF-8 BOM hides the first pattern (minor). Fixed: D1 strips `EF BB BF` before the split. The spec has the scenario "Byte order mark", and the golden git check has a BOM case.
5. Only `ignore` is pinned against `Cargo.lock` (minor). Fixed: the D5 test pins `ignore` and `globset`. Task 2.5 records it.
6. A dirty `.giraphignore` makes each watcher cycle slower (minor). Fixed in the docs only: D6 and task 4.1 state the cost. No code handles it until a measurement shows a cost.
7. The "No TLA+ model" section and task 1.2 are out of date (minor). Fixed: the section "TLA+ model" points to `design.tla` and `design.cfg` with the three controls. Task 1.2 refers to the model run.

Cross-change items:

- Shared fingerprint mechanism. Fixed: `add-schema-and-package-nodes` owns it and lands it first. This change adds only `("domain", 1)` (section "Composition").
- `add-document-ingest` needs an exclude predicate for documents. Fixed by finding 1. That change must call `Exclude` and merge after this change.
- Composition with the package rule. No change necessary: `widen` puts a manifest that moves in or out of the domain into `changes.changed`. The schema model abstracts that step, and this model checks it.

Implementation model: Opus. The change sits on the incremental rebuild path. The gate, `widen`, and the two preconditions must hold together for the fold equals full index property.

Dependencies: `add-schema-and-package-nodes` must merge first, because it owns `graph::build::PASSES` and the `pass` line format. `add-document-ingest` merges after this change.

## Implementation deviations

1. The seam names are `Exclude::load` and `Exclude::matches`, not `of` and `excludes`. The orchestrator of this group fixed these names for `add-document-ingest`. The text above uses the new names.
2. `incremental` does not call `build(tree)` for `Affected::All`. It calls the crate-private `build_files(tree, &files)` with its domain, as `build_partitions` does. So the fingerprint rule also reads `.giraphignore` once per delta, and an invalid line logs once. `build(tree)` is `build_files(tree, &domain::files(tree)?)`.
3. `Cargo.lock` resolves `globset` to 0.4.21. The pin test holds `IGNORE_VERSION = "0.4.33"` and `GLOBSET_VERSION = "0.4.21"`.
4. The test of precondition (a) is in `incremental_tests.rs` (`excluded_import_target_becomes_a_name_edge`), not in `build.rs`. It checks the `Dep` of a probe into an excluded path and the re-inclusion. The existing test `adding_a_file_at_an_absent_probe_reresolves_the_importer` checks the absent path.
5. The golden check against git leaves out the path `VENDOR/v.py`. A case-insensitive disk (the macOS default) puts it into `vendor/`. The test `match_is_case_sensitive` checks the case rule.
6. A `.giraphignore` over 1 MiB gives the log line `giraph: .giraphignore is over 1 MiB, not used`.

## Pre-merge review

A Claude review of the working tree gave four findings. Each outcome:

1. Major, fixed: `ignore` turns on `{a,b}` alternation, but git has none. `parse` now escapes each `{` and `}` outside a class (D1, `literal_braces`). The golden check `same_answer_as_git` has `*.{js,ts}`, `{a`, the files `a.js`, `b.ts`, `x.{js,ts}`, and `{a`, and the line `deep` with trailing spaces. The invalid-line tests use the dangling escape `q\`, which git also never matches. The reviewer's other choice, `[z-a]`, is not broken in git: git matches `z`. `docs/cli.md` lists it as a known difference. `domain::VERSION` stays 1, because v1 has not shipped.
2. Major, fixed: the change is now one commit on `gf/add-index-exclude-file`, with `domain.rs` and `tests/exclude.rs`. Tasks 5.1 and 5.2 ran in full and are ticked.
3. Minor, fixed: a failure of `GitignoreBuilder::build` now logs `giraph: .giraphignore not used: <error>` before the engine uses no filter. The comment is corrected, and Error cases has the line. No test: a set over the regex size limit needs a large fixture, and the branch is one log call.
4. Minor, fixed: `fold_equals_index` has the operation `Op::Ignore`, which writes `.giraphignore` from a fixed set of five bodies. A mutation check confirms the property: with `widen` adding no path, the property test fails.

Trailing whitespace: `add_line` removes trailing tabs, and git removes only trailing spaces. giraph does not change this. `docs/cli.md` lists it as a known difference, and the golden check has a trailing-space case.
