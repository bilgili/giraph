# Deep Interview Spec: giraph — git-versioned incremental code graph

## Metadata
- Interview ID: di-giraph-20261019
- Rounds: 12 (plus Round 0 topology)
- Final Ambiguity Score: 7%
- Type: greenfield
- Generated: 2026-10-19T10:00:00Z
- Threshold: 0.2
- Threshold Source: default
- Initial Context Summarized: no
- Status: PASSED

## Clarity Breakdown
| Dimension | Score | Weight | Weighted |
|-----------|-------|--------|----------|
| Goal Clarity | 0.95 | 0.40 | 0.380 |
| Constraint Clarity | 0.95 | 0.30 | 0.285 |
| Success Criteria | 0.90 | 0.30 | 0.270 |
| **Total Clarity** | | | **0.935** |
| **Ambiguity** | | | **0.065** |

## Topology
| Component | Status | Description | Coverage / Deferral Note |
|-----------|--------|-------------|--------------------------|
| Graph engine | active | Own Rust engine. Tree-sitter extractors. Own delta-capable schema. | AC-1, AC-2, AC-3, AC-10 |
| Graph repo | active | Separate git repo. Append-only delta log. `src/<sha>` refs. The only store. | AC-4, AC-5, AC-11, AC-12, AC-13 |
| Commit/rewrite hooks | active | post-commit, post-rewrite, post-merge. Compute delta, commit graph repo, tag, note. | AC-4, AC-6, AC-7 |
| Checkout sync | active | post-checkout moves graph repo to `src/<sha>`. | AC-8 |
| File-watcher service | active | Daemon watches working tree. Rewrites uncommitted `deltas/WORKING.jsonl`. Manual start and stop. | AC-9, AC-14 |
| MCP server | deferred (milestone 2) | Agents query the graph. Owns any materialized index. | User chose "Hooks + watcher, no MCP" as v1 (Round 6). |
| Local database | removed | SQLite cache. | User asked "Why do I need a DB locally?" (Round 9). Dropped. Graph repo is the only store. |
| Agent hook | deferred | Claude Code hook as update trigger. | User: "I dont yet need an agent hook" (Round 0, 2026-10-19). |

## Goal
Build `giraph`: a Rust tool that keeps a code graph in step with a git repository.
A git hook computes a graph delta for each commit and appends it to a separate graph repo.
The graph repo links each graph revision to its source commit.
A checkout hook moves the graph repo to the revision that matches the checked-out commit.
A watcher daemon keeps one uncommitted working-tree delta current in the graph repo.

## Constraints
- Implementation language is Rust. One binary provides the hooks CLI, the engine, and the watcher.
- Parsing uses tree-sitter. Each language is a plugin that implements one extractor trait.
- The extractor is a Rust port of the codebase-memory MCP extractor core, pinned at upstream commit `d4980ad7570b`. Port scope: `cbm.c`, `extract_unified.c`, `extract_defs.c`, `extract_calls.c`, `extract_imports.c`, `extract_usages.c`, `helpers.c`, `lang_specs.c` (about 37k lines of C). The port has no C or FFI binding to codebase-memory code.
- The port keeps the table-driven design: one `LangSpec` row per language (function, class, call, import, variable node types). Per-language special cases are Rust functions attached to the row. Adding a language = add a grammar crate, a `LangSpec` row, and optional hooks.
- Out of port scope: `lsp/` (upstream resolver, about 120k lines), `doclink_*`, `pdf/`, `diagram.c`, `extract_k8s.c`, `sqlite_writer.c`, compression stores. Our own resolver replaces `lsp/`.
- Grammars stay tree-sitter C parse tables, loaded through Rust grammar crates or compiled in `build.rs`. A grammar is data, not ported logic.
- The repository carries `THIRD_PARTY_NOTICES` with the codebase-memory MIT notice.
- Linked worktrees are supported. One graph repo serves one source repo; giraph finds it from the git common directory. Each source worktree has its own linked graph worktree, with its own HEAD and its own `WORKING.jsonl`. Tags, notes and objects are shared.
- The graph repo and `refs/notes/codegraph` are pushed to and fetched from remotes. The graph commit for a source sha must be byte-identical on every machine that uses the same engine fingerprint.
- During `git bisect` or an in-progress rebase, post-checkout moves the graph HEAD only when the tag exists. It computes nothing.
- Language coverage targets the set that codebase-memory MCP supports. A user can add a language without changes to engine code.
- v1 ships two extractors: TypeScript/TSX and Python. They prove the plugin interface.
- The graph repo is the only store. There is no local database in v1.
- The graph repo stores explicit delta records. It does not store full snapshots per commit.
- Delta records use JSON Lines. One file per source commit: `deltas/<source-sha>.jsonl`. The first record is a header that carries `parent_graph_rev`.
- The watcher writes `deltas/WORKING.jsonl` in the graph repo working tree. The hooks never commit this file. The post-commit hook deletes it.
- The full graph at a commit is the fold of delta files along that commit's ancestry.
- A hook computes a delta per changed file: `extract(blob@parent)` versus `extract(blob@commit)`. It reads both blobs from git. It needs no stored state.
- Node identity is a structural key: `id = hash(kind, file_path, qualified_name, signature)`.
- A rename or move produces a remove record, an add record, and one `RENAMED_FROM` edge. The extractor emits the edge when git reports a rename or when the body hash matches.
- The engine has a resolver stage after extraction, modelled on codebase-memory MCP "Hybrid LSP": in-process code, no external language server. Each language plugin supplies an extractor and, optionally, a resolver.
- The resolver reads only git content (blobs and manifests such as `package.json`, `pyproject.toml`). It never reads a live workspace. Its output is deterministic.
- Call edges have two strengths. `CALLS` means the resolver proved one target. `USAGE` means the target is ambiguous or unproven; the edge keeps the callee name.
- v1 resolvers: TypeScript/TSX and Python, import-aware only (follow imports and relative module paths to a defined symbol). Type inference (parameter binding, return types, generics) is a later milestone and plugs into the same interface.
- A change to file B can change the resolution of edges that start in file A. The delta for a commit must include those re-resolved edges. The design review decides how the hook finds the dependent files (reverse import index from the folded graph, or full re-resolve).
- The link from a source commit to a graph revision has two parts. The graph repo ref `refs/tags/src/<source-sha>` is the source of truth. The git note `refs/notes/codegraph` on the source commit is a mirror.
- The config file `.giraph.toml` in the source repo names the graph repo path. The default path is the sibling directory `<repo>-graph`.
- `giraph init` on a repo with history writes one root delta: a full index of HEAD with `parent_graph_rev = none`, tagged `src/<HEAD>`. Commits before HEAD have no graph revision.
- `giraph backfill [--since <rev>]` replays history on demand. It walks commits from `<rev>` (default: root) to the first tagged commit and writes one delta per commit.
- The watcher starts and stops by hand. `giraph watch` runs in the foreground. `giraph watch -d` runs in the background and holds the permanent lock `<git dir>/giraph/watch.lock`. `giraph watch --stop` ends it through the authenticated socket `<git dir>/giraph/watch.sock`. No hook starts the watcher.
- Assumption (not asked): a post-commit hook for a commit that touches fewer than 50 files completes in under 2 seconds on this machine.
- Assumption (not asked): `giraph install` writes the four hooks. If a hook file exists, it appends a call to `giraph hook <name>` instead of a replacement.

## Non-Goals
- MCP server and any agent-facing query API (milestone 2).
- Any local database, index, or cache (milestone 2, owned by the MCP server).
- Claude Code or other agent hooks as update triggers.
- External language servers (pyright, tsserver, clangd) as subprocesses.
- Type inference beyond import-aware resolution (parameter binding, return types, generics) in v1.
- Cross-repository edges.
- Embeddings, similarity edges, or full-text search.
- Delta log compaction and snapshot checkpoints. The design must leave room. v1 does not build them.
- A UI.

## Acceptance Criteria
- [ ] AC-1: `giraph index <path>` on a TypeScript or Python repo writes a delta file that creates File, Folder, Module, Class, Function, Method, and Variable nodes with DEFINES, CONTAINS, IMPORTS, CALLS, USAGE, INHERITS, and IMPLEMENTS edges.
- [ ] AC-2: Running `giraph index` twice on an unchanged tree produces a byte-identical delta. Node ids are deterministic.
- [ ] AC-3: A language extractor added as a new Rust module that implements the extractor trait registers by file extension and needs no change in engine code. A test adds a toy extractor and shows its nodes in the graph.
- [ ] AC-4: After `git commit` in a hooked repo, the graph repo has a new commit, the ref `refs/tags/src/<sha>` points at it, and `git notes --ref codegraph show <sha>` prints the graph commit id.
- [ ] AC-5: The fold of all delta files along the ancestry of `<sha>` equals the graph that a full `giraph index` of that tree produces. A test compares both as sorted node and edge sets.
- [ ] AC-6: After `git rebase` or `git commit --amend`, post-rewrite computes a delta for each new commit against its new parent's graph revision. Each new sha gets its own `src/<sha>` tag. The old tags stay.
- [ ] AC-7: After `git merge` with a merge commit, post-merge computes one delta against the first parent's graph revision and tags the merge sha.
- [ ] AC-8: After `git checkout <sha>`, the graph repo HEAD equals the commit that `src/<sha>` points at. If the tag is missing, the hook computes the delta from the nearest tagged ancestor and creates the tag.
- [ ] AC-9: With the watcher running, an edit to a source file rewrites `deltas/WORKING.jsonl` within 2 seconds. The file holds the delta of the working tree against HEAD. `git -C <graph-repo> status` shows it as untracked. After `git commit` in the source repo, the file is gone.
- [ ] AC-10: A rename of `a.py` to `b.py` with the same body yields one remove, one add, and one `RENAMED_FROM` edge in the next delta.
- [ ] AC-11: A commit that changes no supported source file still produces a `src/<sha>` tag that points at the parent's graph commit (empty delta).
- [ ] AC-12: `giraph init` on a repo with 100 commits creates the graph repo, writes exactly one delta file with `parent_graph_rev = none`, and tags `src/<HEAD>`. No other tag exists.
- [ ] AC-13: `giraph backfill --since <rev>` on that repo writes one delta per commit from `<rev>` to `HEAD~1` and tags each. The fold at `HEAD` through the backfilled chain equals the root delta from AC-12 as sorted node and edge sets.
- [ ] AC-15: In a Python fixture, `a.py` does `from b import f` and calls `f()`. The graph has a `CALLS` edge to the node id of `b.f`. A call to a name that no import or local definition proves yields a `USAGE` edge. The same holds for a TypeScript fixture with `import { f } from './b'`.
- [ ] AC-16: A commit that renames `b.f` to `b.g` and changes only `b.py` produces a delta that also replaces the `CALLS` edge from `a.py` with a `USAGE` edge. The fold at that commit equals a full index.
- [ ] AC-17: Every language row in the ported `LangSpec` table whose grammar is linked yields Function and Class definitions for a minimal fixture through the table-driven path. A test iterates the table.
- [ ] AC-18: For TypeScript, TSX and Python, the Rust extractor passes Rust ports of every TypeScript, TSX and Python case in the upstream C unit tests (`tests/test_extraction*.c`, `tests/test_grammar_imports.c`, `tests/test_grammar_regression.c`). Each ported case keeps the upstream source snippet and expected definitions, calls and imports.
- [ ] AC-19: In a linked source worktree, the hooks and the watcher use the shared graph repo and a per-worktree graph worktree. A hook in worktree W2 never changes the `WORKING.jsonl` or graph HEAD of worktree W1.
- [ ] AC-20: For the same source sha and engine fingerprint, two separate clones produce a byte-identical folded graph (sorted nodes and edges). Graph commit ids match when the graph parent history matches; fetch adoption converges clones onto one tag history. A push and fetch round trip transfers tags and notes; push sends only notes whose graph commits the remote holds. After fetch every note matches its tag, and every adopted tag's fold equals a full index of its source sha.
- [ ] AC-14: `giraph watch -d` starts a detached watcher that holds the permanent lock `<git dir>/giraph/watch.lock` and reports readiness before it returns. `giraph watch --stop` stops it through the authenticated socket `<git dir>/giraph/watch.sock`, removes `WORKING.jsonl`, and reports a failed cleanup. A second `giraph watch -d` while one runs exits with a non-zero status and a message. No code path signals a pid read from a file.

## Assumptions Exposed & Resolved
| Assumption | Challenge | Resolution |
|------------|-----------|------------|
| Graph updates need an agent hook | User corrected mid-Round 0 | A file-watcher daemon updates the working-tree delta. No agent hook. |
| Reuse an existing engine (codebase-memory, gitnexus) | Round 1 asked build vs wrap | Build own engine and own schema. The schema must support deltas. |
| One language is enough to start | Round 2 | Target the codebase-memory language set. Language support must be extensible (plugin interface). v1 ships TS and Python. |
| Commit → graph link is one mechanism | Round 3 | Tag in graph repo is the truth. Git note is a mirror. |
| Deltas are needed; git could diff snapshots instead | Round 4, contrarian | User keeps explicit delta records. Full graph = fold. |
| The watcher has no consumer | Round 5 | MCP server for agents is the consumer, deferred to milestone 2. |
| All five components are v1 | Round 6, simplifier | v1 = hooks + checkout + watcher. No MCP. |
| Implementation language is open | Round 7 | Rust. |
| Node identity is implicit | Round 8 | Structural key hash plus RENAMED_FROM edge. |
| A local DB is needed | User asked why (Round 9) | Dropped. Hooks diff git blobs. Watcher writes an uncommitted delta file. Graph repo is the only store. |
| Delta layout, repo location, first extractors | Round 10 | Defaults accepted. |
| A parent graph revision always exists | Round 11 asked about init on existing history | Root delta at HEAD. `giraph backfill` replays history on demand. |
| "Small running service" starts itself | Round 12 | Manual `giraph watch` with `-d` and `--stop`. No auto-start. |
| Will it use LSP? | Post-interview: user asked; codebase-memory checked | In-process resolver, no language servers. CALLS vs USAGE edge strengths. v1 = import-aware resolvers for TS and Python. |
| Worktrees, sharing, bisect | Design review escalations E1-E3 | Graph worktree per source worktree; graph repo and notes pushed and fetched; bisect and rebase checkouts only move HEAD. |
| Reuse codebase-memory C code? | Post-interview: MIT license, `cbm_extract_file` reviewed | No C binding. User: convert the C extractor to Rust. Port the extractor core and full `LangSpec` table; TS and Python special cases first; other languages' special cases follow. MIT notice kept. |

## Technical Context
- Working directory `~/projects/giraph` is empty and not a git repo. Greenfield.
- Reference tool codebase-memory MCP: pure C, SQLite with FTS5, tree-sitter, claims 162 languages. Node kinds include Function, Class, Module, Package, File, Folder, Variable, Route, EnvVar. Edge kinds include CALLS, IMPORTS, DEFINES, INHERITS, IMPLEMENTS, DEPENDS_ON. It re-indexes through a watcher with git-based change detection.
- Rust crates to evaluate: `tree-sitter` plus grammar crates, `notify` (fs events), `git2` or shelling out to `git`, `serde_json`.
- Data flow, commit path: source commit → hook → changed-file list (`git diff --name-status parent..sha`) → extract parent blob and commit blob per file → diff node and edge sets → delta records → write `deltas/<sha>.jsonl` → commit graph repo → tag `src/<sha>` → note on source commit → delete `WORKING.jsonl`.
- Data flow, watcher path: fs event → debounce → extract HEAD blob and working file → diff → rewrite `deltas/WORKING.jsonl`.
- Seam: the engine owns node identity, extraction, set diff, and the delta format. Hooks and watcher are thin callers that pick the two inputs (parent blob versus commit blob, or HEAD blob versus working file). The graph repo owns refs and notes.
- Open design point for the plan: `git notes` rewrite on rebase needs `notes.rewriteRef=refs/notes/codegraph` or the post-rewrite hook rewrites notes itself. The hook must do it, because the tag, not the note, is the truth.

## Ontology (Key Entities)
| Entity | Type | Fields | Relationships |
|--------|------|--------|---------------|
| CodeGraph | core domain | nodes, edges, source_sha | fold of DeltaRecords along ancestry |
| Node | core domain | id (structural key), kind, file_path, qualified_name, signature, span | has many Edges |
| Edge | core domain | kind (DEFINES, CONTAINS, IMPORTS, CALLS, INHERITS, IMPLEMENTS, RENAMED_FROM), from_id, to_id or to_name | connects two Nodes |
| DeltaRecord | core domain | op (add_node, remove_node, add_edge, remove_edge), payload | belongs to one Delta |
| Delta | core domain | header (source_sha, parent_graph_rev), ordered DeltaRecords | file `deltas/<sha>.jsonl` or `deltas/WORKING.jsonl` |
| Engine | core domain | extractors, set differ, delta writer | produces Deltas; consumes LanguageExtractors |
| LanguageExtractor | supporting | language, file extensions, tree-sitter grammar, queries | registered in Engine by extension |
| GraphRepo | core domain | path, delta files, refs | holds GraphRevisions; tagged by GraphTag; the only store |
| GraphRevision | core domain | graph commit sha, parent_graph_rev | points at one SourceCommit |
| SourceCommit | external system | sha, parents, changed files, blobs | linked by GraphTag and GraphNote |
| GraphTag | supporting | `refs/tags/src/<source-sha>` | GraphRepo → GraphRevision |
| GraphNote | supporting | `refs/notes/codegraph` | SourceCommit → GraphRevision (mirror) |
| GitHook | supporting | post-commit, post-rewrite, post-merge, post-checkout | invokes Engine, writes GraphRepo |
| WatcherService | supporting | watched root, debounce | invokes Engine, rewrites WORKING delta |
| McpServer | deferred | query tools, optional index | reads GraphRepo fold (milestone 2) |
| Language | supporting | name, extensions | served by one LanguageExtractor |
| RootDelta | core domain | full index of one SourceCommit, `parent_graph_rev = none` | first Delta of a GraphRepo chain; also created by backfill start |

## Ontology Convergence
| Round | Entity Count | New | Changed | Stable | Stability Ratio |
|-------|-------------|-----|---------|--------|----------------|
| 1 | 10 | 10 | - | - | - |
| 2 | 11 | 1 | 0 | 10 | 100% |
| 3 | 13 | 2 | 0 | 11 | 100% |
| 4 | 15 | 2 | 0 | 13 | 100% |
| 5 | 16 | 1 | 0 | 15 | 100% |
| 6 | 17 | 1 | 0 | 16 | 100% |
| 7 | 17 | 0 | 0 | 17 | 100% |
| 8 | 17 | 0 | 0 | 17 | 100% |
| 9 | 16 | 0 | 0 | 16 (LocalDb removed) | 94% |
| 10 | 16 | 0 | 0 | 16 | 100% |
| 11 | 17 | 1 | 0 | 16 | 100% |
| 12 | 17 | 0 | 0 | 17 | 100% |

## Interview Transcript
<details>
<summary>Full Q&A (12 rounds + Round 0)</summary>

### Round 0
**Q:** Topology: graph engine, graph repo, commit/rewrite hooks, checkout sync, live working-tree update (agent hook)?
**A:** Live working tree is a small running service that watches folder changes. No agent hook yet.

### Round 1
**Q:** Build own engine or wrap codebase-memory / gitnexus?
**A:** Build own engine and own schema. Schema must be incremental with deltas.
**Ambiguity:** 72% (Goal 0.45, Constraints 0.20, Criteria 0.15)

### Round 2
**Q:** Which source languages in v1?
**A:** All the languages codebase-memory supports. (Mid-turn, Round 4: language support must be extensible.)
**Ambiguity:** 65% (Goal 0.50, Constraints 0.35, Criteria 0.15)

### Round 3
**Q:** How does a source commit point at its graph revision?
**A:** Both: graph repo tag by source sha, plus git note mirror.
**Ambiguity:** 55% (Goal 0.60, Constraints 0.40, Criteria 0.30)

### Round 4 (contrarian)
**Q:** Store deltas, or snapshots and let git diff?
**A:** Explicit delta records.
**Ambiguity:** 47% (Goal 0.70, Constraints 0.50, Criteria 0.35)

### Round 5
**Q:** Who consumes the live local graph, via what interface?
**A:** MCP server for agents.
**Ambiguity:** 39% (Goal 0.78, Constraints 0.55, Criteria 0.45)

### Round 6 (simplifier)
**Q:** Simplest v1 you would call success?
**A:** Hooks + watcher, no MCP.
**Ambiguity:** 31% (Goal 0.80, Constraints 0.60, Criteria 0.65)

### Round 7
**Q:** Implementation language?
**A:** Rust.
**Ambiguity:** 23% (Goal 0.82, Constraints 0.78, Criteria 0.68)

### Round 8
**Q:** Node identity across commits?
**A:** Structural key plus RENAMED_FROM edge.
**Ambiguity:** 17% (Goal 0.92, Constraints 0.80, Criteria 0.75)

### Round 9
**Q:** (User) Why do I need a DB locally? Drop it?
**A:** Drop it. Graph repo is the only store. Watcher writes uncommitted `deltas/WORKING.jsonl`.
**Ambiguity:** 14% (Goal 0.93, Constraints 0.85, Criteria 0.78)

### Round 10
**Q:** Remaining defaults wrong? (delta layout, graph repo location, TS + Python first)
**A:** All three are fine.
**Ambiguity:** 11% (Goal 0.93, Constraints 0.92, Criteria 0.80)

### Round 11
**Q:** What does `giraph init` do on an existing repo with history?
**A:** Root delta at HEAD, plus an optional `giraph backfill [--since <rev>]` command.
**Ambiguity:** 9% (Goal 0.94, Constraints 0.92, Criteria 0.85)

### Round 12
**Q:** How does the watcher daemon start and stop?
**A:** Manual: `giraph watch`, `-d` with pidfile, `--stop`.
**Ambiguity:** 7% (Goal 0.95, Constraints 0.95, Criteria 0.90)
</details>
