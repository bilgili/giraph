# Design: giraph v1

Design state: **IMPLEMENTED**, revision 6. Revision 4 folds the Codex pre-merge findings. Revision 5 folds the first Codex re-review. Revision 6 folds the third Codex review by removing mechanisms: no automatic removal of git lock files, runtime state in the git directory, and fetch sections bounded by a count of git calls. The design text states the behaviour of the code. The performance budget has measured values (see "Measurements").
Source snapshot: worktree `giraph-v1`, branch `feat/v1`, base commit `0e4e293`. Upstream reference: codebase-memory MCP (Model Context Protocol server) at `d4980ad7570b`.
Revision 2 folds an independent design review (crate cycle, engine fingerprint, fold cache, parity taxonomy, git command details, node collisions, tree domain, repository marker, install safety, seams, manifests, operations). It also folds the user decisions E1 (linked worktrees), E2 (sharing across machines), and E3 (bisect and rebase checkouts).

## Context

The approved input is `.omc/specs/deep-interview-giraph.md` (acceptance criteria AC-1 to AC-18). The fixed decisions in that spec are not open here. This document defines the owners, the seams, the data that crosses each seam, and the failure behavior.

The repository is greenfield. The only reference code is the upstream C extractor (MIT license). We read it as data. We port it to Rust. We do not link it.

## Goals / Non-Goals

**Goals:**
- One owner for each behavior, and one handler for all four hooks.
- Byte-identical deltas for identical input and engine (AC-2).
- Fold of a delta chain equals a full index (AC-5), also when a file changes the resolution of other files (AC-16).
- Hooks never block or fail a git operation. A supervisor kills a hook run at a hard deadline (D10). A crash at any step leaves a state that the next invocation repairs.
- A new language needs no engine change (AC-3).
- Each source worktree has its own graph `HEAD` and `deltas/WORKING.jsonl` file (E1, AC-9).
- Graph revisions travel between machines with explicit `giraph push` and `giraph fetch` commands (E2).

**Non-Goals:**
- MCP server, local database, agent hooks, language servers, type inference, compaction, snapshots, UI (spec non-goals).
- Graph revisions for the second parent of a merge.
- Upstream features outside the node and edge model: complexity metrics, MinHash fingerprints, routes, HTTP clients, test roles, Kubernetes facts, doc links.
- A `pre-push` hook that pushes the graph repository (see D17).

## Architecture overview

```
 source repo (.git common dir)            giraph binary                        graph repo (<repo>-graph)
 ┌───────────────────┐  hook argv/stdin  ┌──────────┐  targets   ┌───────────┐  Delta   ┌──────────────────────────┐
 │ post-commit       │ ────────────────▶ │  cli     │ ─────────▶ │  sync     │ ───────▶ │ repo                     │
 │ post-rewrite      │                   └──────────┘            │ (owner of │ ◀─────── │  deltas/<sha>.jsonl      │
 │ post-merge        │                         │                 │  hook     │  Graph   │  refs/tags/src/<sha>     │
 │ post-checkout     │                         │ watch           │  policy)  │  (fold)  │  per graph worktree:     │
 └───────────────────┘                         ▼                 └─────┬─────┘          │   HEAD, WORKING.jsonl    │
          ▲  refs/notes/codegraph        ┌──────────┐                  │ calls          └──────────────────────────┘
          └──────────────────────────────│  watch   │──── sync ────────┤ graph::affected, graph::build
                                         └──────────┘                  ▼ over a TreeView
                                                               ┌──────────────────────────────────────┐
                                                               │ graph (owns trait TreeView)           │
                                                               │  affected → paths (deps, manifests,   │
                                                               │             engine fingerprint)       │
                                                               │  build: extract → FileFacts           │
                                                               │         resolve → Resolution, deps    │
                                                               │         NodeKey → NodeId (hash)       │
                                                               │  diff → Delta                         │
                                                               └──────────────────────────────────────┘
```

Data flow for one commit: `sync` gets a target sha. `repo` gives the folded graph of the nearest tagged ancestor (from the fold cache, D14) and a `TreeView` at the target. `graph::affected` computes the affected paths. `graph::build` and `graph::diff` compute the delta. `repo` writes the graph commit, the tag, the note, and the graph `HEAD` of the current worktree.

## Decisions

### D1. Crate and module boundaries

The workspace has two crates. The grammar build is slow and the port is large, so `gg-extract` is a separate crate. `gg-extract` is the language layer: it owns every type that a language plugin names. All other modules are in the `giraph` crate. Module visibility (`pub(crate)`) enforces the seams.

The first design put `Resolver` in `giraph::resolve`, but `gg-extract::LanguagePlugin::resolver()` named it. That is a crate cycle. The fix moves the plugin contract down into `gg-extract`: `FileFacts`, `NodeKey`, `Kind`, the label-to-kind map, signature normalisation, `Resolver`, `ModuleView`, `Resolution`, and `Resolved`. Discarded alternative: a third crate `gg-core` for these types. `giraph` links `gg-extract` in all cases, so `gg-core` gives no build gain and adds one more version boundary. Discarded alternative: one crate per module, which adds build and version friction for no test benefit.

| Owner | Owns | Input across seam | Output across seam | Must not |
|---|---|---|---|---|
| `gg-extract` (crate) | Port of the upstream extractor core, `LangSpec` table, `LangHooks`, grammars, `LanguagePlugin` trait, `PLUGINS` registry, plugin contract types (`FileFacts`, `NodeKey`, `Kind`, label map, signature normalisation), `Resolver` and `ModuleView` traits, Python and TypeScript resolvers, manifest parsing | `(path: &str, bytes: &[u8])`; for resolvers `&FileFacts` and `&mut dyn ModuleView` | `FileFacts`; `Resolution`: one optional proven target (`Resolved { key: NodeKey, label }`) for each call, import, and base | Know about node id hashing, git, or files on disk; hold state across runs |
| `giraph::graph` | `trait TreeView`, `affected()` (dep rule, manifest rule, folder rule, fingerprint rule), `Node`, `Edge`, `Dep`, `NodeId` hashing of a `NodeKey`, partitions, `build`, `diff`, `fold`, delta JSONL codec, canonical order, engine fingerprint | `&dyn TreeView` at one commit, base `Graph`, changed paths | `Delta`; `Graph`; affected paths | Call git directly; write files |
| `giraph::repo` | Graph repository: init, marker, delta file write, graph commit objects, tags, notes, graph `HEAD` checkout, graph worktree primitives (list with source state, create, remove), the `deltas/WORKING.jsonl` file (`repo::working` is its single owner), lock, fold cache, the chain read and its tree check (D8), `TreeView` over `git cat-file --batch`, the single git runner (`GIT_*` env scrub), push and fetch plumbing, best-effort `git gc --auto`. The mutation primitives are crate-private (D8). | sha strings, `Delta` bytes | `Graph` (via `graph::fold`), `impl TreeView`, ref states, worktree states, note bodies | Decide what to compute, which graph worktree to remove or create, or which note to rewrite or remove |
| `giraph::supervise` | The hard deadline of a hook run and of a watcher cycle (D10, D12): spawn the worker in a new process group, wait, kill the group, reap | a worker command, the deadline, a cancel flag | exit status, timed out, or cancelled | Run git; read the repository |
| `giraph::sync` | Hook policy: target selection, `ensure_tag`, tag acceptance (D8), nearest tagged ancestor, note repair, graph `HEAD` move and lazy graph worktree creation, graph worktree cleanup, stale `WORKING` delete, bisect and rebase gate (E3), error log, exit 0; `sync::share`: tag adoption checks (D8 rule, chain, fingerprint, `FoldEqualsIndex`), the note rewrite-or-remove decision at fetch, and the note set of a push (D17) | hook name, argv, stdin | calls into `graph` and `repo` | Contain engine logic |
| `giraph::watch` | `notify` loop, debounce, supervised cycles, overlay `impl TreeView`, validate-then-write, instance-lock lifecycle | fs events, source `HEAD` | `WORKING.jsonl` through `repo` | Commit anything; move tags; contain engine logic; hold the graph lock in the daemon process |
| `giraph::cli` | `clap` commands: `init`, `install`, `index`, `backfill`, `hook`, `watch`, `push`, `fetch` | argv | calls into `sync`, `watch`, `graph`, `repo` | Contain policy |

`sync` is the single owner of the hook state machine. All four hooks, `backfill`, `fetch`, and the watcher repair path call `sync::ensure_tag`. This removes a guard per caller.

`graph` owns `trait TreeView` and `affected()`. `repo` and `watch` implement `TreeView`. `sync` and `watch` are thin callers of `graph::affected` and `graph::build`. This removes the `repo` to `graph` cycle of the first design, where `graph` consumed a type that `repo` owned. The data flow is one way: `sync`/`watch` → `graph` (pure) and `sync`/`watch` → `repo` (effects).

### D2. Node, edge, and dependency model

- `Node { id, kind, file, qn, sig, name, label, span: [start_line, end_line], body_hash, exported }`.
- `kind` is one of File, Folder, Module, Class, Function, Method, Variable. `label` keeps the upstream label (for example `Interface`, `Enum`, `Type`). The kind table in `gg-extract` maps `Interface`, `Enum`, and `Type` to `Class`.
- `NodeKey { kind, file, qn, sig }` is the identity. `gg-extract` builds it. `graph` hashes it.
- `id = hex(blake3(lp(kind) ‖ lp(file) ‖ lp(qn) ‖ lp(sig))[0..16])`. `lp(x)` is a 4-byte little-endian length and the UTF-8 bytes. Length prefixes stop field-boundary collisions.
- `sig` is the parameter text with each whitespace run replaced by one space. An absent signature is the empty string. File, Folder, and Module nodes use the empty string. The normalisation function lives in `gg-extract`, so a resolver and the extractor make equal keys.
- `qn` is the module path plus the definition path, for example `pkg.mod.Class.method`. The upstream QN starts with the project (checkout directory) name. We drop that prefix, because it makes ids depend on the clone path (G8). `QnCtx` carries the project prefix. Production passes the empty prefix. The parity suite passes `t` (D4).
- `Edge { kind, from: NodeId, to: Target }`. `Target` is `Node(NodeId)` or `Name(String)`. Edges are a set. An edge carries no call-site span, so a line shift does not change edges.
- Edge kinds: DEFINES, CONTAINS, IMPORTS, CALLS, USAGE, INHERITS, IMPLEMENTS, and the lineage kind RENAMED_FROM.
- `Dep { file, path }`: file `file` probed `path` during resolution. The path can be absent from the tree.

**Partition rule.** Each node belongs to the partition of its `file`. A Folder node belongs to the partition `<dir>/`. Each edge and each dep belongs to the partition of its `from` file. `Index(tree)` is the union of all partitions. A partition is a pure function of the file bytes, the bytes of the paths in its dep set, and the engine fingerprint (D3).

Containment: Folder CONTAINS Folder and File. File CONTAINS Module. Module DEFINES Function, Class, and Variable. Class DEFINES Method. IMPORTS goes from Module to Module (`Node`) or to a module specifier (`Name`) for an external or unresolved import.

**Edge source.** `graph::build` picks the source node of each edge.
- DEFINES goes from a Class to its Method when the partition holds that Class. Every other DEFINES goes from the Module. A nested definition therefore has a DEFINES edge from the Module.
- A call or a usage goes from the first Function or Method node that has the enclosing QN, in key order. If no node has that QN, the source is the Module.

**Key collisions in one file.** Two definitions in one file can have one `NodeKey`. Examples: a Python function defined in both branches of an `if`, and a TypeScript interface that merges with a class of the same name. `graph::build` merges colliding definitions into one node. The node takes the payload of the definition with the lowest start line. Its span is the union of the spans. `graph::build` then asserts that all keys in the partition are unique before the codec encodes it.

**Order rule.** No decision depends on `HashMap` iteration order. The engine uses `BTreeMap` or sorts before each decision that picks one element, and before each encode.

### D3. Delta record schema and canonical order

A delta file is UTF-8 JSON Lines. Each line ends with `\n`. Line 1 is the header. The codec writes keys in the fixed order below, with no spaces, and with no floats. `null` appears only where shown.

```
{"t":"header","v":1,"kind":"root|commit|working","source_sha":"<40 hex>|null","base_source_sha":"<40 hex>|null","parent_graph_rev":"<40 hex>|null","engine":"giraph <semver>","fingerprint":"<32 hex>"}
{"op":"remove_edge","kind":"CALLS","from":"<id>","to":"<id>"}
{"op":"remove_edge","kind":"USAGE","from":"<id>","to_name":"f"}
{"op":"remove_node","id":"<id>"}
{"op":"remove_dep","file":"a.py","path":"b.py"}
{"op":"add_node","id":"<id>","kind":"Function","file":"b.py","qn":"b.g","sig":"()","name":"g","label":"Function","span":[1,3],"body_hash":"<32 hex>","exported":true}
{"op":"add_edge","kind":"USAGE","from":"<id>","to_name":"f"}
{"op":"add_dep","file":"a.py","path":"b.py"}
{"op":"add_edge","kind":"RENAMED_FROM","from":"<new id>","to":"<old id>"}
```

- `kind:"root"`: full index, `parent_graph_rev` null. `kind:"commit"`: `base_source_sha` is the tagged ancestor that the delta starts from. `kind:"working"`: `source_sha` null, `base_source_sha` is the source `HEAD`.
- Record order: group 1 `remove_edge`, group 2 `remove_node`, group 3 `remove_dep`, group 4 `add_node`, group 5 `add_edge` (lineage last inside the group), group 6 `add_dep`. Inside a group, the codec sorts by the bytes of the record key: `id` for nodes, `(kind, from, to|to_name)` for edges, `(file, path)` for deps.
- A node whose payload changes but whose id stays gets a `remove_node` and an `add_node` with the same id. Fold applies all removes before all adds, so this is a replace.
- `remove_*` records carry keys only. Discarded alternative: full payload in removes, which allows inverse deltas. v1 does not need inverse deltas.
- Fold keeps lineage records in a separate `lineage` list. They never enter the node or edge set (see gap G1).
- A header field `kind:"snapshot"` is reserved for a later checkpoint record. Fold treats it as a reset. v1 never writes it. The path `snapshots/<sha>.jsonl` is reserved for that record. v1 never writes it.

**Engine fingerprint.** `fingerprint` is the first 16 bytes of a blake3 hash, as hex, over a canonical list: the giraph semver, the version of each `tree-sitter*` crate that `gg-extract` depends on, with the core `tree-sitter` crate included (from `Cargo.lock` through `build.rs`), and for each registered plugin sorted by name the tuple (name, sorted extensions, plugin `version()`, resolver name, resolver `version()`). A plugin with no resolver has the empty resolver name and version 0. A plugin author bumps `version()` when the output of the plugin changes. The fingerprint holds no path, no host data, and no time.

Rule: if the fingerprint in the header of the base graph commit differs from the current fingerprint, `Affected` is all files (D7). This applies to hooks, backfill, and the watcher. If that delta has no records, the hook still writes a header-only delta file. So the next commit sees a base with the current fingerprint and does not re-extract all files again (gap G15).

### D4. Port mapping from upstream to the model

`gg-extract` ports `cbm.c`, `extract_unified.c`, `extract_defs.c`, `extract_calls.c`, `extract_imports.c`, `extract_usages.c`, `helpers.c`, and `lang_specs.c`. The port keeps the code paths that feed the retained fields below. It drops code paths that only feed dropped fields. A list of dropped paths sits in `gg-extract/PORTING.md` with upstream file and line citations.

| Upstream | `FileFacts` field | Graph use |
|---|---|---|
| `CBMDefinition.label`, `name`, `qualified_name`, `file_path`, `start_line`, `end_line`, `signature` | `Def` | Node of the mapped kind; key inputs |
| `CBMDefinition.parent_class` | `Def.parent` | Class DEFINES Method |
| `CBMDefinition.base_classes` | `Def.bases` | INHERITS or IMPLEMENTS through the resolver |
| `CBMDefinition.is_exported`, `decorators`, `return_type` | `Def` | Node payload; resolver export table |
| body node text (new) | `Def.body_hash` | Rename lineage (D9) |
| `CBMCall.callee_name`, `enclosing_func_qn`, `is_method`, `callee_is_locally_bound`, `receiver_is_self_attribute` | `Call` | CALLS or USAGE from the enclosing node |
| `CBMImport.local_name`, `module_path`, `member`, `is_default`, `type_checking_only` | `Import` | IMPORTS; resolver bindings |
| `CBMUsage`, candidate call-reference sites | `Usage` | USAGE to the name (function passed as a value) |
| `CBMPyNamespaceFacts` | `PyNamespace` | Python export table (`__all__`, star imports) |
| `parse_incomplete`, `error_ranges` | `FileFacts.parse_incomplete` | File node payload flag |
| complexity, fingerprint, routes, HTTP, test roles, variants, args | dropped | none |

The upstream per-file parse timeout makes output depend on machine speed. That breaks AC-2. The port has no timeout. It skips a file larger than 1 MiB and emits only its File node with `label:"skipped:size"` (see gap G12).

**Usage facts.** Upstream sets the kind `CBM_USAGE_CALL_REFERENCE` only in its language-server pass, which v1 drops. So the port keeps each candidate call-reference site as a `Usage` fact and drops the plain value reads. A `Usage` fact always gives a USAGE edge to its name. The resolver proves no usage.

**Upstream language-server pass not ported.** Upstream `cbm.c:3946-3967` runs `cbm_run_py_lsp` and `cbm_run_ts_lsp` after extraction. These passes add `py_builtins` pseudo-definitions, synthetic calls, and `resolved_calls`. v1 does not port them (spec non-goal: language servers, type inference). A definition whose file is a pseudo-file never becomes a node.

**Dropped upstream environment and global reads.** `PORTING.md` lists each one. The port reads no environment variable. The list: `CBM_WALK_MAX_NODES` (`cbm.c:617`), the quarantine file `CBM_INDEX_QUARANTINE_FILE` (`cbm.c:1299`, check at `cbm.c:3650`), the crash marker `CBM_INDEX_MARKER_FILE` (`cbm.c:1262`), the test seam `CBM_TEST_WALK_BUDGET_NODES` (`extract_unified.c:2666`), and the cross-file `return_type_table` (`extract_unified.c:805`).

**LangSpec as Rust data.** Each row is a `static`:

```rust
pub struct LangSpec {
    pub name: &'static str,
    pub extensions: &'static [&'static str],
    pub grammar: Option<fn() -> tree_sitter::Language>,
    pub function_node_types: &'static [&'static str],
    pub class_node_types: &'static [&'static str],
    pub field_node_types: &'static [&'static str],
    pub module_node_types: &'static [&'static str],
    pub call_node_types: &'static [&'static str],
    pub import_node_types: &'static [&'static str],
    pub import_from_types: &'static [&'static str],
    pub branching_node_types: &'static [&'static str],
    pub variable_node_types: &'static [&'static str],
    pub assignment_node_types: &'static [&'static str],
    pub throw_node_types: &'static [&'static str],
    pub throws_clause_field: Option<&'static str>,
    pub decorator_node_types: &'static [&'static str],
    pub embedded: &'static [EmbeddedLangSpec],
    pub hooks: &'static LangHooks,
    pub resolver: Option<&'static dyn Resolver>,
    pub version: u32,
}
pub struct LangHooks {
    pub def: Option<fn(&mut DefCtx, Node) -> Flow>,
    pub call: Option<fn(&mut CallCtx, Node) -> Flow>,
    pub import: Option<fn(&mut ImportCtx, Node) -> Flow>,
    pub qn: Option<fn(&QnCtx, Node) -> Option<String>>,
}
```

The sketch shows four `LangHooks` fields. The code has more. Each field holds one upstream `case CBM_LANG_*` group: `class_body`, `vars`, `callee`, `call_dispatch`, `qn_outer`, `params`, `usage_site`, `exported`, `keywords`, `resolvable_builtins`, `bases`, `namespace_kinds`, `namespace_def`, `descend_func`, and `node_calls`. `gg-extract/PORTING.md` lists them with the upstream citations.

The port copies all upstream rows as data (165 rows). Rows without a linked grammar have `grammar: None`. Such a row is data: it is not a plugin, and its extensions are not indexable.

**Grammars.** Python uses `tree-sitter-python` `=0.25.0`, and TypeScript uses `tree-sitter-typescript` `=0.23.2`. Both parse with the same tables as upstream. The TSX crate is the unpatched ABI 14 grammar. Upstream regenerated its TSX grammar as ABI 15 and applied one patch: a lone `&` in JSX text or in a JSX string is plain text. So a lone `&` in JSX can parse differently in v1. The node types are the same. The JavaScript row has hooks and no grammar, because no crate ships the upstream fork. v1 does not index JavaScript files. `env_access_*` fields are not ported, because the graph has no env node in v1. The upstream `switch (lang)` branches become `LangHooks` functions. v1 ports the TypeScript, TSX, and Python branches. Other branches follow in later changes. The resolver of a language sits beside its row in the `resolver` field. Discarded alternative: a second `linkme` slice of resolvers keyed by plugin name. It adds a lookup that can miss, for no gain.

**Extension contract (AC-3).**

```rust
pub trait LanguagePlugin: Sync {
    fn name(&self) -> &'static str;
    fn extensions(&self) -> &'static [&'static str];
    fn version(&self) -> u32;
    fn extract(&self, path: &str, src: &[u8], qn: &QnCtx) -> Result<FileFacts, ExtractError>;
    fn resolver(&self) -> Option<&'static dyn Resolver> { None }
}
#[linkme::distributed_slice] pub static PLUGINS: [&'static dyn LanguagePlugin];
```

All items above live in `gg-extract`. A generic `TablePlugin(&'static LangSpec)` implements the trait for every linked row. A new language adds a module with `#[distributed_slice(PLUGINS)] static P: &dyn LanguagePlugin = &MyPlugin;`. The engine reads only `PLUGINS`. A registry test fails if two plugins claim one extension. Discarded alternatives: an explicit `match` in the engine (breaks AC-3); a `build.rs` scan (more moving parts than `linkme`).

**Parity suite (AC-18).** The inventory holds every TypeScript, TSX, and Python case of the pinned upstream test files. Each case is either ported or marked N/A. A case can be N/A for one of three reasons only:

- (a) The case asserts only dropped fields (D4 table).
- (b) The case depends on the upstream `lsp/` pass (`cbm_run_py_lsp`, `cbm_run_ts_lsp`, `cbm.c:3946-3967`): `py_builtins` pseudo-definitions, synthetic calls, or `resolved_calls`.
- (c) The case tests C memory or IO internals, or an environment test seam.

The parity runs call the port with the project prefix `t` through `QnCtx`. So the G8 prefix drop does not rewrite upstream expectations. The test checks: inventory count = ported count + N/A count, and each N/A row names its reason letter.

### D5. Resolver and the read-set

```rust
pub trait Resolver: Sync {
    fn name(&self) -> &'static str;
    fn version(&self) -> u32;
    fn manifests(&self) -> &'static [&'static str];
    fn resolve(&self, file: &FileFacts, view: &mut dyn ModuleView) -> Resolution;
}
pub trait ModuleView {
    fn facts(&mut self, path: &str) -> Option<Arc<FileFacts>>; // records the probe
    fn manifest(&mut self, path: &str) -> Option<Arc<[u8]>>;  // records the probe
}
```

Slice 5 changes two shapes. `ModuleView::facts` returns `Option<Arc<FileFacts>>`, because the resolver keeps a target's facts while it probes again. `Resolution` holds parallel vectors: `calls[i]`, `imports[i]`, and `bases[d][b]` are each an `Option<Resolved>` for the fact with the same index. `Resolved { key, label }` holds the key of the target and the upstream label of its definition. `graph::build` owns the edges: it finds the enclosing node (D2), picks the edge kind, and hashes the key. The label types a base edge: the label `Interface` gives IMPLEMENTS, and any other label gives INHERITS. A `None` keeps the name target. Discarded alternative: the resolver returns whole edges. Then the enclosing-node rule has two owners.

`graph::build` gives each resolver a `ModuleView` that records every probed path, present or absent. The recorded set is the dep set of the file. The resolver cannot forget a dependency, because the view records it, not the resolver. This is the build-system "read-set" pattern. The model mutant M6 shows that a view which records only probes that found a file breaks `FoldEqualsIndex`.

- A name gives a target only when its binding chain ends at one `NodeKey` (D6). The chain goes through the lexical scopes of the call site, then the module scope, then one member step for each further dotted segment. A call proves a Function, a Method, or a Class (a constructor call). A call with `callee_is_locally_bound` is never proven. An import proves the Module of the imported file. A base proves a Class.
- Python: absolute imports search the repository root, then each root that `pyproject.toml` declares (`where`, `package-dir`, poetry `from`). A line scan reads `pyproject.toml`. It is not a TOML parser. Relative imports resolve against the importer directory. Candidate order follows CPython: the package `m/__init__.py` before the module `m.py`, then a namespace package `m/`. The module scope comes from the namespace facts: the last binding wins, and a shadowing assignment leaves the name unproven. With no binding, star imports apply, last first, limited by `__all__` when the target sets it. An UNKNOWN fact binds no name, and a binding before it stays valid. Re-exports follow `from x import y` chains and `__all__`. A call name that has one target gives `CALLS`. All other calls give `USAGE`.
- TypeScript/TSX: the resolver strips a `.js`, `.jsx`, `.mjs`, or `.cjs` suffix, then tries `x.ts`, `x.tsx`, `x.d.ts`, `x/index.ts`, `x/index.tsx`, and `x/index.d.ts` in that order. `tsconfig.json` `baseUrl` and `paths` apply. `paths` resolve against `baseUrl` when it is set, and else against the directory of the config that declares them. The resolver tries every substitution of a pattern in order. Named, default, and namespace imports bind names. `export { f } from './c'` chains are followed. An uppercase JSX tag is a call fact. It gives `CALLS` only when the tag name resolves to one definition. Otherwise it gives `USAGE`.
- `tsconfig.json` is JSONC (JSON with comments and trailing commas). The resolver parses JSONC. An invalid manifest is the empty manifest, deterministically. The probe stays recorded, so a fix to the manifest re-resolves the files. The resolver follows `extends` through `ModuleView::manifest`, so each file in the `extends` chain is a recorded probe.
- A member call on an unknown receiver gives `USAGE` with the full callee text.
- The cache of `FileFacts` lives for one `build` call only. There is no state across runs.

### D6. Edge target identity (AC-5)

The resolver returns a `NodeKey` (`Resolved::key`). The resolver gets the target `FileFacts` from the `ModuleView` at the same commit and builds the key with the `gg-extract` key functions. `graph::build` hashes the key into a `NodeId`. The resolver never computes an id. The id depends only on `(kind, file, qn, sig)` at that commit. So a full index and an incremental build give the same id for the same tree.

An edge from file A to a node in file B is in partition A. Partition A lists B in its dep set. Any change to B puts A in the affected set (D7). So no edge can point at a node that the fold removed. The TLA+ invariant `FoldEqualsIndex` checks this argument on an abstraction with content-dependent probes.

### D7. Dependent re-resolution (AC-16)

`graph::affected` owns this rule. `sync` and `watch` call it. For a delta from tagged base commit `b` to commit `s`:

1. `repo` gives the fold of `tag(b)`: nodes, edges, deps, and the base fingerprint (D14 cache).
2. `repo` lists changed paths with `git -c diff.renames=true -c diff.renameLimit=1000 diff --name-status -M50% -z <b> <s>`. Renames count as a delete and an add. The pinned flags make rename detection independent of user config.
3. If the base fingerprint differs from the current fingerprint, `Affected` = all files. Stop here.
4. `Affected = Changed ∪ {f | (f, p) ∈ deps(fold), p ∈ Changed} ∪ {all ancestor folders of added or deleted paths}`.
5. If a manifest in `Changed` belongs to a resolver, every file of that language joins `Affected`.
6. For each affected path present at `s`, `graph::build` extracts, resolves, and builds the new partition.
7. `graph::diff` compares the old partitions (from the fold) with the new partitions and emits the delta.

`Changed` is not filtered by extension. A probe can name a path with no plugin extension, for example a manifest or an extension-less import target.

Correctness argument: a partition is a function of its own bytes, the bytes of its dep set, and the fingerprint. If none changed, the partition did not change. Induction over the chain gives `Fold(tag(s)) = Index(tree(s))`. Mutant M1 in the model shows that without step 4 the invariants fail. Mutant M7 shows that without step 3 an engine upgrade breaks `FoldEqualsIndex`.

**Before-image from the fold, not from parent blobs.** The spec data flow re-extracts parent blobs. The fold is needed anyway for step 4. The fold is also exact for the stored chain: a delta made against it can never remove a record that the chain does not hold. This also holds after an extractor upgrade. See gap G5.

**Cost bound.** Fold cost is O(R), R = records along the chain, once per process (D14). Extraction cost is O(|Affected|) files. Dep lookup is O(D) to build a reverse map, D = deps in the fold. A widely imported file makes all importers affected. That is the correct minimum, not an overhead. An engine upgrade costs one full extraction per worktree chain. The upgrade path for long chains is the reserved snapshot record (D3).

Discarded alternatives: (a) full re-resolve of the repository per commit, O(repository) per hook, which breaks the 2-second budget; (b) a reverse import index file in the graph repository, which is a snapshot that the spec forbids in v1; (c) dependents from IMPORTS edges only, which misses absent-path probes (a new `b.py` must re-resolve `a.py`) and re-export chains.

### D8. Graph repository layout and writes

- Layout: `deltas/<source-sha>.jsonl`. The tree of a graph commit is the tree of its parent plus one file. `repo` writes it with plumbing: `hash-object -w`, `mktree`, `commit-tree -p <parent>`. The tree entries come from the parent tree listing and the new blob. The index file and the graph working tree are not involved. So `deltas/WORKING.jsonl` (AC-9) cannot enter a commit, and it stays untracked. The AC-9 test checks that a graph commit made while the file exists lists only `deltas/<sha>.jsonl` entries.
- Graph commits are deterministic and machine-independent (E2). `repo` sets `GIT_AUTHOR_NAME`, `GIT_AUTHOR_EMAIL`, `GIT_COMMITTER_NAME`, and `GIT_COMMITTER_EMAIL` to `giraph` and `giraph@invalid`. Both dates are the committer date and offset of the source commit. The message is `src <sha>\n`. `repo` runs `commit-tree --no-gpg-sign` with `-c i18n.commitEncoding=UTF-8`. Delta paths are repository-relative with `/` separators, as git stores them. So the same source sha, engine fingerprint, and parent graph commit give the same graph commit id on every machine. A rerun after a crash writes the same object id.
- Notes commits are not deterministic. `repo` pins the same identity for the notes ref, but it keeps the wall-clock dates. So the notes commit ids differ between machines. No reader depends on a notes commit id, because a note is a mirror of a tag (D11) and `fetch` rewrites notes from local tags (D17). Graph commits are not affected.
- Fold reads the delta of each link of a chain from the tree of the chain tip, by name `deltas/<sha>.jsonl`, with `<sha>` from the commit message (one `ls-tree`). The tip tree is used only after a check proves it truthful for every link (Codex B5). The induction base is a commit that a local tag reaches: `write_commit` built it as the parent tree plus one entry, or `fetch` checked it before adoption. The step is every other link: `git log --raw <tip> --not --glob=refs/tags/src/*` must show exactly one change against its git parent, the add of `deltas/<its sha>.jsonl`. So no link rewrites an inherited blob, and the tip tree holds the blob that each link committed. A hook folds a local tag, so its check is one empty `git log`. Discarded alternative: read `<commit>:deltas/<sha>.jsonl` per link. That is a linear tree search per link, so the chain read is O(n²) for every reader (1,146 ms for 10,000 commits). The check costs one tree diff per unchecked link only, and only at fetch.
- Tag write: `git update-ref refs/tags/src/<sha> <graph-commit> ""`. The empty old value makes the update create-only. A second writer fails and keeps the first value. `create_tag` returns `TagExists { existing }` when the tag holds another commit, and success when it holds the same commit. `sync` accepts an existing tag `src/<s>` only when the subject of its commit is `src <s>`, or `src <b>` where `b` is an ancestor of `s` (empty-delta alias, AC-11). `sync` applies this rule to a tag that exists before `ensure_tag` and to `TagExists`. `fetch` applies the same rule to a remote tag. Any other tag is a conflict. The tag keeps its value, the run fails, and the hook writes the conflict to `hook.log` in the state directory (D16). `sync` also applies the rule to every tag that it reads as a base or as a target for a graph `HEAD` move (finding F7). A tag that fails the rule is never a base, and it never moves a graph `HEAD`. One function (`sync::tag_mismatch`) holds the rule for all of these readers.
- Note write: the note body is exactly `<graph-commit>\nsource <sha>\n`. `repo` writes it with `git notes --ref codegraph add -f -F - <sha>` and the body on stdin. `git notes add -F -` applies stripspace to the body. The two-line body has no blank line, no trailing space, and one final newline, so stripspace keeps the bytes. Two `-m` flags put a blank line between the lines, so `repo` does not use them. `repo` reads the note first and skips the write when the bytes are equal.
- Graph `HEAD` of a graph worktree: `git -c core.hooksPath=<empty dir> checkout -f -q --detach <graph-commit>`. `repo` skips the checkout when `HEAD` already names that commit. The untracked `WORKING.jsonl` survives the checkout. If the graph worktree of a linked source worktree does not exist, `sync` creates it with the `repo` primitive instead (D16).
- After a write, the caller runs `git gc --auto` in the graph repository after it releases the lock. `gc` is housekeeping. `repo` logs a `gc` failure and ignores it, so it never fails a command.
- `repo` validates each sha as 40 lowercase hex before it builds a path. This stops path injection through ref names.
- `repo` removes every environment variable whose name starts with `GIT_` before it runs any git child process. Then it sets `GIT_NO_LAZY_FETCH=1`, so a partial clone never fetches a missing object from a promisor remote during a hook. It also sets `GIT_NO_REPLACE_OBJECTS=1`, so a local `refs/replace/*` never changes the tree or the date of a source commit, and graph commit ids stay machine-independent (E2). A two-clone test with a replace ref checks it. Then it passes `-C <dir>` explicitly. One function (`repo::git`) builds every git child process. Git sets these variables in hooks. Without the scrub, graph commands change the source repository. The scrub also removes `GIT_CONFIG_GLOBAL` and `GIT_CONFIG_NOSYSTEM`, so a user cannot isolate the git config of graph commands with them. Accepted trade-off. Discarded alternative: a list of the variables to remove, which can miss a variable that a later git version adds.

**Mutation boundary.** The graph-repository mutation primitives are crate-private: graph commit, tag, note, graph `HEAD`, graph worktree create and remove, and the push and fetch ref writes. Outside callers use the command APIs (`init`, `sync`, `backfill`, `watch`, `sync::share`), which keep the write order of D10 and take the lock. Tests reach the primitives through `repo::seams`, which exists only with the cargo feature `test-seams`. `compile_fail` doctests check the boundary.

**Repository marker.** `init` writes `giraph.role=graph` and `giraph.sourceRoot=<sha>` into the graph repository config. `<sha>` is the root commit of the first-parent chain of the source `HEAD` at init. `init` also writes `giraph.graphRepo=<absolute path>` into the source common config. Every command reads the graph path from that key with `git config --file <common dir>/config --get`. So a per-worktree config cannot change the graph path. Every command refuses a graph path that has no marker, a path inside the source worktree or source common directory, and a `sourceRoot` that is not a commit of the source repository.

**Git version.** giraph needs git 2.31 or later, because `git rev-parse --path-format=absolute` starts in that version (D16).

Discarded alternative: `git2` or `gix` in-process. Shelling out keeps exact git semantics and user config. `cat-file --batch` keeps blob reads to one process. Revisit if the measured budget fails.

### D9. Rename lineage (AC-10)

`graph::diff` pairs a removed node and an added node in two cases. Case 1: git reports a rename of their file, and the nodes have equal (qn suffix after the module path, kind, sig). A File node and a Module node have the empty suffix, so each renamed file gives one File pair and one Module pair. Case 2: the nodes are definitions (not File, Module, or Folder), they were not paired in case 1, and their (kind, `body_hash`) values are equal and unique among the removed and added nodes of the delta. The watcher passes no renames (D12), so it pairs by case 2 only. If a key matches more than one candidate on either side, `graph::diff` skips the pairing for that key. Each pair gets one `RENAMED_FROM` edge from the new id to the old id. `body_hash` is the blake3 hash of the body node bytes. The body excludes the name, so a renamed function with the same body pairs. `graph::diff` walks candidates in sorted key order (D2 order rule).

### D10. Hook handler, ordering, and failure policy

All hooks run `giraph hook <name> "$@"`. `post-rewrite` passes stdin.

**Supervisor.** The `giraph hook` process that git starts runs no git. It starts `giraph hook --worker <name> "$@"` as a child in a new process group, with stdin inherited. Every git child of the worker inherits that group. `supervise::run` waits up to the hard deadline: `GIRAPH_DEADLINE_SECS` (whole seconds), 20 s by default. At the deadline it ends the whole group and reaps the worker, but never inside a write section (see below). The kernel then releases the graph lock, because only the worker holds the lock file descriptor (`O_CLOEXEC`, so no git child inherits it). The supervisor appends one line to `hook.log` in the state directory (D16), prints one stderr line, and exits 0. The supervisor finds the state directory without git: it reads `<cwd>/.git`. A worker that dies by itself (an abort, a stack overflow, an injected crash) is reported the same way. The deadline is an environment variable, because the supervisor must not run git to read a config key. A deadline kill is a crash at any step, so the crash table below covers it.

**Worker group lifetime (revision 5, Codex M1 and M2).** `supervise::Group` owns the worker process group. Its `Drop` ends the group on every exit path of the supervisor: the deadline, a cancel request, an error, an early return, and a panic. The supervisor ends a group in three steps. It sends SIGTERM to the group, so git removes its own lock files. It waits up to the grace period of 2 s for the worker to exit. Then it sends SIGKILL to the group and reaps the worker. The supervisor reaps the worker last, so the group id stays reserved until the SIGKILL. The hook supervisor turns SIGINT, SIGTERM, and SIGHUP into the cancel flag, so a signal ends the worker group before the supervisor exits. SIGKILL cannot be caught, so each worker also watches its supervisor. The supervisor passes its pid in `GIRAPH_SUPERVISOR_PID`. A worker thread compares `getppid()` with that pid every 100 ms. When they differ, the worker sends SIGKILL to its own group at once (revision 6, Codex B4). No grace period applies there, because no process waits for a graceful end. The SIGTERM, grace, SIGKILL sequence is only in the supervisor. macOS has no `PR_SET_PDEATHSIG`, so the worker polls. Discarded alternative: a pipe whose EOF tells the worker that the supervisor died. It needs a second inherited file descriptor and gives the same result.

**Write sections and git lock files (revision 6, Codex B3).** giraph never removes a git `*.lock` file. A kill of a git process that holds a lock file is the only way to leave one, so the supervisor kills a worker only outside a write section. A write section is one git command that takes a git lock file: `update-ref`, `notes add`, `notes remove`, `notes merge`, `checkout`, `worktree add`, `worktree remove`, `worktree prune`, and `gc --auto`. `repo::run_write` is the one runner for these commands. Object writes (`hash-object -w`, `mktree`, `commit-tree`) take no lock file, so they run outside a section.

- Revision 7 (Codex round 4) replaces the worker clock check with a request and grant handshake. The supervisor is the one decision point; the worker reads no clock.
- The supervisor passes two pipes: the write end of the phase pipe in `GIRAPH_PHASE_FD` (worker to supervisor), and the read end of the grant pipe in `GIRAPH_GRANT_FD` (supervisor to worker). The worker marks both fds close-on-exec, so no git child inherits them.
- Before a write section, the worker writes `w` and blocks until it reads one byte from the grant pipe. It starts the git command only on `g`. On `n` or EOF, it starts no git command and returns an error (the cancel path). After the command, it writes `c`.
- The supervisor reads all bytes every 10 ms. When it reads `w`, it decides in one step. If no cancel is pending and the deadline has not passed, it writes `g` and records the open section. Otherwise it writes `n` and enters the closed state: it drops the grant pipe, so it grants no later request.
- The supervisor reads the cancel flag and the clock in the decision for each `w`, not once per read pass (Codex round 5). After the read pass, it reads the cancel flag again before it decides to end the group. So a cancel that arrives after the request and before the decision gets `n`, and no git command starts. The TLA+ mutant `StaleCancel = TRUE` shows the race of a per-pass sample.
- The supervisor ends the group when no section is open and the deadline has passed, or on a cancel request. It enters the closed state first. It ends the group inside a section only when the section is older than the write deadline: 3 times the deadline, 60 s by default.
- Leader exit (Codex round 5): the supervisor checks the worker with `waitid(WNOWAIT)`, so the worker stays unreaped and the group id stays reserved. Then it reads the phase pipe, so it sees a `c` that the worker sent before its exit. If no section is open, the supervisor ends the whole group and reaps the worker. So no git descendant outlives the worker. If a section is open and the group has a live member, the supervisor waits until the group is empty or the section passes the write deadline. A worker that crashes inside a section can leave its git command running; D10 lets that command end. `Group` has no other path that reaps the worker, so its `Drop` always ends the group, except after `release`.
- Linux limit: `kill(-pgid, 0)` succeeds for a group that holds only the zombie worker. On Linux, the supervisor then waits for the write deadline after a crash inside a section. macOS returns `EPERM` for that group, so the wait there ends when the git command ends.
- Safety argument: the worker starts a lock-taking git command only after `g`. The supervisor writes `g` and records the section in the same step, and it keeps the section until it reads `c`. So no kill before the write deadline hits a running lock-taking git command. A request that the supervisor has not read when it ends the group gets no `g`.
- Discarded alternative (revision 6): the worker sent `w`, then read the clock itself. The supervisor could read the pipe, then see the deadline pass, and kill without a new read. A `w` sent between the read and the kill started git, and the kill could leave a git lock file. The TLA+ (Temporal Logic of Actions) mutant `SelfCheck = TRUE` in `supervise.tla` shows this race.

A git write that meets a lock file fails. `repo` reads the git message `Unable to create '<path>': File exists` and returns `Error::Locked`. The hook logs one line with the path and the command `rm '<path>'`, and exits 0. The watcher logs the same line and retries on its timer. The user removes the file. A lock file that a write-deadline kill leaves stays until then. Discarded alternative (revision 5): remove lock files older than the deadline plus the grace period under the graph lock. It depends on the assumption that no other process holds such a file for that long, and it can delete the lock of a live git process. The worker also kills, then reaps, a persistent `cat-file --batch` on drop, so a drop never waits for a stalled reader.

The worker runs `sync::run(targets)`, with these steps:

1. Get the graph lock: `flock` on `<graph-repo>/.git/giraph.lock`, wait up to 5 seconds. On timeout, log and exit 0. All graph worktrees share this lock (E1).
2. Delete the `WORKING.jsonl` of the current graph worktree if its header `base_source_sha` is not the source `HEAD` (finding F1). This is the first step under the lock, before any slow or crash-prone step.
3. Remove the graph worktrees whose source worktree is gone (D16). This step is best effort. An entry that fails is logged and skipped, so it never stops the run.
4. For each target in order: `ensure_tag(t)`, then repair the note of `t`.
5. Read the source `HEAD` again. Delete a stale `WORKING.jsonl` again (finding F6). Move the graph `HEAD` of the current graph worktree to the tag target of the source `HEAD`, if that tag exists and passes the acceptance rule (D8, finding F7). A tag that fails the rule counts as no tag here. The run prints one line and does not move the graph `HEAD`. This move creates the graph worktree when it is missing (D16).
6. Release the lock. Run `git gc --auto` in the graph repository. Exit 0.

| Hook | Targets |
|---|---|
| `post-commit` | `HEAD` |
| `post-merge <squash>` | `HEAD`; none if squash is 1 |
| `post-rewrite <amend\|rebase>` | the new shas from stdin, in input order |
| `post-checkout <prev> <new> <flag>` | `<new>` if flag is 1; none if flag is 0; see E3 gate |

**E3 gate: bisect and rebase checkouts.** A worktree is in a bisect when `git rev-parse --git-path BISECT_LOG` exists. It is in a rebase when `--git-path rebase-merge` or `--git-path rebase-apply` exists. In these states `post-checkout` computes nothing. It moves the graph `HEAD` only if `refs/tags/src/<new>` exists and passes the acceptance rule (D8), and otherwise skips. The same gate applies to the `HEAD` repair of step 5 and to the watcher repair (D12), so a bisect step never starts a computation. `post-commit` and `post-rewrite` during a rebase are not gated, because they make real commits. The first invocation after the bisect or rebase ends repairs the graph `HEAD`.

`ensure_tag(s)`: if the tag exists, return. Otherwise find the nearest tagged commit `b` on the first-parent chain of `s` (`git rev-list --first-parent`) whose tag passes the acceptance rule (D8). The walk skips a tag that fails the rule and continues to the next tagged ancestor (finding F7). If no such commit exists, write a root delta. Discarded alternative: fail the run at the first failing tag. That blocks every descendant of the commit with the foreign tag. Otherwise compute the delta (D7). An empty delta with the current fingerprint tags `s` to `tag(b)` (AC-11). A non-empty delta, or an empty delta after an engine change (D3), writes a graph commit, then the tag.

**Failure policy.** The worker catches all errors and panics (`catch_unwind`), writes them to `hook.log` in the state directory, prints one line `giraph: <hook> failed, see <path of hook.log>` to stderr, and exits 0. The supervisor reports a worker that the deadline killed or that died, and it exits 0. Git ignores the exit status of `post-commit`, `post-merge`, and `post-rewrite`. Git returns the exit status of `post-checkout` as the status of `git checkout`, so exit 0 is required there. The hook line keeps `|| true` (D13) for a supervisor that cannot start. The hooks never start the watcher.

`giraph hook` is a silent no-op with exit 0 when the source repository has no `giraph.graphRepo` key or the graph repository has no marker. A hook line copied into another repository then does nothing.

**Crash between steps.** The write order is object, tag, note, graph `HEAD`. The tag is the commit point.

| Crash after | State | Repair |
|---|---|---|
| graph object write | unreferenced object | rerun writes the same object id, then tags |
| tag write | tag without note; graph `HEAD` stale | next invocation: note repair and `HEAD` move |
| note write | graph `HEAD` stale | next invocation moves `HEAD` |
| WORKING delete | none | none |
| deadline kill | no git lock file: the kill never happens inside a write section | same as the crash at that step |
| write-deadline kill while git holds a lock file (tag, notes ref, checkout) | lock file left | every later write that needs it fails and logs `rm '<path>'`; after the user removes it, the next invocation repairs (`tests/lifecycle.rs`) |

A crash drops the hook event, because git does not retry hooks. The next invocation of any giraph process repairs the source `HEAD` (finding F4). A `HEAD` move with no hook (`git reset --hard`, `git update-ref`) is the same case (finding F5). A missed commit that is not `HEAD` stays untagged until a later checkout, a backfill, or a child commit. A child commit makes one delta from the nearest tagged ancestor, which skips the untagged commit.

**Idempotency.** A rerun for a tagged commit only repairs the note and moves the graph `HEAD`. `git commit --amend` runs `post-commit` and `post-rewrite` for the same new sha. The second run is a no-op. Rebase may run `post-commit` per picked commit through the sequencer. `post-rewrite` then finds the tags and only repairs notes.

**Concurrency.** The graph lock serializes hook runs from parallel git commands in all worktrees, the watcher writes, and `push`/`fetch`. The kernel releases a `flock` when the process ends, so a crash or a deadline kill leaves no stale lock. A supervised run holds the lock for at most the deadline plus one write deadline plus the grace period of 2 s. `fetch` holds it for at most one section at a time, and a section runs at most 2 + 3 × 64 = 194 git calls (D17). The watcher computes without the lock and validates under it (D12). `backfill` releases the lock between targets (D14).

### D11. Why the tag is truth and the note is a mirror

A tag lives in the graph repository with the graph commits. One create-only `update-ref` makes it, so it is atomic and immutable. A note lives in the source repository. Git itself rewrites notes: with `notes.rewriteRef` set, `git commit --amend` and `git rebase` copy the old note onto the new commit. That copied note names the old graph revision. A note therefore cannot be the truth.

Design (finding F3): line 2 of the note is `source <sha>`. A reader accepts a note only if that sha is the annotated commit. Each hook run repairs the notes of its targets. `giraph install` does not set `notes.rewriteRef`. On rewrite, each new sha gets its own tag (AC-6). Old tags stay, because history can still reach the old commits through the reflog and other branches.

Notes from another machine never enter `refs/notes/codegraph` directly. `giraph fetch` regenerates each note from the local tag (D17). Mutant M9 shows that a plain refspec into `refs/notes/codegraph` breaks `NoteMirrorsTag`. That refspec is unsupported.

### D12. Watcher

- `notify` watches the source working tree, `git rev-parse --git-path HEAD`, the ref file of the current branch (`--git-path refs/heads/<branch>`), and `--git-path packed-refs`. `--git-path` resolves the per-worktree and the common paths of a linked worktree, where `.git` is a file (E1). A debounce of 200 ms groups events. The wait ends 1 s after the first pending event, so constant events cannot delay a cycle without end.
- The daemon process runs no cycle and never holds the graph lock. Each cycle is a `giraph watch --cycle` child under `supervise::run`, with the deadline of D10. A cycle that passes the deadline is killed with all its git children, which frees the lock; the daemon logs one line and sets the retry timer. `watch --stop` cancels a running cycle the same way. Exit status 0 means done, 3 means `HEAD` moved (run again), and any other status is a failed cycle.
- Each cycle: (1) `sync::run` with no targets under the lock. Its `HEAD` repair (finding F4, with the E3 gate) covers `HEAD`. (2) Read the source `HEAD` sha `h0` and `tag(h0)`. A `tag(h0)` that fails the acceptance rule (D8, finding F7) counts as no tag. The cycle logs it and the watcher stays idle until the next file event, because the conflict is permanent. (3) Without the lock: list dirty and untracked files with `git --no-optional-locks status --porcelain=v2 -z --untracked-files=all --ignore-submodules=all` (respects `.gitignore`; the flag overrides `status.showUntrackedFiles`; `--no-optional-locks` stops the index refresh write that races with the user). Build an overlay `TreeView` (disk bytes for dirty paths, `h0` blobs for all other paths). Call `graph::affected` and `graph::build` against the fold of `tag(h0)`. (4) Get the lock. Read `HEAD` again. If it is not `h0`, discard and run a new cycle (finding F2). Otherwise write `deltas/WORKING.jsonl.tmp` and rename it to `deltas/WORKING.jsonl` in the same directory. Delete `deltas/WORKING.jsonl` if the delta has no records. Release the lock.
- A failed or skipped cycle sets a retry timer. Failure causes are a lock timeout, a sync error, and an untagged `HEAD` under the E3 gate. The timer starts at 5 s and doubles after each failure up to 60 s. A successful cycle resets it. So the repair of finding F5 happens with no file event.
- The overlay `TreeView` reports no renames. So the lineage of a `WORKING.jsonl` pairs by body hash only (D9 case 2).
- The overlay `TreeView` follows the tree domain of D15. It uses `symlink_metadata` and skips symbolic links on disk.
- After a full commit, the `HEAD` change starts a cycle, the working tree equals `HEAD`, and the watcher deletes nothing new. So AC-9 holds. After a partial commit, the watcher writes the remaining changes, which is the correct delta.
- **Location (AC-9).** The file is `<graph worktree>/deltas/WORKING.jsonl`. `repo::working` owns the path, the atomic write, and the delete. `git -C <graph worktree> status` shows it as untracked.
- **Reader rule.** A reader accepts `WORKING.jsonl` only when its header `base_source_sha` is the source `HEAD` of that worktree and a live watcher holds the instance lock of that worktree. A `WORKING.jsonl` without a live watcher can be stale (for example after `kill -9` and later edits).
- **Lifecycle (revisions 5 and 6, Codex B1, B2).** The daemon owns its stop channel. No code path sends a signal to a pid that it read from a file. The runtime files are in the state directory (D16). The exclusive `flock` on `watch.lock` is the single-instance guard. No code path deletes `watch.lock`, so two processes can never lock two different files of that name. The file holds the pid of the holder as text, for messages only. The daemon starts in this order: instance lock, signal handlers (SIGINT, SIGTERM, SIGHUP set the cancel flag), cleanup guard, stop socket `watch.sock`, readiness report. The daemon removes an old socket file before it binds, because it holds the lock. Only this user can reach the socket, because the state directory has mode 0700. Both sides change to the state directory and use the relative socket path, so a long path cannot pass the `sun_path` limit.
- `watch -d` spawns `giraph watch --child` with `setsid` and passes the write end of a pipe in `GIRAPH_READY_FD`. Only `--child` reads that variable, and only when the fd is an open pipe (`fstat`). The child writes `ready` after it binds the socket, or `error <reason>` (for example "a watcher is already running (pid N)"). `watch -d` waits up to 5 seconds. On a timeout it ends the whole process group of the child with SIGTERM, the grace period, and SIGKILL. Discarded alternative: `fork` in a multithreaded process, which is unsafe.
- `--stop`: open `watch.lock` (create it when it is missing) and try a non-blocking lock first. If the lock succeeds, no watcher runs: with the lock held, remove the stale socket file and the `WORKING.jsonl` of the worktree. A failed delete is an error (Codex m2), also when no watcher ever ran. If the lock is held, connect to the socket. A watcher that is still starting has no socket yet, so `--stop` retries for up to 5 seconds and checks the lock between tries. Both sides check that the peer process runs as the same user (`getpeereid`, `SO_PEERCRED`). `--stop` sends `stop`. The daemon cancels a running cycle, deletes `WORKING.jsonl` under the graph lock, replies `ok` or `error <reason>`, removes the socket, and exits. The kernel releases the instance lock. `--stop` then waits up to 5 seconds for the lock to become free.
- **Cleanup failure (Codex m2).** If the reply is not `ok`, `--stop` deletes `WORKING.jsonl` itself under the graph lock after the daemon exits. If that also fails, `--stop` prints the error and exits non-zero.
- Each source worktree has its own state directory, instance lock, and watcher (E1).

### D13. Init, install, index, backfill

- `init [--graph-repo <path>]`: resolve the graph path once. The order is `--graph-repo`, the existing `giraph.graphRepo` key, the `.giraph.toml` key `graph_repo`, and the default of D16. `init` prints the graph path and its source. `.giraph.toml` is repository content, so `init` does not trust it. `init` refuses a `graph_repo` value that is absolute or that resolves outside the parent directory of the source top. The user then passes `--graph-repo <path>` explicitly. Create the graph repository (`git init`, `core.hooksPath` to an empty directory), write the marker (D8), write the root delta for `HEAD`, tag, note, then run `install`. `init` writes no exclude line, because no runtime file is in the worktree (D16). The graph repository has no `tagOpt` setting, because that is not a git config key. Every graph fetch passes `--no-tags` (D17).
- `init` needs a source `HEAD` commit. In a repository with no commit, `init` fails at its first step (`git rev-parse --verify HEAD^{commit}`) with a git error and exit status 1. It writes no file and no config key.
- `install`: for each of the four hooks, in `core.hooksPath` if set, else `<common dir>/hooks`. `install` reads the scope with `git config --show-scope --get core.hooksPath`. It refuses a `global` or `system` scope without `--force`, because that path serves other repositories. If the hook file is absent, write a `#!/bin/sh` script. If the file exists, has a first line `#!` that names `sh`, `bash`, `dash`, or `zsh`, and has no `giraph hook` line, append the line. Refuse any other existing file and print the reason. Never replace an existing file.
- The hook line: `GG='<absolute path of the giraph binary>'; [ -x "$GG" ] || GG=giraph; command -v "$GG" >/dev/null 2>&1 && "$GG" hook <name> "$@" || true`. The absolute path keeps hooks working in GUI clients with a short `PATH`. The `PATH` fallback covers a moved binary.
- An appended `post-rewrite` line gets no stdin if an earlier line of the user hook reads it. Then `sync` gets no targets and repairs only the source `HEAD`. The other rewritten commits stay untagged until a checkout, a backfill, or a child commit. `install` prints a warning for an existing `post-rewrite` file.
- `index`: a pure engine call over a `TreeView` at `rev`. No graph repository access.
- `backfill [--since <rev>]`: first run the `HEAD` repair of `sync::run` (finding F4). Then walk the first-parent chain of `HEAD` from `<rev>` to `HEAD`, oldest first. Without `--since`, the walk starts at the first-parent root. `<rev>` must be on that chain. Stop before the first tagged commit, and call `ensure_tag` for each commit before it. `ensure_tag(<rev>)` writes a root delta, because no ancestor has a tag. `backfill` takes and releases the lock per target, so hooks can run in between. It carries the fold forward in memory (D14).

### D14. Fold cache

`repo` keeps a fold cache for the life of one process. The key is a graph commit id. The value is the folded `Graph` and its fingerprint. A graph commit is immutable, so a cache entry is always valid and never needs invalidation. The cache is not stored on disk, so it is not a database or a snapshot.

- `backfill` and `post-rewrite` with many targets: after the delta for `s`, the cache stores `fold(tag(s)) = apply(fold(tag(b)), delta)`. The next target folds from there with no chain read.
- The watcher folds `tag(h0)` again in each cycle, because each cycle is a supervised child process (D12). Discarded alternative: keep the fold in the daemon and run the cycle in-process. Then a stalled git child holds the lock in the daemon, and only a per-child timeout can free it. Cost: one cold fold per cycle, 434 ms for a chain of 10,000 commits (Measurements), inside the 2 s budget of AC-9.
- A hook process folds the chain once.

Discarded alternative: a persistent fold file in the graph repository. It is a snapshot, which the spec forbids in v1.

### D15. Tree domain

`TreeView` (owned by `graph`) has two methods. `files()` lists indexable files: blobs with mode `100644` or `100755` and a registered extension. `blob(path)` returns the bytes of any regular blob (mode `100644` or `100755`), for example a manifest. Both skip symbolic links (`120000`), gitlinks (`160000`), and trees.

- A path that is not valid UTF-8 is skipped, and the engine writes one log line for it. Identifier text in a file is decoded with `String::from_utf8_lossy`, which is deterministic.
- **Size cap at the read (revision 5, Codex B2).** `blob(path)` returns `Blob::Bytes` for at most 1 MiB, and `Blob::Large(hash)` above it. An implementation must not allocate the full size of a large blob. `read_blob` keeps at most 1 MiB plus one byte in memory and streams the rest into the blake3 hasher. The hash equals the hash of the whole bytes, so the `skipped:size` File node is unchanged and deterministic. A manifest above the cap reads as absent; the probe stays recorded. The git object size comes from the `cat-file` header, which the reader treats as untrusted.
- Folder nodes: a Folder node exists for each ancestor directory of an indexable file. "Parent folders" in D7 means all ancestors of an added or deleted path.
- `Changed` is not filtered by extension (D7).

### D16. Linked worktrees (E1)

Decision: one graph repository per source repository, and one graph worktree per source worktree. Tags, notes, objects, and the lock are shared. Each graph worktree has its own `HEAD` and its own untracked `deltas/WORKING.jsonl`.

- **Location.** `giraph` finds the source common directory with `git rev-parse --path-format=absolute --git-common-dir`. It reads `giraph.graphRepo` from the common config with `git config --file <common dir>/config --get` (D8). It needs git 2.31 or later for `--path-format`. The default graph path at `init` is `<dirname(common dir)>-graph` when the common directory is named `.git`, and `<common dir without .git suffix>-graph` for a bare repository.
- **Mapping.** The main source worktree maps to the main graph worktree (the graph repository itself). A linked source worktree has the git directory `<common dir>/worktrees/<id>` (from `git rev-parse --git-dir`). It maps to the graph worktree `<graph repo>.worktrees/<id>`. The mapping is a pure function of the source git directory.
- **Creation.** `git worktree add` runs `post-checkout` in the new worktree with flag 1. The `HEAD` move of `sync::run` (step 5 of D10) creates a missing graph worktree. `sync` decides to create it, and `repo` runs the primitive with `git -C <graph repo> worktree add -f --detach <path> <commit>`, under the lock, after `ensure_tag(HEAD)`. The flag `-f` reuses the registration of a graph worktree whose directory is gone. Every invocation makes this check, so a worktree made with `--no-checkout` gets its graph worktree on the next invocation. A new or adopted graph worktree starts with no `WORKING.jsonl`.
- **Cleanup.** `git worktree remove` and `git worktree prune` run no hook. So step 3 of `sync::run` removes each graph worktree whose source worktree is gone (`git worktree remove --force`, then `git worktree prune`), under the lock. `repo` lists each graph worktree with the state of its source worktree. `sync` decides which to remove. The step is best effort: a failed entry, for example a directory that is not a graph worktree, is logged and skipped. It does not run `git worktree list`. It reads `<common dir>/worktrees/<id>/gitdir` and `<common dir>/worktrees/<id>/locked` for each graph worktree id. A source worktree is live when the `locked` file exists, or when the path in `gitdir` exists. This is the `prunable` rule of git, read without a process. The graph worktree of the current source worktree stays.
- **Per-worktree paths (revision 6, Codex B1, B2).** The state directory of a source worktree is `<git dir>/giraph`: `.git/giraph` for the main worktree, `.git/worktrees/<id>/giraph` for a linked one. It is the path of `git rev-parse --git-path giraph`. `state::dir` reads it from `<top>/.git` (a directory, or a file with a `gitdir:` line) without a git process, so the hook supervisor can use it. It holds `watch.lock`, `watch.sock`, `watch.log`, and `hook.log`. `state::dir` creates it with mode 0700. It refuses a directory that is a symbolic link, that another user owns, or that others can open. `state::open` opens every file in it with `O_NOFOLLOW`. So no worktree content and no symbolic link can redirect a giraph write, and git never sees the files. The watcher of a worktree watches the paths that `--git-path` gives for that worktree (D12). Events in the git directory start no cycle, so log writes do not either.
- **Isolation.** A hook in worktree W2 reads and writes only the `WORKING.jsonl` and the `HEAD` of the graph worktree of W2. The model property `HookIsolation` checks this with two worktrees.

Discarded alternatives: one graph repository per worktree, which copies all tags and objects and lets two worktrees give one source commit two tags; worktrees unsupported, which breaks common agent workflows.

### D17. Sharing across machines (E2)

Decision: the graph repository has a remote. Each machine writes its local `refs/notes/codegraph` from its own tags (D11). Two explicit commands move data: `giraph push [<remote>]` and `giraph fetch [<remote>]`. `<remote>` defaults to `origin`. The graph remote has the same name in the graph repository. The user adds its URL with `git -C <graph repo> remote add`.

- **Id determinism (AC-20 amended).** D8 makes graph commit ids byte-identical across machines for the same source sha, fingerprint, and parent graph commit. Notes commit ids are not part of this (D8). Two machines with different tag histories can still make different graph commits for one source sha, because the nearest tagged ancestor differs. Both are correct folds (`FoldEqualsIndex`), so the folded graph (sorted nodes, edges, and deps) of one source sha is byte-identical across clones. Fetch adoption converges clones onto one tag history: after a clone adopts the remote tags, a commit that both clones compute gets one graph commit id. The AC-20 tests check both claims with two clones that start at different commits.
- **fetch**: network transfers (steps 1 and 3) and the adoption checks run outside the graph lock, because a full index can take seconds per tag. The adoption writes of step 2, and steps 4 and 5, run under it in locked sections (revisions 5 and 6, Codex M3, M2). The lock is free between sections. Step 6 takes the lock itself. (1) `git -C <graph repo> fetch --prune --no-tags <remote> '+refs/tags/src/*:refs/giraph/remotes/<remote>/src/*'`. `--prune` removes a tracking ref whose remote tag is gone, so a later fetch never adopts a tag that the remote deleted (Codex m1). (2) For each fetched ref with no local tag, run the adoption checks below. Under the lock, adopt each checked ref with a create-only `update-ref` (step 2 writes no note; step 5 writes it). If the local tag exists and differs, also when a hook wrote it after the checks, the local tag wins. The remote tag stays under `refs/giraph/remotes/<remote>/src/<sha>`, and `fetch` prints one line per conflict. (3) Fetch the source notes ref into `refs/notes/remotes/<remote>/codegraph`, if the remote has one. (4) Run `git notes --ref codegraph merge -s ours refs/notes/remotes/<remote>/codegraph`. (5) Reconcile (revision 6, Codex M1): `repo` lists the local tags and each note in the merged ref with its body. `sync::share` takes the union of both sha sets. For a sha with a local tag, it writes the note from the tag (D8 format) when the note is missing or its bytes differ. For a sha with no local tag, it removes the note. After this pass every note names a local tag, and every local tag has its note. So a crash right after an adoption batch, or a note lost for any other reason, is repaired by the next `fetch`. (6) Run the `HEAD` repair of `sync::run`.
- **Adoption checks (user decision "Verify each adopted tag").** (a) The subject of the fetched commit must be `src <sha>`. That source sha must be `<sha>` or an ancestor of it in the source repository (an empty-delta alias names an ancestor, AC-11). (b) The chain read of `GraphRepo::chain` checks each link: the tree check of D8, at most one parent, a header `source_sha` equal to the sha of the link, a `parent_graph_rev` equal to the git parent, and no source sha twice. (c) A full fold decodes every record. The codec rejects an edge whose `from` node is missing where one delta decides it: in a root delta, `from` must be an added node; in a later delta, `from` must not be a node that the delta removes and does not add back. The fold rejects a delta after which an edge starts at an absent node. It checks the added edges and the removed nodes only, so the cost is O(records × log E). (d) The fingerprint of the fold must be the fingerprint of this engine. (e) `FoldEqualsIndex`: the fold must equal `graph::build` over the source `TreeView` at `<sha>`. A failed check rejects the tag, and `fetch` prints one line. So a structurally valid chain with a wrong graph is never adopted. Cost: one full index per adopted tag (see the budget). Upgrade path: fold forward from an adopted parent with `graph::affected`, which needs a proof that the parent was checked.
- **Locked sections (revision 6, Codex M2, M3).** The bound of a section is a count of git calls, not a time. One adoption section takes at most 64 checked tags (`share::BATCH`). It reads the local tags again under the lock (one `for-each-ref`), reports a tag that a hook wrote since the check as a conflict, and creates the other tags in one atomic `update-ref --stdin` transaction of `create` lines: 2 git calls. A tag without its note until step 5 is the D10 state "crash after tag write". One reconcile section takes at most 64 shas: one `for-each-ref`, at most 3 calls per sha (note read: `notes list` and one `cat-file --batch` that reads at most `MAX_NOTE_BYTES`; note write), and one `notes remove`: at most 2 + 3 × 64 = 194 git calls. The merge of step 4 is one section of one call. Each git call is bounded by the size of its input, not by a clock. A hook waits for the lock at most one section; the test `large_fetch_does_not_starve_a_commit_hook` checks this against the 5 s hook lock timeout with 300 tags.
- **Check budget.** One `fetch` checks at most 10,000 remote tags that have no local tag. It reports the rest, and the next `fetch` checks them.
- **Trust model for remote metadata cardinality (accepted residual, user decision, Codex round 5).** The graph remote belongs to the user, and the user trusts it for size. The budgets above bound the bytes of each ref, note, and chain. They do not bound the number of refs or notes that a remote holds. `repo::remote::fetch_tracking` collects all tracking refs in one list. `GraphRepo::notes_in` collects all note names and bodies of a notes ref in memory. A remote with millions of refs or notes can make one `fetch` use much memory and time. This change accepts that risk. A hostile or very large graph remote is out of scope. Upgrade path: stream these lists and stop at a count budget.
- **push (AC-20 amended, user decision)**: four phases, and other machines can act between them (model revision 5): the tag push, the remote snapshot (`ls-remote`), the notes build, and the notes push. Run `fetch` first. Then push `refs/tags/src/*` to the graph remote without `--force`. The push skips each known conflict with a negative refspec `^refs/tags/src/<sha>`. The remote refuses to move an existing tag, so remote tags are also immutable. Then push notes: `push` reads the remote tags (`ls-remote`) and builds one notes commit in the source repository. Its flat tree holds one note per remote tag `src/<s> -> g` whose body `g\nsource s\n` is in the local notes or in the fetched remote notes; the blob is reused. So the commit holds only notes of graph commits that the remote holds after the tag push. A local note for a conflict sha names the local tag and stays home; the remote note of the other machine for that sha survives. A remote note that mirrors no remote tag is dropped. The parent of the notes commit is the fetched remote notes commit (step 3 of `fetch`), and `push` sends it to `refs/notes/codegraph` of the source remote without `--force`. If the remote notes ref moved after the fetch, the remote rejects the non-fast-forward push. `push` then prints the failure and exits non-zero, and the user runs `push` again; the next `fetch` merges the new remote notes. If the tree equals the tree of the parent, `push` skips the notes push. The local notes ref is not changed by `push`; the next `fetch` merges the pushed commit `-s ours`. If another machine pushed tags in between, the tag push fails the same way. Discarded alternative: push the local notes ref. A local note for a conflict sha would name a graph commit that the remote lacks.
- **Tag conflicts** never move a tag. A conflict is only a report. The losing graph commit stays reachable through the tracking ref, so a user can compare the two.
- Discarded alternative: a `pre-push` hook in the source repository that also pushes the graph repository. It adds network time and a second failure mode to every `git push`. A hook must never block git (D10), so it would have to hide the failure. An explicit command reports it. A later change can add an opt-in hook on top of `giraph push`.

## Seams

| Seam | Producer → consumer | State owner | Failure, retry, timeout | Delivery | Concurrency and order | Security boundary | Claim | Verification |
|---|---|---|---|---|---|---|---|---|
| git → hook | git → `hook` supervisor → worker → `sync` | git | hook crash drops the event; no retry; repair on next invocation; hard deadline (default 20 s) kills the worker group outside a write section and frees the lock; a write section past the write deadline (60 s) is killed and can leave a git lock file, which the user removes | at most once | git runs hooks serially per command; parallel commands in all worktrees meet at the graph lock | hook env carries `GIT_*` vars; `repo` removes all of them | git operation never fails or hangs because of giraph | integration test with injected engine error; `post-checkout` exit status; worker crash test; fake `git` that never exits (`tests/liveness.rs`) |
| `sync` → graph repo refs | `sync` → `repo` | graph repo | lock timeout 5 s → log, exit 0 | tag create-only, idempotent | serialized by `flock` | sha validated as 40 hex; marker check | `TagImmutable`, `FoldEqualsIndex`, `ObjectsMatchSource` | TLC; crash-injection tests (env `GIRAPH_CRASH_AT=object\|tag\|note`, live only in builds with the cargo feature `test-seams`, which `cargo test` enables) |
| `sync` → source notes | `sync` → source repo | source repo (git may copy notes) | repair every run; skip when equal | at least once, idempotent | serialized by the lock | note content is checked by readers | `NoteMirrorsTag` | TLC mutant M3; amend test with `notes.rewriteRef` |
| watcher → WORKING | `watch` (supervised cycle) → `repo` | graph worktree of the source worktree | stale result discarded; next cycle; a cycle past the deadline is killed and retried | last writer wins under the lock | compute outside the lock, validate inside | none | `NoStaleWorking`, `WorkingCorrect`, `HookIsolation` | TLC mutant M2; AC-9 test; stalled-cycle test |
| source worktree → graph worktree | `sync` → `repo` | graph repo worktrees | created or removed lazily under the lock | idempotent | serialized by the lock | path from a pure mapping of the source git dir | per-worktree `HEAD` and `WORKING` | TLC `worktrees.cfg`; worktree add/remove test |
| graph remote ↔ graph repo | `repo` (`push`/`fetch`) ↔ remote | each repo owns its tags; the remote notes ref mirrors remote tags | push rejected (tags or notes) → report, exit non-zero; fetch conflict → local wins, report | create-only both ways; notes push without force | checks outside the lock, writes under it; no remote lock | remote content is data; marker, sha checks, tree check, fold invariants, fingerprint, `FoldEqualsIndex` against a full index | `TagImmutable`, `NoteMirrorsTag`, `FoldEqualsIndex` after fetch, `RemoteNoteHeld` | TLC `remote.cfg`, mutants M14, M15, M17; two-clone tests; forged-chain tests |
| watcher stop channel | `watch --stop` → daemon (`watch.sock` in the state directory) | daemon (instance lock holder) | no answer within 5 s → error, nothing signalled; failed cleanup → `--stop` retries it, then exits non-zero | one `stop` line, one reply line | the daemon binds the socket after its handlers; `--stop` retries the connect while the lock is held | peer user checked on both sides; state directory mode 0700, files opened with `O_NOFOLLOW`; no signal to a pid from a file | B1, B2, m2 | `tests/lifecycle.rs` (stop during startup, stale socket and reused pid, locked instance lock with no socket, failed cleanup with and without a watcher, symbolic links refused) |
| extractor → resolver | `gg-extract` → `gg-extract::resolve` | none (pure) | parse errors flag `parse_incomplete` | n/a | single thread per build | untrusted source bytes; 1 MiB cap; tree-sitter only | determinism | AC-2 double run; AC-18 parity |
| resolver → graph | `gg-extract` → `graph` | none (pure) | invalid manifest = empty, probe recorded | n/a | n/a | reads git content only | read-set completeness | AC-16 test; TLC mutant M6; fold vs index property test on random commit sequences |
| `TreeView` → graph | `repo`/`watch` → `graph` | `repo` (blobs) or disk (overlay) | missing blob = absent path | n/a | n/a | regular blobs only; symlinks and gitlinks skipped | tree domain (D15) | unit tests with symlink, gitlink, non-UTF-8 path |

## Model-check findings

Model: `design.tla` with six configs (revision 6 adds the switches `KeepGitLocks` and `UnionReconcile`, both TRUE in every config). Run `sany design.tla`, then `tlc design.tla -config <cfg> -workers auto` for each config. The log of all runs is `design.tlc.log`.

| Config | Scope | Bounds |
|---|---|---|
| `design.cfg` | 1 worktree, no remote | 3 user git operations, 1 edit, 1 hook crash, engine 1 to 2, 1 watcher start or stop action, no foreign tag |
| `remote.cfg` | 1 worktree, remote, safety only (revision 5) | 2 user git operations, no edit, no hook crash, engine 1 to 2, 3 remote actions (remote index, push, fetch, hand-pushed notes; a phased push or fetch counts once), 1 foreign tag that fails the acceptance rule (remote or local), watcher always on |
| `remote-live.cfg` | 1 worktree, remote, all properties with fairness (revision 5) | the bounds of `remote.cfg` with 2 remote actions |
| `push.cfg` | 1 worktree, remote, safety only (revision 5) | the bounds of `remote.cfg` with engine 1 only, and one foreign writer that moves or deletes a remote tag (`edit`) |
| `forge.cfg` | 1 worktree, remote, safety only | the bounds of `remote.cfg`, and the foreign tag can also pass the acceptance rule with a wrong delta (`fold`) or a rewritten ancestor delta (`tree`), or move or delete a remote tag (`edit`) |
| `worktrees.cfg` | 2 worktrees, no remote | 2 user git operations, 1 edit, 1 hook crash, engine 1 only, 1 watcher start or stop action, no foreign tag |

All bounds are model bounds. The results are bounded results, not proofs for all histories. In `design.cfg` and `worktrees.cfg` the one hook crash is a crash or a stall (`HStall`), followed by the deadline kill.

**Result (revision 6):** SANY parses with no error. TLC 2.19 on 18 workers, under `caffeinate`, reports "Model checking completed. No error has been found." for each config that revision 6 affects. `remote.cfg` (now also `ReconcileComplete`): 290,159,942 states generated, 98,109,518 distinct states, depth 33, 9 min 31 s. `remote-live.cfg`: 26,839,889 generated, 9,327,772 distinct, depth 31, 7 min 37 s. `push.cfg`: 35,774,374 generated, 13,261,026 distinct, depth 32, 1 min 14 s. `forge.cfg` at engine 1 only: 79,332,198 generated, 29,659,137 distinct, depth 32, 2 min 32 s. `worktrees.cfg`: 7,795,193 generated, 2,351,341 distinct, depth 25, 2 min 38 s. `design.cfg` (now also `GitLockKept`) ran bounded, at engine 1 only: with 3 user git operations 21,853,829 generated, 7,585,851 distinct, depth 34, 9 min 4 s; with 2 operations 689,530 generated, 238,316 distinct, depth 24, 12 s. The full `design.cfg` (engines 1 to 2) and the full `forge.cfg` were not run again; they took 2 h 44 min and 30 min 31 s for revision 5.

**Result (revision 5):** SANY parses with no error. TLC 2.19 on 18 workers reports "Model checking completed. No error has been found." for each config that revision 5 affects. `remote.cfg`: 280,550,223 states generated, 93,994,357 distinct states, depth 32, 9 min 27 s. `remote-live.cfg`: 26,379,608 states generated, 9,113,116 distinct states, depth 31, 7 min 34 s. `push.cfg`: 35,697,023 states generated, 13,229,030 distinct states, depth 32, 1 min 2 s. `forge.cfg`: 845,596,894 states generated, 294,599,364 distinct states, depth 33, 30 min 31 s; at engine 1 only it takes 2 min 35 s (77,976,013 generated, 29,053,337 distinct, depth 32). `worktrees.cfg` gives the revision 4 counts again (4,261,629 generated, 1,361,143 distinct, depth 25, 1 min 10 s). `design.cfg` was not run again: `MaxRemote = 0` disables every revision 5 action, so its state space is unchanged. Bound change: `remote.cfg` with liveness at 3 remote actions did not finish within 30 min, so revision 5 checks liveness in `remote-live.cfg` at 2 remote actions and safety in `remote.cfg` at 3. The first runs ran outside `caffeinate` and the host throttled them to about half a core; all results above come from runs under `caffeinate`.

**Result (revision 4):** SANY parses with no error. TLC 2.19 on 18 workers reports "Model checking completed. No error has been found." for each config. `design.cfg`: 55,895,104 states generated, 18,824,690 distinct states, depth 35. `worktrees.cfg`: 4,261,629 states generated, 1,361,143 distinct states, depth 25, 2 min 16 s. `remote.cfg`: 20,027,867 states generated, 7,042,724 distinct states, depth 26, 9 min 52 s. `forge.cfg`: 31,539,182 states generated, 11,530,948 distinct states, depth 26, 2 min 35 s. The `design.cfg` run reports 2 h 44 min wall time, but the host slept during the run (average CPU 139 % of 1,800 %); the TLC progress lines show about 30 min of active search. Revision 3 used `remote.cfg` with every foreign writer and liveness; with the two new foreign writers that run passed 2 h with no result, so revision 4 moves them to the safety-only `forge.cfg`. Revision 3 results follow.

**Result (revision 3):** SANY parses with no error. TLC 2.19 on 18 workers reports "Model checking completed. No error has been found." for each config. `design.cfg`: 46,523,009 states generated, 16,438,063 distinct states, depth 35, 15 min 34 s. `worktrees.cfg`: 3,434,349 states generated, 1,154,687 distinct states, depth 25, 53 s. `remote.cfg`: 22,667,664 states generated, 7,422,247 distinct states, depth 26, 5 min 23 s. An extra run of `remote.cfg` with 1 hook crash also reports no error: 87,020,270 states generated, 26,691,286 distinct states, depth 26, 24 min 26 s. Revision 2 used 4 remote actions in `remote.cfg`. Revision 3 adds actions, so it uses 3 remote actions and moves the crash to the extra run.

Revision 5 properties: `RemoteNoteHeld` now excludes a sha whose remote tag a foreign writer moved or deleted (ghost `rtouched`), because nothing locks the remote; run M21 shows that the claim without the exclusion fails at once. `RemoteNoteObj` (invariant): every remote note names a graph commit that the remote holds, also for a moved tag. `RemoteNoteKept` (action property): a push never drops the remote note of an unmoved remote tag.

Checked properties: `FoldEqualsIndex` (for tags that pass the acceptance rule), `TagTargetsExist`, `ObjectsMatchSource` (for objects that no foreign writer made), `NoteMirrorsTag`, `RemoteNoteHeld`, `GraphHeadSynced`, `NoStaleWorking`, `WorkingCorrect`, `BaseIsAncestor`, `NoConflictAdopted`, `NoConflictInUse` (invariants); `TagImmutable`, `HookIsolation`, `GitLockKept`, `ReconcileComplete` (action properties); `EventuallySynced` (liveness, under weak fairness of hook, watcher, and recover steps). `BaseIsAncestor`: the parent of each graph commit names an ancestor of its source sha, so no run uses a conflict tag as a base. `NoConflictAdopted`: a local tag that fails the acceptance rule exists only when a foreign writer put it there; giraph (hook, watcher, fetch) never writes or adopts one. `NoConflictInUse`: a graph `HEAD` and a `WORKING.jsonl` base never rest on a conflict tag. `ObjectsMatchSource` replaces `WorkingNeverCommitted`. The old invariant was true by the structure of the model, so it checked nothing. The new invariant says that every graph commit object, tagged or not, folds to the index of its own source commit tree.

**Abstraction.** A tree maps the files `a`, `b`, `c` to a value or ABSENT. Probes depend on content: `a` probes `b`, and probes `c` only when `b = 1`. A partition holds the file value, the set of (path, value) pairs that the resolver read, and an engine-dependent part. Deps are stored in each delta. `Affected` uses the deps of the folded base graph. Actions: commit, amend or rebase (with and without a note copy), merge, checkout, `Reset` (`HEAD` moves with no hook), edit (change, add, delete), engine `Upgrade`, watcher start and stop, hook steps and crashes, watcher compute and write, watcher repair, and for the remote: remote index with any engine, push, and fetch. The liveness property assumes that the watcher of a worktree eventually stays on. It does not assume a running watcher in general. The model checks the protocol and the affected-set rule, not the Rust code.

**Revision 6 (Codex third review).** These model changes follow the code:

- `glock`: a git lock file that a write-deadline kill left. `HStall` in a lock-taking write (tag, note, graph `HEAD`) goes to `stalledw`; `HDeadline` from `stalledw` sets `glock`. While `glock` holds, `HTag`, `Recover`, `FetchAdopt`, and `FetchNotes` write nothing. Only `UserUnlock` clears it, with no fairness. `GitLockKept` (action property): no step except `UserUnlock` clears `glock`. `EventuallySynced` excludes `glock` like a conflict.
- `FetchAdopt` writes the tag only. `FetchNotes` reconciles over the union of tags and notes (switch `UnionReconcile`). `ReconcileComplete` (action property): after `FetchNotes`, every local tag has its note.
- Not modeled here: the compute and write deadlines as clocks. The model has one stall per crash budget and kills it in one step. The module `supervise.tla` models the write handshake of D10 with the deadlines as events (see below).

Revision 6 mutants (each fails as expected; log in `design.tlc.log`):

| Run | Change | Result |
|---|---|---|
| M22 | `KeepGitLocks = FALSE` (the revision 5 removal at `HBegin`), property `GitLockKept`, `design.cfg` at 1 operation, engine 1 | violated in 7 states: commit, `HBegin`, `HStall`, `HDeadline` (lock left), `HBegin` removes it |
| M23 | `UnionReconcile = FALSE` (reconcile over the notes only), property `ReconcileComplete`, `remote.cfg` | violated: `FetchAdopt` adopts a tag, `FetchNotes` leaves it without a note |
| M24 | property `EventuallySyncedIgnoringLocks` (no `glock` exclusion), `design.cfg` at 1 operation, engine 1 | violated: after `HDeadline` leaves the lock, every run fails and the behavior stutters |
| C24 | control for M24: all properties, same bounds | no error |

**Revision 7 (Codex round 4): `supervise.tla`.** This module models the write handshake of D10: one supervisor, one worker, the phase pipe as a sequence, and the grant pipe. The supervisor reads one byte per step until the pipe is empty, then decides in a separate step, so the worker can send a request between the two. The deadline, the write deadline of the open section, and a cancel request are events. Invariants: `NoEarlyLock` (a git lock file is left only by a kill past the write deadline), `GitInsideSection` (the worker runs a lock-taking git command only while the supervisor records an open section), `NoGitAfterClose`, and `NoGrantAfterCancel` (Codex round 5: the supervisor sends no `g` while a cancel is pending). The history variable `gac` records a `g` sent while a cancel is pending. Liveness: `Answered` (every request gets an answer) and `Ends` (the supervisor ends), under weak fairness of the supervisor, the worker, and the clock events.

| Run | Change | Result |
|---|---|---|
| C25 | `supervise.cfg`: `SelfCheck = FALSE`, `StaleCancel = FALSE`, `MaxReq = 3`, all properties | no error: 1,951 states generated, 856 distinct states, depth 23, under 1 s (revision 7, Codex round 5) |
| M25 | `supervise-selfcheck.cfg`: `SelfCheck = TRUE` (the revision 6 worker clock check), invariant `NoEarlyLock` | violated in 5 states: cancel, the supervisor reads an empty pipe, the worker sends `w` and starts git, the supervisor kills (git lock file left) |
| M26 | `supervise-stalecancel.cfg`: `StaleCancel = TRUE` (the supervisor samples `cancel` when a read pass starts), invariant `NoGrantAfterCancel` | violated in 4 states: the pass samples no cancel, cancel, the worker sends `w`, the supervisor reads `w` and sends `g` |

**Revision 5 (Codex re-review findings).** These model changes follow the code:

- Push has four phases with the lock free between them: `PushTags` (the fetch that reads the remote notes, then the create-only tag push), `PushSnap` (`ls-remote`), `PushBuild` (switch `PushSnapshot`: the notes come from the snapshot, not from the local tags), and `PushNotes` (switch `NotesCAS`: the remote rejects the push when its notes ref moved since the fetch; a version counter `rver` models the ref value).
- `RemoteTagEdit`: a foreign writer moves or deletes a remote tag at any time, also between the push phases.
- Fetch has three phases: `FetchCheck` outside the lock, `FetchAdopt` (one locked create-only adoption per step; switch `Revalidate`), and `FetchNotes` (merge and verify under the lock). Hooks, the watcher, and `Recover` run between the steps. A batch of up to 64 tags is a run of `FetchAdopt` steps with no other step between, so the model covers it. The code can split a tag and its note across two sections; the model keeps them in one step, and the split state is the D10 state "crash after tag write".
- Not modeled: the 5 s hook lock timeout (the model has no clock). The test `large_fetch_does_not_starve_a_commit_hook` carries that claim. Revision 6 drops the 1 s section time; the section bound is a count of git calls (D17).

**Revision 4 (Codex pre-merge findings).** These model changes follow the code:

- `Push` sends objects and tags, then one notes commit (switch `NotesFilter`): a note per remote tag with the body of that tag, from a local note or a remote note with that body. The remote notes ref is a function `rnote`. `RemoteIndex` pushes the note of its tag. Invariant `RemoteNoteHeld`: every remote note names the remote tag of its own sha.
- `Fetch` adopts a remote tag only if it is adoptable (switch `VerifyFold`): the acceptance rule, the local engine, and `FoldIn(objects, tag) = Index(tree, engine)`.
- Each object carries `over`: NONE, or the rewrite of an ancestor delta in its tree. With `OwnDeltaRead` the fold reads each link from its own object, which the tree check of D8 proves equal to the tip-tree read. Without it, every rewrite along the chain replaces the delta of that link.
- `RemoteForgeObj` plants a remote tag that passes the acceptance rule: kind `fold` (an empty delta) or kind `tree` (a right delta, a rewritten parent delta). The other machine does not build on such a tag (`RT`).
- `HStall`: a git child of a hook run stalls, and the run holds the lock (shares the crash budget). `HDeadline` (switch `Deadline`): the supervisor kills the run at the deadline, a crash-like event that frees the lock. `HDeadline` is part of `HookNext`, so it is weakly fair.

**Revision 3 (implemented design).** These model changes follow the code:

- `Push` sends objects and tags only. The model had no notes push before, and it has none now.
- `Fetch` adopts a remote tag only when no local tag exists and the tag passes the acceptance rule (D8). It writes the note of each adopted tag. Then it merges a remote notes ref with `-s ours` and runs the verify pass: a note with a local tag is rewritten from that tag, and a note with no local tag is removed. `HandPushNotes` gives the remote a notes ref that mirrors the remote tags, forged tags included. So `NoteMirrorsTag` is still checked against foreign notes.
- Acceptance rule (T1): the source sha of the tag target must be the commit or an ancestor of it. The ancestor test uses all parents, so the model now keeps the second parent of a merge (`parent2`). The hook (begin, `TagExists` at the tag write, `HEAD` repair at finish), the watcher repair, and fetch apply the rule. A conflict keeps the tag, fails the run, and leaves the `HEAD` event unrepaired.
- Foreign tags: `RemoteForge` puts a tag on the graph remote. `LocalForge` puts a local tag (a plain `git fetch --tags` or `update-ref`). Each points at a real graph commit of a commit that is not an ancestor. The other machine indexes only from remote tags that pass the rule.
- `sync::run` order: the stale `WORKING.jsonl` delete (F1) is the first locked step. The best-effort prune follows. The prune changes no modeled variable, so it is a no-op after the delete. A crash in the prune is `HCrash`. Mutant M10 puts a failing prune before the delete and lets it abort the run.
- Liveness under a permanent conflict: `EventuallySynced` excludes a worktree whose `HEAD` holds a conflict tag (`<>[](Synced(w) \/ Conflict(head[w]))`). A conflict is permanent by design. Every run fails and logs it until a user deletes the tag, so no fairness condition can repair it. Run M13 shows that the form without the exclusion fails. Control run C13 passes with the exclusion at the same bounds.

Findings that changed the design:

| Id | Counter-example (TLC trace) | Design change |
|---|---|---|
| F1 | Edit → watcher writes WORKING (base 1) → commit 2 → hook begins → hook crashes. Quiescent state with WORKING base 1 and HEAD 2. `NoStaleWorking` fails. | The hook deletes a stale WORKING as its first step under the lock, before any slow or crash-prone step (D10 step 3). |
| F2 | (mutant M2, `Validate = FALSE`) Edit → watcher computes against HEAD 1 → commit → hook crash → watcher writes WORKING with base 1. `NoStaleWorking` fails. | The watcher reads HEAD again under the lock and discards a stale result (D12 step 4). |
| F3 | Amend with `notes.rewriteRef` copies the note of the old commit to the new commit → hook begins → crash → hook begins for the post-rewrite event → crash. Quiescent state with a note that names the old graph revision. `NoteMirrorsTag` fails. | The note names its source sha on line 2. Readers reject a note for another sha. Hooks always repair notes (D11). |
| F4 | (`GraphHeadSyncedStrict`) Commit → hook begins → crash. The graph `HEAD` is stale with no pending event. | Every giraph invocation first runs `sync` for the source `HEAD`. The watcher runs it each cycle. The safety claim holds only when no `HEAD` event is unrepaired (`dirty`). |
| F5 | (revision 2, `Reset` with no repair flag) `git reset --hard 0` from HEAD 1. Commit 0 has no tag, and no hook runs. `GraphHeadSynced` fails in 2 states. | A `HEAD` move with no hook is an unrepaired event, the same as a crash. The watcher repair and the next invocation repair it. The liveness claim needs a watcher that stays on; without one, no claim holds until the next invocation (run M8). |
| F7 | (revision 3, mutant M12, the current code) A foreign local tag `src/0` points at the graph commit of commit 1. The user rewrites onto 0 with the tree of 1, so commit 2 has parent 0. The hook takes the nearest tagged commit 0 as the base. The delta is empty, so the run tags 2 with the graph commit of 1 (alias). Commit 1 is not an ancestor of 2. `NoConflictAdopted` fails in 6 states. With a non-empty delta the fold is also wrong (`ObjectsMatchSource`). | The base walk of `ensure_tag` skips a tag that fails the acceptance rule and continues to the next tagged ancestor (switch `BaseCheck`). Failing the run instead would block every descendant. The same rule stops a failing tag from moving a graph `HEAD` (D10 step 5, the E3 gate, the watcher). Implemented: `ensure_tag`, `sync::run` step 5, and the watcher call `sync::tag_mismatch` (D8, D10). Tests: `f7_*` in `tests/sync.rs`. |
| F6 | (revision 2) Commit 2 queued → `Reset` to 1 → edit → watcher writes WORKING (base 1) → hook begins for 2 (HEAD is 1, so WORKING is not stale) → `Reset` to 2 → tag, note, finish. The finish clears the repair flag. Quiescent state with WORKING base 1 and HEAD 2. `NoStaleWorking` fails (11 states). | HEAD can move while a run holds the lock. The last locked step reads HEAD again and deletes a stale WORKING again before it moves the graph `HEAD` (D10 step 5, switch `FinishRecheck`). |

Mutant runs (each turns one design rule off; each must fail):

| Run | Config change | Result |
|---|---|---|
| M1 | `ReResolve = FALSE` | `ObjectsMatchSource` violated (4 states). With only `FoldEqualsIndex` (M1b): violated (5 states: commit, begin, write, tag) |
| M2 | `Validate = FALSE` | `NoStaleWorking` violated (6 states: edit, compute, reset, recover, write) |
| M3 | `NoteSelfCheck = FALSE` | `NoteMirrorsTag` violated (2 states: rewrite with note copy) |
| M4 | invariant `GraphHeadSyncedStrict` | violated (2 states: reset with no hook) |
| M5 | `SyncOnInvoke = FALSE` | `EventuallySynced` violated (14 states: edit, commit, hook runs, a crash, then stuttering) |
| M6 | `RecordAbsent = FALSE` (record only probes that found a file) | `WorkingCorrect` violated (4 states). With only `FoldEqualsIndex` (M6b): violated (6 states, see below) |
| M7 | `EngineFingerprint = FALSE` | `ObjectsMatchSource` violated (7 states). With only `FoldEqualsIndex` (M7b): violated (9 states: three commits, edit, upgrade, begin, write, tag) |
| M8 | property `EventuallySyncedNoWatcher` | violated (12 states: watcher stop, commits, hook runs with a crash, then stuttering with a stale graph `HEAD`) |
| M9 | `remote.cfg` with `RawNotesFetch = TRUE` | `NoteMirrorsTag` violated (5 states: two commits, remote index, raw note fetch) |
| F6 | `FinishRecheck = FALSE` | `NoStaleWorking` violated (11 states, trace F6) |
| M10 | `PruneBestEffort = FALSE` (a failing prune runs before the F1 delete and aborts the run) | `EventuallySynced` violated (9 states: stray directory, edit, user operation, every hook run fails, then stuttering) |
| M11 | `remote.cfg` with `TagCheck = FALSE` ("accept any existing tag") | `NoConflictAdopted` violated (6 states: two commits, the remote indexes commit 1, a forged remote tag `src/0` names the graph commit of 1, fetch adopts it) |
| M12 | `remote.cfg` with `BaseCheck = FALSE` (the current base walk) | `NoConflictAdopted` violated (6 states, trace F7) |
| M13 | property `EventuallySyncedIgnoringConflicts`, `MaxForge = 1` | violated (9 states: user operation, edit, begin, local foreign tag at `HEAD`, write, crash, begin fails, then stuttering) |
| C13 | control for M13: `EventuallySynced` and all invariants at the same bounds | no error (9,988 distinct states) |
| M14 | `remote.cfg`, `Spec`, `VerifyFold = FALSE`, `ForgeKinds = {"fold"}` | `FoldEqualsIndex` violated (7 states: two commits, upgrade, remote index, a forged `fold` tag for a commit with an ancestor-named object, fetch adopts it) |
| M15 | `remote.cfg`, `Spec`, `VerifyFold = FALSE`, `OwnDeltaRead = FALSE`, `ForgeKinds = {"tree"}` | `FoldEqualsIndex` violated (6 states: two commits, remote index, a forged `tree` tag, fetch adopts it, and the tip-tree read takes the empty parent delta) |
| C15 | control for M15: `OwnDeltaRead = TRUE`, the rest as M15 | no error (3,034,223 distinct states): the own-delta read alone stops the tree rewrite |
| M16 | `design.cfg` with `MaxOps = 1`, `MaxEdits = 0`, `MaxToggles = 0`, `MaxEng = 1`, `Deadline = FALSE` | `EventuallySynced` violated (5 states: user operation, hook begins, a git child stalls, then stuttering with the lock held) |
| C16 | control for M16: `Deadline = TRUE` at the same bounds | no error (120 distinct states) |
| M17 | `remote.cfg`, `Spec`, `NotesFilter = FALSE` | `RemoteNoteHeld` violated (4 states: a rewrite with a note copy, a commit, push sends the copied note). Revision 5: violated in 6 states (user operation, the four push phases) |
| M18 | `remote.cfg`, `Spec`, `PushSnapshot = FALSE`, invariants only | `RemoteNoteHeld` violated (10 states: two commits, upgrade, two remote indexes, then the four push phases build a note from a local tag that differs from the remote tag) |
| M19 | `remote.cfg`, `Spec`, `NotesCAS = FALSE` | `RemoteNoteKept` violated (9 states: two commits, upgrade, push tags, the other machine indexes and pushes its note, snapshot, build, the notes push drops that note). Same on `push.cfg` (M19p, 8 states) |
| M20 | `remote.cfg`, `Spec`, `Revalidate = FALSE` | `TagImmutable` violated (7 states: two commits, remote index, fetch check, a foreign writer plants a local tag, the adoption overwrites it) |
| M21 | `push.cfg`, `Spec`, invariant `RemoteNoteHeldStrict` | violated (5 states: a commit, a user operation, the other machine indexes and pushes its note, a foreign writer moves that remote tag): the reason for the `rtouched` exclusion |

M6b trace: the tree at HEAD 1 has `b = 1` and no `c`, so `a` probes the absent `c`. The user adds `c` and commits. The view did not record the absent probe, so `a` is not affected. The delta replaces only `c`. The fold keeps the old partition of `a`, which read `c` as absent. `FoldEqualsIndex` fails at the tag write.

Produce a mutant config with `sed`, for example `sed 's/Validate = TRUE/Validate = FALSE/' design.cfg > m2.cfg`. Then run TLC with `-config m2.cfg`. Safety mutants run with `SPECIFICATION Spec` and no `PROPERTIES` section, which is faster.

Revision 4 models a foreign tag whose target passes the acceptance rule with a wrong fold (`forge.cfg`, M14, M15). The fetch check `FoldEqualsIndex` rejects it, so `FoldEqualsIndex` for adopted tags no longer rests on trust in remote data. Not modeled: the remote notes ref that moves between the fetch and the notes push (the remote rejects the push; nothing local changes), a stall of a watcher cycle (the same supervisor and the same effect as `HStall`; the watcher is not a lock holder in the model), and the fold invariant on edge `from` nodes (the abstract partitions have no edges; unit tests carry it). The step 6 `HEAD` repair inside `fetch` is left to the watcher repair, which is the same step. Not modeled: the E3 gate (a single-owner guard in `sync`, no new interleaving; its effect is a longer unrepaired window, which F4 and F5 already cover), the fold cache (a pure memo of an immutable value), and file system atomicity.

Limits of this evidence: the model is a finite abstraction. It does not check the Rust code, git internals, or file system atomicity. The crash-injection tests and the AC tests carry those claims.

## Byte and count budgets

Revisions 5 and 6 (Codex B2, M2, M3, M4). Remote graph data and git object headers are untrusted. Each budget is checked before the allocation or the work that it bounds. Local writes stay inside the per-delta budgets, and each write boundary owns its check (Codex M4): `GraphRepo::write_commit` checks a committed delta, and `Working::write_atomic` checks `WORKING.jsonl`. So every chain and every working delta that this engine writes stays readable.

| Budget | Value | Owner | Check |
|---|---|---|---|
| Source blob in memory | 1 MiB + 1 byte (`MAX_FILE_BYTES`) | `graph::build::read_blob` | Larger blobs stream into the hash (`Blob::Large`). |
| One delta blob | 512 MiB (`codec::MAX_DELTA_BYTES`) | `repo::read::ChainBudget`; at the write: `GraphRepo::write_commit`, `Working::write_atomic` | The `cat-file` header size is checked before the allocation. A header that claims 8 GiB is refused at once. |
| One record line | 8 MiB (`codec::MAX_LINE_BYTES`) | `codec::check_limits` | Checked before the JSON parse of the line. |
| All deltas of one chain read | 4 GiB (`budget::MAX_CHAIN_BYTES`) | `repo::read::ChainBudget` | Checked per header. The fold takes one delta at a time, so memory holds one delta and the folded graph. |
| One note blob | 4 KiB (`budget::MAX_NOTE_BYTES`) | `GraphRepo::notes_in` | A larger blob is not a D8 note. It reads as an empty body, which no tag matches. |
| `cat-file` header line | 256 bytes | `repo::read::read_header` | A longer line does not parse. |
| Links of one chain read, and `cat-file` names | 1,048,576 (`budget::MAX_CHAIN_LINKS`) | `GraphRepo::chain`, `check_trees` | Counted on the streamed `git log` before a link is kept. |
| Entries of the `deltas/` tree of a chain tip | 1,048,576 (`budget::MAX_TREE_ENTRIES`) | `GraphRepo::chain` | Counted on the streamed `ls-tree -z`; only the entries of the chain links are kept. |
| One record of streamed git output | 4 KiB (`budget::MAX_RECORD_BYTES`) | `repo::run_records` | A longer log line or tree entry is refused; the runner never buffers the whole output. |
| Tags or notes per locked section | 64 (`share::BATCH`) | `sync::share::fetch` | At most 2 + 3 × 64 = 194 git calls per section. |
| Checked tags per fetch | 10,000 (`share::MAX_FETCH_TAGS`) | `sync::share::fetch` | The rest wait for the next `fetch`. |
| Worker grace period | 2 s (`supervise::GRACE`) | `supervise::Group` | SIGTERM, then SIGKILL. |
| Write deadline | 3 × deadline (60 s by default, `supervise::WRITE_FACTOR`) | `supervise::run` | A write section older than this is killed; its git lock file stays for the user. |

## Performance budget

| Claim | Budget | Status |
|---|---|---|
| `post-commit` with fewer than 50 changed files | < 2 s (spec assumption) | Met. 641 ms for 50 of 500 Python files with resolution, chain length 1, on the revision 4 host (the base commit measures 619 ms on the same host). A cold fold of 10,000 commits adds 437 ms. See Measurements. |
| Hook run, hard deadline | 20 s by default (`GIRAPH_DEADLINE_SECS`) | Enforced. At the deadline the supervisor kills the worker and its git children, the kernel frees the lock, and the hook exits 0 (`tests/liveness.rs`, 2 s deadline, exit in under 6 s). The same deadline bounds one watcher cycle. Cost: one extra process start per hook run (about 20 ms). |
| Watcher cycle fold | one cold fold per cycle | Accepted. 437 ms for 10,000 commits, inside the 2 s of AC-9 (D14). |
| `fetch` | per adopted tag: one tree diff per unchecked link, one fold, one full index of its source sha | Accepted. A full index is about 2.5 s for 500 Python files on the revision 4 host (the `init` measurement). The checks run outside the graph lock, so hooks do not wait for them. 10,000 unchecked links cost 2,675 ms. Upgrade: fold forward from a checked parent. |
| Watcher update after a save | < 2 s (AC-9) | Met by test. `crates/giraph/tests/watch.rs` asserts `WORKING.jsonl` within 2 s, also under constant file churn. The debounce is 200 ms with a 1 s cap. Measurements has no latency value. |
| Fold | O(records on chain), once per process | Ceiling. Upgrade: the reserved snapshot record. |
| `mktree` of `deltas/` | O(files in `deltas/`) per commit | Ceiling. Upgrade: fan-out directories, which needs a spec change. |
| Engine upgrade | one full extraction per chain head | Accepted. The header-only delta stops a repeat. |
| Worktree reconcile | one directory read and two file reads per graph worktree, no git process | Accepted; included in the `post-commit` time. |
| Root index at `init` (G14) | one full extraction of the source tree | Accepted. About 0.9 s for 500 Python files (910 ms, revision 3 host) and 2.5 s on the slower revision 4 host (2,413 ms for the base commit, 2,517 ms after this change). `init` runs once, so the 2 s hook budget does not apply. |

## Measurements

Task 8.6. Machine: Apple M5 Pro, 18 cores, macOS, git 2.54.0, rustc 1.99.1, release build. Source: `crates/giraph/tests/measure.rs`. Run it with `cargo test --release --test measure -- --ignored --nocapture`.

| Measurement | Input | Result |
|---|---|---|
| Fold, cold cache | chain of 100 graph commits | 28 ms |
| Fold, cold cache | chain of 1,000 graph commits | 55 ms |
| Fold, cold cache | chain of 10,000 graph commits | 279 ms |
| `post-commit` | 50 of 500 Python files changed, chain length 1 | 410 ms (slice 5, with resolution: 450 ms; same machine before slice 5: 426 ms) |
| `init` (root delta) | 500 Python files | 843 ms (slice 5, with resolution: 910 ms; same machine before slice 5: 874 ms) |

Revision 4 (same machine, release build, `--test-threads 1`; the host ran slower that day, so the base commit was measured again beside it):

| Measurement | Input | Base commit `d532665` | Revision 4 |
|---|---|---|---|
| Fold, cold cache, tip tagged (hook) | chain of 100 / 1,000 / 10,000 graph commits | n/a (harness wrote fake parents) | 49 / 90 / 437 ms |
| Fold, cold cache, no tag (fetch) | chain of 100 / 1,000 / 10,000 graph commits | n/a | 52 / 125 / 2,675 ms |
| `post-commit` | 50 of 500 Python files changed, chain length 1 | 619 ms | 641 ms |
| `init` (root delta) | 500 Python files | 2,413 ms | 2,517 ms |

The harness now writes the real `parent_graph_rev` of each link through `git fast-import` `get-mark`, because the chain read checks it. The untagged fold checks the tree of every link (D8), so it is quadratic in the chain length; only `fetch` pays it, and only for links that no local tag reaches.

The fold chain has a root delta with 2,000 nodes, then 5 replaced nodes in each commit. `git fast-import` makes the chain. Each fold starts with an empty fold cache, the same as a hook process.

The `post-commit` time includes process start, the lock, extraction of the affected files, `ls-tree` and `mktree`, the tag, the note, and the graph `HEAD` move. An estimate for a chain of 10,000 commits is 410 ms plus 279 ms. This is less than the 2-second budget (G14).

The chain read uses one `ls-tree` of the `deltas/` tree of the tip commit and one `cat-file --batch` call. A lookup of each delta by path costs O(n) for each lookup in a flat tree, so the chain read was O(n²). The first run measured 1,146 ms for 10,000 commits with that lookup.

## Risks / Trade-offs

- [Fold cost grows with history] → Measure in task 8. The snapshot record is reserved. A spec change is needed to write it.
- [An existing hook ends with `exit`] → `install` prints a warning when the line before the append is an `exit` command.
- [A tool such as husky sets `core.hooksPath`] → `install` writes to that path and prints it. A global or system path needs `--force`.
- [Users set `notes.rewriteRef`] → The self-checking note and the repair cover it (F3).
- [The TSX grammar crate is ABI 14 and unpatched] → A lone `&` in JSX can parse differently from upstream (D4). `PORTING.md` records it.
- [Port drift from upstream] → The pin is `d4980ad7570b`. `PORTING.md` cites file and line for each ported function.
- [Resolver misses a dependency] → The `ModuleView` records probes, so a resolver cannot skip a record (M6). A property test compares fold and full index on random commit sequences.
- [Untrusted source bytes] → Tree-sitter parses data only. The size cap bounds memory. No source content is executed.
- [Untrusted remote graph data] → A fetched tag is adopted only if no local tag exists and it passes every check of D17: the tree check, the headers, the codec and fold invariants, the engine fingerprint, and `FoldEqualsIndex` against a full index.
- [A graph remote with millions of refs or notes] → Accepted residual (user decision, Codex round 5). The user owns the graph remote and trusts it for size. `repo::remote::fetch_tracking` and `GraphRepo::notes_in` keep the full lists in memory, so such a remote can make `fetch` slow and large in memory. No count budget applies (D17 trust model).
- [A git child stalls in a hook or a watcher cycle] → The supervisor kills the worker group at the deadline and the kernel frees the lock (D10).
- [Two machines tag one sha differently] → Local wins, the other stays in the tracking namespace, and `fetch` reports it (D17).

## Migration Plan

Greenfield. Rollback: `giraph` removes nothing on uninstall in v1. Remove the hook lines by hand, delete `<repo>-graph` and `<repo>-graph.worktrees`, and run `git update-ref -d refs/notes/codegraph`.

## Open Questions and spec gaps

These items need a decision from the user. The design does not change the spec in silence. It records a default for each.

- G1. AC-5 and AC-10 conflict. A full index has no history, so it cannot hold `RENAMED_FROM` edges. Default: lineage records stay apart from the node and edge sets and are excluded from the AC-5 comparison.
- G2. AC-10 says "one remove, one add". A file rename moves the File, the Module, and every definition. Default: one triple per moved node. The test checks the File triple and the triple for each definition.
- G3. AC-11 (tag points at the parent graph commit) conflicts with "one delta file per source commit". Default: no file for an empty delta.
- G4. AC-13 asks for the fold at `HEAD` through the backfill chain, but the `HEAD` tag already points at the init root and tags are immutable. Default: the test computes fold(`HEAD~1`) plus the delta to `HEAD` in memory.
- G5. The spec data flow re-extracts the parent blobs and "needs no stored state". The design reads the folded parent graph as the before-image and for dependents. The spec allowed a reverse index from the folded graph for AC-16.
- G6. The ontology lists four record ops. The design adds `add_dep` and `remove_dep` for the resolver read-set.
- G7. The spec says the resolver never reads a live workspace. The watcher must read working files. Default: an overlay of disk bytes for dirty paths on the `HEAD` tree, for WORKING only.
- G8. Upstream qualified names start with the project directory name. That breaks AC-2 across clones. Default: drop the prefix. The parity suite passes the prefix `t`.
- G9. AC-4 says the note prints the graph commit id. The note has the id on line 1 and `source <sha>` on line 2 (F3).
- G10. The ontology edge list omits USAGE. AC-1 needs it. Default: USAGE is an edge kind.
- G11. AC-8 does not say what happens when no ancestor has a tag. Default: a root delta for that commit.
- G12. The upstream parse timeout breaks determinism. Default: no timeout, a 1 MiB size cap.
- G13. The spec lists `install` as an assumption and does not say whether `init` installs hooks. Default: `init` runs `install`.
- G14. The 2-second hook budget is an unasked assumption. Measured: see "Measurements". The root index at `init` costs about 0.9 s for 500 files. This cost is outside the hook budget.
- G15. An engine change writes a header-only delta file even when no record changes (D3). This is an exception to G3.
- G16. AC-8 is amended by decision E3: during a bisect or a rebase, `post-checkout` moves the graph `HEAD` only if the tag exists, and computes nothing (D10).
- G17. AC-18 says "every case". Decision: a case can be N/A only for the three reasons of D4.
- G18. The spec names the graph path in `.giraph.toml`. A tracked file can differ between worktrees and branches. Default: `init` reads it once and stores the absolute path in the source common config key `giraph.graphRepo` (D8).
- G19. `giraph push` and `giraph fetch` are new commands that the spec does not list (decision E2).
