## ADDED Requirements

### Requirement: Full index of a committed tree
The `giraph index <path> [--rev <rev>]` command SHALL read the committed tree at `<rev>` (default `HEAD`) from git. It SHALL write one root delta in the delta format to standard output or to the file named by `-o`. The delta SHALL create File, Folder, Module, Class, Function, Method, and Variable nodes. It SHALL create DEFINES, CONTAINS, IMPORTS, CALLS, USAGE, INHERITS, and IMPLEMENTS edges where the source has those constructs. The command SHALL NOT read the working tree and SHALL NOT write to the graph repository.

#### Scenario: Python repository (AC-1)
- **WHEN** a user runs `giraph index` on a Python fixture repository that has a package folder, a class with a method and a base class, a function, a module variable, an import, a resolved call, and an unresolved call
- **THEN** the delta contains `add_node` records of kinds File, Folder, Module, Class, Function, Method, and Variable
- **AND** the delta contains `add_edge` records of kinds DEFINES, CONTAINS, IMPORTS, CALLS, USAGE, and INHERITS

#### Scenario: TypeScript repository (AC-1)
- **WHEN** a user runs `giraph index` on a TypeScript fixture repository with an interface and a class that implements it
- **THEN** the delta contains an `add_edge` record of kind IMPLEMENTS and the same node kinds as the Python scenario

### Requirement: Deterministic delta bytes
The engine SHALL produce byte-identical delta output for identical input. Node ids SHALL be `blake3(kind, file_path, qualified_name, signature)` truncated to 128 bits, as lowercase hex. The id input SHALL be length-prefixed fields. Qualified names SHALL NOT contain the checkout directory name. The delta SHALL contain no timestamp, no absolute path, and no host data.

#### Scenario: Index twice (AC-2)
- **WHEN** a user runs `giraph index` twice on the same commit
- **THEN** the two outputs are byte-identical

#### Scenario: Index in two clones
- **WHEN** a user runs `giraph index` on the same commit in two clones with different directory names
- **THEN** the two outputs are byte-identical

### Requirement: Language plugin registration
A language plugin SHALL implement the `LanguagePlugin` trait and SHALL register itself with a `linkme` distributed slice. The engine SHALL select a plugin by file extension. Adding a plugin SHALL NOT need a change to engine code. Two plugins that claim the same extension SHALL make the registry check fail.

#### Scenario: Toy extractor (AC-3)
- **WHEN** a test crate adds a toy plugin for the extension `.toy` that emits one Function per line
- **THEN** `giraph index` on a tree with `x.toy` emits Function nodes for that file
- **AND** no file under the engine modules changes

### Requirement: Table-driven LangSpec port
The extractor SHALL be a Rust port of the upstream extractor core at commit `d4980ad7570b`. It SHALL keep one `LangSpec` row per upstream language. Per-language special cases SHALL be Rust functions in a `LangHooks` value attached to the row. A row whose grammar is not linked SHALL have `grammar: None`.

#### Scenario: Iterate the table (AC-17)
- **WHEN** a test iterates every `LangSpec` row whose grammar is linked and extracts a minimal fixture with one function and one class
- **THEN** each row yields one Function definition and one Class definition through the table-driven path

### Requirement: Upstream test parity
For TypeScript, TSX, and Python, the extractor SHALL pass a Rust port of every case for those languages in the upstream files `tests/test_extraction*.c`, `tests/test_grammar_imports.c`, and `tests/test_grammar_regression.c`, except N/A cases. Each ported case SHALL keep the upstream source snippet and the expected definitions, calls, and imports. Each case SHALL cite the upstream file and test name. A case SHALL be N/A only for one of these reasons: (a) it asserts only dropped fields; (b) it depends on the upstream language-server pass (`cbm_run_py_lsp`, `cbm_run_ts_lsp`), including `py_builtins` pseudo-definitions, synthetic calls, and `resolved_calls`; (c) it tests C memory or IO internals or an environment test seam. The parity suite SHALL run the port with the project prefix `t`. A definition in a pseudo-file SHALL NOT become a node.

#### Scenario: Parity suite (AC-18)
- **WHEN** a developer runs `cargo test --test upstream_parity`
- **THEN** every ported case in the parity inventory passes
- **AND** the inventory count equals the ported count plus the N/A count, and equals the count from the pinned upstream source
- **AND** each N/A case names its reason letter

### Requirement: Import-aware resolution with edge strength
The resolver SHALL read only git content: blobs and manifests (`package.json`, `tsconfig.json`, `pyproject.toml`) at the indexed commit. The watcher overlay is the one exception (see `working-tree-watcher`). A call with exactly one proven target SHALL give a `CALLS` edge to the target node id. A call with no proven target or more than one SHALL give a `USAGE` edge that keeps the callee text. The resolver SHALL record every path that it probes, present or absent, as a resolution dependency of the calling file. The resolver SHALL parse `tsconfig.json` as JSONC, SHALL follow its `extends` chain as recorded probes, and SHALL treat an invalid manifest as an empty manifest. The Python resolver SHALL try the package `m/__init__.py` before the module `m.py`.

#### Scenario: Python import (AC-15)
- **WHEN** `a.py` contains `from b import f` and calls `f()`, and `b.py` defines `f`
- **THEN** the graph has a `CALLS` edge from the caller to the node id of `b.f`
- **AND** a call to a name that no import or local definition proves gives a `USAGE` edge

#### Scenario: Probe of an absent path
- **WHEN** `a.py` imports `c` and no `c.py` or `c/__init__.py` exists, and a later commit adds `c.py`
- **THEN** the delta of that commit replaces the partition of `a.py`
- **AND** the fold at that commit equals a full index of that commit

#### Scenario: TypeScript import (AC-15)
- **WHEN** `a.ts` contains `import { f } from './b'` and calls `f()`, and `b.ts` exports `f`
- **THEN** the graph has a `CALLS` edge from the caller to the node id of `f` in `b.ts`

### Requirement: Dependent re-resolution
A delta for a change to file B SHALL also replace the outgoing edges of every file whose resolution dependencies contain a changed, added, deleted, or renamed path. A change to a manifest SHALL re-resolve every file of the languages that read that manifest. If the engine fingerprint in the header of the base graph commit differs from the current engine fingerprint, the delta SHALL re-extract and re-resolve every file. The changed-path set SHALL NOT be filtered by file extension.

#### Scenario: Callee renamed (AC-16)
- **WHEN** a commit renames `b.f` to `b.g` and changes only `b.py`
- **THEN** the delta removes the `CALLS` edge from `a.py` and adds a `USAGE` edge with callee text `f`
- **AND** the fold at that commit equals a full index of that commit

#### Scenario: Engine upgrade
- **WHEN** a user installs a giraph binary with a new engine fingerprint and makes a commit that changes one file
- **THEN** the delta compares every file against the fold of the base
- **AND** the delta header holds the new fingerprint, also when the delta has no records

### Requirement: Engine fingerprint
The delta header SHALL hold an engine fingerprint. The fingerprint SHALL be a hash over the giraph version, the linked grammar crate versions, and the name, extensions, and version of each registered plugin and resolver. It SHALL NOT contain a path, host data, or a time.

#### Scenario: Plugin version change
- **WHEN** a plugin increments its version
- **THEN** the engine fingerprint changes

### Requirement: Node key uniqueness
When two definitions in one file have the same kind, file, qualified name, and signature, the engine SHALL merge them into one node. The node SHALL take the payload of the definition with the lowest start line and the union of the spans. No engine decision SHALL depend on hash map iteration order.

#### Scenario: Conditional redefinition
- **WHEN** a Python file defines `f()` in both branches of an `if`
- **THEN** the delta has one `add_node` record for `f`, and two runs give equal bytes

### Requirement: Tree domain
The engine SHALL index only blobs with mode `100644` or `100755` whose extension a plugin registers. It SHALL skip symbolic links, gitlinks, and paths that are not valid UTF-8. A Folder node SHALL exist for each ancestor directory of an indexed file.

#### Scenario: Symbolic link
- **WHEN** a tree has a symbolic link `l.py` to `a.py`
- **THEN** the delta has no node with file `l.py`

### Requirement: Rename lineage
When git reports a rename and a removed and an added definition have equal qualified-name suffix, kind, and signature, or when a removed and an added definition have equal body hashes that are unique in the delta, the delta SHALL contain the remove record, the add record, and one `RENAMED_FROM` edge from the new node to the old node for each moved node. `RENAMED_FROM` edges SHALL be lineage records. The fold SHALL keep them apart from the node and edge sets. The engine SHALL skip a pairing when a key matches more than one candidate. The engine SHALL detect renames with pinned settings that do not depend on user git config.

#### Scenario: File rename with the same body (AC-10)
- **WHEN** a commit renames `a.py` to `b.py` with no content change
- **THEN** the next delta has, for the File node, one `remove_node`, one `add_node`, and one `RENAMED_FROM` edge
- **AND** each definition in the file has its own triple

### Requirement: Fold equals full index
The fold of the delta chain of a tagged commit SHALL equal the full index of that commit, compared as sorted node sets, sorted edge sets, and sorted dependency sets. Lineage records SHALL be excluded from the comparison.

#### Scenario: Fold check (AC-5)
- **WHEN** a test folds every delta along the chain of `<sha>` and runs `giraph index --rev <sha>`
- **THEN** both give equal sorted node, edge, and dependency sets
