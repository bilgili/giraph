## Why

Coding agents and humans need a code graph that matches each commit of a repository. Existing tools rebuild one graph for the working tree and lose the link to history. `giraph` keeps a versioned graph: one graph revision for each source commit, stored as explicit delta records in a separate git repository.

The approved input is the deep-interview spec `.omc/specs/deep-interview-giraph.md` (acceptance criteria AC-1 to AC-18). This change implements milestone 1 (v1) of that spec.

## What Changes

- Add a Rust binary `giraph`. One binary supplies the command line interface (CLI), the engine, the git hook handlers, and the watcher.
- Add an extractor. The extractor is a Rust port of the codebase-memory MCP (Model Context Protocol server) extractor core at upstream commit `d4980ad7570b`. It uses tree-sitter grammars and a table of language rows (`LangSpec`). v1 links the TypeScript, TSX, and Python grammars.
- Add an in-process resolver. It makes `CALLS` edges for proven targets and `USAGE` edges for unproven targets. v1 resolvers for TypeScript/TSX and Python follow imports only.
- Add a delta format (JSON Lines) with byte-identical output for identical input.
- Add a graph repository. It is the only store. The ref `refs/tags/src/<sha>` links each source commit to a graph revision. The note `refs/notes/codegraph` on the source commit mirrors that link.
- Add the commands `giraph init`, `giraph install`, `giraph index`, `giraph backfill`, `giraph hook <name>`, `giraph watch`, `giraph push`, and `giraph fetch`.
- Add git hooks: `post-commit`, `post-rewrite`, `post-merge`, and `post-checkout`. The hooks never block or fail a git operation.
- Add a manual watcher. It keeps the untracked file `deltas/WORKING.jsonl` equal to the delta of the working tree against `HEAD`.
- Support linked worktrees: one graph repository per source repository, and one graph worktree per source worktree (decision E1).
- Share graph revisions between machines with `giraph push` and `giraph fetch`. Tags stay immutable, and the local tag wins a conflict (decision E2).
- During a bisect or a rebase, `post-checkout` moves the graph `HEAD` only to an existing tag and computes nothing (decision E3).
- Write an engine fingerprint in each delta header. A fingerprint change re-extracts all files.
- Add `THIRD_PARTY_NOTICES` with the codebase-memory MIT license notice.

## Capabilities

### New Capabilities

- `code-graph-engine`: extraction, language plugins, `LangSpec` table, resolver, node identity, delta format, fold, and `giraph index` (AC-1, AC-2, AC-3, AC-5, AC-10, AC-15, AC-16, AC-17, AC-18).
- `graph-repo-sync`: graph repository layout and marker, tags, notes, `init`, `install`, `backfill`, the four git hooks, linked worktrees, and `push`/`fetch` (AC-4, AC-5, AC-6, AC-7, AC-8, AC-11, AC-12, AC-13).
- `working-tree-watcher`: the `giraph watch` command, its instance lock and stop socket, and the `WORKING.jsonl` delta (AC-9, AC-14).

### Modified Capabilities

None. The repository has no existing specs.

## Impact

- New Cargo workspace with two crates: `gg-extract` (the port, the grammars, the plugin contract, and the resolvers) and `giraph` (everything else).
- New dependencies: `tree-sitter`, `tree-sitter-python`, `tree-sitter-typescript`, `serde`, `serde_json`, `blake3`, `notify`, `linkme`, `fs2` (file locks), `clap`, `toml`, and a JSONC parser for `tsconfig.json`.
- External tool: the `git` CLI (version 2.31 or later, for `rev-parse --path-format`) on `PATH`.
- Source repositories get hook files under `.git/hooks` (or `core.hooksPath`), a runtime state directory `<git dir>/giraph` (outside the worktree), and notes under `refs/notes/codegraph`.
- A sibling graph repository `<repo>-graph` appears by default. Linked worktrees get graph worktrees under `<repo>-graph.worktrees/`.
- The source common config gets the key `giraph.graphRepo`.
- Out of scope: the MCP server, any local database, agent hooks, language servers, type inference, compaction, and UI.
