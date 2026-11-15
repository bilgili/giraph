## ADDED Requirements

### Requirement: Slang declarations and imports
The Slang plugin SHALL claim the extensions `slang` and `slangh`. A function definition in a `struct`, `class` or `interface` body SHALL be a Method under the QN of that type. A function in a `namespace` body SHALL have the QN of the namespace as its scope. Each Slang function definition SHALL have the parameter list as its signature. An `interface` SHALL give a definition with the label `Interface`. An `extension` SHALL give no definition, and each function in its body SHALL be a Method under the QN of the extended type name. The plugin SHALL read each top-level `import a.b;` and `__exported import a.b;`, also in a preprocessor conditional block, as a module import with the text `a.b`.

#### Scenario: Struct method
- **WHEN** `a.slang` holds `struct S { float eval(float x) { return x; } };`
- **THEN** the graph has a Method `a.S.eval` with the signature `(float x)`

#### Scenario: Interface and namespace
- **WHEN** `a.slang` holds `interface I { float f(); };` and `namespace N { float g() { return 1.0; } }`
- **THEN** the graph has a definition `a.I` with the label `Interface` and a Function `a.N.g`

#### Scenario: Extension
- **WHEN** `a.slang` holds `struct S {};` and `extension S { float twice() { return k(); } }`
- **THEN** the graph has one Class `a.S` and a Method `a.S.twice`
- **AND** the call `k()` has the enclosing scope `a.S.twice`

#### Scenario: Header file
- **WHEN** the tree holds `h.slangh` with `float k() { return 0.0; }`
- **THEN** the graph has a Function `h.k`

#### Scenario: Import of an ancestor module
- **WHEN** `shaders/cam/p.slang` holds `import common;` and calls `f()`, and `shaders/common.slang` defines `f` and no `shaders/cam/common.slang` exists
- **THEN** the graph has an `IMPORTS` edge to the Module of `shaders/common.slang` and a `CALLS` edge to the node id of `f`

#### Scenario: Ambiguous imported name
- **WHEN** `a.slang` imports `b` and `c`, both define `f`, and `a.slang` calls `f()`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Unresolved import
- **WHEN** `a.slang` imports `b` and `missing`, `b.slang` defines `f`, no file for `missing` exists, and `a.slang` calls `f()`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Call in a type body
- **WHEN** `a.slang` imports `b`, `b.slang` defines a free function `helper`, and a method of `struct S` in `a.slang` calls `helper()`
- **THEN** the call gives a `CALLS` edge to `a.S.helper` when `S` defines `helper`
- **AND** the call gives a `USAGE` edge when `S` does not define `helper`

#### Scenario: Open scope or open exports
- **WHEN** `a.slang` imports `d` and calls `f()`, `d.slang` defines `f`, and `a.slang` also holds `#include "c.slang"`, or `a.slang` also imports `b` and `b.slang` holds `__exported import c;`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Conditional import
- **WHEN** `a.slang` holds `#if defined(X)`, `import b;`, `#else`, `import c;`, `#endif` and calls `f()` at the top level, `b.slang` defines `f`, and `c.slang` does not define `f`
- **THEN** the graph has `IMPORTS` edges to the Modules of `b.slang` and `c.slang`, and a `CALLS` edge to the node id of `f` in `b.slang`
- **AND** when `c.slang` also defines `f`, the call gives a `USAGE` edge

#### Scenario: Include is not a module import
- **WHEN** `a.slang` holds `#include "b.slang"` and `b.slang` exists
- **THEN** the `IMPORTS` edge for the include targets the name `b.slang`, not the Module of `b.slang`

## MODIFIED Requirements

### Requirement: Table-driven LangSpec port
The extractor SHALL be a Rust port of the upstream extractor core at commit `d4980ad7570b`. It SHALL keep one `LangSpec` row per upstream language. A first-party language SHALL have one `LangSpec` row in the hand-written list `FIRST_PARTY_ROWS`, outside the generated upstream table. A first-party change to the data of an upstream row SHALL be a patched row in the hand-written list `PATCHED_ROWS`, which replaces the upstream row of the same name. Per-language special cases SHALL be Rust functions in a `LangHooks` value attached to the row. A row whose grammar is not linked SHALL have `grammar: None`.

#### Scenario: Iterate the table (AC-17)
- **WHEN** a test iterates every `LangSpec` row whose grammar is linked and extracts a minimal fixture with one function and one class
- **THEN** each row yields one Function definition and one Class definition through the table-driven path

#### Scenario: A RustAI file
- **WHEN** the extractor reads `a.rai` that holds `spec { requires x > 0; } pub fn f(x: i32) -> i32 { x }` and `struct S;`
- **THEN** it selects the `rustai` row and yields the same Function and Struct definitions as for the same text in `a.rs` without the `spec` block

#### Scenario: A RustAI body file
- **WHEN** the extractor reads `rai.gen/<sha>.rs` that holds one block
- **THEN** it selects the `rust` row, and the calls of the block belong to the module of that file

#### Scenario: Rust uses the vendored grammar
- **WHEN** giraph is built with the default features
- **THEN** the engine fingerprint holds `vendored/rust` and `vendored/rustai`, and holds no `tree-sitter-rust` crate

#### Scenario: A patched row
- **WHEN** a test compares each linked row with its data row
- **THEN** the data row of `slang` is the patched row, and the extension `slangh` is unique among all data rows

### Requirement: Import-aware resolution with edge strength
The resolver SHALL read only git content: blobs and manifests (`package.json`, `tsconfig.json`, `pyproject.toml`) at the indexed commit. The watcher overlay is the one exception (see `working-tree-watcher`). A call with exactly one proven target SHALL give a `CALLS` edge to the target node id. A call with no proven target or more than one SHALL give a `USAGE` edge that keeps the callee text. The resolver SHALL record every path that it probes, present or absent, as a resolution dependency of the calling file. The resolver SHALL parse `tsconfig.json` as JSONC, SHALL follow its `extends` chain as recorded probes, and SHALL treat an invalid manifest as an empty manifest. The Python resolver SHALL try the package `m/__init__.py` before the module `m.py`. The Slang resolver SHALL map a module name `a.b` to the relative path `a/b.slang`, and then to the same path with each `_` changed to `-`. It SHALL probe both paths in the directory of the importing file, then in each parent directory up to the tree top, and the first present file SHALL win.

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

#### Scenario: Slang nearer module wins
- **WHEN** `s/cam/p.slang` imports `common`, and both `s/cam/common.slang` and `s/common.slang` exist
- **THEN** the import resolves to `s/cam/common.slang`
- **AND** a later commit that deletes `s/cam/common.slang` re-resolves `s/cam/p.slang` to `s/common.slang`
- **AND** the fold at that commit equals a full index of that commit
