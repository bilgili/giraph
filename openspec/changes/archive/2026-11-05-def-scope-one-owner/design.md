## Context

The extractor gives each file a module qualified name (QN, `FileFacts.module_qn`) and gives each definition a QN. For most languages `fqn_compute` builds both from the path without its extension. It drops a last segment `__init__` or `index` from a definition QN, but not from the module QN. So `pkg/__init__.py` has the module QN `pkg.__init__` and defines `pkg.f`. A language with `module_is_dir` (Go, Java) uses `fqn_compute_lang`: the module QN is the folder QN, and a definition QN is the folder QN and the name.

This document calls the QN prefix of the top-level definitions of a file the definition scope. Three places encode the definition scope:

- `fqn_compute` itself, which makes it.
- `resolve::top_scope` (`crates/gg-extract/src/resolve.rs`), for the lexical scope and for `top_qn`. Only the Python, TypeScript, and TSX rows have a resolver.
- `Node::short_qn` (`crates/giraph/src/graph/model.rs`), for the name inside the file. `history`, the `outline` shape of `file_graph`, `commit_changes` (through `serve::tools`), and the rename lineage call it. `graph::changes` supplies the file module QN.

`giraph` keeps no language on a node. It knows the path (`Node.file`) and the file module QN.

## Goals / Non-Goals

**Goals:**
- One owner of the definition scope in `gg-extract`, with the language input `module_is_dir`.
- `top_scope` and `Node::short_qn` use that owner.
- A type named `index` in `index.ts` shows its method as `index.m`.
- No change for Go and Java, and no change to the extractor output.

**Non-Goals:**
- A definition scope field in the delta format or on `Node`.
- A change to the output of `fqn_compute`.
- A rewrite of old deltas.

## Decisions

A reference "finding N" in this document names a finding of the design review of this change.

### D1. The owner: `def_scope` in `gg-extract`

`helpers` gets `def_scope_lang(path, module_qn, module_is_dir) -> &str`. The result is a slice of `module_qn`:

1. When `module_is_dir` is true, the result is `module_qn`.
2. Else, take the last segment of the path without its extension. The extension rule is the rule of the module QN (`strip_ext_len`: dotfiles and Dockerfile variants keep their name). Read the raw segment, before `fqn_compute` removes a leading `.`. So `.index.ts` does not match.
3. When that segment is `__init__` or `index` and `module_qn` is equal to the segment, the result is the empty string.
4. When that segment is `__init__` or `index` and `module_qn` ends with `.` and the segment, the result is `module_qn` without that end.
5. Else, the result is `module_qn` (finding 6).

`fqn_compute` and `def_scope_lang` call one private predicate `drops_from_defs(segment)`. So the set `{__init__, index}` has one place.

`plugin` gets the public `def_scope(path, module_qn) -> &str`. It finds the plugin of the path with `registry().for_path(path)` and reads its `module_is_dir`. A path with no plugin uses `false`. `lib.rs` exports `def_scope`.

The input is the module QN, not a `QnCtx`. So the caller does not need the project prefix, and the result needs no allocation.

A property test pins the promise (finding 3). For each path of a list of edge cases, for `module_is_dir` true and false, and for the projects `""` and `t`: `fqn_compute_lang(path, Some(n))` is equal to the definition scope of `fqn_compute_lang(path, None)`, a `.`, and `n`. When the definition scope is empty, it is equal to `n`.

Discarded alternative: a pure rule on `(path, module_qn)` with no language. `pkg/index/index.go` (Go, module QN `pkg.index`) and `pkg/index.ts` (TypeScript, module QN `pkg.index`) have the same last segment and the same module QN. Only `module_is_dir` tells them apart.

### D2. The language input: `LanguagePlugin::module_is_dir`

`LanguagePlugin` gets `fn module_is_dir(&self) -> bool`, with the default `false`. `TablePlugin` gives `self.0.hooks.module_is_dir`. A plugin that is not a table row, such as `gg-toy-plugin`, keeps the default. The method has a default, so a new plugin needs no engine change ("Language plugin registration").

The doc comment of the method states the contract: a plugin builds its QNs as `fqn_compute_lang` does with this flag. The rows that call `fqn_compute` directly (C family, Kotlin, the batch B5 rows, Agda) and the toy plugin have the flag `false`, so they keep the contract (finding 7).

`module_is_dir` already changes the extractor output, and the plugin version covers that output. So the method adds no input to the engine fingerprint.

Discarded alternative: a definition scope field on `FileFacts`. It serves the resolver, but `giraph` does not keep `FileFacts` at query time, so `Node::short_qn` still needs the registry. Two sources of one value is the defect that this change removes.

### D3. `resolve::top_scope`

`top_scope(facts)` becomes `def_scope(&facts.path, &facts.module_qn)`.

For the rows with a resolver (Python, TypeScript, TSX), the result is the same as before, with one exception (finding 5). The old code cut the file name at the first dot. For a stem that starts and ends with `index` or `__init__`, such as `index.index.ts`, the old scope was `t.index`. The extractor gives the definitions `t.index.index.f`, so the old scope was wrong. The new scope is `t.index.index`. For `index.d.ts`, both rules give the module QN.

This changes the resolver output for those files. The Python and TypeScript resolvers therefore go to version 2. The resolver version is an input of the engine fingerprint, so a graph repository rebuilds on the new engine (pre-merge review finding 2).

### D4. `Registry::for_path` cost

`for_path` walks every key of `by_key` and tests each key for a `/` (finding 4). `top_scope` now calls `for_path` once per call site and once per `top_qn`, and `short_qn` calls it once per node. `Registry::build` therefore keeps the keys that hold a `/` in a separate list, `slash_keys`. `for_path` tests only that list, then does map lookups. The order of the rules in `for_path` does not change. This is one change in one owner, and every caller of `for_path` gets it.

### D5. `Node::short_qn`

`short_qn(module)` keeps its signature. The precondition is that `module` is the file module QN of `self.file` (finding 1). With a module QN `m`, it computes the definition scope `p = def_scope(&self.file, m)`:

- When `p` is empty, the result is `qn`.
- When `qn` starts with `p` and a `.`, the result is `qn` without them.
- Else the result is `qn`.

With no module, the result is `qn`. The callers do not change. The rule changes in one owner, not in each caller.

| file | module QN | node QN | before | after |
|---|---|---|---|---|
| `a.py` | `pkg.a` | `pkg.a.C.m` | `C.m` | `C.m` |
| `pkg/__init__.py` | `pkg.__init__` | `pkg.f` | `f` | `f` |
| `src/index.ts` | `t.src.index` | `t.src.index` | `index` | `index` |
| `src/index.ts` | `t.src.index` | `t.src.index.m` | `m` | `index.m` |
| `pkg/index/index.go` | `pkg.index` | `pkg.index.F` | `F` | `F` |
| `index.ts` | `index` | `f` | `f` | `f` |

### D6. The rename lineage

The rename lineage pairs a removed node and an added node by `(suffix, kind, sig)`, and the suffix is `short_qn` (`graph::lineage`). A rename from `src/index.ts` to `src/app.ts` with the class `index` and its method `m` gave the suffixes `m` and `index.m` before. So the lineage wrote no `RENAMED_FROM` record for `m`. Now both sides give `index.m`, and the lineage writes the record (finding 2).

The spec of "Rename lineage" says "qualified-name suffix" and does not define it. The delta defines the suffix as the name inside the file. Old deltas keep their records, and the change does not rewrite them. The names in query output change at query time, with no migration.

### D7. Tests

- `helpers`: `def_scope_lang` for Python `__init__`, TypeScript `index`, the empty project at the root, `index.d.ts`, `index.index.ts`, a dotfile, a module QN that does not end with the segment, and Go. The property test of D1 over `a.py`, `pkg/__init__.py`, `index.ts`, `src/index.d.ts`, `.index.ts`, `a//index.ts`, `index.index.ts`, `Dockerfile.index`, `index`, `pkg/index/index.go`, and `main.go`.
- `plugin`: `module_is_dir` is true for Go and Java and false for Python. `for_path` still finds a slash key such as `.ssh/config`.
- `graph::model::tests::short_qn_and_file_module`: the ceiling case becomes `index.m`. Add the Go case `pkg/index/index.go`.
- `graph::lineage`: the rename from `src/index.ts` to `src/app.ts` pairs the method `m` of the class `index`.
- `serve::tools::changes_json_shape`: each node gets the path of its entry. A new `src/index.ts` entry gives the method `m` the `qn` `index.m`.
- `resolve`: `top_qn` of `index.index.ts` is `t.index.index.f`. The old rule gave `t.index.f`.

### D8. TLA+

No TLA+ model: the change is a pure function with one owner and no state, order, or concurrency. The design review agrees (finding 10).

## Risks / Trade-offs

- [Risk] A `giraph` test binary that links no Go plugin gives `false` for a `.go` path. → The default features of `gg-extract` include Go and Java. The Go case in `graph::model` proves it.
- [Trade-off] `def_scope` reads a global registry, so `Node::short_qn` is no longer pure. The registry is a `OnceLock` and is the one source of the language of a path. `graph::build` uses it too.
