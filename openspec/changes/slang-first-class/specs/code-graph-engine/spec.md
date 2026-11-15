## ADDED Requirements

### Requirement: Slang declarations and imports
The Slang plugin SHALL claim the extensions `slang` and `slangh`. It SHALL give Slang definitions the qualified names, labels and signatures that the C++ rules of the C-family hooks give for the same text. An `interface` SHALL give a definition with the label `Interface`. An `extension` of a named type SHALL give no definition, and each of its methods SHALL be a Method under the name of the extended type. The plugin SHALL read `import a.b;`, `__exported import a.b;` and `import "path";` as imports.

#### Scenario: Struct method
- **WHEN** `a.slang` holds `struct S { float eval(float x) { return x; } };`
- **THEN** the graph has a Method `a.S.eval` with the signature `(float x)`

#### Scenario: Interface and namespace
- **WHEN** `a.slang` holds `interface I { float f(); };` and `namespace N { float g() { return 1.0; } }`
- **THEN** the graph has a definition `a.I` with the label `Interface` and a Function `a.N.g`

#### Scenario: Extension
- **WHEN** `a.slang` holds `struct S {};` and `extension S { float twice() { return 2.0; } }`
- **THEN** the graph has one Class `a.S` and a Method `a.S.twice`

#### Scenario: Header file
- **WHEN** the tree holds `h.slangh` with `float k() { return 0.0; }`
- **THEN** the graph has a Function `h.k`

#### Scenario: Import of an ancestor module
- **WHEN** `shaders/cam/p.slang` holds `import common;` and calls `f()`, and `shaders/common.slang` defines `f` and no `shaders/cam/common.slang` exists
- **THEN** the graph has an `IMPORTS` edge to the Module of `shaders/common.slang` and a `CALLS` edge to the node id of `f`

#### Scenario: Ambiguous imported name
- **WHEN** `a.slang` imports `b` and `c`, both define `f`, and `a.slang` calls `f()`
- **THEN** the call gives a `USAGE` edge with the callee text `f`

#### Scenario: Re-exported module
- **WHEN** `a.slang` holds `import b;` and calls `f()`, `b.slang` holds `__exported import c;`, and `c.slang` defines `f`
- **THEN** the graph has a `CALLS` edge to the node id of `f` in `c.slang`

## MODIFIED Requirements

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
