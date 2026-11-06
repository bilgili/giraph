## Why

The rule "which qualified-name prefix do the definitions of a file carry" has three encodings. This document calls that prefix the definition scope.

- `gg_extract::helpers::fqn_compute` drops a last path segment `__init__` or `index` from the qualified name (QN) of a definition. A language whose module is its folder (`module_is_dir`, Go and Java) keeps no file segment at all.
- `gg_extract::resolve::top_scope` cuts the file name at the first dot and strips `__init__` or `index` from the module QN. It does not read `module_is_dir`.
- `giraph::graph::model::Node::short_qn` strips the module QN, else the module QN without a last segment `__init__` or `index`. It does not know the language.

The `short_qn` encoding has a known defect. A type named `index` in `src/index.ts` has the method QN `t.src.index.m`. `short_qn` gives `m`, not `index.m`, because the module prefix `t.src.index` matches first. The pre-merge review of `file-graph-outline` (findings 1 and 2) names this defect and the duplicate rule.

## What Changes

- `gg-extract` gets one owner of the rule: `def_scope(path, module_qn)`. It gives the definition scope of the file. It reads `module_is_dir` of the language of the path.
- `fqn_compute` and `def_scope` share one predicate for the segments `__init__` and `index`.
- `LanguagePlugin` gets the method `module_is_dir`, with the default `false`. `TablePlugin` gives `spec.hooks.module_is_dir`.
- `resolve::top_scope` calls `def_scope`.
- `Registry::build` keeps the keys that hold a `/` in a separate list, so `for_path` does not walk every key.
- `Node::short_qn` strips the definition scope that `def_scope` gives. A type named `index` in `index.ts` now shows its method as `index.m`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `code-graph-engine`: a new requirement "Definition scope", and "Rename lineage" (the suffix is the name inside the file).
- `graph-query-server`: "Commit changes tool" (the `qn` rule uses the definition scope).

## Impact

- `crates/gg-extract/src/helpers.rs`: `def_scope_lang` and the shared predicate.
- `crates/gg-extract/src/plugin.rs`: `LanguagePlugin::module_is_dir`, `def_scope`, and the list of slash keys in `Registry`.
- `crates/gg-extract/src/lib.rs`: export `def_scope`.
- `crates/gg-extract/src/resolve.rs`: `top_scope`.
- `crates/giraph/src/graph/model.rs`: `Node::short_qn` and its test.
- `crates/giraph/src/graph/lineage.rs`: a test of a rename from an `index` file.
- `crates/giraph/src/serve/tools.rs`: the test `changes_json_shape` gives each node its real path.
- No change to the delta format. The extractor output does not change, except the resolver scope of files such as `index.index.ts`.
- The Python and TypeScript resolvers get version 2, so the engine fingerprint changes.
- The rename lineage (`graph::lineage`) uses `short_qn`. A rename between an `index` file and another file can now pair the members of a type named `index`. Old deltas keep their records.
- The resolver gives a different definition scope for a file name such as `index.index.ts`, where the old scope was wrong.
