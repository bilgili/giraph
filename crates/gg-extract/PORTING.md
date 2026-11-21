# Porting notes for gg-extract

## Source

- Upstream: codebase-memory-mcp, MIT License. The license text is in `THIRD_PARTY_NOTICES`.
- Pinned commit: `d4980ad7570b`.
- Upstream directory: `internal/cbm/`.
- The port treats the upstream source as read-only reference text. The build executes no upstream code.

## Grammar

- The Python row uses the crate `tree-sitter-python` `=0.25.0` with `tree-sitter` `0.25.10`.
- Upstream vendors the Python grammar at tag `v0.25.0` (`vendored/grammars/MANIFEST.md:218`, ABI 15).
- The `src/parser.c` and `src/scanner.c` files of the crate are byte-equal to the upstream vendored files. The only difference is one trailing newline at the end of each file.
- So the port parses with the same parse tables as upstream.
- The TypeScript and TSX rows use the crate `tree-sitter-typescript` `=0.23.2` (`LANGUAGE_TYPESCRIPT`, `LANGUAGE_TSX`). Upstream vendors both at commit `75b3874edb2d`, which is v0.23.2 (`vendored/grammars/MANIFEST.md:251`).
- The crate `typescript/src/parser.c` is byte-equal to the upstream vendored `typescript/parser.c`. The `scanner.c` files differ only in the include path of `_common_scanner.h`.
- The crate `tsx/src/parser.c` is not byte-equal. Upstream regenerated its TSX grammar with tree-sitter-cli 0.25.10 (ABI 15) and applied one patch (`MANIFEST.md:56`): a lone `&` in JSX text or in a JSX string is a plain fragment, not an error. The crate is the unpatched ABI 14 grammar. The node types are the same. Only a lone `&` in JSX can parse differently. See "Divergences from upstream".
- The JavaScript row links the vendored upstream fork of tree-sitter-javascript (`third_party/grammars/javascript`, US-006). No crate ships that fork.

## Grammar linkage (US-006)

- Each linked language is one module `src/lang/<language>.rs`. The module builds its row from the data row in `rows.rs` with struct update syntax. It adds the grammar and the hooks, and it calls `register_row!` once.
- The Cargo feature `lang-<language>` gates the module. The batch list files `src/lang/b1.rs` to `src/lang/b10.rs` and `src/lang/done.rs` declare the modules, one `#[cfg]` line per language.
- A crate grammar is an optional dependency that the feature turns on (`dep:`).
- A vendored grammar is C source in the git submodule `third_party/grammars` (repository `giraph-grammars`). `build.rs` compiles `third_party/grammars/<language>/{parser.c,scanner.c}` with `cc` when the feature is on and its `Cargo.toml` line has no `dep:`.
- The `default` feature links every language except the eight heaviest vendored grammars (feature `heavy`). The feature `all-languages` links all of them.
- The engine fingerprint (D3) records the crate versions of the enabled grammar crates, a blake3 hash of each compiled vendored directory, and the enabled language list.
- `docs/port-status.md` lists the linkage and the port status of every upstream language. `us006-inventory.md` records the crate-or-vendor decision per grammar.

## Module map

Each Rust module starts with a comment that names the upstream file it ports.

| Rust module | Upstream file | Content |
|---|---|---|
| `lib.rs` `extract` | `cbm.c` | `extract_file_ex_body` (cbm.c:3619): parse, module QN (cbm.c:3855), pass order (cbm.c:3879-3883) |
| `helpers.rs` | `helpers.c` | `cbm_node_text` (59), `cbm_is_exported` (342), `python_keywords` (78), `js_keywords` (88), `cbm_is_keyword` (272), `python_resolvable_builtins` (322), `strip_ext_len` (1715), `should_skip_fqn_part` (1739), `append_path_segments` (1753), `cbm_fqn_compute` (1788), `cbm_fqn_module` (1830), `cbm_fqn_module_source_lang` (1844), `cbm_fqn_folder` (2024) |
| `spec.rs` | `lang_specs.c`, `lang_specs.h` | `CBMLangSpec` (lang_specs.h:19), `cbm_kind_in_set` (helpers.c:578) |
| `lang/python.rs` | `lang_specs.c:200-213`, `lang_specs.c:1720-1724` | Python row and all `CBM_LANG_PYTHON` branches as `LangHooks` |
| `lang/typescript.rs`, `lang/tsx.rs`, `lang/javascript.rs` | `lang_specs.c:216-254`, `lang_specs.c:1727-1748` | TypeScript, TSX, and JavaScript rows; their `case` branches as `LangHooks` live in `lang/typescript.rs` |
| `defs.rs` | `extract_defs.c` | see "Definitions" |
| `unified.rs` | `extract_unified.c` | see "Unified walk" |
| `calls.rs` | `extract_calls.c` | see "Calls" |
| `usages.rs` | `extract_usages.c` | see "Usages" |
| `rows.rs` | `lang_specs.c`, `language.c` | every `LangSpec` row as data, `pub const` with `grammar: None` (generated, see "LangSpec rows") |
| `lang/<language>.rs` | `lang_specs.c` row | one linked language: row, grammar, hooks, registration (US-006) |
| `plugin.rs` | none (design D4) | `LanguagePlugin`, `PLUGINS`, `TablePlugin`, `Registry`, fingerprint inputs |
| `resolve.rs` | none (design D5, D6) | `Resolver`, `ModuleView`, `Resolution`, `Resolved`, and the name-resolution core that both resolvers share |
| `py_resolve.rs` | `py_lsp.c` import binding (semantics only) | Python resolver: module search, relative imports, `__all__`, star imports, re-exports, `pyproject.toml` roots |
| `ts_resolve.rs` | `path_alias.c`, `doc_links_ts.c` `tr_path_file` (semantics only) | TypeScript and TSX resolver: candidate order, `tsconfig.json` (JSONC, `extends`, `paths`, `baseUrl`), re-exports |
| `build.rs` | none (design D3) | records the linked grammar crate versions from `Cargo.lock` |
| `coverage.rs` | `cbm.c` | the parse-coverage signal `parse_incomplete` (cbm.c:4518): error regions (1475, 1591, 1634), recovered-region subtraction (1864, 2486), the Phase 2 line map (1688, 2777), and the file-macro subtraction (2559, 2697) |
| `lang/c_preprocessed.rs` | `cbm.c`, `preprocessor.cpp` | the C, C++, and CUDA preprocessed second pass (cbm.c:3981-4425) on `gg-simplecpp` |
| `facts.rs` | `cbm.h` | retained subset of `CBMDefinition`, `CBMCall`, `CBMImport`, `CBMUsage` (design D4 table); `CBMPyNamespaceFacts` (cbm.h:419-486) as `PyNamespace`; `EsNsFact` (no upstream record) |

## LangSpec rows

- `src/rows.rs` holds 165 rows, one per entry of `lang_specs[]` (lang_specs.c:1713). It is generated: `python3 -I tools/gen_rows.py <upstream checkout> > src/rows.rs`, then `rustfmt`. The generator reads the upstream files as text.
- The `CBMLanguage` enum has 170 values. Five have no row upstream: `NIM` (removed), `OBJECTSCRIPT_EXPORT`, `PDF`, `ASCIIDOC`, and `DIAGRAM` (extraction reads the file itself, lang_specs.c:2724-2740).
- The row `name` is the lower-case enum name (`CSHARP` gives `csharp`).
- `extensions` lists the keys of `EXT_TABLE` and `FILENAME_TABLE` (language.c:31-771) for the language. A key with a leading dot loses the dot. A key without one is a whole file name (`justfile`, `go.mod`). `Registry::for_path` ports `lang_for_filename` (language.c:1006) by name and path only (see "Wave 2 consolidation"). The content-based choices of upstream (`cbm_disambiguate_inc`, `cbm_disambiguate_cls`, the shebang probe) and the user config (`userconfig.c`) are not ported.
- `embedded` holds the five `CBMEmbeddedLangSpec` arrays (lang_specs.c:898-922). The `language` field is the `name` of the target row.
- `env_access_functions` and `env_access_member_patterns` are not ported (the graph has no env node in v1).
- Every row in `rows.rs` is data (`grammar: None`). A linked row lives in `lang/<language>.rs` (see "Grammar linkage"). The test `linked_rows_equal_upstream_rows_and_are_the_registered_plugins` compares each linked row with its data row, so the linked data cannot drift from upstream.
- A row that no enabled `lang-<language>` feature links is not a plugin, and its extensions are not indexable (`k8s`, `kustomize`, and `openapi` have no grammar of their own).

## Engine fingerprint

`gg_extract::fingerprint_inputs` lists the inputs, in this order. `graph::build::fingerprint` hashes them with the engine version (design D3).

1. `grammar <crate> <version>` for `tree-sitter` and for each grammar crate that an enabled `lang-<language>` feature turns on, and `grammar vendored/<language> blake3:<hash>` for each compiled vendored grammar directory. Sorted. `build.rs` reads the crate versions from `Cargo.lock` and hashes every file of the directory.
2. `features <language>,<language>,...`: the enabled `lang-*` features, sorted.
3. `plugin <name> [<extensions>] v<version> resolver <name> v<version>` for each plugin, sorted by plugin name. The extensions are sorted. A plugin with no resolver has the empty name and version 0.

## Ported functions

### Definitions (`extract_defs.c`)

- `cbm_extract_definitions` (12790): the Module definition first, then the walk, then module variables.
- `walk_defs` (12480): explicit stack, generic function and class branches, default descent.
- Python walk branch (12588) and `py_push_def_body` (12011): the body of a def is walked under the QN of the def.
- `py_push_method_bodies` (12021) and the class tail (12657).
- `extract_func_def` (6832): name, QN, the enclosing-scope prefix for Python (6955), signature, return type (6984), decorators.
- `extract_class_def` (7853) and `emit_class_def` (8157): class QN, `class_label_for_kind` (4861), bases, decorators, methods, class variables.
- `extract_base_classes` (4575) field path and `collect_bases_from_field` (4448), including the Python `identifier`, `attribute`, and `subscript` cases.
- `extract_decorators` (4026), previous-sibling path.
- `find_class_body` (8466), `extract_class_methods` (8882), `push_method_def` (8687).
- `compute_class_qn` (11885), `push_class_body_children` (11973), `push_nested_class_nodes` (11802), `wd_push_children_reverse` (11592).
- `push_var_def_qn_doc` (9234), `extract_vars_mainstream` Python case (9749), `extract_variables` (10635), `extract_class_variables` (11426).
- `find_function_params` (5491) and `func_name_node` (238), generic paths.

### Imports (`extract_imports.c`)

- `path_last` (85), `python_import_root` (118), `python_join_from_import` (131).
- `emit_py_aliased_import` (212), `process_py_import_stmt` (231), `resolve_py_module_node` (263), `process_py_import_from` (290).
- `py_is_type_checking_condition` (338), `process_py_import_node` (354), `py_record_subtree_imports` (391), `py_drop_rebound_imports` (415), `process_py_type_checking_block` (440), `parse_python_imports` (470).
- Python namespace facts, all of them (slice 5): `py_ns_unknown` (596), `py_ns_slice` (533), `py_ns_identifier_bytes` (544), `py_ns_name` (563), `py_ns_plain_string` (600), `py_ns_safe_expr` (617), `py_ns_signature_safe` (654), `py_ns_class_safe` (659), `py_ns_import_fact` (697), `py_ns_import` (735), `py_ns_all_literal` (770), `py_ns_assignment` (812), `py_ns_delete` (851), `py_ns_alternative_imports` (906), `py_ns_type_checking_block` (948), `py_ns_statement` (972), `cbm_extract_python_namespace_facts` (1025). The port keeps every fact kind and the fact order. The output is `FileFacts::py_namespace` (`PyNamespace { status, facts: Vec<PyNsFact> }`). `PyNsFact` has the fields of `CBMPyNamespaceFact`; the flag `CBM_PY_NS_IMPORT_BINDS_ROOT` is the field `binds_root`. A Python file has the status `Complete`; another file has `NotCaptured`. The allocation and limit failures (`CBMPyNamespaceFailure`) and `cbm_py_namespace_facts_valid` are C memory internals and are not ported.
- ES bindings for the TypeScript resolver: `lang/typescript.rs` `bind` and `export_facts` record `FileFacts::es_namespace` (`EsNsFact`) beside the import records. Upstream binds ES imports in the language-server pass, which v1 does not port.

### Calls (`extract_calls.c`)

- `handle_calls` (4421), primary-call path, with the Python flags (4463) and the IRIS callee rewrite (4579).
- `extract_callee_name` (2208), `extract_callee_from_fields` (279), `unwrap_await_callee` (271), `extract_constructor_callee` (221), `strip_generic_args` (199).
- Python dictionary dispatch in `extract_callee_lang_specific` (1514).
- `primary_callee_name_is_allowed` (4312).
- `python_receiver_rooted_at_self` (3718), `python_receiver_is_exempt` (3733), `python_callee_is_bound_parameter` (3809).
- `python_iris_cls_callee` (2400), `strip_and_validate_string_arg` (2316), `is_string_like` (62), `extract_nth_string_arg` (2378), `s_py_dispatch_suffixes` (91) and the dispatch tail of `handle_calls`.

### Unified walk (`extract_unified.c`)

- `cbm_extract_unified` (2619): cursor walk, depth tracking, trivia check (`is_unified_trivia_node`, 2088).
- `push_scope` (309), `pop_expired_scopes` (440), `py_nearest_scope_qn` (924).
- `compute_func_qn` (935) and `compute_class_qn` (1137), generic tails.
- `push_boundary_scopes` (2423): function, class, and lexical frames; `lexical_boundary_kind` (2345).
- `py_param_bind` (215), `py_param_unwind_to` (244), `cbm_walk_python_param_is_bound` (257), `py_parameter_name` (268), `py_bind_scope_parameters` (291).

### Usages (`extract_usages.c`)

- `handle_usages` (2653), reduced to call-reference candidates.
- `call_reference_candidate_site` (1610), Python cases.
- `python_direct_callable_attribute_site` (1443), `is_direct_argument_value` (1348), `paren_wrapped_direct_argument_site` (1571).
- `is_argument_container_kind` (1292), `is_labeled_argument_kind` (1297).

Upstream emits each reference as a value usage. A language-server row upgrades a candidate site (`may_be_call_reference`) to `CBM_USAGE_CALL_REFERENCE`. v1 does not port the language-server pass. So the port keeps the candidate sites as `Usage` facts and drops the plain value reads. See "Divergences from upstream".

### TypeScript, TSX, and JavaScript (`lang/typescript.rs`)

Every `CBM_LANG_TYPESCRIPT`, `CBM_LANG_TSX`, and `CBM_LANG_JAVASCRIPT` branch that feeds a retained field:

- `extract_defs.c`: `resolve_toplevel_arrow_name` (680, in `func_name_node`); `walk_defs` function descent (12614) and namespace branch (12638, `namespace_kinds`); `extract_typescript_namespace_def` (11917); `extract_ts_bases` (4338) with `collect_ts_bases` (4303) and `push_base_text` (4273); the child-decorator path of `extract_decorators` (3974); the fallback body kinds of `find_class_body` (8466); the class-field arrow method in `extract_class_methods` (8923); `extract_enum_members` (9499) with `is_enum_member_kind` (9380) and `push_enum_member` (9411); `extract_js_vars` (9703), `extract_destructured_vars` (9583), `destructure_ident` (9567), and `is_require_import_call` (9546).
- `extract_imports.c`: `walk_es_imports` (1244), `parse_es_imports` (1291), `process_es_import_statement` (1151), `process_import_clause` (1118), `process_named_imports` (1092), `process_commonjs_require` (1188), `find_es_source_node` (1076), `strip_quotes` (82).
- `extract_calls.c`: the member-call receiver flag of `handle_calls` (4482); `extract_jsx_component_ref` (3169, TSX and JavaScript only).
- `extract_unified.c`: the `SCOPE_NAMESPACE` branch of `push_boundary_scopes` (2506).
- `extract_usages.c`: the `ts_family` case of `call_reference_candidate_site` (1627).
- `helpers.c`: `js_keywords` (88), `cbm_is_namespace_scope_kind` (600).

The TypeScript-only namespace branches do not apply to the JavaScript row, as upstream gates them. The heritage walker applies to JavaScript too. This is a deliberate deviation (see "Batch B3", "Deliberate deviations").

Upstream quirks that the port keeps: a bare enum member (`Green` in `enum { Red = 1, Green }`) is a `property_identifier` and makes no Variable; `require` is in `js_keywords`, so a bare `require(...)` call is no Call fact; a generator function expression bound to a variable makes neither a Variable nor a Function.

## Dropped code

### Language-server pass

- `cbm.c:3946-3967` runs `cbm_run_py_lsp` (cbm.c:3947) and `cbm_run_ts_lsp` (cbm.c:3966) after extraction. The port does not run them (design D4, spec non-goal).
- This drops `py_builtins` pseudo-definitions, synthetic calls, and `resolved_calls`.
- The `lsp/` directory is not ported.

### Environment and global reads

The port reads no environment variable and no process-global state.

| Upstream read | Location | Reason |
|---|---|---|
| `CBM_WALK_MAX_NODES` | `cbm.c:617` | Node budget; the walk has no budget (G12) |
| `CBM_TEST_WALK_BUDGET_NODES` | `extract_unified.c:2666` | Test seam |
| `CBM_INDEX_QUARANTINE_FILE` | `cbm.c:1299`, check at `cbm.c:3650` | Crash quarantine |
| `CBM_INDEX_MARKER_FILE` | `cbm.c:1262` | Crash marker |
| `CBM_TEST_CRASH_ON`, `CBM_TEST_HANG_ON`, `CBM_TEST_EXIT_ON` | `cbm.c:1401-1411` | Fault-injection test seams |
| `CBM_TEST_SQL_FULL_PARSE_ON` | `cbm.c:3336` | SQL test seam |
| `CBM_TEST_WALL_STALL_ON` | `cbm.c:3776` | Parse-time test seam |
| `CBM_TEST_LSP_SKIP_ON` | `cbm.c:3841` | Language-server test seam |
| `return_type_table` | `extract_unified.c:805` | Cross-file table; makes a file depend on other files |
| `g_extract_macros` | `cbm.c:61` | C macro switch; no C row in v1 |
| parse and extract counters (`total_*_ns`) | `cbm.c:48-53` | Profiling |
| thread-local parser and cursor caches | `cbm.c:679`, `cbm.c:935-1034` | The port makes one parser per call |

### Timeouts and size

- The upstream per-file parse timeout (`cbm_timeout_cb`, cbm.c:656) is not ported. The port has no timeout (G12).
- `giraph::graph::build` skips a file over 1 MiB and emits only its File node with the label `skipped:size`.

### Memory internals

- Arenas, `result_spill.c`, `result_compact.c`, LZ4 and Zstandard stores, and the `wd_grow` frame allocator are not ported. Rust `Vec` replaces them.

### Paths that feed only dropped fields (design D4)

- `extract_defs.c`: docstrings (`extract_docstring`), complexity (`set_def_complexity`), MinHash fingerprints (`compute_fingerprint`), routes (`extract_route_from_decorators`), test roles, platform variants (`cbm_platform_neutral_qn`), parameter names and types, Python field types (`extract_py_field_types`, 7764).
- `extract_unified.c`: string constants, URL builders, throws, read and write records, type references, environment accesses, type assignments, string references, YAML and infrastructure bindings, loop and branch depth, the lexical-binding table (`cbm_finalize_lexical_usages`, extract_usages.c:2437).
- `extract_calls.c`: call arguments, URL and topic arguments, route prefixes, handler arguments, call-site spans.
- `cbm.c`: definition variants (`cbm_mark_def_variants`, 2964), preprocessor passes, error ranges, parse-coverage metrics, enclosing-callable sweep (3549). `parse_incomplete` keeps only `root.has_error()`.

### Deferred to later slices

- The other `LangSpec` rows and their branches. Slice 3 ports TypeScript and TSX. Slice 4 copies all rows.
- `inside_import` (extract_unified.c:2145, `is_actual_import_boundary`, JavaScript family branch). It suppresses ordinary usages inside an import. The port keeps only call-reference candidates. A candidate site is never inside an import or re-export, so no fact changes.
- `node_already_has_lexical_scope` (extract_unified.c:2402). The port can push a second lexical frame for one node. This only nests one parameter lifetime again and does not change any fact.

## Label to kind map

`gg_extract::kind_for_label` maps upstream labels to node kinds.

| Upstream label | Kind |
|---|---|
| `Module`, `Class`, `Function`, `Method`, `Variable` | same name |
| `Interface`, `Enum`, `Type`, `Struct` | `Class` |
| `Field`, `Constant` | `Variable` |

`graph::build` drops every other label and logs one count line per run. A search of the label assignments in the upstream `internal/cbm/*.c` files finds these other labels: `ADR`, `Diagram`, `DiagramElement`, `Index`, `Macro`, `Model`, `Route`, `Section`, `Storage`, `Table`, `Trigger`, `View`, and `XData`. The Python row emits none of them. `Table` and `View` (`add-schema-and-package-nodes`) and `Section` (`add-rationale-and-section-nodes`) are node kinds now.

## Divergences from upstream

- `LangSpec` has the fields `embedded` and `resolver` (design D4). `SPECS` and `spec_for_path` of slice 2 are gone. The registry replaces them.
- QN prefix: upstream QNs start with the project name. `QnCtx` carries the prefix. Production passes the empty prefix and adds no leading `.` (G8).
- Module QN of the Module definition: upstream sets `mod.name` to the file path (extract_defs.c:12801). The port keeps this.
- TSX and JavaScript emit a Call for an uppercase JSX tag. Upstream marks it `requires_lsp_resolution` (extract_calls.c:3169). v1 has no language-server pass, so the resolver (slice 5) decides whether the Call becomes a CALLS edge.
- `graph::build` types a base edge by the label of the resolved target, as upstream does (`cbm_semantic_base_edge_type`, pass_semantic.c:816). The target is a node when the resolver proves it. An unresolved base is INHERITS to its name.
- JSX component tags: an uppercase tag gives CALLS when the tag name resolves to exactly one definition. Otherwise it gives USAGE to the tag name. This is the rule for every call.
- The resolvers port semantics, not code. Upstream resolves in `pass_calls.c` and the language-server pass with type inference. v1 proves a call only through import and definition bindings (design D5, D6).
- `tsconfig.json` `paths` resolve against `baseUrl` when it is set, else against the directory of the config that declares `paths`. This is the TypeScript compiler rule. Upstream `load_tsconfig_file` (path_alias.c:174) always uses the config directory and tries only the first substitution. v1 tries every substitution in order. Upstream applies `baseUrl` only to a specifier that contains `/` and does not start with `@`; v1 applies it to every non-relative specifier, as the compiler does.
- The Python resolver treats an UNKNOWN namespace fact as a barrier that binds no name. A binding before it stays valid. Upstream withholds proof after some UNKNOWN facts.
- Member call callees (`callee-name-chains` D1, D2). Upstream records the callee of a member call as the full text of the callee node (extract_calls.c:279). When the receiver is a call, a subscript, or another expression, that text is source code, such as `os.path.join("a", "b").strip`. The shared rule `calls::chain_callee` replaces this text. The `chain` field of `LangHooks` gives the rule the grammar of the row. A call on a name chain records the chain, joined by `.` with no white space (`self.a.b`, `a.b.c` on several lines). A call on any other receiver records the method name (`strip`) and sets `Call::receiver_is_expression`. When the method name is a keyword of the row, the call records no callee (`df.groupby(k).filter(f)` records only `df.groupby`). The rule runs before the `callee_first` hook. The rule walks a chain in a loop, not by recursion, so a chain of any length gives no stack overflow. This deviation applies to the rows `python`, `typescript`, `tsx`, `arkts`, `javascript`, `java`, `c`, `cpp`, `cuda`, `kotlin`, `rust`, and `rustai`.
- Python (`callee-name-chains`). The chain of an `attribute` ends in an `identifier`; `self` and `cls` are identifiers. The string dispatch (`s_py_dispatch_suffixes`) also accepts the bare method name when the call has `receiver_is_expression`, so `x().classMethodValue("C", "m")` still calls `C.m`. A bare call `classMethodValue("C", "m")` gives no dispatch call, as upstream. The IRIS rewrite (`iris.cls("P.X").M()` is `P.X.M`) clears `receiver_is_expression`, because its callee is a name chain again. After `callee-name-chains`, the Python row version was 4.
- TypeScript and TSX (`callee-name-chains`). The chain of a `member_expression` ends in an `identifier`, `this`, or `super`. An optional chain (`a?.b()`) and a non-null assertion (`a!.b()`) are transparent: both give `a.b`. After `callee-name-chains`, the TypeScript and TSX row versions were 5.
- Resolvers (`callee-name-chains` D4). `resolve::run` proves no target for a call with `receiver_is_expression`. So `os.path.join(a, b).strip()` stays a USAGE edge `strip` when the module defines `strip`. Upstream proves such a call only through its language-server pass, which v1 does not port. After `callee-name-chains`, the Python and TypeScript resolver versions were 3.
- Python parameters as arguments (`callee-name-chains` D5). `usages::handle_usages` records no `Usage` fact for a direct call argument that is a bare name of a parameter of an enclosing function (`check(args)` in `def run(args)`). The rule also applies to the value of a keyword argument (`apply(key=cb)`) and to a name in parentheses (`apply((cb))`). A call of a parameter (`cb(1)`) keeps its call fact. The rule reads `Walk::param_is_bound`, which only the Python `params` hook fills. An attribute argument keeps its `Usage` fact (`apply(obj.cb)` records `cb`). Upstream records the parameter as a candidate site (extract_usages.c:1610).
- Python class and decorated bindings (`python-proof-coverage` D1). The namespace facts do not change: `ns_class_safe` still rejects a class with a base or a body that is not only methods, and `ns_statement` still records a `Shadow` fact with the reason `UnprovenClass` or `Decorated`. `py_resolve::lookup` resolves such a fact to the definition of the name, as for an `OwnDef` fact. Upstream gives no proof for these names. A `CALLS` edge names the definition that the source names, also when a decorator replaces it at run time.
- Python scoped imports (`python-proof-coverage` D4). Upstream `parse_python_imports` reads the top-level statements only. `FileFacts::imports` keeps that set, so `receiver_is_exempt` and its pins do not change. `parse_imports` puts each import statement below the top level (in a function, a class, `try`, `if`, or `with`) into `FileFacts::scoped_imports`. In an `if TYPE_CHECKING:` block, `imports` keeps the upstream set: the direct imports of the consequence that no alternative binds again. `type_checking_block` puts the other imports of the block into `scoped_imports`: a consequence import that an alternative binds again, every import of the consequence after a star import, and every import of the `elif` and `else` branches. Upstream drops these imports. `graph::build` writes an `IMPORTS` edge for each fact of both lists.
- Python scope bindings (`python-proof-coverage` D3). The `boundary` hook of the Python row records `FileFacts::py_scope_bindings` after the unified walk opens the scope of a `def` or a `class`. The scope QN is the QN of the walk frame. A binding is a nested definition (`Def`), an import (`Import`, with the fact that `ns_import` gives), or another binding (`Other`). The scan does not enter the body of a nested definition or a lambda. It reads their headers, so a walrus in a default, an annotation, a decorator, or a base binds the scope (re-check m2). In a comprehension it records only a walrus target. Each binding records its line and the kind of its scope node. A name of a `global` or `nonlocal` statement is no binding of the scope when the scope only reads it. When the scope also binds it in another way, the scope gets one `Other` binding of the name. Upstream has no such record; its language-server pass binds locals with type inference.
- Python receiver class (`python-proof-coverage` D2). `Call::self_class_qn` is the QN of the nearest enclosing class for a call `r.m()` with a direct receiver `r`, when all of these conditions are true. A `def` is between the class and the call; the outermost such `def` is the method. `r` is the name of the first parameter of the method, with any spelling. The method has no `staticmethod` decorator. The method scope binds `r` exactly once. No nested function or lambda between the method and the call binds `r`. The site context of the method body holds the rule (see "Python site context"). A nested `def` or lambda that binds `r` clears it. A call in a parameter default of a method gets no class. `receiver_is_self_attribute` keeps its upstream meaning.
- JS-family receiver class (`python-proof-coverage` D2). `Call::self_class_qn` is the QN of the class for `this.m()` in an instance method, an arrow function in one, or an instance field initializer. A `function`, an object-literal method, a static method, a static field, and a static block give no class. The `node_calls` hook of the JS family records each class field that is no Method definition (`m = 1`, `m: () => void;`) in `FileFacts::class_fields`. An arrow-function field is a Method definition and is not in the list.
- Python comprehension targets (`python-proof-coverage`, review item W7). The Python call hook sets `callee_is_locally_bound` when the head name of the callee is a visible `for` target of a comprehension around the call. A lambda inside the comprehension sees its targets (`proven-variable-reads`, review item W1). The first iterable of a comprehension does not see them. Upstream sets the flag only for a parameter.
- Python site context (branch review M1, M3, m1, m2). The `boundary` hook of the Python row pushes a `PySite` onto `Walk::py_sites` for a node whose children evaluate in another context. `Walk::pop_expired` removes it with its node. The body of a `def` or `class` opens a context. The header and the decorators of a definition, a lambda, a comprehension, and its first iterable each open one too. A header and a decorator have the context around the definition. A lambda body and a comprehension, but not its first iterable, clear `class_first`. A lambda default keeps the context around the lambda (re-check B2). The `pre_node` hook opens a body context before the hooks of the body node run, because a lambda body can be a site itself. The call hook and the read hook read the top context only, so each site costs O(1). Upstream has no such state. `Call` gets `scope_qn`, `scope_line`, and `class_first`, as `Read` has. The Python call hook sets them from the site context; the other rows keep `enclosing_func_qn`, line 0, and no class first. `enclosing_func_qn` stays the source of the edge, also for a call directly in a class body. `PyScopeBinding` gets the span and the kind of its scope node. So a property getter and its setter keep their bindings apart, and so do a class and a function of one QN. `FileFacts::class_sites` records the header context of each class, and the resolver reads the bases of the class from it (re-check B1). `Call::site_line` and `Read::site_line` hold the line of a class-first site. A class binding counts only when it takes effect on an earlier line; a later one gives the module scope, as `LOAD_NAME` does (re-check m1). A binding takes effect at the last line of its statement, so a `def` or `class` binds after its header (re-check N1). A class binding under an `if`, a loop, a `match`, or a `with` proves nothing; a `try` binding still counts (re-check N2). The call hook tests a callee head with the rule of the read hook. So a parameter does not bind a call in its own default (re-check m4).
- Resolvers (`python-proof-coverage` D2, D3, D5). `resolve::value` looks up the head of a callee in one walk over the enclosing function scopes (`Lang::scope_binding`), before the module scope. One nested definition or one import of the name proves its target. Another binding, or two bindings, stops the walk with no proof. The default `scope_binding` (TypeScript) reads the definitions only. A callee with white space, a bracket, a comma, `=`, or a quote gives no lookup and no probe. `resolve::run` applies the receiver rule to a call with `self_class_qn`. The rule walks the bases breadth first over distinct classes, so each class costs one step; `MAX_DEPTH` bounds the distance from the class of the call. The rule skips a base that an `Impl` fact of the class names (`implements I`). A class field in `class_fields` binds its name with no proof. The Python resolver indexes the scope bindings of each file once per call. In the Python resolver, a package attribute in a call-site chain that no binding gives is a submodule only when an import statement of the file under resolution, or of the `__init__.py` of the package, names it (`Lang::member_module`). The check compares locations (`dir/sub`), not dotted names. `from . import sub` in `pkg/__init__.py` takes the submodule step. After `python-proof-coverage`, the Python row version was 5 and the JavaScript row version was 5. The TypeScript and TSX row versions were 6, and the Python and TypeScript resolver versions were 4. The rows `arkts`, `html`, `vue`, `svelte`, and `astro` kept their versions: they have no resolver, so `self_class_qn` does not change their graph output.
- Python reads (`proven-variable-reads` D3). Upstream drops plain value reads (see "Usages"). The `pre_node` hook of the Python row records a `Read` fact for an identifier or the outermost `attribute` of a chain of identifiers. The site is in an expression position, inside a function or a class. `reader_qn` is the QN of the definition that holds the read, and `reader_line` is the first line of that definition. `scope_qn` is the scope where Python evaluates the read. For a read in the body, it is the reader. For a header read (a parameter default, a decorator, a class base or keyword), it is the frame around the definition, or the module QN at the top level. The site context gives `reader_qn`, `scope_qn`, `scope_line`, and `class_first`. The hook records no fact for a callee, a keyword-argument name, an attribute member alone, a definition or parameter name, or a binding target. It also records no fact for a `del` target, a `global` or `nonlocal` name, an import, or an annotation. A `match` pattern and a read at module level give no fact either. A `del` target is a name whose chain of tuples, lists, parentheses, and expression lists ends at a `delete_statement`. So `del (A, B)` and `del X.y` give no fact, and `del Z[0]` reads `Z`. The hook records no fact when a visible comprehension target binds the head name. It records none when a parameter of an open `def` or lambda binds it, except a parameter of the `def` whose header holds the read. `Walk::py_reads` keeps one fact for one name, reader, reader line, scope, scope line, and class-first flag. A call argument keeps its `Usage` fact.
- Python variables (`proven-variable-reads` D2). `py_resolve::lookup` resolves a last binding fact `Shadow` with the reason `Value` to the `Variable` node of the name. `ns_assignment` records that fact only for an assignment of one identifier. A `Variable` definition with no binding fact proves nothing: a class attribute keeps a module-level QN, and an annotation alone or a tuple target binds no name in the namespace facts. Upstream proves no variable.
- Read rule (`proven-variable-reads` D4). `resolve::run` resolves each `Read` fact with `value` from its `scope_qn` and keeps a `Variable` target only. A call goes through the same `value` from its own scope fields. When `class_first` is true, the walk sees the class scope `scope_qn` first and then skips each outer class. Each step reads the scope node whose span holds `scope_line`. `graph::build` writes the edge from the node of `reader_qn` whose span holds `reader_line`. A call keeps only callable kinds. After `proven-variable-reads`, the Python row version was 6 and the Python resolver version was 5.
- JavaScript resolution (`javascript-resolver` D1, D5, D6). Upstream resolves JavaScript calls only in its language-server pass. The `javascript` row uses the TypeScript resolver. The resolver tries the candidates of a module path in this order. First come the path with a `.ts`, `.tsx`, `.mts`, or `.cts` extension, and the stem with `.ts`, `.tsx`, `.d.ts`, `.mts`, `.cts`. Then come the path with a JavaScript extension, and the stem with `.js`, `.jsx`, `.mjs`, `.cjs`. Last come the TypeScript `index` files and the JavaScript `index` files. So `./util.js` still resolves to `util.ts` when both files exist. A file of the stem now comes before a directory index, as in TypeScript with `allowJs`: `./one` with `one.js` and `one/index.ts` resolves to `one.js`. An importer of the `javascript` row has no `.d.ts` candidate. `Lang::call_module` gives the value of a call of a module. The TypeScript resolver gives the whole CommonJS export (`module.exports = f`). An ES namespace object gives nothing.
- `require` bindings (`javascript-resolver` D2, D3). Upstream `process_commonjs_require` binds only an identifier. The shared hooks also bind each shorthand property `{ a }` and each pair `{ a: b }` of an object pattern to the member `a`. A rest element and a nested pattern bind nothing. Upstream `extract_destructured_vars` gives a `Variable` node for each destructured name. The port gives no `Variable` node for a declarator whose value is a `require` call, for an identifier and for an object pattern. An array pattern keeps its nodes. A binding needs a top-level declaration and a `require` call with exactly one string argument. A nested `require` binds its names in the scope of the declaration, as a parameter does, so a call of such a name proves nothing. Its import fact stays. This applies to the rows `javascript`, `typescript`, `tsx`, `arkts`, and to the scripts of `html`, `vue`, `svelte`, and `astro`.
- CommonJS exports (`javascript-resolver` D4). Upstream records no CommonJS export. The `javascript` row reads the top-level statements in source order. `module.exports = { a, b: c }` and `module.exports = f` remove the earlier CommonJS exports. `module.exports.a = x` and `exports.a = x` export `x` as `a` when `x` is an identifier. `exports.a = x` gives nothing in a file that assigns `module.exports`. The surviving exports are `EsNsFact::Export` facts. `FileFacts::commonjs` marks the file and holds the whole export. A write to `module.exports`, `module.exports.x`, `module.exports[..]`, `exports.x`, or `exports[..]` at any depth sets the mark, and so does `Object.assign(module.exports, ..)` or `Object.assign(exports, ..)`. A CommonJS module exports only its facts: the resolver does not use a top-level definition as an implicit export. A marked file also records its ES export declarations (`export function f`, `export class C`, `export const x`) as export facts.
- TypeScript module scope (`javascript-resolver` W1). An object-literal method and a nested function get a QN of the module scope. So `Ts::local` gives no proof for a name with an own top-level declaration (D8) and an import binding. The implicit export of a top-level definition has the same rule. A definition of that QN with no declaration does not hide the import.
- Module-scope declarations (`javascript-resolver` D8). Upstream has no such record. The definitions pass records the start byte of each node that gets a `Function` or `Class` definition, with its QN, in the transient map `ExtractCtx::def_nodes`; the facts do not change. The shared import hook records an `EsNsFact::Decl` fact for each name that a top-level statement declares: a function, a class, an enum, an interface, a type alias, a namespace, and each name of a `const`, `let`, or `var` pattern. The hook reads them through `export`, `export default`, and `declare`. The flag `own` is true when the declaring node (the declaration, or the value of an identifier declarator) has a definition with the QN of the top-level name. A value counts only when it is an arrow function, a function expression, a generator function, or a class: a call or a member access starts at the byte of its left end. A non-kept overload signature gives no fact. `Ts::local` and the implicit export prove a name only when each of its declarations is own; a block that declares a name twice merges the same way. A declaration without `own` hides the name, unless an import binds it. With no declaration, the import binding decides, so a nested definition or an object-literal member hides nothing. The hosts of an embedded script record the same facts; they have no resolver.
- Block declarations (`javascript-resolver` D9). Upstream has no such binding. The `params` hook binds the names that the statements of a `statement_block` declare, through `export`, in the frame of that block. It also binds a `catch` parameter, the variables of a `for` header, and the own name of a named function or class expression. A name carries the QN of the `def_nodes` entry of its declaring node, or none. The walk keeps its bindings in a map from a name to a stack, so a lookup costs O(1). A call whose innermost binding has a QN gets `Call::local_def_qn`, and the shared driver proves it from that definition. A call whose innermost binding has no QN is locally bound. Known limits: a `var` of a nested block binds only in its block, a declaration of a `switch` case binds nothing, and a `namespace` import alias binds nothing.
- JS-family parameters (`javascript-resolver` P1). The `params` hook of the shared hooks binds the parameters of a function, an arrow function, and a method. A call whose callee head is such a parameter has `callee_is_locally_bound`. This also applies `callee-name-chains` D5: a parameter passed on as an argument records no `Usage` fact. The innermost binding wins: a declaration of an inner block (D9) hides a parameter of an outer function. Upstream records the parameter as a candidate site.
- Versions (`javascript-resolver`). After `javascript-resolver`, the JavaScript row version was 6, the TypeScript and TSX row versions were 7, and the TypeScript resolver version was 5. The rows `arkts`, `html`, `vue`, `svelte`, and `astro` had the version 5, because the `Variable` rule changes their output.
- TypeScript function overload sets (`node-key-collisions` D2). Upstream gives each `function_signature` of an overload set its own definition, so one function name in one scope has several node keys and the resolver proves no call of it. The port gives one definition for the set. A set is a run of sibling statements of one scope that declare one name with `function_signature` nodes, then at most one `function_declaration`, which ends the run. The scope is a module, a namespace body, or an ambient block. The run looks through `export_statement`, `ambient_declaration`, and comments. Any other statement ends the run. The kept member is the `function_declaration`, else the first signature. The `def` hook of the TypeScript-only hooks (`overload_def`) skips the other members. The `func_def` hook (`overload_func_def`) sets the first line of the set, the last line of the set, and the type names of every member in source order. It also sets the body hash from the bytes of the whole set, from the start of the first member to the end of the last member (`defs::range_hash`). So an edit of any member changes the node. A class method with overloads already gives one Method definition, and an interface member gives none, so the rule does not touch them. The JavaScript row has no `function_signature` and no such hooks.
- Versions (`node-key-collisions` D3). After `node-key-collisions`, the TypeScript and TSX row versions were 8, and the ArkTS row version was 6. The rows `html`, `vue`, `svelte`, and `astro` had the version 6, because a `<script lang="ts">` block with an overload set gives one definition (`tests/ts_overload_sets.rs`). No parity pin of these rows changes.
- `LangHooks` has more fields than the sketch in design D4: `class_body`, `vars`, `callee`, `call_dispatch`, `qn_outer`, `params`, `usage_site`, `exported`, `keywords`, and `resolvable_builtins`. Slice 3 adds `bases`, `namespace_kinds`, `namespace_def`, `descend_func`, and `node_calls`. Each field holds one upstream `case CBM_LANG_*` group.

## Batch B5

Batch B5 ports the per-language special cases of Haskell, OCaml, Elm, PureScript, ReScript, Agda, Lean, Racket, Scheme, Common Lisp, Clojure, Emacs Lisp, Fennel, Janet, and Chialisp. Upstream is `d4980ad7570b`. The language modules are `src/lang/<language>.rs`. The helpers that several of them share are in `src/lang/b5_common.rs`.

Tests:

- `tests/parity_b5.rs` ports the upstream test cases (inventory below). Run `cargo test -p gg-extract --test parity_b5`. The Lean cases need `--features lang-lean` (Lean is in `heavy`).
- `tests/parity_b5_branches.rs` has one test for each special case that no upstream test pins.
- `tests/linked_rows.rs` keeps only the pair `("ocaml", "Class")` in `PENDING`. Upstream has no OCaml class-name branch, so upstream also yields no OCaml class.

### New `LangHooks` fields

The wave 1 consolidation replaced the fields of this table. See "Wave 1 consolidation" for the current field names.

| Field | Upstream | Core call site |
|---|---|---|
| `func_name` | `cbm_resolve_func_name` (extract_defs.c:737) | `defs::resolve_func_name` (defs.rs:126), used in `extract_func_def` (defs.rs:150) and `compute_func_qn` (unified.rs:121) |
| `class_name` | `extract_class_def` name fallbacks (extract_defs.c:7976, 8072) | `extract_class_def` (defs.rs:229) |
| `call_skip` | `call_node_is_definition_container` (extract_calls.c:743), `lean_is_in_type_position` (extract_calls.c:2217) | first lines of `extract_callee_name` (calls.rs:110) |
| `func_qn` | `compute_func_qn` language branches (extract_unified.c:935) | `compute_func_qn` (unified.rs:116) |
| `outer_func_only` | OCaml skip of nested `value_definition` (extract_unified.c:2439) | `push_boundary_scopes` (unified.rs:198), `Walk::has_func_scope` (unified.rs:100) |
| `source_views` | `extract_cpp_branch_views` (cbm.c:3392), `cpp_branch_views.c` | `extract_views` after the unified walk (lib.rs:166, 177) |

The existing fields `def`, `import`, `callee`, and `keywords` carry the rest. Each language sets `keywords` to `GENERIC_KEYWORDS` (helpers.c:146), because `cbm_is_keyword` uses that table for a language with none of its own. The core has no such default yet.

### Special cases by language

`ported` means a hook with a citation in the module. `N/A` gives the reason letter of design D4.

| Language | Upstream branch | State |
|---|---|---|
| Haskell | cpp_branch_views.c:13, cbm.c:3392, 3340 (`#if` branch views) | ported (`source_views`) |
| Haskell | extract_calls.c:1604 (`extract_fp_callee`) | ported |
| Haskell | extract_defs.c:509, 742 (`signature` has no name, `function` name) | ported (`func_name`) |
| Haskell | extract_imports.c:3840 (`parse_haskell_imports`) | ported |
| Haskell | extract_usages.c:124, 485 | N/A(a): value usages |
| Haskell | helpers.c:908, 1590 | N/A(a): test definitions; the root is not a module parent, so no module variable |
| Haskell | spawn_patterns.c:357 | N/A(a): process-spawn facts |
| OCaml | extract_defs.c:368 (`resolve_ocaml_func_name`) | ported |
| OCaml | extract_calls.c:1604 | ported |
| OCaml | extract_imports.c:3843 (`open_module`) | ported |
| OCaml | extract_unified.c:2439 (outermost definition only) | ported (`outer_func_only`) |
| OCaml | extract_defs.c:5130, 5165 | N/A(a): parameter types |
| OCaml | extract_usages.c:126, 862; helpers.c:910, 1592; spawn_patterns.c:367 | N/A(a) |
| Elm | extract_defs.c:513, 1064 (`value_declaration` name) | ported |
| Elm | extract_calls.c:1564 (`extract_elm_callee`) | ported |
| Elm | extract_imports.c:3955 (`parse_elm_imports`) | ported |
| Elm | extract_calls.c:4252 (callee leaf) | N/A(a): call descriptor |
| Elm | extract_usages.c:157, 480 | N/A(a) |
| PureScript | extract_calls.c:1604 | ported |
| PureScript | extract_imports.c:3995 (default `parse_spec_imports`) | ported |
| PureScript | extract_calls.c:4256 (callee leaf); extract_usages.c:189, 482 | N/A(a) |
| ReScript | extract_defs.c:861 (`function` name from `let_binding`) | ported |
| ReScript | extract_defs.c:8072 (`type_binding` class name) | ported (`class_name`) |
| ReScript | extract_imports.c:3995 | ported |
| ReScript | extract_usages.c:187, 481 | N/A(a) |
| Agda | extract_defs.c:965, 7976 (function and class names) | ported |
| Agda | extract_unified.c:1056 (call scope of the body clause) | ported (`func_qn`) |
| Agda | extract_calls.c:757, 1644, 1414 (definition role, application head) | ported (`call_skip`, `callee`) |
| Agda | extract_imports.c:3995 | ported |
| Agda | extract_calls.c:4179, 4249 (callee descriptor); extract_usages.c:184, 476 | N/A(a) |
| Lean | extract_defs.c:524 (`resolve_lean_func_name`) | ported |
| Lean | extract_calls.c:2217 (type position) | ported (`call_skip`) |
| Lean | extract_imports.c:3862 | ported |
| Lean | extract_usages.c:490; helpers.c:922, 1628 | N/A(a) |
| Racket, Scheme, Clojure | extract_defs.c:12292, 12544 (`extract_lisp_def`) | ported (`def`) |
| Racket, Scheme, Clojure | extract_calls.c:745, 1569 (definition role, `extract_lisp_callee`) | ported |
| Racket, Scheme, Clojure | extract_unified.c:520, 993 (`compute_lisp_func_qn`) | ported (`func_qn`) |
| Racket, Scheme, Clojure | extract_imports.c:3883, 3884, 3888 (`parse_lisp_imports`, `ns` clauses) | ported |
| Racket, Scheme, Clojure | extract_usages.c:152, 162, 164, 574 | N/A(a) |
| Common Lisp | extract_defs.c:501 (`defun` name) | ported |
| Common Lisp | extract_calls.c:622, 635, 746, 1569 | ported |
| Common Lisp | extract_imports.c:3887 (`defpackage`, `in-package`) | ported |
| Common Lisp | extract_usages.c:153, 470; helpers.c:1624 | N/A(a) |
| Emacs Lisp | extract_calls.c:639, 746, 1570 | ported |
| Emacs Lisp | extract_imports.c:3885 | ported |
| Emacs Lisp | extract_usages.c:161 | N/A(a) |
| Fennel | extract_calls.c:1570 | ported |
| Fennel | extract_imports.c:3886 | ported |
| Fennel | extract_usages.c:163, 471 | N/A(a) |
| Janet | extract_defs.c:12562 (`extract_janet_def`) | ported (`def`) |
| Chialisp | extract_defs.c:12292-12560 (labels, quote, `mod`, descent) | ported |
| Chialisp | extract_calls.c:777, 812, 867, 1571 (operators, binders, quotes) | ported |
| Chialisp | extract_unified.c:521, 994 | ported |
| Chialisp | extract_imports.c:2745, 3889 (`include`, `embed-file`, `compile-file`) | ported |
| Chialisp | extract_usages.c:165, 469, 555 | N/A(a) |

All usage branches are N/A(a): the port keeps the call-reference candidates only (see "Usages"). None of the 15 languages stamps a candidate (`language_may_stamp_exact_callable_value_candidate`, extract_usages.c:1465).

### Divergences and quirks

- The namespace or package that `lisp_set_namespace` records (`CBMFileResult.namespace_name`) is a dropped field. The `:require` and `:use` clauses still give imports.
- The upstream comment says the Clojure, Racket, and Scheme walk descends into the children of a definition list. It does not: the list is also a function node type, so the walk continues without descending. A nested `define` gives no definition. The port keeps this.
- `lean_is_in_type_position` compares the start of an `apply` with the end of the first `type` field child. In the vendored Lean grammar that child is the `:` token, so the type of `def greet : IO Unit` gives a call `IO`. The port keeps this.
- Calls and usages that a Haskell branch view repeats come back as duplicates (cbm.c:3389). `Calls` in the facts therefore hold duplicates for a file with `#if` groups. Definitions and imports are deduplicated as upstream does.
- OCaml and PureScript `class_declaration`-like nodes without a `name` field give no class definition. Upstream has no branch for them.
- `find_base_from_children` (extract_defs.c:4843) is not in the core. None of the 15 rows has a class node with those child kinds.

### Conflict points with other batches

A batch that adds a hook for the same upstream branch would add the same core call site. The sites are: `resolve_func_name` and the `class_name` call in `defs.rs`, the `call_skip` call at the top of `extract_callee_name`, the `func_qn` and `outer_func_only` lines in `unified.rs`, and `extract_views` in `lib.rs`. The merge keeps one copy of each.

### Inventory

Count: 110. The id is `<file>:<line>` of the upstream `TEST`, or `<file>:<language>` for a table row. The prefixes are `ext` (`test_extraction.c`), `gi` (`test_grammar_imports.c`), `gr` (`test_grammar_regression.c`), `gpa`, `gpb`, `gpc`, `gpd` (`test_grammar_probe_*.c`), `ncp` (`test_node_creation_probe.c`), `cv` (`test_conditional_variants.c`), `cx` (`test_complexity.c`), `sp` (`test_spawns.c`), `lc` (`test_lang_contract.c`), and `lang` (`test_language.c`). For an N/A row, the note is the justification.

| Id | Test | Language | Disposition | Notes |
|---|---|---|---|---|
| ext:1769 | haskell_function | Haskell | ported |  |
| ext:1781 | ocaml_function | OCaml | ported |  |
| ext:1966 | chialisp_puzzle_defs_and_labels | Chialisp | ported |  |
| ext:2007 | chialisp_comment_line_endings | Chialisp | ported |  |
| ext:2026 | chialisp_library_defs_and_quoted_data | Chialisp | ported |  |
| ext:2047 | chialisp_export_names_do_not_duplicate_defs | Chialisp | ported |  |
| ext:2071 | chialisp_comment_before_def_head_keeps_the_name | Chialisp | ported |  |
| ext:2090 | chialisp_dialect_sigil_is_not_a_file_import | Chialisp | ported |  |
| ext:2159 | elm_function | Elm | ported |  |
| ext:2729 | emacs_lisp_defun | Emacs Lisp | ported |  |
| ext:2742 | emacs_lisp_defvar | Emacs Lisp | ported |  |
| ext:2754 | haskell_data_type | Haskell | ported |  |
| ext:2767 | clojure_function | Clojure | ported |  |
| ext:3501 | commonlisp_defun | Common Lisp | ported |  |
| ext:3512 | commonlisp_multiple_functions | Common Lisp | ported |  |
| ext:3521 | commonlisp_defmacro | Common Lisp | ported |  |
| ext:10418 | extract_rescript_let_bindings_use_the_walk_cursor | ReScript | N/A(a) | asserts `result->usages` count of `target` (128 and 1024 reads) and the slow-parent counter; value usages are dropped (PORTING.md, Usages) and the counter is a C seam (c) |
| gi:haskell | grammar_imports_extracted haskell | Haskell | ported |  |
| gi:ocaml | grammar_imports_extracted ocaml | OCaml | ported |  |
| gr:agda | grammar_regression_all agda | Agda | ported |  |
| gr:clojure | grammar_regression_all clojure | Clojure | ported |  |
| gr:commonlisp | grammar_regression_all commonlisp | Common Lisp | ported |  |
| gr:emacslisp | grammar_regression_all emacslisp | Emacs Lisp | ported |  |
| gr:fennel | grammar_regression_all fennel | Fennel | ported |  |
| gr:haskell | grammar_regression_all haskell | Haskell | ported |  |
| gr:ocaml | grammar_regression_all ocaml | OCaml | ported |  |
| gr:purescript | grammar_regression_all purescript | PureScript | ported |  |
| gr:racket | grammar_regression_all racket | Racket | ported |  |
| gr:rescript | grammar_regression_all rescript | ReScript | ported |  |
| gr:scheme | grammar_regression_all scheme | Scheme | ported |  |
| gr:chialisp | grammar_regression_all chialisp | Chialisp | ported |  |
| gr:elm | grammar_regression_all elm | Elm | ported |  |
| gr:janet | grammar_regression_all janet | Janet | ported |  |
| gpa:372 | probe_clojure_functions | Clojure | ported |  |
| gpa:388 | probe_clojure_defmulti | Clojure | ported |  |
| gpa:406 | probe_clojure_defrecord | Clojure | ported |  |
| gpa:420 | probe_clojure_imports_edge | Clojure | N/A(c) | asserts IMPORTS edges of the index pipeline and store (`m.imports >= 1`); the import facts are ported in gpb:1017, gpb:1099, and gpc:196 |
| gpa:447 | probe_commonlisp_functions | Common Lisp | ported |  |
| gpa:461 | probe_commonlisp_defmacro | Common Lisp | ported |  |
| gpa:476 | probe_commonlisp_defstruct | Common Lisp | ported |  |
| gpa:491 | probe_commonlisp_imports_edge | Common Lisp | N/A(c) | asserts IMPORTS edges of the index pipeline and store (`m.imports >= 1`) |
| gpa:734 | probe_emacslisp_functions | Emacs Lisp | ported |  |
| gpa:750 | probe_emacslisp_defvar | Emacs Lisp | ported |  |
| gpa:767 | probe_emacslisp_imports_edge | Emacs Lisp | N/A(c) | asserts IMPORTS edges of the index pipeline and store (`m.imports >= 1`) |
| gpa:793 | probe_fennel_functions | Fennel | ported |  |
| gpa:807 | probe_fennel_lambda | Fennel | ported |  |
| gpa:820 | probe_fennel_imports_edge | Fennel | N/A(c) | asserts IMPORTS edges of the index pipeline and store (`m.imports >= 1`) |
| gpb:983 | racket_function_nodes | Racket | ported |  |
| gpb:1000 | racket_struct_node | Racket | ported |  |
| gpb:1017 | racket_require_import_extracted | Racket | ported |  |
| gpb:1037 | racket_imports_edge | Racket | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`) |
| gpb:1063 | rescript_function_nodes | ReScript | ported |  |
| gpb:1077 | rescript_type_node | ReScript | ported |  |
| gpb:1099 | rescript_open_import_extracted | ReScript | ported |  |
| gpb:1117 | rescript_imports_edge | ReScript | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`) |
| gpc:179 | scheme_function_nodes | Scheme | ported |  |
| gpc:196 | scheme_import_not_extracted | Scheme | ported |  |
| gpc:209 | scheme_require_not_extracted | Scheme | ported |  |
| gpc:222 | scheme_module_node | Scheme | ported |  |
| gpd:191 | probe_agda_function | Agda | ported |  |
| gpd:209 | probe_agda_data_type | Agda | ported |  |
| gpd:228 | probe_agda_imports_edge | Agda | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`) |
| gpd:511 | probe_elm_function | Elm | ported |  |
| gpd:527 | probe_elm_type_alias | Elm | ported |  |
| gpd:550 | probe_elm_imports_edge | Elm | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`) |
| gpd:640 | probe_janet_no_crash | Janet | ported |  |
| gpd:654 | probe_janet_function_extraction_gap | Janet | ported |  |
| gpd:719 | probe_lean_imports_edge | Lean | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`) |
| gpd:1197 | probe_purescript_function | PureScript | ported |  |
| gpd:1213 | probe_purescript_data_type | PureScript | ported |  |
| gpd:1234 | probe_purescript_imports_edge | PureScript | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`) |
| ncp:1409 | probe_haskell_functions_calls | Haskell | ported |  |
| ncp:1424 | probe_haskell_data_type | Haskell | ported |  |
| ncp:1495 | probe_ocaml_functions_calls | OCaml | ported |  |
| cv:349 | cv_haskell_cpp | Haskell | ported | `variants` property and graph edges omitted (a) |
| cv:360 | cv_haskell_cpp_elif_nested | Haskell | ported | `variants` property and graph edges omitted (a) |
| cx:1313 | complexity_rescript_error_recovery_lexing_is_linear | ReScript | N/A(c) | counts the bytes the C lexer pulls through a `TSInput` callback; the grammar scanner is the same, but the byte counter is a C test seam |
| sp:81 | spawn_match_bare_names (Haskell rows) | Haskell | N/A(a) | asserts `cbm_spawn_api` matches `callProcess`; process-spawn facts are not retained (design D4) |
| lc:705 | contract_chialisp_constant_resolves_across_files | Chialisp | N/A(a) | asserts a cross-file USAGE edge to a `Constant` node of the index store; value usages and cross-file registry edges are not ported (the `Constant` definition is asserted in ext:1966) |
| lang:167 | lang_ext_haskell | Haskell | ported |  |
| lang:171 | lang_ext_ocaml | OCaml | ported |  |
| lang:175 | lang_ext_mli | OCaml | ported |  |
| lang:217 | lang_ext_clojure | Clojure | ported |  |
| lang:221 | lang_ext_cljs | Clojure | ported |  |
| lang:225 | lang_ext_cljc | Clojure | ported |  |
| lang:253 | lang_ext_commonlisp | Common Lisp | ported |  |
| lang:257 | lang_ext_lsp | Common Lisp | ported |  |
| lang:261 | lang_ext_cl | Common Lisp | ported |  |
| lang:265 | lang_ext_elm | Elm | ported |  |
| lang:309 | lang_ext_emacslisp | Emacs Lisp | ported |  |
| lang:926 | lang_ext_scheme | Scheme | ported |  |
| lang:932 | lang_ext_chialisp | Chialisp | ported |  |
| lang:941 | lang_ext_fennel | Fennel | ported |  |
| lang:972 | lang_ext_agda | Agda | ported |  |
| lang:977 | lang_ext_racket | Racket | ported |  |
| lang:987 | lang_ext_rescript | ReScript | ported |  |
| lang:993 | lang_ext_purescript | PureScript | ported |  |
| lang:1044 | lang_ext_janet | Janet | ported |  |
| lang:799 | lang_res_rescript_stays_rescript | ReScript | N/A(c) | asserts `cbm_disambiguate_res` reads the file to tell ReScript from a Godot `.res` resource; content disambiguation is not ported (PORTING.md, LangSpec rows) |
| lang:1431 | language_classify table rows r.res and q.res | ReScript | N/A(c) | asserts `cbm_disambiguate_res` on file content (`RSRC` binary gives no language); content disambiguation is not ported (PORTING.md, LangSpec rows) |
| ext:1874 | lean_function | Lean | ported |  |
| ext:3142 | lean_parse | Lean | ported |  |
| ext:3152 | lean_call | Lean | ported |  |
| ext:3165 | lean_type_annotation_not_call | Lean | ported |  |
| gi:lean | grammar_imports_extracted lean | Lean | ported |  |
| gr:lean | grammar_regression_all lean | Lean | ported |  |
| gpd:676 | probe_lean_def_functions | Lean | ported |  |
| gpd:688 | probe_lean_theorem | Lean | ported |  |
| gpd:704 | probe_lean_structure_type | Lean | ported |  |
| lang:323 | lang_ext_lean | Lean | ported |  |

## Batch B1

Batch B1 ports the C-family rows: `c`, `cpp`, `cuda`, `objc`, `ispc`, and `dlang` (US-006).

### Module and seams

- `src/lang/c_family.rs` owns every `CBM_LANG_C`, `CBM_LANG_CPP`, `CBM_LANG_CUDA`, `CBM_LANG_OBJC`, `CBM_LANG_ISPC`, and `CBM_LANG_DLANG` branch that feeds a retained field (design D4). `src/lang/b1.rs` declares it when one of the six features is on.
- The six row files (`src/lang/{c,cpp,cuda,objc,ispc,dlang}.rs`) only select hooks. Each row has `version: 2`, because the hooks change the output of the generic table path (design D3).
- `c_family.rs` branches on the row name in the same places where upstream tests `ctx->language`.

New `LangHooks` fields (batch-b1 region of `src/spec.rs`):

| Field | Upstream | Core call site |
|---|---|---|
| `defs_done` | `drop_c_typedefs_shadowed_by_tags` (extract_defs.c:8432) and `cbm_rescue_defs_from_projection` (cbm.c:3219) | `src/defs.rs:73`, after `walk_defs` |
| `func_scope_qn` | `compute_func_qn` (extract_unified.c:935) | `src/unified.rs:111` |
| `class_scope_qn` | `compute_class_qn` (extract_unified.c:1137) | `src/unified.rs:126` |

- `src/spec.rs:40` adds the type alias `ScopeQnHook` for the two scope hooks.
- `src/defs.rs` makes `class_label_for_kind` and `extract_base_classes` `pub(crate)`. Their behaviour does not change.
- The existing fields `def`, `vars`, `import`, `callee`, `usage_site`, `keywords`, and `namespace_kinds` carry the other branches.
- `c_family.rs` keeps its own copy of `generic_keywords` (helpers.c:146). The core has no shared copy yet. A later merge can move it to `helpers.rs`.

### Ported functions

Definitions (`extract_defs.c`, `helpers.c`):

- `walk_defs` C-family branches (12480): ERROR-head recovery, macro definitions, the function branch with `is_template_class_node` (11835), and the class branch.
- Function names: `cbm_resolve_func_name` (737) with `resolve_func_name_c_family` (712), `find_cpp_template_inner_node` (656), the D `identifier` child (808), `cbm_resolve_c_declarator_name_node` (helpers.c:1106), `cbm_c_recovered_func_name` (helpers.c:1034), `cbm_c_macro_wrapped_name_node` (helpers.c:1069), `cbm_c_qualifier_is_recovered` (helpers.c:991), `resolve_qualified_name` (helpers.c:978), `cbm_func_name_node_text` (helpers.c:1189) with `cbm_c_reserved_func_name` (helpers.c:1159).
- `extract_func_def` (6832): the namespace QN (6952), the GoogleTest names (6886, `resolve_cpp_test_macro_name` 5823), the out-of-line method (7023, `cbm_cpp_out_of_line_parent_class` 544), `find_c_params` (5459), `c_declared_return_type` (5711) with `c_rt_render`, and `resolve_cpp_trailing_return` (5733).
- Classes: `extract_class_def` (7853) with the ObjC and D name branches (7886, 7932, 8054), `is_c_tag_reference` (5590), `emit_class_def` (8157) with the D `Struct` label (8194), `extract_c_typedef` (8367), `c_typedef_alias_node` (8337), `drop_c_typedefs_shadowed_by_tags` (8432), `find_class_body` (8466) with the ObjC branch (8484), `compute_class_qn` (11885), `push_class_body_children` (11973), and `push_nested_class_nodes` (11802).
- Bases: the D `base_class` children (4681), the generic fields, and `extract_cpp_base_classes` (4153) with `extract_cpp_base_text` (4124).
- Members: `member_iter_*` (8797, the `cbm_conditional_block_types` flattening, lang_specs.c:2764), `extract_class_methods` (8882), `extract_objc_impl_methods` (8858), `resolve_method_name` (8613), `push_method_def` (8687), `extract_class_fields` (11040) with `extract_c_member_fields` (10914), `c_member_declarator_name` (10777), `c_member_type_text` (10829), `c_macro_typed_member_name` (10890), `fence_fields_named_like_methods` (11387), and `extract_class_variables` (11426).
- Enums: `extract_enum_members` (9499), `extract_c_enum_members` (9467), `c_enum_slot_scan_error` (9442), `push_enum_member` (9411), `c_enum_is_scoped` (5622), and `c_enum_scope_is_class` (5616).
- Variables: `extract_c_declarator_name` (9275), the C case of `extract_vars_mainstream` (9801), the default branch of `extract_var_names` (10269), and the module-level gate `get_module_parents` (helpers.c:1562).
- ERROR-head recovery: `recover_c_error_tag_heads` (11735) and `c_matching_brace_line` (11618).

Rescue pass (`cbm.c`):

- `cbm_rescue_defs_from_projection` (3219) with `cbm_first_branch_projection` (3127), `cbm_proj_directive` (3044), `cbm_proj_if_zero` (3067), `cbm_proj_scan_comments` (3085), `cbm_collect_error_regions` (1634), `cbm_is_eof_terminator_miss` (1561), `cbm_line_contains` (1924), and `cbm_span_contains_callable_def` (1958). It runs for C, C++, and CUDA.

Imports (`extract_imports.c`):

- `parse_c_imports` (1443) with `parse_c_imports_in` (1408), `find_include_path_node` (1370), and `strip_angle_brackets` (1385), for C, C++, and ObjC.
- `parse_dlang_imports` (3392) for D.
- `parse_spec_imports` (2149) with `try_generic_path_fields` (1675) and `generic_import_from_text` (1693), the default branch that CUDA and ISPC take.

Calls, usages, and the unified walk:

- `extract_objc_callee` (extract_calls.c:543).
- The C, C++, and CUDA case of `call_reference_candidate_site` (extract_usages.c:1610).
- `compute_func_qn` with the ObjC selector (extract_unified.c:1009) and the C++ out-of-line class (1103); `compute_class_qn` with the ObjC `identifier` child (1157).
- `cbm_is_namespace_scope_kind` (helpers.c:597) for C++ and CUDA, through `namespace_kinds`.

### Not ported

| Upstream | Reason |
|---|---|
| `extract_cpp_operator_call`, `extract_cpp_implicit_calls` (extract_calls.c:3440, 3538) | Each call is `requires_lsp_resolution`; only the dropped C language-server pass joins it (reason b) |
| `cbm_run_c_lsp` (cbm.c:3924, 4074) | Language-server pass (design D4) |
| `extract_c_macro_def` (extract_defs.c:12206) as a fact | Label `Macro` has no kind in v1. The defs stay on `ExtractCtx::macros` for the coverage signal and the second pass. The walk does not descend into a macro definition |
| `cbm_run_c_lsp` on the expanded source (cbm.c:4074) and the source-origin stamps | Language-server pass and call sites (design D4) |
| Configured test declarations (`tdx_*`, `cbm_test_definition_*`, extract_defs.c:5887-6700, 6836, 6961-6985, 12582, 12616; extract_unified.c:2427) | Configuration seam and test roles (reasons a and c) |
| `doc_anchor_c` and the doc trivia tables (extract_defs.c:1428-2304) | Docstrings are dropped |
| `is_signature_non_parameter` C branch (extract_defs.c:5318) | Signature parameter types are dropped |
| `cbm_is_test_file` C branch (helpers.c:447) | Test roles are dropped |
| `func_kinds_for_lang` C branch (helpers.c:893) | Feeds only the legacy usage walker and dropped passes (throws, writes, env reads, type assigns) |
| `c_family_variant_lang` (helpers.c:1932) | Platform variants are dropped |
| `is_reference_node` `field_identifier` case (extract_usages.c:118) | Plain value usages are dropped (see "Usages") |

### Divergences

- Wave 2: the preprocessed second pass and the projection rescue run in `post_extract`, after the whole raw extraction, as upstream does (see "Wave 2 consolidation").
- A rescued definition gets its body hash from the projected text. The projection keeps every byte offset, so the hash covers the same span with directive lines blanked.
- An ERROR-head def (`recover_c_error_tag_heads`) gets its body hash from the keyword token.
- `cpp-qualified-calls-and-bases`: the callee of a call whose function is a `qualified_identifier` is the innermost name of the path, without template arguments (`ns::f` is `f`, `std::make_unique<Mem>` is `make_unique`). Upstream keeps the path text, which the last `.`-segment rule of the query layer never matches. Rows `cpp` and `cuda`.
- `cpp-qualified-calls-and-bases`: the innermost name of a `qualified_identifier` that is a direct call argument is a usage site (`apply(ns::f)` records `f`). Upstream records nothing. Rows `cpp` and `cuda`.
- `cpp-qualified-calls-and-bases`: a `qualified_identifier` base is its innermost name, a `template_type` reduced to its `name` (`std::vector<T>` is `vector`). Upstream keeps the path up to the first `<`. Rows `cpp`, `cuda`, `hlsl`, and `slang`. The pins of `inh:731`, `inh:775`, `inh:800`, and `inh:835` change accordingly.
- `callee-name-chains` (D2, D3): a member call uses the shared rule `calls::chain_callee` with `c_family::CHAIN` (see "Divergences from upstream"). A `field_expression` with `.` or with `->` joins with `.`: `p->bump()` is `p.bump`, `this->bump()` is `this.bump`, and `s->ops->read()` is `s.ops.read`. Upstream keeps `->`, and the query layer cannot match a name without `.`. A chain ends in an `identifier`, `this`, or a `qualified_identifier` that is a path of names (`ns::obj.m`). The member name has no template arguments and no path: `a.b<int>()` is `a.b`, `obj.template get<int>()` is `obj.get`, and `a.B::c()` is `a.c`. A destructor or an operator member gives the empty name, so the call records no callee (`p->~W()`, `obj.operator()()`). A path terminal gets its text from its names, so a comment in the path is not in the callee (`ns:: /* c */ obj.m()` is `ns::obj.m`). tree-sitter-cuda 0.21.1 does not parse an operator member call, so the CUDA test leaves it out. A call on any other receiver records the method name (`std::string("a").append("b")` gives `append`). Rows `c`, `cpp`, and `cuda`. After `callee-name-chains`, the C row version was 4, and the C++ and CUDA row versions were 5. The pin `p->m` of `tests/cpp_paths_and_bases.rs` changes to `p.m`.

### Parity

- Suite: `tests/parity_b1.rs`. Run it with `cargo test -p gg-extract --test parity_b1`.
- Sources: every C-family `TEST` block of `tests/test_extraction.c` (79), the C++ rows of `tests/test_extraction_inheritance.c` (20), the C-family rows of `tests/test_grammar_imports.c` (3), `tests/test_grammar_regression.c` (6), and `tests/test_grammar_labels.c` (6), the D and ObjC probes of `tests/test_grammar_probe_a.c` and `tests/test_grammar_probe_d.c` (9), and the C-family rows of `tests/test_conditional_variants.c` (5).
- The suite extracts with the row of the upstream language, not by extension. Upstream passes the language explicitly, and `objc` has no extension.
- The port has no call line. An upstream `call_at_line(r, callee, n)->enclosing_func_qn` check becomes "a call of `callee` with that enclosing QN exists".
- The probes and the conditional-variant cases check the facts that the upstream graph metrics read. IMPORTS and INHERITS edges are the resolver's (design D5).
- Out of the inventory: `tests/test_c_lsp.c` (language-server pass), the pipeline, store, and registry tests, `tests/test_parse_coverage.c` (coverage metrics), and the `cbm_export_macro_candidates` contract tests of `tests/test_extraction.c` (a C helper of the preprocessed pass).

| Disposition | Count |
|---|---|
| Ported and passing | 116 |
| N/A (a) dropped field | 7 |
| N/A (b) upstream `lsp/` pass | 0 |
| N/A (c) C internals, IO, or seam | 5 |
| Total | 128 |

#### B1-1 and B1-2: closed in wave 2

- B1-1 (16 cases: `ext:225`, `ext:7711`, `ext:7777`, `ext:7983`, `ext:8119`, `ext:8163`, `ext:8187`, `ext:8206`, `ext:8237`, `ext:9065`, `ext:9084`, `ext:9108`, `ext:9144`, `ext:9172`, `ext:9184`, `ext:9198`): the preprocessed second pass is ported. The cases are ported and pass.
- Deliberate deviation: `gg-simplecpp` limits macro expansion depth, token count, text bytes, and expansion count (`gg-simplecpp/PORTING.md`, "Resource budgets"). Upstream has no limits. When a limit stops the run, `preprocess_with_map` returns `None`, and `c_preprocessed` skips the second pass, as it does when upstream preprocessing fails. No B1-1 case reaches a limit.
- B1-2 (`ext:273`): `coverage::parse_incomplete` subtracts the in-body calls of a file macro (#1071). The case is ported and passes. The change is in the core, and no parity result of another language changes.
- The extra defines of `ext:7777` are a configuration seam (c). The port runs the case without defines.

## Batch B4

Batch B4 ports the upstream special cases of 13 languages: Rust, Zig, Odin, Hare, Crystal, Pony, Go, go.mod, Go templates, templ, Elixir, Erlang, and Gleam. Crystal is a heavy grammar. Test it with `--features all-languages`.

### Result

- The 13 rows have 96 upstream references (`docs/port-status.md`). B4 ports 55 of them. The other 41 feed dropped fields (design D4 reason a) or the language-server pass (reason b). No in-scope branch stays unported.
- Each linked row has `version: 2`. The output of the row differs from the generic table path (design D3).
- The core parses every row with the virtual final newline (`parse_source`). See "Generic upstream paths".
- The pairs of B4 left `PENDING` in `tests/linked_rows.rs`. The Erlang fixture got one `-type` attribute. The generic path now yields a class-kind definition for it.
- Parity: `tests/parity_b4.rs` (inventory, 152 cases) and `tests/parity_b4_special.rs` (27 tests, one per ported branch).

### New `LangHooks` fields

The wave 1 consolidation replaced the fields of this table. See "Wave 1 consolidation" for the current field names.

All fields sit in the `batch-b4` regions of `spec.rs`. Each call site is small and guarded by `if let Some(h) = spec.hooks.<field>`, or by a `bool` that is false for the other rows.

| Field | Upstream | Core call site |
|---|---|---|
| `module_is_dir` | `cbm_lang_module_is_dir` (helpers.c:1841), `cbm_fqn_compute_source_lang` (1857) | `ExtractCtx::fqn` (`lib.rs:114`); module QN (`lib.rs:170`); `defs.rs` and `unified.rs` call `ctx.fqn` where they called `fqn_compute(ctx.qn, ctx.path, ..)` |
| `virtual_newline` | `cbm_parse_source` (cbm.c:539) | `lib.rs:154`, `parse_terminated` (`lib.rs:190`) |
| `no_module_variables` | `cbm_is_module_level_p` (helpers.c:1651), module-parent table (1556) | `defs.rs:550` |
| `func_name` | `cbm_resolve_func_name` (extract_defs.c:737), `resolve_method_name` (8607) | `resolve_func_name` (`defs.rs:121`), used at `defs.rs:147`, `defs.rs:418`, `unified.rs:114` |
| `func_def` | `extract_func_def` (extract_defs.c:6998, 7049) | `defs.rs:164` |
| `class_name` | `extract_class_def` (extract_defs.c:8044) | `defs.rs:229` |
| `class_label` | `emit_class_def` (extract_defs.c:8189) | `defs.rs:242` |
| `class_fields` | `extract_class_fields` (extract_defs.c:11023) | `defs.rs:253` |
| `not_call` | `call_node_is_definition_container` (extract_calls.c:743) | `calls.rs:142` |
| `callee_first` | `extract_callee_name` (extract_calls.c:2234) | `calls.rs:110` |
| `scope_func_qn` | `compute_func_qn` (extract_unified.c:935) | `unified.rs:111` |
| `scope_class_name` | `compute_class_qn` (extract_unified.c:1137) | `unified.rs:128` |

Two more core edits: `extract_decorators` is `pub(crate)` (the `Field` defs of a Rust struct read the attributes), and `extract_class_def` names the walk lifetime (the `class_fields` hook needs it). `lib.rs` holds no other change.

### Shared helpers

`src/lang/b4_common.rs` holds the ports that several B4 rows share. Each function cites its upstream line.

- `GENERIC_KEYWORDS` (helpers.c:117): the keyword table of every row without its own table.
- The generic import parsers `try_generic_path_fields` (extract_imports.c:1648), `generic_import_from_text` (1672), `generic_imports` (1716), `spec_imports` (2149), `push_path_import` (3095), and `push_string_descendant_import` (3120).
- `default_vars` (extract_defs.c:10379): the default variable-name fallback.
- `class_fields` (extract_defs.c:11023, 8571, 11347) and `type_spec_label` (8189).
- `receiver_method` (extract_defs.c:6998, 5775).

### Generic upstream paths that the core did not have

The Python and TypeScript port needed only part of the generic upstream code. These generic paths now exist for the B4 rows. Each is a hook or a flag, so another row is unchanged. A later change can move them into the core for all rows.

- Keyword table. A row without a table uses `generic_keywords`. Python, TypeScript, Go, and Rust have their own tables.
- Imports. A row without a dedicated parser reads the root children of the kinds in `import_node_types` (`spec_imports`).
- Variables. A row without a variable branch uses the `name` field, the C declarator, or the first `identifier` child.
- Typed members. `class_fields` emits one `Field` def per member with a `type` field.
- Receiver. A function with a `receiver` field is a Method. Upstream does not gate this by language. Go and templ reach it.
- `type_spec` label. An `interface_type` gives Interface and a `struct_type` gives Struct. Upstream does not gate this by language. Go and templ reach it.
- Module-parent table. A language without an entry in `get_module_parents` mints no module variable. Odin, Hare, Pony, Gleam, Crystal, templ, and Go templates set `no_module_variables`.
- Directory module. Only Java and Go use it (helpers.c:1841). The Java row belongs to batch B2 and can set `module_is_dir` the same way.
- Virtual final newline. Upstream parses every file as if its last line ends with a newline (cbm.c:539, #2078). Without it, `go.mod` without a final newline gives `parse_incomplete`. The core `lib::parse_source` runs this for every row, as upstream does (wave 1 consolidation).

### Branches by language

Each row lists the upstream references of the extractor files (`extract_defs.c`, `extract_calls.c`, `extract_imports.c`, `extract_usages.c`, `extract_unified.c`, `helpers.c`, `cbm.c`). The `lang_specs.c` rows are data in `rows.rs`.

**Go** (25 references; 12 ported)

- Ported: `helpers.c:1841` (directory module), `helpers.c:279` (keywords), `helpers.c:347` (exported), `helpers.c:1564` (module parents; Go has an entry), `extract_defs.c:8476` (the BODY_TYPES scan finds the same node as the `type` field), `extract_defs.c:9771` and `10281` (package variables), `extract_defs.c:11047` (struct body), `extract_defs.c:11347` (blank field), `extract_imports.c:3778` (imports; the cgo `"C"` pseudo-package is dropped), `extract_usages.c:1471`, `1653` (call-reference sites).
- Skipped: `helpers.c:416` (test file, reason a), `helpers.c:880` (function kinds of the enclosing-function finder, reason a), `extract_defs.c:1471`, `2161`, `2190`, `2193`, `2306`, `2817`, `2909` (docstrings, reason a), `extract_defs.c:5332` (parameter multiplicity of `signature_param_types`, reason a), `extract_calls.c:2117` (route group prefix, reason a), `extract_usages.c:112` (reference node kinds of value usages, reason a), `cbm.c:3921` (Go language server, reason b).
- Also ported: the chained selector callee (`extract_calls.c:157`, called from `extract_callee_from_fields`), and the `receiver` Method (`extract_defs.c:6998`).

**Rust** (27 references; 12 ported)

- Ported: `helpers.c:291` (keywords), `helpers.c:1566` (module parents), `extract_defs.c:8193` (Struct label), `extract_defs.c:9810` and `10291` (constants and statics), `extract_defs.c:12627` (`impl_item` and `extract_rust_impl`, 8767), `extract_imports.c:3802`, `extract_unified.c:1167` and `1184` (impl class scope; generic arguments cut), `extract_usages.c:69`, `1476`, `1662`.
- Skipped: `helpers.c:437` (test file, a), `helpers.c:889` (function kinds, a), `extract_defs.c:1427`, `1458`, `1479`, `2182`, `2912` (docstrings, a), `extract_defs.c:6966`, `8709` (`is_abstract`, a), `extract_defs.c:7076` (`is_test`, a), `extract_usages.c:116` (reference kinds, a), `extract_usages.c:2168`, `2329` (lexical import bindings of value usages, a), `extract_unified.c:2533` (dead code upstream: `impl_item` is a class kind, so the class branch runs first), `cbm.c:3977` (Rust language server, b).
- `extract_rust_impl` records the trait in `impl_trait`, a dropped field. The Method def of an impl has the parameters and no return type, as upstream.

**Zig** (6 references; 4 ported)

- Ported: `extract_defs.c:374` (`test "name"` is a Function named by its string), `extract_defs.c:8125` (a struct, enum, or union is named by its `variable_declaration`), `extract_imports.c:3834` (`@import` and `@cImport`), `helpers.c:1584` (module parents).
- Skipped: `helpers.c:912` (function kinds, a), `extract_unified.c:2198` (import boundary of value usages; no candidate site lies inside an import, a).
- A Zig container has no class body. Its member functions are free Functions with a flat QN, as upstream.

**Elixir** (14 references; 7 ported)

- Ported: `extract_defs.c:12506` (`extract_elixir_call`: `defmodule`, `def`, `defp`, `defmacro`, `if`, `unless`), `extract_calls.c:481`, `497` (operator and target callee), `extract_calls.c:760` (a definition head is no call), `extract_imports.c:3824` (the root `call` nodes), `extract_unified.c:1000` (function scope of a `def`), `helpers.c:1594` (module parents).
- Skipped: `extract_usages.c:472`, `1132`, `1187`, `1264` (binding and occurrence tables of value usages, a), `extract_calls.c:4509` (`first_string_arg`, a), `helpers.c:906` (function kinds, a), `extract_unified.c:2179` (import boundary, a).
- Upstream quirks that stay: the import of a root `defmodule` is the module text after the first space; a binding such as `y = 3` yields the call `y` through the first-identifier fallback; `unless` is no keyword and yields a call.

**Erlang** (8 references; 5 ported)

- Ported: `extract_defs.c:10157` and `10313` (macro and record names), `extract_calls.c:1601` (callee text of a `call`), `extract_imports.c:3837` (`module_attribute` imports), `helpers.c:1588` (module parents).
- Skipped: `extract_usages.c:128`, `486` (reference kinds and clause occurrence of value usages, a), `helpers.c:916` (function kinds, a).
- `-import` is a separate attribute kind and gives no import, as upstream. The `-module` attribute imports the module itself.

**Gleam, Hare, Odin, Pony, Crystal, go.mod, Go templates** (all ported)

- Gleam: `extract_defs.c:8068` (type name is the first `type_identifier` below the node).
- Hare: `extract_defs.c:8055` (type name), `extract_imports.c:3874` (`use_statement`).
- Odin: `extract_defs.c:808` (procedure name), `extract_defs.c:8056` (declaration name).
- Pony: `extract_defs.c:977`, `8646` (method name), `extract_defs.c:7913` (class name), `extract_defs.c:7049` (a function inside a class is a Method with `parent_class`). The grammar names `be` a `behavior` node, which is no function kind of the row.
- Crystal: `extract_imports.c:3946` (`require`). `extract_usages.c:494` (binding table of value usages) is skipped, reason a.
- go.mod: `extract_defs.c:10362` (one Variable per required or replaced module), `helpers.c:1636` (module parents).
- Go templates: `extract_defs.c:12533` (`define`), `extract_unified.c:984` (scope QN), `extract_calls.c:2234` (`template`, `include`, `tpl` call the named template). A name in backticks is a `raw_string_literal`. Upstream reads `interpreted_string_literal` only, so it makes no Function.
- templ: no upstream branch. The row uses the generic Go-like paths: Method from `receiver`, `type_spec` label, generic keywords, and the spec-driven imports.

### Parity inventory (`tests/parity_b4.rs`)

The id of a case is `<prefix>:<line>` of the upstream `TEST` block, plus `#<row>` for a table row. Prefixes: `ext` is `test_extraction.c`, `imp` is `test_extraction_imports.c`, `inh` is `test_extraction_inheritance.c`, `gimp` is `test_grammar_imports.c`, `greg` is `test_grammar_regression.c`, `cov` is `test_parse_coverage.c`, `so` is `test_stack_overflow.c`, `probe_b` is `test_grammar_probe_b.c`, `lang` is `test_language.c`, `userconfig` is `test_userconfig.c`, and `grp` is a file that the port drops as a whole.

B4 counts default: ported=93 na_a=43 na_b=4 na_c=10 total=150
B4 counts all-languages: ported=95 na_a=43 na_b=4 na_c=10 total=152

- Ported cases. Go, Rust, Zig, Elixir, Erlang, and Go templates from `test_extraction.c`; 11 Go and 15 Rust import rows plus exact-count and local-name checks; 5 grammar-import rows; 13 grammar-regression rows (Crystal needs the heavy feature); the go.mod final-newline row; the Hare and Odin import probes; `go_calls_exceed_1024`; 17 language lookups.
- Reason a. Complexity (8 Go cases), docstrings (6), routes and URL arguments (2), `is_test`, the 20 `impl_traits` rows of the inheritance table, the display name of `language_name`, and the files `test_doc_mentions_go.c`, `test_doc_mentions_rs.c`, `test_complexity.c`, `test_spawns.c`, and `test_simhash.c`.
- Reason b. `test_go_lsp.c`, `test_rust_lsp.c`, `test_lsp_resolution_probe.c`, and the Rust macro test of `test_parallel.c`.
- Reason c. The user configuration, and the pipeline, store, discovery, registry, memory, and graph-probe files.

### Parity bug B4-1: quadratic time on deep nesting (fixed)

- Test: `lsp_go_deep_nesting_no_crash` (`test_stack_overflow.c:711`) is a ported case in `tests/parity_b4.rs`. The 2000-level variant also stays.
- Cause: the call-reference candidate site climbed with `Node::parent`. Tree-sitter answers `parent` by a descent from the root, so the time grew with the square of the depth (8000 levels: 14 s).
- Fix (wave 1 consolidation): the unified walk keeps its ancestor chain, as upstream climbs with the walk cursor (cbm.c:608). `LangHooks::usage_site` receives that chain, and `usages::is_direct_argument_value` and `usages::paren_wrapped_direct_argument` read it. The 30000-level input now takes less than 1 s in a debug build.

### Deliberate deviations

- Rust path calls and trait impls (`rust-qualified-calls-and-impls`). Upstream records the callee of `a::b::f()` as the full path text (extract_calls.c:279, the `scoped_identifier` case). The port records the last segment, `f`. Upstream records nothing for a `generic_function` callee such as `f::<T>()` or `s.parse::<T>()`. The port records the callee of the call without the turbofish. Upstream records a path argument such as `map(Self::f)` as the usage `Self::f` (extract_usages.c:69). The port records `f`. The hooks are `callee_first` and `usage_site` in `lang/rust.rs`, so the query layer matches the edge by name. `impl Trait for Type` records an `Impl` fact (`facts.rs`) that upstream has no record for; upstream keeps the trait text on the Method defs, which the port drops. After `rust-qualified-calls-and-impls`, the Rust row version was 3 and the RustAI row version was 2.
- Rust method chains (`rust-method-chain-callees`). Upstream records the callee of a method call as the full `field_expression` text (extract_calls.c:279). When the receiver is a call, an index, or another expression, that text is source code, such as `f(x).trim`. The port records the method name, `trim`, when the receiver is not a name chain (an `identifier`, `self`, a path of names only, or a field of a name chain). A method call on a name chain records the chain and the method joined by `.`, without white space, such as `self.x.y`. On one line, this is the upstream text. When the receiver is not a name chain, a method name that is a keyword of the row (`write`, `format`) records no callee, as a path call does. A call on a name chain, such as `file.write(x)`, keeps its chain. The change `callee-name-chains` moves this rule into the shared rule `calls::chain_callee`. The Rust grammar is `rust::CHAIN`. A path terminal gets its text from its names in a loop, so a comment in the path is not in the callee. The pins of `tests/rust_method_chains.rs` and `tests/rust_paths_and_impls.rs` do not change. After `rust-method-chain-callees`, the Rust row version was 4 and the RustAI row version was 3.
- Tests: in `tests/parity_b4_special.rs`, `rust_impl_methods_are_qualified_by_the_type_without_generics` pins the callee `make`, not the upstream `Self::make`, and `rust_scoped_identifier_argument_is_one_candidate` pins the usage `c`, not the upstream `a::b::c`. `tests/rust_paths_and_impls.rs` and `tests/rust_method_chains.rs` pin the rows.
- Go and templ method names (`node-key-collisions` D1). Upstream gives a method the QN `<scope>.<name>` and links the receiver type through `parent_class` only (extract_defs.c:6998). So two methods of one name on two types of one file have one node key and merge into one node. The port gives a method with a receiver type name the QN `<QN of the receiver type>.<name>`, as a Rust `impl` method has. `go_receiver_type_name` gives the type name without the pointer star, without parentheses, and without the type parameters. Upstream stops at a `parenthesized_type`; the port reads through it (`(w (*T))`, `(b (T))`, `((*T))`), so such a method also gets its `DEFINES` edge from the type. One helper, `b4_common::go_method_qn`, gives the QN. `receiver_method` sets the QN of the definition from it, and the `func_qn` hook `method_scope_qn` gives it to the unified walk, so a call in a method has the method as its enclosing QN. `defs::extract_func_def` returns the QN after the `func_def` hook ran. A receiver with no type name keeps the QN `<scope>.<name>`. After `node-key-collisions`, the Go and templ row versions were 3.
- Tests: the parity pins `ext:6669` (`extract_go_no_filename_in_module_qn`, `tests/parity_b4/cases_ext.rs`) and `go_receiver_makes_a_method_with_the_type_as_parent` (`tests/parity_b4_special.rs`) pin `proj.myapp.db.Conn.Query` and `t.p.Stack.Push`, not the upstream `proj.myapp.db.Query` and `t.p.Push`. `tests/go_method_names.rs` pins the rule for both rows.
- Rust `use` leaves and aliases (`row-fixes-from-probe` D1, D2). Upstream records one import for each root `use_declaration`: the text of the declaration without `use ` and `;`. That text keeps the `use_list` and the visibility prefix, and a `use` inside a function or a `mod` block records nothing. The port records one import for each leaf of a `use` tree, at any depth of the file, in source order. The module path is the full path of the leaf joined by `::`, with no visibility prefix and no leading `::`. The local name is the alias, else the last name, and it is empty for a glob. A `self` leaf has the path of its list. An `extern crate` declaration records one import. The hook `callee_resolve` in `lang/rust.rs` replaces a callee that is exactly an alias of a leaf of a top-level `use` with the last name of that leaf. It makes no change when the file defines the alias name. An alias inside a function or a `mod` block gives no rewrite. The rewrite applies only when the function of the call is a plain identifier (or a macro name); a path call such as `x::h2()` keeps its callee. The import hook builds the alias map one time for each file, so the rule costs one lookup for each call. A local variable or a parameter with the alias name is also rewritten; that is a known limit.
- Tests: two pins change. In `tests/parity_b4_special.rs`, `rust_consts_statics_imports_and_macros` pins the imports `std::io::{self, Write}` and `pub use crate::a::B` as the text of the declaration. It now pins `std::io`, `std::io::Write`, `crate::a::B`, and `inner::X` (the `use` inside `mod m`). The table row `rust_pub_use` (`tests/parity_b4/cases_tables.rs`) expects the substring `crate::error::Error`. The substring still matches, so the row has no edit. The exact paths are pinned in `tests/rust_use_leaves.rs`. After `row-fixes-from-probe`, the Rust row version was 5 and the RustAI row version was 4.
- C# first base in the same file (`row-fixes-from-probe` D3). Upstream records the first base of a class or record as a base class. The port adds an `Impl` fact when the same file defines exactly one class or interface of the last name of that base, and that definition is an interface. The pass is the `defs_done` hook `first_base_interfaces` in `lang/csharp.rs`, so the order of the two declarations does not matter. The graph builder then writes an `IMPLEMENTS` edge. After `row-fixes-from-probe`, the C# row version was 5.
- Kotlin member names (`row-fixes-from-probe` D4). Upstream records each `simple_identifier` of a `navigation_suffix` as a usage site (extract_usages.c:1677). The port records it only when its `navigation_expression` is a direct call argument. A member call then records its callee only. After `row-fixes-from-probe`, the Kotlin row version was 5.

### Merge notes

- `ExtractCtx::fqn` replaces `fqn_compute(ctx.qn, ctx.path, ..)` at every QN site of `defs.rs` and `unified.rs`. Java (batch B2) uses the same `module_is_dir` field.
- The wave 1 consolidation merged the B4 hooks into the shared hooks of `spec.rs`. See "Wave 1 consolidation".
- Python class-body Variables carry no `parent` in the port, while upstream sets `parent_class` for them (`var_parent_class`, extract_defs.c:11474). This affects the Variable defs of a Rust trait body too.
## Batch B2

Batch B2 ports the special cases of Java, Kotlin, Scala, Groovy, C#, F#, Swift, Dart, Smali, Apex, SOQL, and SOSL.
The upstream source is the same pinned commit `d4980ad7570b`. The port reads it as text and runs none of it.

### Scope

- Each language has a module `src/lang/<language>.rs`. The module sets `version: 2`, because its output changed (design D3).
- `src/lang/b2_common.rs` holds the functions that several of these languages reach together. It is a module of `src/lang/b2.rs` without a feature gate, so a build with one `lang-*` feature still compiles.
- Out of scope, by the batch rules: anything under `lsp/`, the dropped fields of design D4 (docstrings, routes, parameter types, the callable descriptor, the namespace name, spawn programs, test roles), the environment and test seams, and the arena internals.
- Counts of the upstream references `CBM_LANG_<X>` in `extract_{defs,calls,imports,usages,unified}.c`, `helpers.c`, and `cbm.c`:

| Language | References | Ported | Out of scope |
|---|---|---|---|
| java | 17 | 10 | 7 |
| kotlin | 31 | 20 | 11 |
| scala | 14 | 5 | 9 |
| groovy | 10 | 6 | 4 |
| csharp | 21 | 8 | 13 |
| fsharp | 8 | 7 | 1 |
| swift | 14 | 9 | 5 |
| dart | 14 | 6 | 8 |
| smali | 6 | 6 | 0 |
| apex, soql, sosl | 0 | 0 | 0 |

Apex, SOQL, and SOSL have no `CBM_LANG_<X>` branch. They take the `default` paths of the shared functions: the generic keyword table (helpers.c:305), the spec-driven import scan (`parse_spec_imports`, extract_imports.c:2156), and the default variable-name fallback (extract_defs.c:10386). Apex also takes the generic member path.

### New `LangHooks` fields (region `batch-b2` of `spec.rs`)

The wave 1 consolidation replaced the fields of this table. See "Wave 1 consolidation" for the current field names.

| Field | Upstream | Core call site |
|---|---|---|
| `module_is_dir` | `cbm_lang_module_is_dir` (helpers.c:1838), `cbm_fqn_compute_source_lang` (helpers.c:1857) | `ExtractCtx::fqn` (`lib.rs:118`), module QN (`lib.rs:161`); `defs.rs` and `unified.rs` call `ctx.fqn` |
| `func_name` | `cbm_resolve_func_name` language branches (extract_defs.c:737) | `func_name_of` (`defs.rs:122`) |
| `class_name` | `extract_class_def` (7863), `compute_class_qn` (11885), unified `compute_class_qn` (1137) | `class_name_of` (`defs.rs:129`); the argument `ClassNameSite` tells the three callers apart |
| `class_label` | `emit_class_def` (extract_defs.c:8193) | `extract_class_def` (`defs.rs:258`) |
| `func_params` | `find_function_params` (extract_defs.c:5491) | `find_function_params` (`defs.rs:178`) |
| `decorator_wrapper` | `find_jvm_modifiers` (extract_defs.c:3938) | `extract_decorators` (`defs.rs:205`) |
| `member_body` | `find_class_member_body` (extract_defs.c:8545) | `push_class_body_children` (`defs.rs:494`) |
| `conditional_blocks` | `cbm_conditional_block_types` (lang_specs.c:2764) | `push_class_body_children` (`defs.rs:513`) |
| `members` | `emit_class_def` member passes (extract_defs.c:8157) | `extract_class_def` (`defs.rs:269`) |
| `usage_site_in` | `call_reference_candidate_site` (extract_usages.c:1610) | `handle_usages` (`usages.rs:84`) |
| `boundary` | `push_boundary_scopes` (extract_unified.c:2543) | `push_boundary_scopes` (`unified.rs:209`) |

Design note for `usage_site_in`: `tree_sitter::Node::parent` costs O(depth). A hook that calls it for each identifier makes a file with deep nesting quadratic. The unified walk now keeps the ancestors of the current node in a vector and passes them to the hook. `Walk::push`, `compute_func_qn`, `collect_bases_from_field`, `return_type`, `extract_decorators`, `find_function_params`, `is_argument_container`, and `is_labeled_argument` become `pub(crate)`. No other language changes behaviour.

### Ported branches

Java (`lang/java.rs`):

- `parse_java_imports` (extract_imports.c:1298).
- Directory module (helpers.c:1838-1860): `t.dir.Class`, not `t.dir.File.Class`.
- `find_jvm_modifiers` (extract_defs.c:3957): annotations come from the `modifiers` child.
- `find_class_member_body` (extract_defs.c:8548): an enum keeps its members in `enum_body_declarations`.
- `extract_vars_mainstream` and `extract_java_field_name` (extract_defs.c:9791, 10286).
- Callable references (extract_calls.c:3912, 4375): the callee of a `method_reference` is a Usage fact.
- Keywords (helpers.c:294) and export rule (helpers.c:351).
- The base path with the `extends_interfaces` and `super_interfaces` children (extract_defs.c:4757).

Kotlin (`lang/kotlin.rs`):

- Names as child identifiers: functions (extract_defs.c:788), classes (7896), and the unified class scope (extract_unified.c:1150).
- `find_function_params` (extract_defs.c:5507), `resolve_method_name` (8651), and the secondary constructor (8962).
- `extract_kotlin_bases` (extract_defs.c:4622), variables (10015, 10304), and `recover_kotlin_error_classes` (12497).
- `parse_kotlin_imports` (extract_imports.c:3793), the first-child callee (extract_calls.c:533), and the usage candidates (extract_usages.c:1478, 1677; extract_calls.c:3915, 4381; extract_usages.c:2690).
- Keywords (helpers.c:298) and export rule (helpers.c:353).

Scala: `parse_generic_imports` (extract_imports.c:3796), `extract_fp_callee` (extract_calls.c:1605), the constructor child callee (extract_calls.c:221), variables (extract_defs.c:10003, 10303), keywords (helpers.c:295).

Groovy: the `function` name field (extract_defs.c:952, 8627), `groovy_import` imports (extract_imports.c:3853), `extract_groovy_callee` (extract_calls.c:1589), variables (extract_defs.c:10022, 10305).

C# (`lang/csharp.rs`):

- `parse_csharp_imports` (extract_imports.c:3799).
- Attributes from every `attribute_list` (extract_defs.c:3962).
- Primary-constructor parameters as Fields (extract_defs.c:8288).
- Variables (extract_defs.c:9798, 10287) and the usage candidates (extract_usages.c:1477, 1665).
- Export rule (helpers.c:352) and conditional blocks (lang_specs.c:2770).

F#: `parse_fsharp_imports` (extract_imports.c:3949), the function-binding name (extract_defs.c:934), the type name (7918, 8082), the label rule (8218), the `inherit` base (4663), `extract_fsharp_callee` (extract_calls.c:1574).

Swift: `parse_generic_imports` (extract_imports.c:3856), the child names (extract_defs.c:788, 7896, 8651, 11896), the Struct label (8193, 8204), `extract_swift_callee` (extract_calls.c:1611), and the `modifiers` annotations (3959).

Dart (`lang/dart.rs`): `parse_dart_imports` (extract_imports.c:3859), `resolve_dart_method_name` (extract_defs.c:8635), the unnamed extension (11944), `extract_dart_callee` (extract_calls.c:1595), and the function scope at the body (extract_unified.c:1027, 2543).

Smali (`lang/smali.rs`): `parse_smali_imports` (extract_imports.c:3961), the method name (extract_defs.c:1103), the class name (8000), the class node as member body (8494), the schema field (11008), and the walk that keeps the methods as file-level Functions (11986).

### Out of scope, with the reason

- Docstring branches (extract_defs.c:1432-1461, 1960, 2299): the docstring is a dropped field (design D4).
- Route branches (extract_defs.c:3738, 8758, 8759, 8769, 12815): `route_path` and `route_method` are dropped fields.
- Parameter type branches (extract_defs.c:5114-5165): `param_types` is a dropped field. `Def.signature` keeps the raw parameter text.
- `decl_namespace` (extract_defs.c:8253), `capture_namespace_decl` (extract_imports.c:3766-3770), and `namespace_name`: no slot in `FileFacts`.
- URL and argument branches for Swift (extract_calls.c:2932, 4519): call arguments are a dropped field.
- Kotlin operator and desugared call carriers (extract_calls.c:4617): they carry `requires_lsp_resolution` and exist to join the language-server rows. v1 has no language-server pass, and the carriers would fabricate textual CALLS edges.
- Descriptor bookkeeping for Scala infix and Dart (extract_calls.c:4128, 4134, 4297; extract_unified.c:2451; extract_usages.c:244): it only suppresses plain usages. The port keeps the candidates only.
- C# import context (extract_unified.c:2167) and the F# lexical binding table (extract_usages.c:487): they serve the dropped plain usages.
- Test-file detection (helpers.c:430-445) and the enclosing-function and module-parent tables (helpers.c:891-918, 1568-1617): the port derives scopes in the unified walk and drops test roles.
- The language-server entries (cbm.c:3968-3974) and the semantic pass (extract_semantic.c:31).

### Upstream quirks that the port keeps

- Java: an `implements` list gives each base twice. The field `interfaces` and the child `super_interfaces` both match (extract_defs.c:4745, 4757).
- Java and C#: a field with several declarators gives one Field, the first.
- Kotlin: the definitions walk has no Kotlin class-name fallback (extract_defs.c:11885). A nested class is qualified by the module, not by the outer class. The same holds for every Kotlin class in `enum_class_body`, which `find_class_body` does not know.
- Kotlin: an `interface` body with a function without a body is an `ERROR` node in the grammar, so its members are lost.
- Kotlin: an import alias stays in the module path (`a.b.d as e`).
- Scala: an import gives only its first `path` identifier (`import scala.collection.mutable` gives `scala`). A `extends_clause` is one raw base (`extends Base with Mixin`).
- Groovy: a static import keeps the word `static` in the module path.
- C#: the grammar has no `alias` field, so `using J = A.B;` gives the local name `B`.
- Dart: every `selector` that follows an identifier is a call, including `.member` accessors (extract_calls.c:1040).
- F#: a value binding (`let x = 5`) has no definition: its name is under `identifier_pattern`.
- Smali: the class name is the raw descriptor (`Lcom/example/Foo;`). Methods are file-level Functions.
- Class variables and fields record the owning class in `Def.parent`, as upstream sets `parent_class`. `graph::build` reads `parent` for a Method only.

### Tests

- `tests/parity_b2.rs` ports the pinned upstream tests (inventory below). `tests/parity_b2_hooks.rs` checks each ported branch that no upstream test covers.
- The tables of `tests/parity_b2/tables.rs` come from one script run over the upstream files. The `line` of a row is its line in the upstream file.
- The deep-nesting tests of `test_stack_overflow.c` use depth 30000, as upstream. They pass without a fork: the extractor returns.

### Parity bugs

None. No B2 case is marked `FAIL`.

### Deliberate deviations

The change `declared-implements-edges` adds these deviations. Upstream has no `implements` hook. The port records an `Impl` fact per declared implementation, and the graph builder types the base as IMPLEMENTS.

- Java and Apex: the `interfaces` field of a class, record, or enum gives one `Impl` per name. A `type_list` accepts a `scoped_type_identifier` and unwraps an `annotated_type`, so `implements a.b.I` gives the base `a.b.I` and `implements @A I` gives `I`; upstream gives the raw clause text.
- Kotlin: a delegation specifier that is no constructor call gives an `Impl`, except in an interface and in a class without a primary constructor that has a secondary constructor. A base is the full `user_type` text cut at `<` (`pkg.IBar`); upstream takes the first segment (`pkg`). An `explicit_delegation` (`Store by impl`) gives its type; upstream keeps the whole text. A class recovered from an `ERROR` node gets the same `Impl` facts, without the secondary-constructor exception.
- C#: a struct and a `record struct` give an `Impl` per `base_list` entry, and a class or record per entry but the first. The `argument_list` of a class's `: B(x)` is no base; upstream reads it as one.
- Swift: the bases are every `inheritance_specifier` with a `user_type`, cut at `<`; upstream keeps the first entry only, with its type arguments. A struct, enum, actor, or extension gives an `Impl` per base, and a class per base but the first. A type whose only entry is no `user_type` (`~Copyable`) keeps the old text through the generic path.
- Scala: the bases are one entry per parent of the `extends_clause`; upstream keeps the raw clause text as one base. The pin of `scala_bases_are_the_parents` in `tests/parity_b2_hooks.rs` changes accordingly. A class, object, or enum gives an `Impl` per base but the first; a trait gives none.

The change `callee-type-arguments` adds one more deviation:

- `callee-type-arguments`: a C# call whose function is a `generic_name` records its `identifier` (`Helper<int>()` is `Helper`), and a member access whose `name` is a `generic_name` records `expression.identifier` (`Enumerable.Empty<string>()` is `Enumerable.Empty`); upstream keeps the type arguments or records nothing. A Scala call whose function is a `generic_function` records its `function` text (`foo[Int]()` is `foo`); upstream records nothing.

The change `callee-name-chains` adds two deviations. Both use the shared rule `calls::chain_callee` (see "Divergences from upstream").

- Java: the receiver of a `method_invocation` is its `object` field. An object that is a chain of `field_access` links ending in an `identifier`, `this`, or `super` gives the chain (`A.this.m`, `super.m`). Any other object gives the method name: `Paths.get("a", "b").toString().trim()` records `trim`, `toString`, and `Paths.get`. Upstream joins the full object text and the name. A call without an object keeps the generic path. After `callee-name-chains`, the Java row version was 4.
- Kotlin: the receiver of a `navigation_expression` is its named child 0, and the member is the `simple_identifier` of its `navigation_suffix`. A safe call joins with `.`: `w?.bump()` is `w.bump`. A chain ends in a `simple_identifier` or a `this_expression`. Any other receiver gives the member name: `f().g()` records `g` and `f`. Upstream records the text of the first child, `f().g`. A non-null assertion is part of a name chain: `a!!.b()` is `a.b`, and `a!!.b!!.c()` is `a.b.c`. A `super_expression` ends a chain as `super` (`super.m`). The `callee` hook gives the text of the first child only when it is a `simple_identifier`. So `f()()` and `xs[0]()` record no callee; upstream records `f()` and `xs[0]`. After `callee-name-chains`, the Kotlin row version was 4.

### Inventory

Inventory count: 223

| Disposition | Count |
|---|---|
| Ported and passing | 170 |
| N/A (a) dropped field | 49 |
| N/A (b) upstream `lsp/` pass | 4 |
| N/A (c) C memory, IO, or environment seam | 0 |
| FAIL (parity bug, test ignored) | 0 |

| Id | Upstream | Test | Language | Disposition | Notes |
|---|---|---|---|---|---|
| inh:337 | test_extraction_inheritance.c:337 | Dog | java | ported |  |
| inh:345 | test_extraction_inheritance.c:345 | ConcreteList | java | ported |  |
| inh:353 | test_extraction_inheritance.c:353 | MyThread | java | ported |  |
| inh:361 | test_extraction_inheritance.c:361 | DefaultLinkTool | java | ported |  |
| inh:369 | test_extraction_inheritance.c:369 | Svc | java | ported |  |
| inh:377 | test_extraction_inheritance.c:377 | MyList | java | ported |  |
| inh:385 | test_extraction_inheritance.c:385 | Box | java | ported |  |
| inh:394 | test_extraction_inheritance.c:394 | AbstractSvc | java | ported |  |
| inh:402 | test_extraction_inheritance.c:402 | ReadWriteRepo | java | ported |  |
| inh:410 | test_extraction_inheritance.c:410 | Status | java | ported |  |
| inh:419 | test_extraction_inheritance.c:419 | Handler | java | ported |  |
| inh:427 | test_extraction_inheritance.c:427 | Mega | java | ported |  |
| inh:435 | test_extraction_inheritance.c:435 | Inner | java | ported |  |
| inh:443 | test_extraction_inheritance.c:443 | Point | java | ported |  |
| inh:452 | test_extraction_inheritance.c:452 | Shape | java | ported |  |
| inh:460 | test_extraction_inheritance.c:460 | Data | java | ported |  |
| inh:468 | test_extraction_inheritance.c:468 | Pair | java | ported |  |
| inh:477 | test_extraction_inheritance.c:477 | AppException | java | ported |  |
| inh:486 | test_extraction_inheritance.c:486 | Codec | java | ported |  |
| inh:494 | test_extraction_inheritance.c:494 | AnnotatedSvc | java | ported |  |
| inh:514 | test_extraction_inheritance.c:514 | Dog | csharp | ported |  |
| inh:522 | test_extraction_inheritance.c:522 | Repo | csharp | ported |  |
| inh:530 | test_extraction_inheritance.c:530 | Service | csharp | ported |  |
| inh:538 | test_extraction_inheritance.c:538 | Worker | csharp | ported |  |
| inh:546 | test_extraction_inheritance.c:546 | OrderList | csharp | ported |  |
| inh:554 | test_extraction_inheritance.c:554 | Stack | csharp | ported |  |
| inh:562 | test_extraction_inheritance.c:562 | ICrud | csharp | ported |  |
| inh:570 | test_extraction_inheritance.c:570 | AbstractHandler | csharp | ported |  |
| inh:578 | test_extraction_inheritance.c:578 | SingletonService | csharp | ported |  |
| inh:586 | test_extraction_inheritance.c:586 | Handler | csharp | ported |  |
| inh:597 | test_extraction_inheritance.c:597 | PartialSvc | csharp | ported |  |
| inh:605 | test_extraction_inheritance.c:605 | OrderRecord | csharp | ported |  |
| inh:613 | test_extraction_inheritance.c:613 | Point | csharp | ported |  |
| inh:621 | test_extraction_inheritance.c:621 | Mega | csharp | ported |  |
| inh:629 | test_extraction_inheritance.c:629 | AppException | csharp | ported |  |
| inh:637 | test_extraction_inheritance.c:637 | Inner | csharp | ported |  |
| inh:645 | test_extraction_inheritance.c:645 | OrderSvc | csharp | ported |  |
| inh:653 | test_extraction_inheritance.c:653 | IAdvancedService | csharp | ported |  |
| inh:661 | test_extraction_inheritance.c:661 | Repo | csharp | ported |  |
| inh:669 | test_extraction_inheritance.c:669 | Resource | csharp | ported |  |
| inh:1319 | test_extraction_inheritance.c:1319 | Dog | kotlin | ported |  |
| inh:1327 | test_extraction_inheritance.c:1327 | Repo | kotlin | ported |  |
| inh:1335 | test_extraction_inheritance.c:1335 | Service | kotlin | ported |  |
| inh:1344 | test_extraction_inheritance.c:1344 | Codec | kotlin | ported |  |
| inh:1356 | test_extraction_inheritance.c:1356 | AbstractSvc | kotlin | ported |  |
| inh:1364 | test_extraction_inheritance.c:1364 | User | kotlin | ported |  |
| inh:1373 | test_extraction_inheritance.c:1373 | Success | kotlin | ported |  |
| inh:1382 | test_extraction_inheritance.c:1382 | ConsoleLogger | kotlin | ported |  |
| inh:1391 | test_extraction_inheritance.c:1391 | Box | kotlin | ported |  |
| inh:1399 | test_extraction_inheritance.c:1399 | MyClass | kotlin | ported |  |
| inh:1408 | test_extraction_inheritance.c:1408 | Status | kotlin | ported |  |
| inh:1417 | test_extraction_inheritance.c:1417 | AppException | kotlin | ported |  |
| inh:1425 | test_extraction_inheritance.c:1425 | Version | kotlin | ported |  |
| inh:1435 | test_extraction_inheritance.c:1435 | Car | kotlin | ported |  |
| inh:1444 | test_extraction_inheritance.c:1444 | Node | kotlin | ported |  |
| inh:1452 | test_extraction_inheritance.c:1452 | UpperTransformer | kotlin | ported |  |
| inh:1462 | test_extraction_inheritance.c:1462 | Worker | kotlin | ported |  |
| inh:1472 | test_extraction_inheritance.c:1472 | AnnotatedClass | kotlin | ported |  |
| inh:1481 | test_extraction_inheritance.c:1481 | UserId | kotlin | ported |  |
| inh:1491 | test_extraction_inheritance.c:1491 | UserRepository | kotlin | ported |  |
| imp:603 | test_extraction_imports.c:603 | java_single | java | ported |  |
| imp:608 | test_extraction_imports.c:608 | java_multi | java | ported |  |
| imp:614 | test_extraction_imports.c:614 | java_static | java | ported |  |
| imp:619 | test_extraction_imports.c:619 | java_wildcard | java | ported |  |
| imp:624 | test_extraction_imports.c:624 | java_static_wildcard | java | ported |  |
| imp:629 | test_extraction_imports.c:629 | java_deep_nested | java | ported |  |
| imp:634 | test_extraction_imports.c:634 | java_mixed | java | ported |  |
| imp:640 | test_extraction_imports.c:640 | java_android | java | ported |  |
| imp:647 | test_extraction_imports.c:647 | java_javax | java | ported |  |
| imp:652 | test_extraction_imports.c:652 | java_lombok | java | ported |  |
| imp:657 | test_extraction_imports.c:657 | java_spring | java | ported |  |
| imp:665 | test_extraction_imports.c:665 | java_interface_imports | java | ported |  |
| imp:672 | test_extraction_imports.c:672 | java_enum_imports | java | ported |  |
| imp:703 | test_extraction_imports.c:703 | kotlin_simple | kotlin | ported |  |
| imp:708 | test_extraction_imports.c:708 | kotlin_alias | kotlin | ported |  |
| imp:713 | test_extraction_imports.c:713 | kotlin_wildcard | kotlin | ported |  |
| imp:718 | test_extraction_imports.c:718 | kotlin_multi | kotlin | ported |  |
| imp:723 | test_extraction_imports.c:723 | kotlin_android | kotlin | ported |  |
| imp:728 | test_extraction_imports.c:728 | kotlin_coroutines | kotlin | ported |  |
| imp:735 | test_extraction_imports.c:735 | kotlin_mixed | kotlin | ported |  |
| imp:740 | test_extraction_imports.c:740 | kotlin_deep_nested | kotlin | ported |  |
| imp:746 | test_extraction_imports.c:746 | kotlin_jvm_static | kotlin | ported |  |
| imp:751 | test_extraction_imports.c:751 | kotlin_many | kotlin | ported |  |
| imp:759 | test_extraction_imports.c:759 | kotlin_ktor | kotlin | ported |  |
| imp:766 | test_extraction_imports.c:766 | kotlin_sealed_class | kotlin | ported |  |
| imp:772 | test_extraction_imports.c:772 | kotlin_extensions | kotlin | ported |  |
| imp:779 | test_extraction_imports.c:779 | kotlin_annotation | kotlin | ported |  |
| imp:786 | test_extraction_imports.c:786 | kotlin_object | kotlin | ported |  |
| imp:919 | test_extraction_imports.c:919 | cs_simple | csharp | ported |  |
| imp:924 | test_extraction_imports.c:924 | cs_nested | csharp | ported |  |
| imp:929 | test_extraction_imports.c:929 | cs_static | csharp | ported |  |
| imp:934 | test_extraction_imports.c:934 | cs_alias | csharp | ported |  |
| imp:939 | test_extraction_imports.c:939 | cs_multi | csharp | ported |  |
| imp:945 | test_extraction_imports.c:945 | cs_linq | csharp | ported |  |
| imp:950 | test_extraction_imports.c:950 | cs_aspnet | csharp | ported |  |
| imp:956 | test_extraction_imports.c:956 | cs_ef | csharp | ported |  |
| imp:963 | test_extraction_imports.c:963 | cs_json | csharp | ported |  |
| imp:968 | test_extraction_imports.c:968 | cs_multi_alias | csharp | ported |  |
| imp:974 | test_extraction_imports.c:974 | cs_xunit | csharp | ported |  |
| imp:979 | test_extraction_imports.c:979 | cs_global_using | csharp | ported |  |
| imp:984 | test_extraction_imports.c:984 | cs_mixed | csharp | ported |  |
| imp:990 | test_extraction_imports.c:990 | cs_threading | csharp | ported |  |
| imp:997 | test_extraction_imports.c:997 | cs_azure | csharp | ported |  |
| zero:1028 | test_extraction_imports.c:1028 | java_no_imports | java | ported |  |
| zero:1030 | test_extraction_imports.c:1030 | kotlin_no_imports | kotlin | ported |  |
| zero:1032 | test_extraction_imports.c:1032 | cs_no_imports | csharp | ported |  |
| greg:73 | grammar_cases.h:73 | java | java | ported |  |
| greg:74 | grammar_cases.h:74 | kotlin | kotlin | ported |  |
| greg:78 | grammar_cases.h:78 | c_sharp | csharp | ported |  |
| greg:99 | grammar_cases.h:99 | dart | dart | ported |  |
| greg:100 | grammar_cases.h:100 | swift | swift | ported |  |
| greg:101 | grammar_cases.h:101 | scala | scala | ported |  |
| greg:103 | grammar_cases.h:103 | groovy | groovy | ported |  |
| greg:130 | grammar_cases.h:130 | apex | apex | ported |  |
| greg:153 | grammar_cases.h:153 | fsharp | fsharp | ported |  |
| greg:241 | grammar_cases.h:241 | smali | smali | ported |  |
| greg:285 | grammar_cases.h:285 | soql | soql | ported |  |
| greg:286 | grammar_cases.h:286 | sosl | sosl | ported |  |
| gimp:41 | test_grammar_imports.c:41 | csharp | csharp | ported |  |
| gimp:46 | test_grammar_imports.c:46 | dart | dart | ported |  |
| gimp:58 | test_grammar_imports.c:58 | groovy | groovy | ported |  |
| gimp:68 | test_grammar_imports.c:68 | java | java | ported |  |
| gimp:74 | test_grammar_imports.c:74 | kotlin | kotlin | ported |  |
| gimp:101 | test_grammar_imports.c:101 | scala | scala | ported |  |
| gimp:109 | test_grammar_imports.c:109 | swift | swift | ported |  |
| ext:586 | test_extraction.c:586 | java_class | java | ported |  |
| ext:602 | test_extraction.c:602 | class_field_is_one_field_not_also_a_variable | java | ported | Solidity and GDScript parts belong to batches B9 and B3 (no grammar here) |
| ext:639 | test_extraction.c:639 | java_method | java | ported |  |
| ext:651 | test_extraction.c:651 | java_interface | java | ported |  |
| ext:668 | test_extraction.c:668 | java_interface_no_duplicate_function_issue1234 | java | ported |  |
| ext:687 | test_extraction.c:687 | java_enum_dedup_preserves_calls_issue1234 | java | ported |  |
| ext:727 | test_extraction.c:727 | java_class_extends_and_implements | java | ported |  |
| ext:860 | test_extraction.c:860 | csharp_class | csharp | ported |  |
| ext:872 | test_extraction.c:872 | csharp_interface | csharp | ported |  |
| ext:883 | test_extraction.c:883 | swift_class | swift | ported |  |
| ext:895 | test_extraction.c:895 | swift_protocol | swift | ported |  |
| ext:911 | test_extraction.c:911 | kotlin_function | kotlin | ported |  |
| ext:923 | test_extraction.c:923 | kotlin_class | kotlin | ported |  |
| ext:935 | test_extraction.c:935 | scala_function | scala | ported |  |
| ext:947 | test_extraction.c:947 | scala_class | scala | ported |  |
| ext:959 | test_extraction.c:959 | dart_class | dart | ported |  |
| ext:972 | test_extraction.c:972 | dart_extension_members | dart | ported |  |
| ext:1009 | test_extraction.c:1009 | groovy_class | groovy | ported |  |
| ext:2136 | test_extraction.c:2136 | fsharp_function | fsharp | ported |  |
| ext:2429 | test_extraction.c:2429 | swift_struct | swift | ported |  |
| ext:2441 | test_extraction.c:2441 | swift_simple_call | swift | ported |  |
| ext:2451 | test_extraction.c:2451 | swift_method_call | swift | ported |  |
| ext:2461 | test_extraction.c:2461 | swift_constructor_call | swift | ported |  |
| ext:2471 | test_extraction.c:2471 | swift_chained_call | swift | ported |  |
| ext:2490 | test_extraction.c:2490 | swift_force_unwrap_scanner_shift | swift | ported | the scanner shift is a C undefined-behaviour check; the parse is the check (c) |
| ext:2523 | test_extraction.c:2523 | dart_top_level_function | dart | ported |  |
| ext:4032 | test_extraction.c:4032 | java_imports | java | ported |  |
| ext:5185 | test_extraction.c:5185 | extract_java_method_annotations_issue382 | java | ported |  |
| ext:5419 | test_extraction.c:5419 | extract_java_jaxrs_path_composition_issue1005 | java | N/A(a) | asserts `route_path` and `route_method` of `list` and `count`; the definitions exist only to carry them |
| ext:5451 | test_extraction.c:5451 | extract_java_jaxrs_relative_path_templates | java | N/A(a) | asserts `route_path` and `route_method` of three methods; the definitions exist only to carry them |
| ext:5492 | test_extraction.c:5492 | extract_java_jaxrs_empty_path_means_class_path | java | N/A(a) | asserts `route_path` and `route_method` of `root` and `index`; the definitions exist only to carry them |
| ext:5527 | test_extraction.c:5527 | extract_java_spring_relative_string_not_route_path | java | N/A(a) | asserts `route_path` "/" and `route_method` of `listOrders`; the definition exists only to carry them |
| ext:5619 | test_extraction.c:5619 | extract_blazor_page_directive_routes_component | csharp | ported | `route_path` and `route_method` of the Module definition omitted (a) |
| ext:5649 | test_extraction.c:5649 | extract_blazor_component_without_page_has_no_route | csharp | N/A(a) | asserts that the Module `route_path` is NULL; the Module definition exists only to carry it |
| ext:5676 | test_extraction.c:5676 | extract_razor_page_directive_routes_cshtml_view | csharp | N/A(a) | asserts `route_path` "/orders" and `route_method` of the Module definition |
| ext:5699 | test_extraction.c:5699 | extract_razor_layout_without_page_has_no_route | csharp | N/A(a) | asserts that the Module `route_path` is NULL; the Module definition exists only to carry it |
| ext:5750 | test_extraction.c:5750 | swift_call_string_arg_issue1892 | swift | N/A(a) | asserts `first_string_arg` of the `AF.request` call; the call exists only to carry it |
| ext:5767 | test_extraction.c:5767 | swift_labeled_call_string_arg_issue1892 | swift | N/A(a) | asserts `first_string_arg` of the `URLSession.shared.dataTask` call; the call exists only to carry it |
| ext:5783 | test_extraction.c:5783 | swift_nested_url_constructor_issue1892 | swift | N/A(a) | asserts `first_string_arg` of the `URLSession.shared.dataTask` call; the call exists only to carry it |
| ext:5799 | test_extraction.c:5799 | swift_nested_url_no_bang_issue1892 | swift | N/A(a) | asserts `first_string_arg` of the `client.send` call; the call exists only to carry it |
| ext:5815 | test_extraction.c:5815 | swift_non_url_constructor_untouched_issue1892 | swift | N/A(a) | asserts that `first_string_arg` of the `log.write` call is NULL; the call exists only to carry it |
| ext:6621 | test_extraction.c:6621 | extract_java_no_double_class_qn | java | ported |  |
| ext:8656 | test_extraction.c:8656 | field_named_like_method_is_fenced | java | ported |  |
| ext:9868 | test_extraction.c:9868 | doc_csharp_xml_doc_run_and_top_level_function | csharp | N/A(a) | asserts the `docstring` of `Turn` and `AddOne`; the definitions exist only to carry it |
| ext:9892 | test_extraction.c:9892 | doc_java_javadoc_over_line_comment_and_field | java | N/A(a) | asserts the `docstring` of `turn` and `steps`; the definitions exist only to carry it |
| ext:9914 | test_extraction.c:9914 | doc_kotlin_kdoc_folded_after_imports | kotlin | N/A(a) | asserts the `docstring` of `BaseKnob`; the definition exists only to carry it |
| ext:10336 | test_extraction.c:10336 | extract_csharp_argument_values_use_the_walk_cursor | csharp | ported | the work counters and the slow-parent counter are test seams of the C walk (c) |
| ext:10926 | test_extraction.c:10926 | call_args_skip_comments_between_arguments | java | N/A(a) | asserts the `args` of the `get` and `TestCase` calls (argument text and count); the call args are a dropped field |
| lc:276 | test_lang_contract.c:276 | contract_kotlin_imports_extracted | kotlin | ported |  |
| lc:328 | test_lang_contract.c:328 | contract_java_extract_no_crash | java | ported | upstream forks and checks for a signal; Rust has no crash to observe (c) |
| so:516 | test_stack_overflow.c:516 | lsp_java_deep_nesting_no_crash | java | ported | upstream forks and checks for a signal; the check here is that the extractor returns (c) |
| so:650 | test_stack_overflow.c:650 | lsp_java_lambda_args_exceed_params_no_crash | java | ported | upstream forks and checks for a signal; Rust has no crash to observe (c) |
| so:753 | test_stack_overflow.c:753 | lsp_kotlin_deep_nesting_no_crash | kotlin | ported | upstream forks and checks for a signal; the check here is that the extractor returns (c) |
| pcv:1557 | test_parse_coverage.c:1557 | cs_collection_expression_in_conditional_is_complete_issue1748 | csharp | ported | `error_ranges` of the failure message omitted (a) |
| pcv:1599 | test_parse_coverage.c:1599 | cs_calls_inside_collection_expression_extracted_issue1748 | csharp | ported |  |
| pcv:1631 | test_parse_coverage.c:1631 | cs_malformed_conditional_remains_partial_issue1748 | csharp | ported | `error_ranges` assertion omitted (a) |
| imp:1126 | test_extraction_imports.c:1126 | import_count_java_exact | java | ported |  |
| imp:1138 | test_extraction_imports.c:1138 | import_count_kotlin_exact | kotlin | ported |  |
| imp:1150 | test_extraction_imports.c:1150 | import_count_csharp_exact | csharp | ported |  |
| imp:1227 | test_extraction_imports.c:1227 | java_local_name_last_segment | java | ported |  |
| imp:1244 | test_extraction_imports.c:1244 | csharp_local_name_last_segment | csharp | ported |  |
| cs:191 | test_callable_sig.c:191 | callable_sig_cap_keeps_identity | java | N/A(a) | asserts the callable signature suffix (`cbm_callable_sig`), a dropped identity descriptor |
| cs:227 | test_callable_sig.c:227 | callable_sig_every_language_is_none | java | N/A(a) | asserts `cbm_callable_identity` and `cbm_callable_sig`, a dropped identity descriptor |
| sp:103 | test_spawns.c:103 | spawn_program_rules | kotlin | N/A(a) | asserts the spawned program name that `sp_program` derives (Kotlin, Swift, Groovy rows); spawn programs are a dropped field |
| lrp:1502 | test_lsp_resolution_probe.c:1502 | lrp_kotlin_s8_field_type_hint | kotlin | N/A(b) | asserts the call edges that the Kotlin language-server pass resolves across files |
| dm:41 | test_doc_mentions.c:41 | doc_mentions_extract_cs_tokens | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:99 | test_doc_mentions.c:99 | doc_mentions_cs_scope_blob | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:179 | test_doc_mentions.c:179 | doc_mentions_cs_declarator_modifiers | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:253 | test_doc_mentions.c:253 | doc_mentions_cs_namespace_scopes | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:348 | test_doc_mentions.c:348 | doc_mentions_cs_namespace_publication | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:507 | test_doc_mentions.c:507 | doc_mentions_cs_namespace_boundaries | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:633 | test_doc_mentions.c:633 | doc_mentions_cs_control_scopes | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:703 | test_doc_mentions.c:703 | doc_mentions_cs_control_publication | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:901 | test_doc_mentions.c:901 | doc_mentions_cs_utf8_surfaces | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:4247 | test_doc_mentions.c:4247 | doc_mentions_ship_gate | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:5591 | test_doc_mentions.c:5591 | doc_mentions_incremental_project_files | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:5937 | test_doc_mentions.c:5937 | doc_mentions_parallel_equals_sequential | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:6004 | test_doc_mentions.c:6004 | doc_mentions_cs_scan_nested_holes | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:6053 | test_doc_mentions.c:6053 | doc_mentions_cs_scan_holes_stack | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:6169 | test_doc_mentions.c:6169 | doc_mentions_cs_scan_declarator_modifier_work | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:6205 | test_doc_mentions.c:6205 | doc_mentions_cs_shared_doc_work | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:6246 | test_doc_mentions.c:6246 | doc_mentions_cs_shared_doc_allocation_failure | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:6288 | test_doc_mentions.c:6288 | doc_mentions_cs_shared_doc_replay | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:6633 | test_doc_mentions.c:6633 | doc_mentions_cs_shared_doc_sources | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:8334 | test_doc_mentions.c:8334 | doc_mentions_cs_text_forms | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:10119 | test_doc_mentions.c:10119 | doc_mentions_cs_scanner_output_reads_back | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dm:10442 | test_doc_mentions.c:10442 | doc_mentions_directives_only_failure | csharp | N/A(a) | asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field |
| dmj:25 | test_doc_mentions_jvm.c:25 | doc_mentions_jvm_java_tokens | java | N/A(a) | asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field |
| dmj:101 | test_doc_mentions_jvm.c:101 | doc_mentions_jvm_kotlin_tokens | kotlin | N/A(a) | asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field |
| dmj:199 | test_doc_mentions_jvm.c:199 | doc_mentions_jvm_malformed_and_oversized | java | N/A(a) | asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field |
| dmj:312 | test_doc_mentions_jvm.c:312 | doc_mentions_jvm_java_scope_blob | java | N/A(a) | asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field |
| dmj:385 | test_doc_mentions_jvm.c:385 | doc_mentions_jvm_kotlin_scope_blob | kotlin | N/A(a) | asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field |
| dmj:2235 | test_doc_mentions_jvm.c:2235 | doc_mentions_jvm_scope_parse_errors | java | N/A(a) | asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field |
| dmj:2532 | test_doc_mentions_jvm.c:2532 | doc_mentions_jvm_family_names | java | N/A(a) | asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field |
| dmj:2598 | test_doc_mentions_jvm.c:2598 | doc_mentions_jvm_scope_delta_rules | java | N/A(a) | asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field |
| par:2913 | test_parallel.c:2913 | parallel_kotlin_external_protocol_does_not_use_project_class_method_tail | kotlin | N/A(b) | asserts the edges of the Kotlin language-server rows (`lsp_kt_iterator`, `lsp_kt_destructure`) that the pipeline resolves |
| par:3051 | test_parallel.c:3051 | parallel_kotlin_nonbinary_operator_carriers_reach_graph | kotlin | N/A(b) | asserts the `lsp_kt_operator` rows that join the Kotlin operator call carriers; the carriers exist only for the language-server pass |
| bench:190 | test_cs_lsp_bench.c:190 | cslsp_bench_resolution_ratio | csharp | N/A(b) | asserts the resolution ratio of the C# language-server pass |
## Batch B3

Batch B3 ports the upstream special cases of JavaScript, ArkTS, PHP, Ruby, Perl, Lua, Luau, Teal, Squirrel, and GDScript (US-006). The pinned upstream is `d4980ad7570b`. The parity suite is `tests/parity_b3.rs` with the cases in `tests/parity_b3/`.

### Design

- Owner: each language module `src/lang/<language>.rs` owns the branches of its row. The generic core (`defs.rs`, `calls.rs`, `lib.rs`) owns only the call site of a hook.
- Seam: a row sets a field of `LangHooks`. The core calls the field when it is `Some`. A row without the field keeps the generic path.
- Data flow: the hook receives the tree-sitter node and the `ExtractCtx`. The hook returns a node, a name, or a fact. The core builds the definition, call, import, or usage.
- Rejected alternative: a `match spec.name` in the core. A match would put the batches into one file and make the merge fragile.
- The B3 rows use the core helpers of the wave 1 consolidation. `push_base_text` is in `lang/php.rs`, its only user.
- The nine rows with changed output and the JavaScript row have `version: 2` (design D3).

### New `LangHooks` fields (region `batch-b3` of `spec.rs`)

The wave 1 consolidation replaced the fields of this table. See "Wave 1 consolidation" for the current field names.

| Field | Upstream | Core call site | Rows |
|---|---|---|---|
| `b3_func_name` | `cbm_resolve_func_name` tail (extract_defs.c:809, 1003, 365) | `defs.rs:126` `func_name`, used at `defs.rs:147`, `defs.rs:441`, `unified.rs:111` | lua, teal, squirrel |
| `b3_class_name` | `extract_class_def` (extract_defs.c:8053) | `defs.rs:241` | squirrel |
| `b3_class_label` | `emit_class_def` (extract_defs.c:8194) | `defs.rs:256` | arkts |
| `b3_class_body` | `find_class_body` (extract_defs.c:8489) | `defs.rs:405` `class_body`, used at `defs.rs:413`, `469`, `497`, `524` | squirrel |
| `b3_member` | `extract_class_methods` (extract_defs.c:8902) | `defs.rs:419` | squirrel |
| `b3_class_fields` | `extract_class_fields` (extract_defs.c:11040) | `defs.rs:269` | arkts, gdscript |
| `b3_decorator_wrapper` | `find_jvm_modifiers` (extract_defs.c:3963) | `defs.rs:198` | php |
| `b3_call_reference` | `is_callable_reference_value` (extract_calls.c:3920) | `calls.rs:136` | php |
| `b3_skip_source` | `cbm_source_nesting_exceeds` (cbm.c:3740) | `lib.rs:142` | perl |

Other core edits: `extract_decorators` in `defs.rs` is `pub(crate)`, because the field extractor calls it. `Cargo.toml` has `lang-arkts = ["lang-typescript"]`, because ArkTS takes the hooks of the TypeScript row (`..*TYPESCRIPT.hooks`). The row `squirrel` leaves `PENDING` in `tests/linked_rows.rs`.

### Branches

The count of a language is the count of `docs/port-status.md` (references in `extract_{defs,calls,imports,usages,unified}.c`, `helpers.c`, and `cbm.c`). A reference is *ported*, *dropped* (a dropped field of design D4, or a path that feeds only a dropped field), or *language server* (the upstream `lsp/` pass). A reference of the module-level tables (helpers.c:1576, 1616, 1662, 1665) is ported by the generic variable loop, because the root node of each of these grammars is the module-level parent.

| Language | Refs | Ported | Dropped | Language server | Other |
|---|---|---|---|---|---|
| javascript | 26 | 11 | 11 | 3 | 1 (host) |
| arkts | 27 | 15 | 12 | 0 | 0 |
| php | 19 | 11 | 7 | 1 | 0 |
| ruby | 8 | 5 | 3 | 0 | 0 |
| perl | 15 | 8 | 6 | 1 | 0 |
| lua | 7 | 5 | 2 | 0 | 0 |
| luau | 0 | 0 | 0 | 0 | 0 |
| teal | 3 | 2 | 1 | 0 | 0 |
| squirrel | 6 | 6 | 0 | 0 | 0 |
| gdscript | 0 | 0 | 0 | 0 | 0 |

- javascript: ported are the ES imports (extract_imports.c:3784), the member-call flag (extract_calls.c:4482), the JSX tag (extract_calls.c:4613), the variables (extract_defs.c:9785, 10282), the function descent (extract_defs.c:12618), the candidate sites (extract_usages.c:104, 1467, 1627), the keywords (helpers.c:285), and the module-level table (helpers.c:1661). They live in `lang/typescript.rs`. JavaScript uses the TypeScript heritage walker (deliberate deviation, below). Dropped: the config-object URL (extract_calls.c:2526), docstrings (extract_defs.c:1439, 2294), the entry-point flag (extract_defs.c:7105), the default-export client (extract_defs.c:12832), `inside_import` and the lexical scope (extract_usages.c:2129, 2318; extract_unified.c:2145), the test-file rule (helpers.c:420), the function-kind table (helpers.c:884), and the URL builders (extract_unified.c:1551). Language server: cbm.c:3949, 3951, 3954. Host: extract_imports.c:2280 is the `lang=` attribute of a `<script>` in a host grammar (B8).
- arkts: ported are the TypeScript family branches (extract_imports.c:3787; extract_calls.c:4483; extract_usages.c:107, 1470, 1628; extract_defs.c:4610, 6954, 9788, 10285, 12619, 12641; helpers.c:288, 600, 1662), taken from the TypeScript row, and the `Struct` label (extract_defs.c:8194). The typed members of a struct are `Field` defs with their decorators (`extract_class_fields`, extract_defs.c:11040). Dropped: docstrings (extract_defs.c:1442, 2297), parameter types (extract_defs.c:5157, 5290), the entry-point flag (extract_defs.c:7106), the default-export client (extract_defs.c:12833), the config-object URL (extract_calls.c:2527), `inside_import` and the lexical scope (extract_usages.c:2132, 2319; extract_unified.c:2148), the test-file rule (helpers.c:423), and the function-kind table (helpers.c:887).
- php: ported are the `attribute_list` decorators (extract_defs.c:3963), the heritage walker (extract_defs.c:4616), the variables (extract_defs.c:9948, 10295), the callee (extract_calls.c:525), the `Route::get` qualification (extract_calls.c:2277), the first-class callable `f(...)` as one usage (extract_calls.c:3920, 4383; extract_usages.c:122), `parse_php_imports` (extract_imports.c:3810), and the module-level table (helpers.c:1576). Dropped: the namespace name (extract_imports.c:3771, no slot in `FileFacts`), docstrings (extract_defs.c:1443), the route group prefix, the route handler, and the Laravel route URI (extract_calls.c:2115, 3141, 4527), the test-file rule (helpers.c:443), and the function-kind table (helpers.c:898). Language server: cbm.c:3940.
- ruby: ported are the variables (extract_defs.c:9954, 10297), the `Widget.new` callee (extract_calls.c:2252), `parse_ruby_imports` (extract_imports.c:3815), and the module-level table (helpers.c:1578). Dropped: `inside_import` (extract_unified.c:2185), the test-file rule (helpers.c:440), and the function-kind table (helpers.c:896).
- perl: ported are the variables (extract_defs.c:9967, 10299), the callee and its identifier filter (extract_calls.c:505), the method-call flag (extract_calls.c:4447), the `use_statement` imports (extract_imports.c:3850), the direct code reference `\&name` (extract_usages.c:2477), the nesting guard (cbm.c:3740), and the module-level table (helpers.c:1616). Dropped: POD docstrings and the module doc (extract_defs.c:1471, 2811, 12827), the reference node and the lexical binding of `my` (extract_usages.c:149, 894), and `inside_direct_perl_coderef` (extract_usages.c:2498). Language server: cbm.c:3943.
- lua: ported are the function name of an assigned function value (extract_defs.c:365), the variables (extract_defs.c:9951, 10296), `parse_lua_imports` (extract_imports.c:3818), and the module-level table (helpers.c:1665). Dropped: `inside_import` (extract_unified.c:2183) and the function-kind table (helpers.c:900).
- luau: no reference in the extractor files. The row takes the generic keyword table.
- teal: ported are the `function_name` child (extract_defs.c:1003) and `parse_teal_imports` (extract_imports.c:3898). Dropped: the lexical binding nodes (extract_usages.c:495).
- squirrel: all six branches are ported (extract_defs.c:809, 4630, 8053, 8489, 8658, 8902).
- gdscript: no reference in the extractor files. The row takes the generic keyword table, the spec-driven imports, the typed `Field` members, and the untyped class `Variable` members.

All ten rows take the generic keyword table (helpers.c:305), which `cbm_is_keyword` uses for every language without a table of its own. The core has this table as `helpers::GENERIC_KEYWORDS`, the default of every row without a table.

### Upstream quirks that the port keeps

- A PHP file makes an import of every top-level expression statement that is no `require` or `include` (`parse_php_imports` falls back to the text of the statement). The import path of `$x = 1;` is `= 1`. The PHP row has no resolver, so no edge follows.
- A PHP `new Foo()` makes no call. The class name is a child without a field, and no callee rule reads it. The PHP language server resolves the constructor upstream.
- A PHP `foo(...)` makes no call. It makes one usage of `foo` (`is_callable_reference_value`).
- A Squirrel class has no name field, so the scope of its calls has no class segment. The call `speak()` in the method `Dog.bark` has the caller QN `<module>.bark`, and the Method def has the QN `<module>.Dog.bark` (upstream `compute_class_qn` of `extract_unified.c` reads only the `name` field).
- A Lua `local x = 1` is a Variable. The assignment `x = 1` at the module level is none, because only `variable_declaration` is a variable kind.
- A GDScript class member `var x = 1` is a Variable. A module-level `var` is none, because the root of the grammar is no module-level parent (helpers.c:1562).
- The PHP and Ruby generic keyword table drops the calls `require`, `include`, `use`, `new`, `method`, and `self`.

### Deliberate deviations

- JavaScript heritage (user decision, wave 1 consolidation). Upstream gates `extract_ts_bases` on TypeScript, TSX, and ArkTS (extract_defs.c:4610). A JavaScript class takes the fallback `find_base_from_children` (extract_defs.c:4191), which keeps the whole `class_heritage` text: `class A extends B` has the base `extends B`, and no resolver binds that name. The port gives the JavaScript row the TypeScript walker (`ts_bases` in `lang/typescript.rs`). In the JavaScript grammar, `class_heritage` holds the `extends` token and the superclass expression with no `extends_clause`, so the walker takes that expression: the base of `class A extends B` is `B`, and the base of `extends mix(E)` is `mix(E)`. After the wave 1 consolidation, the JavaScript row version was 3 (design D3).
- Member call callees (`callee-name-chains`). JavaScript and ArkTS use the TypeScript chain rule `JS_CHAIN` of `lang/typescript.rs` (see "Divergences from upstream"): `path.join("a", "b").trim()` records `trim` and `path.join`, and `a?.b()` records `a.b`. Upstream records the full callee text, such as `path.join("a", "b").trim`. After `callee-name-chains`, the JavaScript row version was 4 and the ArkTS row version was 4. The host rows `html`, `vue`, `svelte`, and `astro` parse a `<script>` block with the JavaScript or TypeScript row (`embedded.rs`), so their output changes too. Their row versions were 4.
- Tests: the unit test `class_heritage_gives_the_superclass_expression` in `lang/javascript.rs` replaces `class_heritage_is_the_fallback_base_text`. No case of `tests/parity_b3.rs` asserts a JavaScript base, so no parity expectation changed.

- `declared-implements-edges`: PHP gives an `Impl` per name of a `class_interface_clause`, through `base_text`. TypeScript, TSX, and ArkTS give an `Impl` per name of an `implements_clause`, through `collect_ts_bases`; JavaScript gives none. Ruby gives an `Impl` per constant argument of an `include` or `prepend` call that is a direct statement of a class or module body, cut at the last `::`. A Ruby base is cut the same way (`ActiveRecord::Base` is `Base`); upstream keeps the path. The pin of `inh:1689` in `tests/parity_b3/tables.rs` changes accordingly.

- `php-namespaced-calls`: a function call whose function is a `qualified_name` or a `relative_name` records its last `name` (`\App\Util\helper()` is `helper`); upstream keeps the path.
- `perl-package-calls`: a function call, a method call, and a `\&name` code reference record the text after the last `::` (`Util::helper()` is `helper`, `$self->SUPER::init()` is `init`, `\&Util::cb` is `cb`); upstream keeps the path. A last segment that is a keyword of the generic table (`SUPER::new`, `Cache::delete`, `Foo::import`) records nothing, as its bare form does; the path text matched no name before either.

### Dropped inputs of the parity suite

- No input is skipped silently. Each upstream test of the ten languages is in the inventory below.
- The reason (c) also covers a test that needs the C store, the MCP server, `discover`, or a `pass_*.c` pipeline pass. `gg-extract` has no such layer. The graph passes are `giraph::graph` (design D5, D6). The extraction facts that feed the asserted edge or node are ported where the test names them.
- The reason (b) covers the PHP, Perl, and TypeScript language servers (`lsp/`).
- There is no open parity bug. No test carries `#[ignore = "parity bug: ..."]`.

### Inventory

The test `inventory_matches_porting_md` compares this table with the suite.

| Id | Upstream | Test | Language | Disposition | Notes |
|---|---|---|---|---|---|
| imp:433 | test_extraction_imports.c:433 | js_es_default | javascript | ported |  |
| imp:438 | test_extraction_imports.c:438 | js_es_named | javascript | ported |  |
| imp:443 | test_extraction_imports.c:443 | js_cjs_require | javascript | ported |  |
| imp:448 | test_extraction_imports.c:448 | js_cjs_destructure | javascript | ported |  |
| imp:453 | test_extraction_imports.c:453 | js_es_namespace | javascript | ported |  |
| imp:458 | test_extraction_imports.c:458 | js_cjs_relative | javascript | ported |  |
| imp:463 | test_extraction_imports.c:463 | js_cjs_scoped | javascript | ported |  |
| imp:468 | test_extraction_imports.c:468 | js_mixed_es_cjs | javascript | ported |  |
| imp:473 | test_extraction_imports.c:473 | js_side_effect | javascript | ported |  |
| imp:478 | test_extraction_imports.c:478 | js_cjs_multiple | javascript | ported |  |
| imp:483 | test_extraction_imports.c:483 | js_named_alias | javascript | ported |  |
| imp:819 | test_extraction_imports.c:819 | php_use_basic | php | ported |  |
| imp:824 | test_extraction_imports.c:824 | php_use_alias | php | ported |  |
| imp:829 | test_extraction_imports.c:829 | php_use_multi | php | ported |  |
| imp:836 | test_extraction_imports.c:836 | php_use_function | php | ported |  |
| imp:841 | test_extraction_imports.c:841 | php_use_const | php | ported |  |
| imp:846 | test_extraction_imports.c:846 | php_grouped_use | php | ported |  |
| imp:851 | test_extraction_imports.c:851 | php_trait_use | php | ported |  |
| imp:856 | test_extraction_imports.c:856 | php_require | php | ported |  |
| imp:861 | test_extraction_imports.c:861 | php_require_once | php | ported |  |
| imp:866 | test_extraction_imports.c:866 | php_include | php | ported |  |
| imp:871 | test_extraction_imports.c:871 | php_laravel_facades | php | ported |  |
| imp:878 | test_extraction_imports.c:878 | php_symfony | php | ported |  |
| imp:885 | test_extraction_imports.c:885 | php_psr | php | ported |  |
| imp:1034 | test_extraction_imports.c:1034 | php_no_imports | php | ported |  |
| imp:1042 | test_extraction_imports.c:1042 | js_no_imports | javascript | ported |  |
| inh:1145 | test_extraction_inheritance.c:1145 | php_Dog | php | ported |  |
| inh:1153 | test_extraction_inheritance.c:1153 | php_Repo | php | ported |  |
| inh:1161 | test_extraction_inheritance.c:1161 | php_Service | php | ported |  |
| inh:1169 | test_extraction_inheritance.c:1169 | php_Codec | php | ported |  |
| inh:1178 | test_extraction_inheritance.c:1178 | php_Mega | php | ported |  |
| inh:1186 | test_extraction_inheritance.c:1186 | php_AbstractSvc | php | ported |  |
| inh:1195 | test_extraction_inheritance.c:1195 | php_FinalSvc | php | ported |  |
| inh:1203 | test_extraction_inheritance.c:1203 | php_OrderService | php | ported |  |
| inh:1212 | test_extraction_inheritance.c:1212 | php_IAdvanced | php | ported |  |
| inh:1220 | test_extraction_inheritance.c:1220 | php_MyException | php | ported |  |
| inh:1228 | test_extraction_inheritance.c:1228 | php_AppException | php | ported |  |
| inh:1237 | test_extraction_inheritance.c:1237 | php_Adapter | php | ported |  |
| inh:1247 | test_extraction_inheritance.c:1247 | php_MyService | php | ported |  |
| inh:1256 | test_extraction_inheritance.c:1256 | php_UserController | php | ported |  |
| inh:1265 | test_extraction_inheritance.c:1265 | php_PsrHandler | php | ported |  |
| inh:1276 | test_extraction_inheritance.c:1276 | php_ValueObject | php | ported |  |
| inh:1285 | test_extraction_inheritance.c:1285 | php_Status | php | ported |  |
| inh:1295 | test_extraction_inheritance.c:1295 | php_PromotedDto | php | ported |  |
| inh:1681 | test_extraction_inheritance.c:1681 | ruby_Dog | ruby | ported |  |
| inh:1689 | test_extraction_inheritance.c:1689 | ruby_ApplicationRecord | ruby | ported |  |
| inh:1697 | test_extraction_inheritance.c:1697 | ruby_User | ruby | ported |  |
| inh:1706 | test_extraction_inheritance.c:1706 | ruby_Panel | ruby | ported |  |
| inh:1714 | test_extraction_inheritance.c:1714 | ruby_AppError | ruby | ported |  |
| reg:60 | test_grammar_regression.c:60 | javascript | javascript | ported |  |
| reg:76 | test_grammar_regression.c:76 | ruby | ruby | ported |  |
| reg:77 | test_grammar_regression.c:77 | php | php | ported |  |
| reg:91 | test_grammar_regression.c:91 | lua | lua | ported |  |
| reg:97 | test_grammar_regression.c:97 | luau | luau | ported |  |
| reg:98 | test_grammar_regression.c:98 | perl | perl | ported |  |
| reg:102 | test_grammar_regression.c:102 | gdscript | gdscript | ported |  |
| reg:190 | test_grammar_regression.c:190 | squirrel | squirrel | ported |  |
| reg:198 | test_grammar_regression.c:198 | teal | teal | ported |  |
| reg:221 | test_grammar_regression.c:221 | arkts | arkts | ported |  |
| gimp:28 | test_grammar_imports.c:28 | arkts | arkts | ported |  |
| gimp:71 | test_grammar_imports.c:71 | javascript | javascript | ported |  |
| gimp:79 | test_grammar_imports.c:79 | lua | lua | ported |  |
| gimp:88 | test_grammar_imports.c:88 | perl | perl | ported |  |
| gimp:90 | test_grammar_imports.c:90 | php | php | ported |  |
| gimp:97 | test_grammar_imports.c:97 | ruby | ruby | ported |  |
| lbl:85 | test_grammar_labels.c:85 | javascript | javascript | ported |  |
| lbl:93 | test_grammar_labels.c:93 | ruby | ruby | ported |  |
| lbl:94 | test_grammar_labels.c:94 | php | php | ported |  |
| lbl:98 | test_grammar_labels.c:98 | lua | lua | ported |  |
| lbl:99 | test_grammar_labels.c:99 | luau | luau | ported |  |
| lbl:100 | test_grammar_labels.c:100 | perl | perl | ported |  |
| lbl:104 | test_grammar_labels.c:104 | gdscript | gdscript | ported |  |
| lbl:146 | test_grammar_labels.c:146 | squirrel | squirrel | ported |  |
| lbl:149 | test_grammar_labels.c:149 | teal | teal | ported |  |
| lbl:156 | test_grammar_labels.c:156 | arkts | arkts | ported |  |
| lc:816 | test_lang_contract.c:816 | ruby | ruby | ported | CALLS edge of the graph pass replaced by its extraction inputs: a Call of `helper` inside the Function `run` |
| lc:817 | test_lang_contract.c:817 | lua | lua | ported | CALLS edge of the graph pass replaced by its extraction inputs: a Call of `helper` inside the Function `run` |
| lc:829 | test_lang_contract.c:829 | perl | perl | ported | CALLS edge of the graph pass replaced by its extraction inputs: a Call of `helper` inside the Function `run` |
| lc:840 | test_lang_contract.c:840 | gdscript | gdscript | ported | CALLS edge of the graph pass replaced by its extraction inputs: a Call of `helper` inside the Function `run` |
| lc:954 | test_lang_contract.c:954 | luau | luau | ported | CALLS edge of the graph pass replaced by its extraction inputs: a Call of `helper` inside the Function `run` |
| lc:975 | test_lang_contract.c:975 | squirrel | squirrel | ported | CALLS edge of the graph pass replaced by its extraction inputs: a Call of `helper` inside the Function `run` |
| lc:981 | test_lang_contract.c:981 | teal | teal | ported | CALLS edge of the graph pass replaced by its extraction inputs: a Call of `helper` inside the Function `run` |
| ext:1611 | test_extraction.c:1611 | js_function | javascript | ported |  |
| ext:1622 | test_extraction.c:1622 | js_class | javascript | ported |  |
| ext:3485 | test_extraction.c:3485 | js_arrow_function | javascript | ported |  |
| ext:3911 | test_extraction.c:3911 | js_imports | javascript | ported |  |
| ext:7680 | test_extraction.c:7680 | extract_js_member_call_flags_is_method | javascript | ported |  |
| ext:10156 | test_extraction.c:10156 | extract_wide_flat_file_is_linear | javascript | ported | scaling ratio and wall-clock bound omitted (c) |
| pcov:1495 | test_parse_coverage.c:1495 | jsx_lone_ampersand_is_not_parse_partial_issue1736 | javascript | ported | TSX path of the same table is covered by the TypeScript suite; `error_ranges` printing omitted (a) |
| pcov:1525 | test_parse_coverage.c:1525 | jsx_broken_markup_still_parse_partial_issue1736 | javascript | ported |  |
| so:48 | test_stack_overflow.c:48 | js_calls_exceed_512 | javascript | ported |  |
| so:171 | test_stack_overflow.c:171 | express_routes_exceed_512 | javascript | ported |  |
| so:245 | test_stack_overflow.c:245 | js_deeply_nested_calls | javascript | ported |  |
| ext:12390#js | test_extraction.c:12390 | python_namespace_facts_parse_errors_are_complete_unknown | javascript | ported | JavaScript half only: the Python half is in PARITY.md; the upstream `NOT_APPLICABLE` status is `NotCaptured` |
| ext:370 | test_extraction.c:370 | extract_gdscript_issue186 | gdscript | ported |  |
| ext:602 | test_extraction.c:602 | class_field_is_one_field_not_also_a_variable | gdscript | ported | GDScript part only; the other languages of the block belong to other batches |
| ext:415 | test_extraction.c:415 | extract_luau_issue39 | luau | ported |  |
| gpb:535 | test_grammar_probe_b.c:535 | luau_function_nodes | luau | ported | graph Function and Method nodes (store) replaced by the Function and Method defs |
| gpb:554 | test_grammar_probe_b.c:554 | luau_type_nodes | luau | ported | graph nodes (store) replaced by the defs of the callable and type-like labels |
| gpb:578 | test_grammar_probe_b.c:578 | luau_class_style_functions | luau | ported | graph Function and Method nodes (store) replaced by the Function and Method defs |
| ext:1679 | test_extraction.c:1679 | lua_function | lua | ported |  |
| ext:2710 | test_extraction.c:2710 | lua_table_method | lua | ported |  |
| ext:4126 | test_extraction.c:4126 | lua_imports | lua | ported |  |
| ext:837 | test_extraction.c:837 | ruby_class | ruby | ported |  |
| ext:849 | test_extraction.c:849 | ruby_module | ruby | ported |  |
| ext:4114 | test_extraction.c:4114 | ruby_imports | ruby | ported |  |
| ext:813 | test_extraction.c:813 | php_class | php | ported |  |
| ext:825 | test_extraction.c:825 | php_function | php | ported |  |
| imp:1167 | test_extraction_imports.c:1167 | php_require_only_extracted | php | ported | the upstream count assertion is informational (`PASS` in both branches) |
| imp:1183 | test_extraction_imports.c:1183 | php_namespace_use_zero | php | ported | the upstream count assertion is informational (`PASS` in both branches) |
| lc:410 | test_lang_contract.c:410 | contract_php_methods | php | ported | graph CALLS edge and type node replaced by their extraction inputs |
| ext:11988 | test_extraction.c:11988 | extract_deep_callee_chain_completes | php | ported | the usage site bytes are omitted (a); the forked child is a thread of the worker stack size |
| so:732 | test_stack_overflow.c:732 | lsp_php_deep_nesting_no_crash | php | ported | the PHP language-server walk is not ported (b); the extraction of the deep file must not crash |
| ext:1703 | test_extraction.c:1703 | perl_function | perl | ported |  |
| ext:7220 | test_extraction.c:7220 | extract_perl_config_string_not_a_callee | perl | ported |  |
| ext:7244 | test_extraction.c:7244 | extract_perl_builtin_call_is_function_not_method | perl | ported |  |
| ext:7267 | test_extraction.c:7267 | extract_perl_method_call_flags_is_method | perl | ported |  |
| pcov:549 | test_parse_coverage.c:549 | perl_format_followed_by_named_sub_is_complete_issue1838 | perl | ported | `error_region_count` and `error_ranges` omitted (a) |
| pcov:568 | test_parse_coverage.c:568 | perl_malformed_source_remains_partial_issue1838 | perl | ported | `error_region_count` and `error_ranges` omitted (a) |
| so:588 | test_stack_overflow.c:588 | lsp_perl_deep_expression_no_crash | perl | ported | the Perl language-server walk is not ported (b); the pre-parse nesting guard answers `Err` |
| ext:5275 | test_extraction.c:5275 | arkts_component_struct | arkts | ported |  |
| ext:5296 | test_extraction.c:5296 | arkts_exported_struct_decorators | arkts | ported |  |
| ext:5310 | test_extraction.c:5310 | arkts_member_decorators | arkts | ported |  |
| ext:5335 | test_extraction.c:5335 | arkts_no_phantom_builtin_defs | arkts | ported |  |
| ext:5355 | test_extraction.c:5355 | arkts_builder_extend_styles | arkts | ported |  |
| ext:5372 | test_extraction.c:5372 | arkts_lazy_import | arkts | ported |  |
| ext:5399 | test_extraction.c:5399 | arkts_ts_compat | arkts | ported |  |
| gpc:420 | test_grammar_probe_c.c:420 | squirrel_function_nodes | squirrel | ported | graph Function nodes (store) replaced by the Function defs |
| gpc:438 | test_grammar_probe_c.c:438 | squirrel_class_node | squirrel | ported |  |
| gpc:455 | test_grammar_probe_c.c:455 | squirrel_class_methods | squirrel | ported |  |
| gpc:471 | test_grammar_probe_c.c:471 | squirrel_class_inheritance | squirrel | ported |  |
| gpc:690 | test_grammar_probe_c.c:690 | teal_function_nodes | teal | ported | graph Function nodes (store) replaced by the Function defs |
| gpc:711 | test_grammar_probe_c.c:711 | teal_record_node | teal | ported |  |
| gpc:731 | test_grammar_probe_c.c:731 | teal_require_not_extracted | teal | ported |  |
| gpc:747 | test_grammar_probe_c.c:747 | teal_interface_node | teal | ported |  |
| lang:21 | test_language.c:21 | lang_ext_javascript | javascript | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| lang:25 | test_language.c:25 | lang_ext_jsx | javascript | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| lang:31 | test_language.c:31 | lang_ext_mjs_cjs | javascript | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| lang:107 | test_language.c:107 | lang_ext_php | php | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| lang:111 | test_language.c:111 | lang_ext_lua | lua | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| lang:131 | test_language.c:131 | lang_ext_ruby | ruby | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| lang:135 | test_language.c:135 | lang_ext_rake | ruby | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| lang:139 | test_language.c:139 | lang_ext_gemspec | ruby | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| lang:187 | test_language.c:187 | lang_ext_perl | perl | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| lang:191 | test_language.c:191 | lang_ext_pm | perl | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| lang:890 | test_language.c:890 | lang_ext_gdscript | gdscript | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| lang:1008 | test_language.c:1008 | lang_ext_teal | teal | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| lang:1023 | test_language.c:1023 | lang_ext_luau | luau | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| lang:1240 | test_language.c:1240 | lang_ext_arkts | arkts | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| lang:1263 | test_language.c:1263 | lang_ext_squirrel | squirrel | ported | `cbm_language_for_extension` replaced by `Registry::for_path` |
| mkc:264 | test_matrix_known_classes.c:264 | mkc_c1_ruby_type_new | ruby | ported | CALLS edge of the graph pass replaced by its extraction input: a Call of `Widget` inside `make` |
| mkc:904 | test_matrix_known_classes.c:904 | mkc_c5_ruby_duck_typed_call | ruby | ported | CALLS edge of the graph pass replaced by its extraction input |
| mkc:967 | test_matrix_known_classes.c:967 | mkc_c6_ruby_class_method | ruby | ported | CALLS edge of the graph pass replaced by its extraction input: the callee spelling is `Config.version` |
| mkc:1054 | test_matrix_known_classes.c:1054 | mkc_c7_ruby_inherited_method | ruby | ported | CALLS edge of the graph pass replaced by its extraction input |
| mkc:614 | test_matrix_known_classes.c:614 | mkc_c3_php8_attribute | php | ported | DECORATES edge of the graph pass replaced by its extraction input: the decorators of the Function |
| mnc:1564 | test_matrix_new_constructs.c:1564 | mn_module_php_namespace | php | ported | graph type and CALLS counts replaced by their extraction inputs |
| crc:128 | test_call_reference_contract.c:128 | call_reference_javascript_use_before_local_shadow_is_not_global | javascript | ported | graph edges and the lexical shadow check omitted (a): the lexical binding table is dropped; the Call and the call-reference usage are kept |
| pipe:17925 | test_pipeline.c:17925 | pipeline_lua_anonymous_functions | lua | ported | graph Function nodes replaced by the Function defs |
| pipe:2928#javascript | test_pipeline.c:2928 | pipeline_call_reference_sequential_parallel_edge_set_parity | javascript | ported | JavaScript row only; edge-set parity of the two drivers and the shadow rows omitted (c) |
| pipe:2928#php | test_pipeline.c:2928 | pipeline_call_reference_sequential_parallel_edge_set_parity | php | ported | PHP row only; edge-set parity of the two drivers omitted (c) |
| pipe:2928#perl | test_pipeline.c:2928 | pipeline_call_reference_sequential_parallel_edge_set_parity | perl | ported | Perl row only; edge-set parity of the two drivers omitted (c) |
| ei:1768 | test_edge_imports.c:1768 | ei_php_declared_functions_and_alias_issue1186 | php | ported | import kind (function, const) omitted (a); the IMPORTS edge targets of the store omitted (c) |
| ext:6888 | test_extraction.c:6888 | complexity_same_name_other_receiver_not_recursive | javascript | N/A(a) | asserts only `ASSERT_FALSE(d->is_recursive)` and `unguarded_recursion` of the def `get`; complexity fields are dropped |
| ext:6905#js | test_extraction.c:6905 | complexity_self_receiver_still_recursive | javascript | N/A(a) | JavaScript half asserts only `ASSERT_TRUE(d->is_recursive)` and `unguarded_recursion` of the def `step`; complexity fields are dropped |
| ext:9947 | test_extraction.c:9947 | doc_perl_pod_section_by_sub_name | perl | N/A(a) | asserts only `ASSERT_STR_EQ(d->docstring, "=head2 turn...")`; docstrings are dropped |
| ext:9974 | test_extraction.c:9974 | doc_perl_module_doc_is_the_pod_no_sub_holds | perl | N/A(a) | asserts only `r->module_doc` and `d->docstring`; docstrings and module docs are dropped |
| ext:10249 | test_extraction.c:10249 | extract_wide_flat_reference_fields_are_linear | javascript | N/A(a) | asserts the count of plain value usages of `target` (`ASSERT_EQ(small_usages, SMALL)`) and internal lookup work counters; v1 keeps only call-reference candidates |
| ext:12595 | test_extraction.c:12595 | python_namespace_facts_unavailable_and_empty_survive_spill | javascript | N/A(c) | round-trips `CBMPyNamespaceFacts` states through `cbm_result_spill_park`; the JavaScript state is only a value of the record (result spill is C memory) |
| gpf:2074 | test_grammar_probe_f.c:2074 | probe_dockerfile_entrypoint_runs | javascript | N/A(c) | indexes a Dockerfile repo through the store; the `node/index.js` file is a fixture of the infra scan |
| gpf:3768 | test_grammar_probe_f.c:3768 | probe_container_env_joins_its_own_image_readers | javascript | N/A(a) | asserts environment-variable join edges of `process.env` reads; env accesses are dropped |
| pipe:527 | test_pipeline.c:527 | pipeline_spill_resolves_namespace_imports_like_memory | php | N/A(c) | runs the full pipeline with `CBM_MEM_SPILL` and compares the store; the namespace map is `pass_*.c` |
| pipe:2506 | test_pipeline.c:2506 | pipeline_js_route_not_bound_to_python_builtin_incremental | javascript | N/A(c) | asserts the incremental pipeline edge set of a JavaScript and a Python file through the store |
| pipe:5210 | test_pipeline.c:5210 | incremental_env_join_repair_keeps_unchanged_pairs | javascript | N/A(a) | asserts environment-variable join edges of `process.env` reads; env accesses are dropped |
| pipe:8720 | test_pipeline.c:8720 | pipeline_html_embedded_member_call_stays_unbound | javascript | N/A(c) | indexes an HTML file with an embedded script through the store and asserts the CALLS edges |
| pipe:9024 | test_pipeline.c:9024 | pipeline_go_rw_usage_never_cross_into_c | perl | N/A(c) | asserts read and write usage edges across languages through the store (`perlsrc/Lib.pm` is a fixture) |
| pipe:11251 | test_pipeline.c:11251 | pipeline_arg_url_rejects_non_http_slash_arguments | javascript | N/A(a) | asserts URL arguments of calls (`regex.js` fixture); call arguments are dropped |
| pipe:12597 | test_pipeline.c:12597 | githistory_is_trackable | javascript | N/A(c) | tests `cbm_is_trackable_file` of the git-history pass |
| pipe:12762 | test_pipeline.c:12762 | testdetect_is_test_file | php | N/A(a) | asserts `cbm_is_test_path` for `.js`, `.php`, and `.lua` names; test roles are dropped |
| pipe:17700 | test_pipeline.c:17700 | pipeline_cross_language_same_name_does_not_share_calls_issue725 | javascript | N/A(c) | asserts that a Python and a JavaScript file share no CALLS edge in the store |
| pipe:21000 | test_pipeline.c:21000 | githistory_is_trackable_file | javascript | N/A(c) | tests `cbm_is_trackable_file` (`node_modules/foo/bar.js`) of the git-history pass |
| pipe:22458 | test_pipeline.c:22458 | trackable_source_files | javascript | N/A(c) | tests `cbm_is_trackable_file` (`lib/server.js`) of the git-history pass |
| pipe:22478 | test_pipeline.c:22478 | trackable_rejects_minified | javascript | N/A(c) | tests `cbm_is_trackable_file` (`bundle.min.js`) of the git-history pass |
| pipe:22485 | test_pipeline.c:22485 | trackable_rejects_vendor_dirs | javascript | N/A(c) | tests `cbm_is_trackable_file` (`node_modules/lodash/index.js`) of the git-history pass |
| pipe:22502 | test_pipeline.c:22502 | test_path_directory_patterns | javascript | N/A(a) | asserts `cbm_is_test_path` for `__tests__/Component.js` and `spec/handler_spec.rb`; test roles are dropped |
| cv:319 | test_conditional_variants.c:319 | cv_ruby_if | ruby | N/A(a) | asserts `variants` of definitions in conditional branches; definition variants are dropped |
| cv:327 | test_conditional_variants.c:327 | cv_php_if | php | N/A(a) | asserts `variants` of definitions in conditional branches; definition variants are dropped |
| mkc:531 | test_matrix_known_classes.c:531 | mkc_c2_ruby_operator_plus | ruby | N/A(c) | asserts a CALLS edge to the operator method `Vec2#+` through the store; the `binary` node is no call node |
| mkc:1160 | test_matrix_known_classes.c:1160 | mkc_c8_php_constructor_samefile | php | N/A(b) | asserts CALLS edges of `new Widget($name)` to the constructor; the edge comes from the PHP language server (`php_lsp.c`) |
| infra:54 | test_infrascan.c:54 | infrascan_client_navigation_is_js_family_only | javascript | N/A(c) | tests the infra scan over repository files |
| disc:2200 | test_discover.c:2200 | shebang_env_node_javascript | javascript | N/A(c) | tests `cbm_discover` shebang detection over files on disk |
| reg2:1078 | test_registry.c:1078 | lang_resolution_compatible_families | javascript | N/A(c) | tests `cbm_lang_resolution_compatible` of the cross-language registry (`pass_calls.c`) |
| reg2:1116 | test_registry.c:1116 | name_guess_vetoed_across_languages | javascript | N/A(c) | tests the name-guess veto of the cross-language registry |
| reg2:1185 | test_registry.c:1185 | cross_language_suffix_match_drops_py_vs_js | javascript | N/A(c) | tests `cbm_suppress_cross_language_suffix_match` of the registry |
| reg2:1213 | test_registry.c:1213 | cross_language_ref_drops_go_vs_c | javascript | N/A(c) | tests the cross-language reference drop of the registry (JavaScript is a bystander) |
| ucfg:33 | test_userconfig.c:33 | userconfig_project_basic | javascript | N/A(c) | tests the `.codebase-memory.json` extension override file (`.mjs`); the user config is not ported |
| ucfg:144 | test_userconfig.c:144 | userconfig_unknown_lang_skipped | javascript | N/A(c) | tests the user config file; the user config is not ported |
| ucfg:183 | test_userconfig.c:183 | userconfig_integration_override | javascript | N/A(c) | tests the user config file through the pipeline; the user config is not ported |
| spawn:50 | test_spawns.c:50 | spawn_match_through_go_rust_js_imports | javascript | N/A(a) | asserts spawn edges of process-spawn calls; the spawn table is dropped |
| spawn:76 | test_spawns.c:76 | spawn_match_bare_names | javascript | N/A(a) | asserts spawn edges of process-spawn calls; the spawn table is dropped |
| lang:605 | test_language.c:605 | lang_fn_blade_php_compound_issue258 | php | ported |  |
| lang:1402 | test_language.c:1402 | lang_classify_matches_every_content_rule | php | N/A(c) | tests the content-based language rules of `language.c`; they are not ported |
| lc:746 | test_lang_contract.c:746 | contract_all_grammars_in_graph | javascript | N/A(c) | indexes the fixture of every grammar through the production pipeline; the extraction half is `grammar_regression_all` |
| lc:1687 | test_lang_contract.c:1687 | contract_edge_commonjs_require_call_resolves_issue871 | javascript | N/A(c) | asserts a CALLS edge that the import resolution of the store pipeline makes |
| so:617 | test_stack_overflow.c:617 | perl_glr_deep_parse_recursion_capped | perl | N/A(c) | parses with the grammar directly to test the `CBM_TS_STACK_MERGE_MAX_DEPTH` patch of the vendored tree-sitter runtime; the crate links the unmodified runtime, and `b3_skip_source` guards the extraction |
| plsp:76 | test_php_lsp.c:76 | phplsp_* (289 tests) | php | N/A(b) | every test of the file drives `cbm_run_php_lsp` (`lsp/php_lsp.c`) |
| perllsp:86 | test_perl_lsp.c:86 | perllsp_* (17 tests) | perl | N/A(b) | every test of the file drives `cbm_run_perl_lsp` (`lsp/perl_lsp.c`) |
| tlsp:45 | test_ts_lsp.c:45 | JavaScript tests of test_ts_lsp.c (JSDoc inference, js_mode) | javascript | N/A(b) | the helper `extract_with(..., CBM_LANG_JAVASCRIPT, ...)` runs `cbm_run_ts_lsp` in `js_mode` |
| dmp:68 | test_doc_mentions_php.c:68 | doc_mentions_php_tokens | php | N/A(a) | asserts doc-comment mention tokens; docstrings and doc links are dropped |
| dmp:105 | test_doc_mentions_php.c:105 | doc_mentions_php_scope_blob | php | N/A(a) | asserts doc-comment mention scopes; docstrings and doc links are dropped |
| dmp:150 | test_doc_mentions_php.c:150 | doc_mentions_php_scope_blocks | php | N/A(a) | asserts doc-comment mention scopes; docstrings and doc links are dropped |
| dmperl:64 | test_doc_mentions_perl.c:64 | doc_mentions_perl_tokens | perl | N/A(a) | asserts POD mention tokens; docstrings and doc links are dropped |
| es:585 | test_edge_structural.c:585 | es_inherits_crossfile_php_red | php | N/A(c) | asserts an INHERITS edge across files in the store; the extraction input (`bases` of the class) is in the `inherit_php` rows |
| par:5156 | test_parallel.c:5156 | parallel_php_vendor_types_never_bind_by_name_issue1186 | php | N/A(c) | runs the parallel pipeline over composer vendor fixtures and asserts the IMPORTS edges |
| par:5406 | test_parallel.c:5406 | parallel_php_external_row_replaces_only_its_exact_occurrence | php | N/A(b) | feeds an external PHP language-server row into the parallel resolve (`cbm_pxc_run_one_with_php_bindings`) |
| ei:1334 | test_edge_imports.c:1334 | ei_php_basic_use | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1345 | test_edge_imports.c:1345 | ei_php_aliased_use | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1356 | test_edge_imports.c:1356 | ei_php_grouped_use | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1370 | test_edge_imports.c:1370 | ei_php_function_use | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1381 | test_edge_imports.c:1381 | ei_php_const_use | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1391 | test_edge_imports.c:1391 | ei_php_multiple_use_statements | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1403 | test_edge_imports.c:1403 | ei_php_interface_use | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1532 | test_edge_imports.c:1532 | ei_php_psr4_class_per_file_issue1186 | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1554 | test_edge_imports.c:1554 | ei_php_psr4_nested_subnamespace_issue1186 | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1578 | test_edge_imports.c:1578 | ei_php_psr4_multiple_roots_longest_prefix_issue1186 | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1608 | test_edge_imports.c:1608 | ei_php_psr4_use_function_not_class_mapped_issue1186 | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1631 | test_edge_imports.c:1631 | ei_php_psr4_missing_class_file_unresolved_issue1186 | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1659 | test_edge_imports.c:1659 | ei_php_vendor_use_same_name_no_edge_issue1186 | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1683 | test_edge_imports.c:1683 | ei_php_vendor_use_cross_language_no_edge_issue1186 | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1704 | test_edge_imports.c:1704 | ei_php_undeclared_namespace_no_composer_no_edge_issue1186 | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1721 | test_edge_imports.c:1721 | ei_php_declared_namespace_per_class_file_issue1186 | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1740 | test_edge_imports.c:1740 | ei_php_vendor_use_empty_namespace_map_issue1186 | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1756 | test_edge_imports.c:1756 | ei_php_global_use_keeps_php_candidate_issue1186 | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1840 | test_edge_imports.c:1840 | ei_php_null_namespace_map_keeps_php_candidate_issue1186 | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1848 | test_edge_imports.c:1848 | ei_php_require_path_keeps_generic_resolution_issue1186 | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:1956 | test_edge_imports.c:1956 | ei_php_vendor_types_never_bind_by_name_issue1186 | php | N/A(c) | indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows |
| ei:2033 | test_edge_imports.c:2033 | ei_php_binding_snapshot_requires_current_complete_evidence | php | N/A(b) | asserts the PHP binding snapshot that the PHP language server (`php_lsp.c`) builds |
| ei:2124 | test_edge_imports.c:2124 | ei_php_binding_snapshot_groups_kinds_and_invalidates_failed_rebuild | php | N/A(b) | asserts the PHP binding snapshot that the PHP language server (`php_lsp.c`) builds |
| ei:2235 | test_edge_imports.c:2235 | ei_php_psr4_missing_class_leaves_type_evidence_unknown | php | N/A(b) | asserts the PHP binding snapshot that the PHP language server (`php_lsp.c`) builds |

## Wave 1 consolidation

The batches B1 to B5 added hooks in parallel. The wave 1 consolidation gives each upstream behaviour one `LangHooks` field and one core call site. The top of `src/spec.rs` lists the shared hooks. A wave 2 batch (B6 to B10) reuses them before it adds a field.

| Former fields | Current field | Rule |
|---|---|---|
| B5 `func_name`, B2 `b2_func_name`, B3 `b3_func_name`, B4 `b4_func_name` | `func_name` | Replaces the generic name (`cbm_resolve_func_name`, extract_defs.c:737). A branch after the generic name calls `defs::func_name_node` first. |
| B3 and B4 name fallbacks at the member site | `method_name` | `resolve_method_name` tail (extract_defs.c:8613), after the generic name. |
| B5 `class_name`, B2 `b2_class_name`, B3 `b3_class_name`, B4 `b4_class_name` | `class_name(node, site)` | After the `name` field. A row without a scope branch answers only `ClassNameSite::Def`. |
| B2 `b2_class_label`, B3 `b3_class_label`, B4 `class_label` | `class_label(ctx, node, label)` | `emit_class_def` (extract_defs.c:8189). |
| B3 `b3_class_fields`, B4 `class_fields` | none (core default) | `defs::extract_class_fields` and `defs::fence_fields_named_like_methods` run for every row (extract_defs.c:8272). |
| B2 `decorator_wrapper`, B3 `b3_decorator_wrapper` | `decorator_wrapper` | `find_jvm_modifiers`, at most 16 wrappers (`MAX_ATTR_WRAPPERS`). |
| B5 `call_skip`, B4 `not_call` | `call_skip` | Checked once in `calls::handle_calls`. |
| B4 `callee_first` | `callee_first` | `extract_callee_name` language-first branch (extract_calls.c:2234). |
| B1 `func_scope_qn`, B5 `func_qn`, B4 `scope_func_qn` | `func_qn` | `ControlFlow`: `Break(qn)` decides the scope. |
| B1 `class_scope_qn`, B4 `scope_class_name` | `class_qn` | Same rule. `unified::scope_qn` is the generic tail. |
| B2 and B4 `module_is_dir` | `module_is_dir` | `ExtractCtx::fqn` and `helpers::fqn_compute_lang`. |
| `usage_site`, B2 `usage_site_in` | `usage_site(node, ancestors)` | Reads the ancestor chain of the unified walk (fixes B4-1). |
| B4 `virtual_newline` | none (core default) | `parse_source` (cbm.c:539) for every parse. |
| B3 `b3_class_body`, `b3_member`, `b3_call_reference`, `b3_skip_source` | `class_body_node`, `member`, `call_reference`, `skip_source` | Batch B3 only. |

Core defaults that every row takes when the field is empty or `None` (upstream applies them to every language):

- `keywords`: `helpers::GENERIC_KEYWORDS` (helpers.c:146), through `LangHooks::keyword_table`.
- `import`: `imports::parse_spec_imports` (extract_imports.c:3995).
- `vars`: `defs::default_vars` (extract_defs.c:10379).

The per-row opt-out `no_module_variables` stays, because upstream gates the module-parent table per language (helpers.c:1556).

Shared helpers moved to the core: `helpers::{GENERIC_KEYWORDS, find_child_by_kind, find_first_descendant_of, find_descendant_by_kind}`, the module `imports` (`strip_quotes`, `push_import`, `push_import_as`, `try_generic_path_fields`, `generic_import_from_text`, `generic_import`, `parse_generic_imports`, `parse_spec_imports`), `defs::{default_vars, c_declarator_name, extract_class_fields, fence_fields_named_like_methods}`, and `usages::{is_direct_argument_value, paren_wrapped_direct_argument}`. `lang/b3_common.rs` is deleted. `b2_common`, `b4_common`, `b5_common`, and `c_family` keep only batch-specific code.

`Def.parent`: Fields and B2 class Variables carry the class QN (upstream `parent_class`). `graph::build` reads `parent` for Methods only, because design D2 gives a Class DEFINES edge only to a Method. Every other def gets DEFINES from the Module. Python class-body Variables keep no `parent`; that is data only and changes no edge.


## Batch B8

Batch B8 ports the per-language special cases of HTML, CSS, SCSS, Vue, Svelte, Astro, Blade, Liquid, Markdown, reStructuredText, BibTeX, Typst, XML, Mermaid, VimScript, PO, Regex, and JSDoc. Upstream is `d4980ad7570b`. The language modules are `src/lang/<language>.rs`. The helpers that several of them share are in `src/lang/b8_common.rs`. The embedded-language walker is `src/embedded.rs`.

Tests:

- `tests/parity_b8.rs` ports the upstream test cases (inventory below). Run `cargo test -p gg-extract --test parity_b8`.
- `tests/parity_b8_branches.rs` has one test for each special case that no upstream test pins.
- `tests/linked_rows.rs` keeps no Batch B8 pair in `PENDING`. A heading is a `Section` def, and the class check counts the kind `Section` (`add-rationale-and-section-nodes` D2).

### Design: the embedded-language walker

Owner: `src/embedded.rs`. It ports `parse_embedded_imports` and its helpers (extract_imports.c:2174-2410). Before B8 the `embedded` data of the rows had no reader.

Seam: a host row calls `embedded::parse_embedded_imports` from its `import` hook. Vue, Svelte, and Astro use it as the whole hook. HTML calls it first, then walks the `src` and `href` attributes (`parse_html_imports`, extract_imports.c:3070). CFML (batch B10) can use the same call for `cfscript`.

Data flow:

1. The walker searches the host tree for the script node types of `LangSpec::embedded`. It keeps at most 16 blocks for each spec and does not search inside a script node.
2. For a markup host (`vue`, `svelte`, `html`, `astro`), the attributes of the script tag decide the block. `src=` rules the block out. `lang=` selects `javascript` or `typescript`. A `type=` that is not empty, `module`, `text/javascript`, or `application/javascript` rules the block out. A block with no attribute keeps the language of the spec row (Astro frontmatter).
3. The walker parses the whole source again with the grammar of the embedded row and one included range (the content node). Byte and point positions stay those of the host file.
4. A sub-context runs the definitions pass without the Module def (`defs::extract_definitions_without_module`), the import hook of the embedded row, and the unified walk. The sub-context takes the facts of the host and gives them back. So the facts of a block join the facts of the host in upstream order.

Discarded alternative: parse the block text alone and shift the positions. The included range keeps the positions without any shift, as upstream does.

The only core edits are the split of `defs::extract_definitions` (the Module def, then `extract_definitions_without_module`) and the `mod embedded;` line in `lib.rs`. Both change no behaviour for other languages.

### New `LangHooks` fields

None. B8 uses `import`, `callee`, `func_name`, `vars`, `def`, `call_skip`, `resolvable_builtins`, and `no_module_variables`.

### Special cases by language

`ported` means a hook with a citation in the module. `core` means the generic path already gives the upstream result. `N/A` gives the reason letter of design D4.

| Language | Upstream branch | State |
|---|---|---|
| CSS | extract_imports.c:3846, 3028 (`parse_css_imports`) | ported |
| CSS | extract_calls.c:1548, 896 (`extract_css_callee`) | ported (`callee`) |
| CSS | extract_calls.c:4323 (`var` keeps the call role) | ported (`resolvable_builtins`: only `var` of the generic keywords is a CSS function) |
| CSS | helpers.c:1598 (module-parent table) | core: no variable node types |
| CSS | extract_calls.c:4159, 4242 (callee expression and leaf) | N/A(a): call site data |
| CSS | extract_usages.c:130 | N/A(a): value usages |
| SCSS | extract_defs.c:1013 (`mixin_statement`, `function_statement` name) | ported (`func_name`) |
| SCSS | extract_defs.c:10179, 10316, 10119 (`extract_scss_var`) | ported (`vars`) |
| SCSS | extract_imports.c:3847, 3028 | ported |
| SCSS | extract_calls.c:1544, 1060 (`extract_scss_callee`) | ported (`callee`) |
| SCSS | helpers.c:1599 (module-parent table) | core: the root is the module parent |
| SCSS | extract_unified.c:2206 (`@include` is no import context) | N/A(a): value usages |
| SCSS | extract_usages.c:134, 870 | N/A(a): value usages |
| HTML | extract_imports.c:3981, 3070, 3050 (`parse_html_imports`) | ported (`import`) |
| HTML | extract_imports.c:2330 (`markup_script_host`) | ported (`embedded.rs`) |
| HTML | helpers.c:1596 (module-parent table) | core: no variable node types |
| Vue, Svelte, Astro | extract_imports.c:2330, 3984-3986 | ported (`import`, `embedded.rs`) |
| Markdown | extract_defs.c:7558, 7459 (`Section` for a heading) | ported (`def`) |
| Markdown | helpers.c:1610 (module-parent table) | core: no variable node types |
| XML | extract_defs.c:7556, 7392 (`element` name) | ported (`def`) |
| XML | helpers.c:1609 (module-parent table) | core: no variable node types |
| Typst | extract_defs.c:1039 (`let` function name) | ported (`func_name`) |
| Typst | extract_calls.c:754, 678 (`typst_call_is_let_pattern`) | ported (`call_skip`) |
| Typst | extract_calls.c:1535, 1254 (`extract_typst_callee`) | ported (`callee`) |
| Typst | extract_usages.c:175, 475 | N/A(a): value usages |
| VimScript | extract_defs.c:377, 351 (`resolve_vimscript_func_name`) | ported (`func_name`) |
| VimScript | extract_usages.c:86, 91, 155, 2231 | N/A(a): value usages and parameter binding |

Rows with no `CBM_LANG_<X>` branch: Blade, Liquid, reStructuredText, BibTeX, Mermaid, PO, Regex, and JSDoc. They use the generic paths and yield the Module def only. `tests/parity_b8_branches.rs` pins this.

`no_module_variables`: Typst and VimScript have no module-parent table (helpers.c:1556), so both rows set the flag. The flag changes nothing for Typst today, because its `let` nodes sit under a `code` wrapper that the root-children loop does not unwrap. It keeps the row equal to upstream.

### Records and divergences

- Doc passes: the doc-link and doc-mention extraction (`doclink*.c`, `doc_adr.c`, `doc_adoc.c`) is out of port scope (design D4). It gives RST its `Section` defs, and Markdown its links. `diagram.c` gives Mermaid its `Diagram` and `DiagramElement` defs. Design D4 drops those labels from the graph. The cases that assert only these facts are N/A(a) in the inventory.
- Markdown and RST `Section` defs come from `sections::outline` (`add-rationale-and-section-nodes` D2). `kind_for_label` maps the label to the kind `Section`. The QN is the heading path, not the flat upstream QN.
- Markdown section bodies (`extract_markdown_section_body`, the #518 docstring) are a dropped field (design D4).
- Blade and JSDoc have no extension. Upstream selects Blade by the compound extension `.blade.php` (language.c:1047) and JSDoc by embedding. The registry reads the last extension only. No path selects the two rows. The parity cases call the plugin by name. Compound-extension routing belongs to the discover layer, which is not ported (`lang:605`).
- Typst imports: the generic import parser reads the root children of kind `import` or `include`. The Typst grammar wraps them in `code`, so upstream and the port yield no Typst import.
- SCSS `@include foo("a")` yields the import `a`: `include_statement` is in the import types, and `css_push_import_from_stmt` takes the first string (extract_imports.c:3041).
- CSS `@import url(x.css)` has no string and yields no import (extract_imports.c:3000).
- Attribute names of an HTML tag are case-sensitive for the `src` and `href` imports (`html_extract_tag_src`, extract_imports.c:3050) and case-insensitive for the script attribute rules (`ascii_trimmed_equals`, extract_imports.c:2223). The port keeps both.
- The row versions of the ten rows with a hook are 2 (design D3).

### Parity inventory

Count: 143. The id is `<file>:<line>` of the upstream `TEST`, or `<file>:<language>` for a table row. The prefixes are `ext` (`test_extraction.c`), `pc` (`test_parse_coverage.c`), `gi` (`test_grammar_imports.c`), `gr` (`test_grammar_regression.c`), `gl` (`test_grammar_labels.c`), `gpc`, `gpe`, `gpg` (`test_grammar_probe_*.c`), `lc` (`test_lang_contract.c`), `es` (`test_edge_structural.c`), `lang` (`test_language.c`), `dg` (`test_diagrams.c`), `dl` (doc-link tests), and `uc` (`test_userconfig.c`). For an N/A row, the note is the justification.

| Id | Test | Language | Disposition | Note |
|---|---|---|---|---|
| ext:2783 | html_elements | HTML | ported |  |
| ext:2967 | css_rules | CSS | ported |  |
| ext:2980 | scss_rules | SCSS | ported |  |
| ext:3058 | svelte_component | Svelte | ported |  |
| ext:3070 | vue_component | Vue | ported |  |
| ext:3097 | vimscript_function | VimScript | ported |  |
| ext:3661 | vimscript_function_extraction | VimScript | ported |  |
| ext:3679 | vimscript_function_without_bang | VimScript | ported |  |
| ext:4170 | svelte_imports_basic | Svelte | ported |  |
| ext:4190 | svelte_imports_no_script | Svelte | ported |  |
| ext:4202 | vue_imports_basic | Vue | ported |  |
| ext:4220 | vue_embedded_structure_issue1410 | Vue | ported |  |
| ext:4263 | vue_embedded_structure_negative_controls_issue1410 | Vue | ported |  |
| ext:4286#hosts | embedded_structure_sibling_hosts_issue1807 | Svelte, HTML, Astro | ported | TypeScript control omitted: ported in B3 (ext:4286) |
| ext:4325 | embedded_structure_inert_blocks_issue1807 | Vue, Svelte, HTML, Astro | ported |  |
| ext:4369 | svelte_embedded_structure_both_blocks_issue1807 | Svelte | ported |  |
| ext:4414 | html_embedded_structure_issue1807 | HTML | ported |  |
| ext:4454 | astro_embedded_structure_issue1807 | Astro | ported |  |
| ext:4487 | html_imports_basic | HTML | ported |  |
| ext:4702 | xml_basic_element | XML | ported |  |
| ext:4716 | xml_self_closing_tag | XML | ported |  |
| ext:4727 | xml_empty_document | XML | ported |  |
| ext:4736 | xml_multiple_children | XML | ported |  |
| ext:4749 | markdown_atx_headings | Markdown | ported |  |
| ext:4760 | markdown_setext_headings | Markdown | ported |  |
| ext:4770 | markdown_heading_content | Markdown | ported |  |
| ext:4783 | markdown_no_headings | Markdown | ported |  |
| ext:11212 | markdown_section_body_becomes_docstring_issue518 | Markdown | N/A(a) | asserts only `d->docstring` (`ASSERT_NOT_NULL(strstr(d->docstring, "bootstrap script"))`); docstrings are dropped (design D4 table) |
| ext:11231 | markdown_section_body_stops_at_next_heading_issue518 | Markdown | N/A(a) | asserts only `alpha->docstring` and `beta->docstring` bodies (`ASSERT_NULL(strstr(alpha->docstring, "betatext"))`); docstrings are dropped (design D4 table) |
| ext:11255 | markdown_section_body_heading_only_has_no_docstring_issue518 | Markdown | N/A(a) | asserts only `ASSERT_NULL(d->docstring)` of a heading-only section; docstrings are dropped (design D4 table) |
| ext:11268 | markdown_section_body_capped_utf8_safe_issue518 | Markdown | N/A(a) | asserts only the length and UTF-8 validity of `d->docstring` (`ASSERT_LTE((int)n, 500)`); docstrings are dropped (design D4 table) |
| pc:1653 | markdown_unterminated_last_line_is_clean_issue2078 | Markdown | ported |  |
| pc:1679 | markdown_terminated_last_line_controls_unchanged_issue2078 | Markdown | ported |  |
| pc:1837 | virtual_newline_adds_no_phantom_line_or_text_issue2078 | Markdown | ported | `parse_unusable` omitted |
| pc:1865 | empty_and_newline_only_files_unchanged_issue2078 | Markdown | ported | Python and C rows ported by B1 and the base suite; `parse_unusable` omitted |
| gi:css | grammar_imports_extracted#css | CSS | ported |  |
| gi:astro | grammar_imports_extracted#astro | Astro | ported |  |
| gi:html | grammar_imports_extracted#html | HTML | ported |  |
| gi:scss | grammar_imports_extracted#scss | SCSS | ported |  |
| gi:svelte | grammar_imports_extracted#svelte | Svelte | ported |  |
| gi:vue | grammar_imports_extracted#vue | Vue | ported |  |
| gr:vimscript | grammar_regression_all#vimscript | VimScript | ported |  |
| gr:jsdoc | grammar_regression_all#jsdoc | JSDoc | ported |  |
| gr:xml | grammar_regression_all#xml | XML | ported |  |
| gr:html | grammar_regression_all#html | HTML | ported |  |
| gr:css | grammar_regression_all#css | CSS | ported |  |
| gr:scss | grammar_regression_all#scss | SCSS | ported |  |
| gr:markdown | grammar_regression_all#markdown | Markdown | ported |  |
| gr:rst | grammar_regression_all#rst | reStructuredText | ported |  |
| gr:bibtex | grammar_regression_all#bibtex | BibTeX | ported |  |
| gr:po | grammar_regression_all#po | PO | ported |  |
| gr:regex | grammar_regression_all#regex | Regex | ported |  |
| gr:liquid | grammar_regression_all#liquid | Liquid | ported |  |
| gr:blade | grammar_regression_all#blade | Blade | ported | the plugin is called by name: no path selects Blade |
| gr:vue | grammar_regression_all#vue | Vue | ported |  |
| gr:svelte | grammar_regression_all#svelte | Svelte | ported |  |
| gr:astro | grammar_regression_all#astro | Astro | ported |  |
| gr:typst | grammar_regression_all#typst | Typst | ported |  |
| gr:mermaid | grammar_regression_all#mermaid | Mermaid | ported |  |
| gl:vimscript | grammar_label_goldens#vimscript | VimScript | ported |  |
| gl:jsdoc | grammar_label_goldens#jsdoc | JSDoc | ported | the plugin is called by name: no path selects JSDoc |
| gl:xml | grammar_label_goldens#xml | XML | ported |  |
| gl:html | grammar_label_goldens#html | HTML | ported |  |
| gl:css | grammar_label_goldens#css | CSS | ported |  |
| gl:scss | grammar_label_goldens#scss | SCSS | ported |  |
| gl:markdown | grammar_label_goldens#markdown | Markdown | ported |  |
| gl:rst | grammar_label_goldens#rst | reStructuredText | N/A(a) | golden `Module:1,Section:1`: the Section is minted by the doc-link pass (`cbm_doclinks_extract`, doclink_rst.c), which is out of scope (design D4) |
| gl:bibtex | grammar_label_goldens#bibtex | BibTeX | ported |  |
| gl:po | grammar_label_goldens#po | PO | ported |  |
| gl:regex | grammar_label_goldens#regex | Regex | ported |  |
| gl:liquid | grammar_label_goldens#liquid | Liquid | ported |  |
| gl:blade | grammar_label_goldens#blade | Blade | ported | the plugin is called by name: no path selects Blade |
| gl:vue | grammar_label_goldens#vue | Vue | ported |  |
| gl:svelte | grammar_label_goldens#svelte | Svelte | ported |  |
| gl:astro | grammar_label_goldens#astro | Astro | ported |  |
| gl:typst | grammar_label_goldens#typst | Typst | ported |  |
| gl:mermaid | grammar_label_goldens#mermaid | Mermaid | N/A(a) | golden `Diagram:1,DiagramElement:2,Module:1`: the diagram defs come from `diagram.c`, a dropped pass whose labels `graph::build` drops (design D4) |
| gpc:763 | vimscript_function_bang_nodes | VimScript | ported |  |
| gpc:787 | vimscript_function_no_bang | VimScript | ported |  |
| gpc:803 | vimscript_autoload_function | VimScript | ported |  |
| gpg:199 | probe_html_minimal_page | HTML | ported |  |
| gpg:212 | probe_html_script_imports | HTML | ported | IMPORTS edge omitted (c); the import facts are asserted |
| gpg:226 | probe_html_no_structural_nodes | HTML | ported |  |
| gpg:245 | probe_xml_element_nodes | XML | ported |  |
| gpg:259 | probe_xml_multiple_elements | XML | ported |  |
| gpg:272 | probe_xml_no_crash | XML | ported |  |
| gpg:288 | probe_css_module_only | CSS | ported |  |
| gpg:305 | probe_css_at_import | CSS | ported | IMPORTS edge omitted (c); the import fact is asserted |
| gpg:325 | probe_scss_variable_node | SCSS | ported |  |
| gpg:342 | probe_scss_at_use_imports | SCSS | ported | IMPORTS edge omitted (c); the import fact is asserted |
| gpg:361 | probe_markdown_section_node | Markdown | ported |  |
| gpg:378 | probe_markdown_multi_heading | Markdown | ported |  |
| gpg:390 | probe_markdown_no_class_variable | Markdown | ported |  |
| gpg:408 | probe_rst_sections | reStructuredText | N/A(a) | asserts `m.sections == 2`: the RST Sections come from the doc-link pass (doclink_rst.c), which is out of scope (design D4) |
| gpg:426 | probe_rst_no_crash | reStructuredText | ported |  |
| gpg:866 | probe_po_module_only | PO | ported |  |
| gpg:892 | probe_regex_module_only | Regex | ported |  |
| gpg:940 | probe_bibtex_module_only | BibTeX | ported |  |
| gpe:871 | probe_vue_no_crash | Vue | ported | pipeline node total omitted (c); the Module def and the script import are asserted |
| gpe:888 | probe_vue_script_imports | Vue | ported | pipeline node total omitted (c); the import facts are asserted |
| gpe:912 | probe_vue_cross_component_import | Vue | ported | IMPORTS edge between two files omitted (c); the import fact is asserted |
| gpe:942 | probe_svelte_no_crash | Svelte | ported | pipeline node total omitted (c) |
| gpe:956 | probe_svelte_script_imports | Svelte | ported | pipeline node total omitted (c); the import facts are asserted |
| gpe:974 | probe_svelte_cross_component_import | Svelte | ported | IMPORTS edge between two files omitted (c); the import fact is asserted |
| gpe:1004 | probe_astro_no_crash | Astro | ported | pipeline node total omitted (c) |
| gpe:1019 | probe_astro_frontmatter_imports | Astro | ported | pipeline node total omitted (c); the import facts are asserted |
| gpe:1037 | probe_astro_cross_component_import | Astro | ported | IMPORTS edge between two files omitted (c); the import fact is asserted |
| gpe:1068 | probe_blade_no_crash | Blade | ported | pipeline node total omitted (c); the plugin is called by name |
| gpe:1082 | probe_blade_include_no_imports_edge | Blade | ported | the IMPORTS edge count is the import fact count; the plugin is called by name |
| gpe:1102 | probe_blade_directives_no_crash | Blade | ported | pipeline node total omitted (c); the plugin is called by name |
| gpe:1129 | probe_liquid_no_crash | Liquid | ported | pipeline node total omitted (c) |
| gpe:1143 | probe_liquid_loop_and_filters | Liquid | ported | pipeline node total omitted (c) |
| gpe:1158 | probe_liquid_render_no_imports_edge | Liquid | ported | the IMPORTS edge count is the import fact count |
| gpe:1319 | probe_mermaid_flowchart_no_crash | Mermaid | ported | pipeline node total omitted (c) |
| gpe:1332 | probe_mermaid_sequence_no_crash | Mermaid | ported | pipeline node total omitted (c) |
| gpe:1346 | probe_mermaid_er_diagram_no_crash | Mermaid | ported | pipeline node total omitted (c) |
| gpe:1375 | probe_jsdoc_params_no_crash | JSDoc | ported | pipeline node total omitted (c); the plugin is called by name |
| gpe:1389 | probe_jsdoc_module_typedef_no_crash | JSDoc | ported | pipeline node total omitted (c); the plugin is called by name |
| gpe:1414 | probe_jsdoc_no_function_or_type_nodes | JSDoc | ported | the plugin is called by name |
| lc:985 | contract_calls_breadth#vimscript | VimScript | ported | the CALLS edge is the call fact of `Run` to `Helper` (c) |
| es:412 | es_calls_vue_embedded_issue1410 | Vue | ported | the CALLS edge is the call fact of `caller` to `callee` (c) |
| es:425 | es_calls_svelte_embedded_issue1807 | Svelte | ported | the CALLS edge is the call fact of `caller` to `callee` (c) |
| lang:245 | lang_ext_vim | VimScript | ported |  |
| lang:353 | lang_ext_html | HTML | ported |  |
| lang:361 | lang_ext_css | CSS | ported |  |
| lang:365 | lang_ext_scss | SCSS | ported |  |
| lang:409 | lang_ext_xml | XML | ported |  |
| lang:455 | lang_ext_markdown | Markdown | ported |  |
| lang:483 | lang_ext_vue | Vue | ported |  |
| lang:487 | lang_ext_svelte | Svelte | ported |  |
| lang:597 | lang_fn_vimrc | VimScript | ported |  |
| lang:605 | lang_fn_blade_php_compound_issue258 | Blade | ported |  |
| lang:885 | lang_ext_typst | Typst | ported |  |
| lang:1065 | lang_ext_astro | Astro | ported |  |
| lang:1081 | lang_ext_liquid | Liquid | ported |  |
| lang:1150 | lang_ext_bibtex | BibTeX | ported |  |
| lang:1273 | lang_ext_rst | reStructuredText | ported |  |
| lang:1283 | lang_ext_mermaid | Mermaid | ported |  |
| lang:1294 | lang_ext_po | PO | ported |  |
| lang:1402 | lang_classify_matches_every_content_rule#xml | XML | N/A(c) | tests `cbm_language_classify` on file content (`s.xml` with `Export generator="IRIS"` gives `CBM_LANG_OBJECTSCRIPT_EXPORT`); content disambiguation is not ported (PORTING.md, LangSpec rows) |
| dg:99 | test_diagrams.c (Mermaid and fenced diagrams) | Markdown, Mermaid, RST | N/A(a) | asserts only `Diagram` and `DiagramElement` defs and arrows of `diagram.c`; the diagram pass and its labels are dropped (design D4) |
| dl:98 | test_doc_links_md.c, test_doc_links_rst.c, test_doc_mentions.c | Markdown, RST, XML | N/A(a) | assert only doc-link and doc-mention facts of `doclink_*.c`; the doc-link pass is out of port scope (design D4, brief) |
| uc:94 | test_userconfig.c (.twig maps to HTML) | HTML | N/A(c) | tests the user language config file (`cbm_userconfig_lookup(cfg, ".twig")`); an environment seam, not ported |

## Batch B9

Batch B9 ports the per-language special cases of JSON, JSON5, Jsonnet, YAML, TOML, INI, Properties, CSV, Requirements, RON, KDL, DotEnv, Diff, gitattributes, gitignore, SSH config, Hyprlang, Protobuf, Thrift, Cap'n Proto, GraphQL, Prisma, Smithy, Pkl, and WIT. Upstream is `d4980ad7570b`. The language modules are `src/lang/<language>.rs`. The helpers that several of them share are in `src/lang/b9_common.rs`.

Tests:

- `tests/parity_b9.rs` ports the upstream test cases (inventory below). Run `cargo test -p gg-extract --test parity_b9`.
- `tests/parity_b9_branches.rs` has one test for each special case that no upstream test pins.
- `tests/linked_rows.rs` has no B9 pair in `PENDING` any more. Every B9 row with function or class types yields a def of that kind for its fixture.

### Design

Owner: each language module owns its hooks. The core gets no new hook field and no new call site. The hooks of the wave 1 consolidation carry every branch:

| Upstream branch | Hook |
|---|---|
| `cbm_resolve_func_name` language names (extract_defs.c:1025, 1147, 1155, 1228); `func_name_node` `rpc_name` (extract_defs.c:241) | `func_name` (generic name first), `method_name` (Protobuf) |
| `extract_class_def` name fallbacks (extract_defs.c:7900, 7912, 7968, 7985, 7988) | `class_name`, answered for `ClassNameSite::Def` only: `compute_class_qn` has no branch for these languages, so a nested class does not extend the scope |
| `find_class_body` (extract_defs.c:8498, 8507) | `class_body_node` |
| `extract_class_fields` with `extract_schema_field` (extract_defs.c:10999) | `members` (`b9_common::schema_members`) |
| `extract_config_class_def` (extract_defs.c:7551, 7554) | `def` (`b9_common::config_class_def`) |
| `walk_defs` WIT guard (extract_defs.c:12572) | `def` |
| `extract_vars_config`, `extract_var_names` (extract_defs.c:10137-10154, 10350) | `vars` |
| `extract_variables` config walk (extract_defs.c:10641-10655, `walk_variables_iter` 10700) | `defs_done` runs the walk; `no_module_variables` stops the generic loop |
| No module-parent table (helpers.c:1556): Jsonnet, Pkl, Thrift, Cap'n Proto | `no_module_variables` |
| `extract_jsonnet_callee` (extract_calls.c:1142, 1527) | `callee` |
| `extract_pkl_callee` (extract_calls.c:1203, 2228) | `callee_first` and `call_skip`, one resolver |
| `parse_*_imports` (extract_imports.c:3296-3375, 3676-3739) | `import` |

The variable walk of the config languages runs in `defs_done`, between the definitions walk and the point where `extract_variables` would run, so the order of the defs equals upstream's. The alternative was a new hook field with a call site in `defs::extract_variables`. `defs_done` and `no_module_variables` already model the order, so the batch adds no core line.

`src/lang/b9.rs` includes `src/lang/b4_common.rs` by `#[path]` for `walk_all` and `push_string_descendant_import`. These two are upstream import helpers (extract_imports.c:3120). A later consolidation moves them to the `imports` module, and then the include and the `clippy::duplicate_mod` allow in `b9.rs` go away.

### Special cases by language

`ported` means a hook with a citation in the module. `N/A` gives the reason letter of design D4.

| Language | Upstream branch | State |
|---|---|---|
| JSON | extract_defs.c:10151, 10311, 10655 (`extract_json_var`, `walk_variables_iter`); helpers.c:1607 (module parents) | ported |
| JSON | extract_defs.c:10581 (top-level `description` on the Module) | N/A(a): docstring |
| JSON | extract_unified.c:2070 (infra-binding scan) | N/A(a): infra bindings |
| YAML | extract_defs.c:10137, 10309 (key variables); 10641 (Helm `values.yaml`); 10649 (Kubernetes object); 10654 (walk); helpers.c:1668 (module parents) | ported |
| YAML | extract_defs.c:10576 (`description` on the Module); extract_unified.c:2046, 2070 (leaf string references, infra bindings); doclink.c:182 (document-link scan) | N/A(a): docstring, string references, infra bindings, document links |
| TOML | extract_defs.c:7551 (table classes); 10144, 10310 (key variables); 10654 (walk); helpers.c:1603 (module parents) | ported |
| INI | extract_defs.c:7554 (section classes); 10154, 10312 (`extract_ini_vars`); 10655 (walk); helpers.c:1608 (module parents) | ported |
| Properties | extract_defs.c:10350 (`key` variables); helpers.c:1634 (module parent `file`) | ported |
| Jsonnet | extract_defs.c:1025 (function bind); extract_calls.c:1527 (callee); extract_imports.c:3925 | ported |
| Jsonnet | extract_usages.c:193, 484 (reference kind and binding table) | N/A(a): value usages |
| Pkl | extract_defs.c:1228, 7913; extract_calls.c:2228; extract_imports.c:3928 | ported |
| Pkl | extract_usages.c:501 (occurrence rule) | N/A(a): value usages |
| Thrift | extract_defs.c:1147, 7912; extract_imports.c:3934 | ported |
| Smithy | extract_defs.c:1147, 7912; extract_imports.c:3973 | ported |
| Cap'n Proto | extract_defs.c:1155, 7968; extract_imports.c:3937 | ported |
| Protobuf | extract_defs.c:7900 (class names); 241 (`rpc_name`, generic upstream path) | ported |
| GraphQL | extract_defs.c:7985, 8498, 10999 | ported |
| Prisma | extract_defs.c:7988, 8507, 11005 | ported |
| WIT | extract_defs.c:12572; extract_imports.c:3970 | ported |
| Hyprlang | extract_imports.c:3976 | ported |
| JSON5, CSV, Requirements, RON, KDL, DotEnv, Diff, gitattributes, gitignore, SSH config | no branch | generic path only |
| Kubernetes, Kustomize, OpenAPI | `extract_k8s.c`, `openapi.c`, content detection | skipped (design D4): the extractors emit Resource nodes, routes, doc links, and infra edges, all dropped fields |

Notes:

- The grep of `CBM_LANG_PROTOBUF` finds one branch. The `rpc_name` fallback is in the generic `func_name_node` (extract_defs.c:241), which only a Protobuf `rpc` reaches. The port puts it in the Protobuf hooks `func_name` and `method_name`. Without it the service functions are lost.
- A language with a module-parent table runs the generic variable loop only when the root is a module parent (helpers.c:1651). YAML, TOML, INI, JSON, and Properties have a table. The others with variable kinds (Jsonnet `local_bind`, Pkl, Thrift `const_definition`, Cap'n Proto `const`) have none, so they mint no module variable.
- `walk_variables_iter` reads the children of a node last to first, so the variables of one node come out in reverse source order. A YAML `block_mapping_pair` is no container: only the keys of the top-level mapping are variables.
- A TOML or INI class has the module-level QN of its name. The `qn_safe_segment` rule turns a run of blanks into one `-` (`[sec ond]` is `t.a.sec-ond`).
- Upstream quirks that stay: a Thrift `service_definition` is a Function whose `return_type` is its own name (the grammar labels the name `type`); a Pkl method in a class has no class in its QN; a Hyprlang `source` path keeps the blank after `=`.

### Parity bugs

No B9 case fails. The routing difference B9-1 is closed in wave 2: `Registry::for_path` matches a key with a `/` as a path suffix, so `.ssh/config` selects `sshconfig`. Upstream has no route by name for `gitignore` (discover consumes `.gitignore` as ignore rules), so the row stays unrouted.

- B9-1 (closed): `Registry::for_path` matched the whole base name and the extension. Upstream `FILENAME_TABLE` also matches the path suffix `.ssh/config` (language.c:756). The row `sshconfig` lists `.ssh/config`, which never matches. `ssh_config` and `sshd_config` match. A row with no extension entry (`gitignore`, upstream consumes `.gitignore` as ignore rules) has no route by path; the parity suite selects such a row by name.

### Upstream tests of the batch

Count: 164. The id is `<file>:<line>` of the upstream `TEST`, or `<file>:<language>` for a table row. The prefixes are `ext` (`test_extraction.c`), `gr` (`test_grammar_regression.c`), `gl` (`test_grammar_labels.c`), `gpe` and `gpg` (`test_grammar_probe_e.c` and `_g.c`), `gpf` (`test_grammar_probe_f.c`), `oa` (`test_openapi.c`), `pc` (`test_parse_coverage.c`), `so` (`test_stack_overflow.c`), `lc` (`test_lang_contract.c`), and `lang` (`test_language.c`). The `gr` and `gl` rows exist once for each of the 25 languages. For an N/A row, the note is the justification.

| Id | Test | Language | Disposition | Note |
|---|---|---|---|---|
| ext:563 | extract_helm_values_toplevel_issue338 | YAML | ported |  |
| ext:1808 | yaml_variables | YAML | ported |  |
| ext:2992 | toml_basic | TOML | ported |  |
| ext:3020 | json_object | JSON | ported |  |
| ext:3033 | protobuf_message | Protobuf | ported |  |
| ext:3046 | graphql_type | GraphQL | ported |  |
| ext:4512 | toml_basic_table_and_pair | TOML | ported |  |
| ext:4526 | toml_nested_table | TOML | ported |  |
| ext:4535 | toml_table_array_element | TOML | ported |  |
| ext:4546 | toml_dotted_key | TOML | ported |  |
| ext:4556 | toml_quoted_key | TOML | ported |  |
| ext:4565 | toml_empty_table | TOML | ported |  |
| ext:4576 | toml_comments_only | TOML | ported |  |
| ext:4587 | toml_boolean_and_integer_values | TOML | ported |  |
| ext:4599 | ini_basic_section_and_setting | INI | ported |  |
| ext:4610 | ini_multiple_sections | INI | ported |  |
| ext:4621 | ini_global_keys | INI | ported |  |
| ext:4631 | ini_comments | INI | ported |  |
| ext:4644 | json_basic_pair | JSON | ported |  |
| ext:4656 | json_nested_object | JSON | ported |  |
| ext:4666 | json_empty_object | JSON | ported |  |
| ext:4675 | json_boolean_null_values | JSON | ported |  |
| ext:4685 | json_package_json_deps | JSON | ported |  |
| ext:9019 | extract_variants_only_in_c_preprocessor_languages_c1 | JSON | ported | `variants` property omitted (a); the Python row belongs to another batch |
| ext:11309 | yaml_toplevel_description_promoted_to_module_issue519 | YAML | N/A(a) | asserts `mod->docstring` of the Module def (the top-level `description` promoted to prose); docstrings are dropped (design D4) |
| ext:11324 | yaml_block_scalar_description_promoted_issue519 | YAML | N/A(a) | asserts `mod->docstring` of the Module def (a block-scalar `description`); docstrings are dropped (design D4) |
| ext:11341 | yaml_summary_promoted_when_no_description_issue519 | YAML | N/A(a) | asserts `mod->docstring` of the Module def (the `summary` key); docstrings are dropped (design D4) |
| ext:11354 | json_toplevel_description_promoted_to_module_issue519 | JSON | N/A(a) | asserts `mod->docstring` of the Module def (a JSON `description`); docstrings are dropped (design D4) |
| ext:11371 | config_description_only_at_top_level_issue519 | YAML | N/A(a) | asserts that a nested `description` stays out of `mod->docstring`; docstrings are dropped (design D4) |
| gr:protobuf | grammar_regression_all protobuf | Protobuf | ported |  |
| gr:dotenv | grammar_regression_all dotenv | DotEnv | ported |  |
| gr:json | grammar_regression_all json | JSON | ported |  |
| gr:json5 | grammar_regression_all json5 | JSON5 | ported |  |
| gr:jsonnet | grammar_regression_all jsonnet | Jsonnet | ported |  |
| gr:yaml | grammar_regression_all yaml | YAML | ported |  |
| gr:toml | grammar_regression_all toml | TOML | ported |  |
| gr:ini | grammar_regression_all ini | INI | ported |  |
| gr:csv | grammar_regression_all csv | CSV | ported |  |
| gr:graphql | grammar_regression_all graphql | GraphQL | ported |  |
| gr:prisma | grammar_regression_all prisma | Prisma | ported |  |
| gr:thrift | grammar_regression_all thrift | Thrift | ported |  |
| gr:capnp | grammar_regression_all capnp | Cap'n Proto | ported |  |
| gr:smithy | grammar_regression_all smithy | Smithy | ported |  |
| gr:wit | grammar_regression_all wit | WIT | ported |  |
| gr:kdl | grammar_regression_all kdl | KDL | ported |  |
| gr:ron | grammar_regression_all ron | RON | ported |  |
| gr:pkl | grammar_regression_all pkl | Pkl | ported |  |
| gr:diff | grammar_regression_all diff | Diff | ported |  |
| gr:requirements | grammar_regression_all requirements | Requirements | ported |  |
| gr:properties | grammar_regression_all properties | Properties | ported |  |
| gr:gitignore | grammar_regression_all gitignore | gitignore | ported |  |
| gr:gitattributes | grammar_regression_all gitattributes | gitattributes | ported |  |
| gr:sshconfig | grammar_regression_all sshconfig | SSH config | ported |  |
| gr:hyprlang | grammar_regression_all hyprlang | Hyprlang | ported |  |
| gr:k8s | grammar_regression_all k8s | k8s | N/A(a) | the row is a content-detected YAML dialect whose extractor (`extract_k8s.c`) emits Resource nodes and infra edges; both are dropped, and the row has no grammar of its own (design D4) |
| gr:kustomize | grammar_regression_all kustomize | Kustomize | N/A(a) | the row is a content-detected YAML dialect whose extractor (`extract_k8s.c`) emits Resource nodes and infra edges; both are dropped, and the row has no grammar of its own (design D4) |
| gl:protobuf | grammar_label_goldens protobuf | Protobuf | ported |  |
| gl:dotenv | grammar_label_goldens dotenv | DotEnv | ported |  |
| gl:json | grammar_label_goldens json | JSON | ported |  |
| gl:json5 | grammar_label_goldens json5 | JSON5 | ported |  |
| gl:jsonnet | grammar_label_goldens jsonnet | Jsonnet | ported |  |
| gl:yaml | grammar_label_goldens yaml | YAML | ported |  |
| gl:toml | grammar_label_goldens toml | TOML | ported |  |
| gl:ini | grammar_label_goldens ini | INI | ported |  |
| gl:csv | grammar_label_goldens csv | CSV | ported |  |
| gl:graphql | grammar_label_goldens graphql | GraphQL | ported |  |
| gl:prisma | grammar_label_goldens prisma | Prisma | ported |  |
| gl:thrift | grammar_label_goldens thrift | Thrift | ported |  |
| gl:capnp | grammar_label_goldens capnp | Cap'n Proto | ported |  |
| gl:smithy | grammar_label_goldens smithy | Smithy | ported |  |
| gl:wit | grammar_label_goldens wit | WIT | ported |  |
| gl:kdl | grammar_label_goldens kdl | KDL | ported |  |
| gl:ron | grammar_label_goldens ron | RON | ported |  |
| gl:pkl | grammar_label_goldens pkl | Pkl | ported |  |
| gl:diff | grammar_label_goldens diff | Diff | ported |  |
| gl:requirements | grammar_label_goldens requirements | Requirements | ported |  |
| gl:properties | grammar_label_goldens properties | Properties | ported |  |
| gl:gitignore | grammar_label_goldens gitignore | gitignore | ported |  |
| gl:gitattributes | grammar_label_goldens gitattributes | gitattributes | ported |  |
| gl:sshconfig | grammar_label_goldens sshconfig | SSH config | ported |  |
| gl:hyprlang | grammar_label_goldens hyprlang | Hyprlang | ported |  |
| gl:k8s | grammar_label_goldens k8s | k8s | N/A(a) | the golden is `Module:1` of a content-detected YAML dialect; the row has no grammar of its own and its extractor emits dropped fields (design D4) |
| gl:kustomize | grammar_label_goldens kustomize | Kustomize | N/A(a) | the golden is `Module:1` of a content-detected YAML dialect; the row has no grammar of its own and its extractor emits dropped fields (design D4) |
| gpe:205 | probe_proto_message_node | Protobuf | ported |  |
| gpe:223 | probe_proto_service_node | Protobuf | ported |  |
| gpe:242 | probe_proto_enum_node | Protobuf | ported |  |
| gpe:266 | probe_proto_import_edge | Protobuf | ported | IMPORTS edge omitted (c); the import fact is asserted |
| gpe:300 | probe_thrift_service_function | Thrift | ported |  |
| gpe:319 | probe_thrift_struct_node | Thrift | ported |  |
| gpe:341 | probe_thrift_exception_node | Thrift | ported |  |
| gpe:365 | probe_thrift_include_edge | Thrift | ported | IMPORTS edge omitted (c); the import fact is asserted |
| gpe:399 | probe_capnp_struct_node | Cap'n Proto | ported |  |
| gpe:415 | probe_capnp_interface_node | Cap'n Proto | ported |  |
| gpe:432 | probe_capnp_enum_node | Cap'n Proto | ported |  |
| gpe:454 | probe_capnp_import_edge | Cap'n Proto | ported | IMPORTS edge omitted (c); the import fact is asserted |
| gpe:486 | probe_wit_record_enum_function | WIT | ported |  |
| gpe:502 | probe_wit_world_node | WIT | ported |  |
| gpe:521 | probe_wit_type_alias | WIT | ported |  |
| gpe:536 | probe_wit_variant_node | WIT | ported |  |
| gpe:553 | probe_wit_use_edge | WIT | ported | IMPORTS edge omitted (c); the import fact is asserted |
| gpe:583 | probe_smithy_structure_node | Smithy | ported |  |
| gpe:607 | probe_smithy_service_node | Smithy | ported |  |
| gpe:635 | probe_smithy_enum_node | Smithy | ported |  |
| gpe:657 | probe_smithy_use_edge | Smithy | ported | IMPORTS edge omitted (c); the import fact is asserted |
| gpe:689 | probe_prisma_model_node | Prisma | ported |  |
| gpe:712 | probe_prisma_multiple_models | Prisma | ported |  |
| gpe:734 | probe_prisma_enum_node | Prisma | ported |  |
| gpe:753 | probe_prisma_datasource_only | Prisma | ported |  |
| gpe:781 | probe_graphql_type_node | GraphQL | ported |  |
| gpe:795 | probe_graphql_multiple_types | GraphQL | ported |  |
| gpe:820 | probe_graphql_interface_node | GraphQL | ported |  |
| gpe:837 | probe_graphql_input_type | GraphQL | ported |  |
| gpg:442 | probe_json_variable_nodes | JSON | ported |  |
| gpg:455 | probe_json_more_variables | JSON | ported |  |
| gpg:479 | probe_json5_module_only | JSON5 | ported |  |
| gpg:500 | probe_yaml_variable_nodes | YAML | ported |  |
| gpg:511 | probe_yaml_three_keys | YAML | ported |  |
| gpg:529 | probe_toml_table_and_key | TOML | ported |  |
| gpg:543 | probe_toml_multiple_tables | TOML | ported |  |
| gpg:563 | probe_ini_section_and_key | INI | ported |  |
| gpg:577 | probe_ini_conf_extension | INI | ported |  |
| gpg:595 | probe_csv_module_only | CSV | ported |  |
| gpg:696 | probe_dotenv_module_only | DotEnv | ported | file routing of `.env` by `index_repository` omitted (c); the row and the Module def are asserted |
| gpg:713 | probe_dotenv_local_suffix | DotEnv | ported | file routing of `.env.local` by `index_repository` omitted (c); the row and the Module def are asserted |
| gpg:734 | probe_gitignore_module_only | gitignore | N/A(c) | asserts `m.modules == 0`: `index_repository` consumes `.gitignore` as ignore rules and never indexes it (discover policy); the extraction half is gr:gitignore and gl:gitignore |
| gpg:761 | probe_gitattributes_module_only | gitattributes | ported | file routing by `index_repository` omitted (c); the row and the Module def are asserted |
| gpg:785 | probe_properties_module_only | Properties | ported |  |
| gpg:809 | probe_requirements_module_only | Requirements | ported |  |
| gpg:821 | probe_requirements_depends_on_edge | Requirements | N/A(c) | asserts `m.depends >= 1`, DEPENDS_ON edges of the index pipeline; the grammar-only extractor emits no dependency fact (the test is RED upstream: no requirements edge resolver) |
| gpg:839 | probe_diff_module_only | Diff | ported |  |
| gpg:916 | probe_sshconfig_module_only | SSH config | ported |  |
| gpf:330 | probe_k8s_* and probe_kustomize_* (the k8s, Kustomize, and infra-scan tests of test_grammar_probe_f.c:330-3768) | k8s | N/A(a) | index Kubernetes, Kustomize, Flux, Terraform, and Ansible files through the pipeline and assert Resource nodes, INFRA_MAPS and DEPLOYS edges, routes, and MCP traces; those nodes are dropped fields and the extractors (`extract_k8s.c`, `pass_k8s.c`) are out of scope (design D4) |
| oa:75 | openapi_yaml | OpenAPI | N/A(a) | asserts Route nodes, their properties, and doc links of an OpenAPI document (`openapi.c`); routes and doc links are dropped fields (design D4) |
| oa:104 | openapi_json | OpenAPI | N/A(a) | asserts Route nodes and links of an OpenAPI JSON document and the OpenAPI row of `cbm_language_for_filename`; the row has no grammar and its nodes are dropped (design D4) |
| oa:197 | openapi_graph | OpenAPI | N/A(a) | asserts the MENTIONS edges and Route nodes of an indexed OpenAPI document; routes and doc links are dropped fields (design D4) |
| pc:451 | missing_final_newline_not_flagged_across_grammars_issue1610 (Hyprlang row) | Hyprlang | ported | the Tcl, Fish, and go.mod rows belong to batches B7 and B4 |
| so:288 | yaml_vars_exceed_256 | YAML | ported |  |
| lc:746 | contract_all_grammars_in_graph | all B9 rows | ported | the index pipeline and the store are omitted (c); the non-Module definitions of each fixture are asserted |
| lang:369 | lang_ext_yaml | YAML | ported |  |
| lang:373 | lang_ext_yaml2 | YAML | ported |  |
| lang:377 | lang_ext_toml | TOML | ported |  |
| lang:405 | lang_ext_json | JSON | ported |  |
| lang:471 | lang_ext_protobuf | Protobuf | ported |  |
| lang:475 | lang_ext_graphql | GraphQL | ported |  |
| lang:479 | lang_ext_gql | GraphQL | ported |  |
| lang:507 | lang_ext_ini | INI | ported |  |
| lang:511 | lang_ext_cfg | INI | ported |  |
| lang:515 | lang_ext_conf | INI | ported |  |
| lang:1093 | lang_ext_prisma | Prisma | ported |  |
| lang:1098 | lang_ext_hyprlang | Hyprlang | ported |  |
| lang:1103 | lang_ext_diff | Diff | ported |  |
| lang:1114 | lang_ext_kdl | KDL | ported |  |
| lang:1119 | lang_ext_json5 | JSON5 | ported |  |
| lang:1124 | lang_ext_jsonnet | Jsonnet | ported |  |
| lang:1130 | lang_ext_ron | RON | ported |  |
| lang:1135 | lang_ext_thrift | Thrift | ported |  |
| lang:1140 | lang_ext_capnp | Cap'n Proto | ported |  |
| lang:1145 | lang_ext_properties | Properties | ported |  |
| lang:1166 | lang_ext_csv | CSV | ported |  |
| lang:1310 | lang_ext_smithy | Smithy | ported |  |
| lang:1315 | lang_ext_wit | WIT | ported |  |
| lang:1325 | lang_ext_pkl | Pkl | ported |  |
| lang:1436 | language_classify table row package.json | JSON | N/A(c) | asserts that `package.json` yields no language (`IGNORED_JSON_FILES`, language.c:1679): discover policy of the file walk; giraph selects files in its tree domain and routes `package.json` to the JSON row |
| lang:1437 | language_classify table row data.json | JSON | ported |  |
## Batch B6

Batch B6 ports the per-language special cases of R, Julia, MATLAB, Wolfram, Magma, FORM, SQL, PL/SQL, COBOL, Fortran, Ada, Pascal, Move, Sway, Solidity, FunC, Cairo, and Mojo. Upstream is `d4980ad7570b`. The language modules are `src/lang/<language>.rs`. The helper that several of them share is `src/lang/b6_common.rs` (the two import walks). SQL has a second module, `src/lang/sql_values.rs`.

SQL, COBOL, and Fortran are heavy languages: the grammars are opt-in features. Their tests need `--features all-languages`.

Tests:

- `tests/parity_b6.rs` ports the upstream test cases (inventory below). Run `cargo test -p gg-extract --features all-languages --test parity_b6`.
- `tests/parity_b6_branches.rs` has one test for each special case that no upstream test pins.
- Six upstream SQL tests run as unit tests of the crate, because they need the crate-private `extract_with` or the scanner: four in `src/lang/sql.rs` and two in `src/lang/sql_values.rs`. Run `cargo test -p gg-extract --features all-languages --lib`. The inventory names each one.
- `tests/linked_rows.rs` keeps two pairs in `PENDING`. See "Pending pairs".

### New `LangHooks` fields

The wave 1 consolidation fields cover most branches. Three upstream branches need a new field. Each field has one core call site.

| Field | Upstream | Core call site |
|---|---|---|
| `call_skip_in(node, ancestors)` | `julia_call_is_definition_head` (extract_calls.c:665, 750) | `calls::handle_calls` (calls.rs:150), after `call_skip`. `handle_calls` has a new parameter, the ancestors of the unified walk (unified.rs:255). |
| `ddl_class_def(ctx, node) -> Flow` | `extract_sql_ddl_class_def` (extract_defs.c:7609, 7860) | `defs::extract_class_def` (defs.rs:262), before the class name. |
| `parse_ranges(src)` | `cbm_sql_values_kept_ranges` (sql_values.c:426, cbm.c:3793) | `extract_with` (lib.rs:156): the parser reads the returned ranges, then the call clears them. `ParseRangesHook` is the type of the field. |

`call_skip_in` exists because `call_skip` has no ancestors. A `Node::parent` climb for each call is quadratic in a deep file (parity bug B4-1). Wolfram uses `call_skip_in` too.

The existing hooks that B6 reuses: `func_name` (Julia, MATLAB, Wolfram, R, SQL, PL/SQL, Cairo, Pascal, Ada, Fortran, COBOL), `class_name` (Julia, Pascal, PL/SQL, Sway), `class_label` (Sway), `bases` (Julia, Pascal, Solidity), `callee` (MATLAB, Wolfram, Solidity, PL/SQL, FunC, Fortran, COBOL, Ada, SQL), `callee_first` (R), `func_qn` (Wolfram), `descend_func` (Wolfram, Ada), `import` (R, Wolfram, Pascal, Ada, Move, Magma, FORM), `vars` (R, Solidity), `defs_done` (SQL, the dbt pass), and `no_module_variables` (Julia, COBOL, Fortran, Ada, Pascal, Move, Sway, Solidity, Cairo, Mojo).

### Special cases by language

`ported` means a hook (or a core default that the branch needs) with a citation in the module. `N/A` gives the reason letter of design D4. Every language takes the generic keyword table, because no B6 language has a table of its own (helpers.c:272).

| Language | Upstream branch | State |
|---|---|---|
| R | extract_defs.c:774, 596 (`resolve_r_func_name`) | ported (`func_name`) |
| R | extract_defs.c:9964, 10298, 9901 (`extract_r_vars`) | ported (`vars`) |
| R | extract_imports.c:3821, 1668, 1611 (`parse_r_imports`) | ported (`import`) |
| R | extract_calls.c:314 (`module$fn` callee) | ported (`callee_first`) |
| R | helpers.c:1620 (module-parent table) | ported (core root walk) |
| R | extract_unified.c:2191 (`inside_import`) | N/A(a): silences ordinary usages |
| R | spawn_patterns.c:351 | N/A(a): process-spawn facts |
| Julia | extract_defs.c:380, 387, 277 (long and short function names) | ported (`func_name`) |
| Julia | extract_defs.c:4655, 4551 (`<:` base) | ported (`bases`) |
| Julia | extract_defs.c:7952, 8092 (`type_head` class name) | ported (`class_name`) |
| Julia | extract_calls.c:750, 665 (definition head is no call) | ported (`call_skip_in`) |
| Julia | helpers.c:1556 (no module-parent table) | ported (`no_module_variables`) |
| Julia | extract_usages.c:473; spawn_patterns.c:375 | N/A(a) |
| MATLAB | extract_defs.c:517 (`function_definition` name) | ported (`func_name`) |
| MATLAB | extract_calls.c:536 (`command` call) | ported (`callee`) |
| MATLAB | helpers.c:1626 (module-parent table) | ported (core root walk) |
| MATLAB | helpers.c:451, 920; extract_usages.c:489 | N/A(a): test definitions and value usages |
| Wolfram | extract_defs.c:528, 481 (set node name) | ported (`func_name`) |
| Wolfram | extract_defs.c:12617 (descend into the definition) | ported (`descend_func`) |
| Wolfram | extract_unified.c:945, 456 (`compute_wolfram_func_qn`) | ported (`func_qn`) |
| Wolfram | extract_calls.c:1608, 407 (`extract_wolfram_callee`) | ported (`callee`, `call_skip_in`) |
| Wolfram | extract_imports.c:3871, 1945 (`<<` and `Needs`) | ported (`import`) |
| Wolfram | helpers.c:928, 1380; extract_usages.c:173, 474 | N/A(a): enclosing-function helpers and value usages |
| Magma | extract_imports.c:3868 (`load_statement` only) | ported (`import`) |
| Magma | helpers.c:1632 (module-parent table) | ported (core root walk) |
| Magma | helpers.c:926 | N/A(a): test definitions |
| FORM | extract_imports.c:3865 (`include_directive`) | ported (`import`, equals the core default) |
| FORM | helpers.c:1630 (module-parent table) | ported (core root walk) |
| FORM | helpers.c:924; extract_usages.c:877 | N/A(a) |
| SQL | extract_defs.c:371, 1051, 312 (`create_function` name) | ported (`func_name`) |
| SQL | extract_defs.c:7609, 7860, 7585 (Table and View defs, relation usages) | ported (`ddl_class_def`) |
| SQL | extract_calls.c:1556, 1080 (`invocation` callee) | ported (`callee`) |
| SQL | cbm.c:3793; sql_values.c:426 (literal rows of `INSERT`) | ported (`parse_ranges`) |
| SQL | cbm.c:3913; extract_dbt.c:165 (dbt `Model`) | ported (`defs_done`) |
| SQL | extract_defs.c:10164, 10314 (`extract_vars_config`) | N/A: the row has no variable kind, so nothing reaches the branch |
| SQL | extract_usages.c:465; helpers.c:1601 | N/A(a) |
| SQL | pass_usages.c:262, pass_parallel.c:3709, registry.c:868 | N/A(c): the pipeline resolves the usages |
| PL/SQL | extract_defs.c:1091 (`fnc_name`, `prc_name`) | ported (`func_name`) |
| PL/SQL | extract_defs.c:8022 (package, type, trigger name) | ported (`class_name`) |
| PL/SQL | extract_calls.c:1583, 957 (`ref_call`) | ported (`callee`) |
| PL/SQL | extract_usages.c:201, 1176 | N/A(a) |
| COBOL | extract_defs.c:988 (`program_name`) | ported (`func_name`) |
| COBOL | extract_calls.c:1560, 1094 (`CALL`) | ported (`callee`) |
| COBOL | extract_usages.c:159, 478, 1726 | N/A(a) |
| Fortran | extract_defs.c:918 (inner statement name) | ported (`func_name`) |
| Fortran | extract_calls.c:1501 (`subroutine_call`) | ported (`callee`) |
| Fortran | extract_usages.c:1723; spawn_patterns.c:373 | N/A(a) |
| Ada | extract_defs.c:821 (specification name) | ported (`func_name`) |
| Ada | extract_defs.c:12619 (descend into the subprogram) | ported (`descend_func`) |
| Ada | extract_calls.c:1580, 936 (`extract_ada_callee`) | ported (`callee`) |
| Ada | extract_imports.c:3952, 3472 (`with_clause`) | ported (`import`) |
| Ada | extract_calls.c:4183, 4264; extract_usages.c:1724 | N/A(a): call descriptor and value usages |
| Pascal | extract_defs.c:836 (`defProc` header name) | ported (`func_name`) |
| Pascal | extract_defs.c:7943, 8118 (`declType` name) | ported (`class_name`) |
| Pascal | extract_defs.c:4746 (`parent` bases) | ported (`bases`) |
| Pascal | extract_imports.c:3877, 2498 (`declUses`) | ported (`import`) |
| Pascal | extract_usages.c:491, 1725 | N/A(a) |
| Move | extract_imports.c:3958, 3537 (`use_declaration`) | ported (`import`) |
| Sway | extract_defs.c:8063 (`impl_item` name) | ported (`class_name`) |
| Sway | extract_defs.c:8177 (`Struct` and `Interface` labels) | ported (`class_label`) |
| Solidity | extract_calls.c:1586, 983 (`extract_solidity_callee`) | ported (`callee`) |
| FunC | extract_calls.c:1638, 1374 (`function_application`) | ported (`callee`) |
| FunC | extract_usages.c:885 | N/A(a) |
| Cairo | extract_defs.c:808 (`identifier` child name) | ported (`func_name`) |
| Mojo | none | the generic table path |

The count of ported and out-of-scope upstream references for each language is in `docs/port-status.md`.

### Divergences and quirks

- Upstream disambiguates a `.m` file (MATLAB, Magma, Objective-C) and a `.frm` file (FORM, Visual Basic) by content (`lang_m_text`, `lang_frm_text`, language.c:1357, 1402). The registry of the port selects the grammar from the path alone: `.m` is MATLAB and `.frm` is FORM. Upstream tests that pass `CBM_LANG_MAGMA` with a `.m` path use the path `test.mag` in the port.
- `process_wolfram_needs` reads the second named child of the `apply`. In the vendored grammar that child is the opening bracket, so `Needs["Pkg`"]` gives the import `[`. Upstream has the same behaviour. The upstream test asserts the count only.
- A Wolfram `x = 42` is a function `x` without a scope QN: the name branch accepts a plain symbol, the scope branch needs an `apply`.
- A Julia `function Base.show(io, p)` is named `Base`: `resolve_julia_func_name` returns the first identifier within four levels. A parametric struct keeps the text of its head (`Box{T}`).
- `resolve_sql_func_name` gives the last identifier below the `object_reference`: a schema-qualified table is named by the table. The QN of a Table or View def is module-level (`push_simple_class_def`), and each run of whitespace in a quoted name becomes one `-` (`qn_safe_segment`).
- A SQL `create_procedure` has no name branch and no def.
- The dbt pass needs the Jinja grammar. The SQL module takes it from the registry (`linked_rows`, the row `jinja2`). A build without `lang-jinja2` skips the pass, as upstream does when `cbm_ts_language` has no grammar. Upstream runs the pass after the unified walk. The port runs it after the definitions walk (`defs_done`). The order of the facts is the same, because SQL has no variables and the unified walk adds no def.
- The SQL parse reads the kept ranges of `sql_values.rs`. The scanner and the unit tests are a direct port of `sql_values.c`. The C test seam `CBM_TEST_SQL_FULL_PARSE_ON` is replaced by a spec without `parse_ranges` in the unit tests.
- Upstream marks the value usages of SQL (`country` in a subquery) in `has_usage_named`. Value usages are dropped (design D4). The two SQL dump tests assert a `MAX` call of the subquery row instead.
- A SQL, PL/SQL, or Pascal fact that upstream stores as a graph label without a v1 node kind (`Table`, `View`, `Model`) stays a def with that label (`kind_for_label` returns `None`). The `PENDING` pair `sql Class` records it.
- A Fortran `derived_type_definition` has no `name` field, and upstream has no branch for it. Upstream gives no Fortran class, and neither does the port. The `PENDING` pair `fortran Class` records it.
- `no_module_variables` is set for every row that lists a variable kind and has no module-parent table (helpers.c:1556): Julia, COBOL, Fortran, Ada, Pascal, Move, Sway, Solidity, Cairo, and Mojo. The rows of R, MATLAB, Magma, and FORM have a table, and the core root walk mints their variables.
- A COBOL `CALL SUB1` with an unquoted name gives the callee `SUB1`: `strip_and_validate_string_arg` removes quotes only when they are there.
- `strip_and_validate_string_arg` exists three times now (Python, Go templates, COBOL). Each copy is local to its module.

### Core divergences that the rows compensate

The audit of this batch found three places where the core path is not the upstream path. The wave 2 consolidation moves the three upstream paths into the core and deletes the row compensations below. A probe of the generic rows that can reach the paths shows no output change.

| Core path | Upstream | Row compensation |
|---|---|---|
| `defs::extract_class_variables` mints a Variable for each class member of a variable kind | `extract_class_variables` skips a member that `extract_class_fields` made a Field (extract_defs.c:11466) | Solidity `vars` skips a state variable that is a Field of the same line. Other generic rows that list a kind as both field and variable: `gdscript` and `dlang` (Java, C#, Swift, and Dart use their `members` hook). |
| `defs::extract_base_classes` stops at the field walkers | the fallback `find_base_from_children` takes the first child of ten kinds (extract_defs.c:4191, 4846) | Solidity `bases` applies the fallback (`inheritance_specifier`). B5 recorded the same gap. |
| `calls::callee_from_fields` has no R branch | `extract_callee_from_fields` reads `extract_operator` (extract_calls.c:314) | R `callee_first` |

### Pending pairs

`tests/linked_rows.rs` removes 14 pairs of B6 and keeps two:

- `fortran Class`: upstream has no Fortran class (see above).
- `sql Class`: upstream gives `Table` and `View`, which are not node kinds in v1.

The MATLAB fixture gains a `classdef`, because the old fixture had no class node.

### Out of scope

- `tests/repro/*.c` is not in the list of test files of the brief (`test_*.c`). The repro suites drive the index pipeline or check the call-node manifest (row data that `linked_rows_equal_upstream_rows` already compares).
- `tests/test_store_nodes.c`, `test_mcp.c`, and `test_ui.c` mention `.sql` or `.pas` only in store and path-filter tests.

### Inventory

Count: 196. The id is `<file>:<line>` of the upstream `TEST` or table row, or `<file>:<language>` for a table row without a line. The prefixes are `ext` (`test_extraction.c`), `gi` (`test_grammar_imports.c`), `gr` (`test_grammar_regression.c`), `lbl` (`test_grammar_labels.c`), `gpa`, `gpb`, `gpc`, `gpd`, `gpg` (`test_grammar_probe_*.c`), `ncp` (`test_node_creation_probe.c`), `cv` (`test_conditional_variants.c`), `pc` (`test_parse_coverage.c`), `lc` (`test_lang_contract.c`), `lang` (`test_language.c`), `tic` (`test_test_impact_classify.c`), and `pl` (`test_pipeline.c`). For an N/A row, the note is the justification. The rows of SQL, COBOL, and Fortran exist only in a build with `--features all-languages`.

| Id | Test | Language | Disposition | Notes |
|---|---|---|---|---|
| ext:132 | extract_r_box_use_imports_issue218 | R | ported |  |
| ext:152 | extract_r_dollar_call_issue219 | R | ported |  |
| ext:602 | class_field_is_one_field_not_also_a_variable | Solidity | ported | the Java, C#, Swift, and GDScript parts belong to other batches |
| ext:1715 | r_function | R | ported |  |
| ext:1863 | matlab_function | MATLAB | ported |  |
| ext:1885 | form_procedure | FORM | ported |  |
| ext:1896 | plsql_package_and_call | PL/SQL | ported |  |
| ext:1919 | plsql_standalone_function | PL/SQL | ported |  |
| ext:1935 | plsql_create_type_as_object_limitation | PL/SQL | ported |  |
| ext:2108 | wolfram_function | Wolfram | ported |  |
| ext:2120 | magma_function | Magma | ported | path `test.mag`: the port gives `.m` to MATLAB (content check belongs to discover) |
| ext:2148 | julia_function | Julia | ported |  |
| ext:3120 | matlab_parse | MATLAB | ported |  |
| ext:3129 | matlab_call | MATLAB | ported |  |
| ext:3188 | form_parse | FORM | ported |  |
| ext:3198 | form_call | FORM | ported |  |
| ext:3211 | magma_procedure | Magma | ported |  |
| ext:3229 | magma_parse | Magma | ported |  |
| ext:3238 | magma_import | Magma | ported |  |
| ext:3249 | magma_call | Magma | ported |  |
| ext:3261 | magma_disambiguation | Magma | ported | path `test.mag`: the port gives `.m` to MATLAB (content check belongs to discover) |
| ext:3281 | wolfram_function_extended | Wolfram | ported |  |
| ext:3298 | wolfram_call | Wolfram | ported |  |
| ext:3314 | wolfram_caller_attribution | Wolfram | ported |  |
| ext:3415 | wolfram_parse | Wolfram | ported |  |
| ext:3424 | wolfram_import | Wolfram | ported |  |
| ext:3435 | wolfram_nested_def | Wolfram | ported |  |
| ext:3696 | julia_function_extraction | Julia | ported |  |
| ext:3713 | julia_function_with_args | Julia | ported |  |
| ext:1837 | sql_create_table | SQL | ported |  |
| ext:2796 | sql_function | SQL | ported |  |
| ext:2807 | sql_ddl_node_labels | SQL | ported |  |
| ext:2819 | sql_view_lineage_usages | SQL | ported |  |
| ext:2838 | sql_schema_qualified_name | SQL | ported |  |
| ext:2871 | dbt_model_and_ref_lineage | SQL | ported |  |
| ext:2887 | dbt_source_and_two_arg_ref | SQL | ported |  |
| ext:2906 | dbt_ignores_non_dbt_jinja | SQL | ported |  |
| ext:2939 | dbt_plain_sql_untouched | SQL | ported |  |
| ext:2413 | fortran_function | Fortran | ported |  |
| ext:2635 | cobol_paragraph | COBOL | ported |  |
| gr:r | grammar_regression_all r | R | ported |  |
| lbl:110 | grammar_label_goldens r | R | ported |  |
| gr:julia | grammar_regression_all julia | Julia | ported |  |
| lbl:111 | grammar_label_goldens julia | Julia | ported |  |
| gr:matlab | grammar_regression_all matlab | MATLAB | ported |  |
| lbl:112 | grammar_label_goldens matlab | MATLAB | ported |  |
| gr:ada | grammar_regression_all ada | Ada | ported |  |
| lbl:113 | grammar_label_goldens ada | Ada | ported |  |
| gr:cairo | grammar_regression_all cairo | Cairo | ported |  |
| lbl:117 | grammar_label_goldens cairo | Cairo | ported |  |
| gr:fortran | grammar_regression_all fortran | Fortran | ported |  |
| lbl:127 | grammar_label_goldens fortran | Fortran | ported |  |
| gr:pascal | grammar_regression_all pascal | Pascal | ported |  |
| lbl:138 | grammar_label_goldens pascal | Pascal | ported |  |
| gr:sway | grammar_regression_all sway | Sway | ported |  |
| lbl:148 | grammar_label_goldens sway | Sway | ported |  |
| gr:func | grammar_regression_all func | FunC | ported |  |
| lbl:152 | grammar_label_goldens func | FunC | ported |  |
| gr:move | grammar_regression_all move | Move | ported |  |
| lbl:154 | grammar_label_goldens move | Move | ported |  |
| lbl:code_defs:move | grammar_code_extracts_defs move | Move | ported |  |
| gr:mojo | grammar_regression_all mojo | Mojo | ported |  |
| lbl:155 | grammar_label_goldens mojo | Mojo | ported |  |
| gr:plsql | grammar_regression_all plsql | PL/SQL | ported |  |
| lbl:157 | grammar_label_goldens plsql | PL/SQL | ported |  |
| lbl:code_defs:plsql | grammar_code_extracts_defs plsql | PL/SQL | ported |  |
| gr:cobol | grammar_regression_all cobol | COBOL | ported |  |
| lbl:171 | grammar_label_goldens cobol | COBOL | ported |  |
| lbl:code_defs:cobol | grammar_code_extracts_defs cobol | COBOL | ported |  |
| gr:magma | grammar_regression_all magma | Magma | ported |  |
| lbl:173 | grammar_label_goldens magma | Magma | ported |  |
| gr:wolfram | grammar_regression_all wolfram | Wolfram | ported |  |
| lbl:175 | grammar_label_goldens wolfram | Wolfram | ported |  |
| gr:form | grammar_regression_all form | FORM | ported |  |
| lbl:177 | grammar_label_goldens form | FORM | ported |  |
| gr:sql | grammar_regression_all sql | SQL | ported |  |
| lbl:192 | grammar_label_goldens sql | SQL | ported |  |
| gr:solidity | grammar_regression_all solidity | Solidity | ported |  |
| lbl:107 | grammar_label_goldens solidity | Solidity | ported |  |
| gi:form | grammar_imports_extracted form | FORM | ported |  |
| gi:magma | grammar_imports_extracted magma | Magma | ported |  |
| gi:r | grammar_imports_extracted r | R | ported |  |
| gi:wolfram | grammar_imports_extracted wolfram | Wolfram | ported |  |
| gpa:196 | probe_ada_functions | Ada | ported |  |
| gpa:216 | probe_ada_package_spec_nodes | Ada | ported |  |
| gpa:230 | probe_ada_no_crash | Ada | ported |  |
| gpa:245 | probe_ada_imports_edge | Ada | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`m.imports >= 1`), expected RED upstream; the `with` import facts are ported in the branch tests |
| gpa:322 | probe_cairo_functions | Cairo | ported |  |
| gpa:338 | probe_cairo_trait_or_type | Cairo | ported |  |
| gpa:351 | probe_cairo_three_functions | Cairo | ported |  |
| gpb:423 | julia_function_and_struct_nodes | Julia | ported |  |
| gpb:445 | julia_using_import_extracted | Julia | ported |  |
| gpb:462 | julia_import_extracted | Julia | ported |  |
| gpb:480 | julia_abstract_subtype_extracted | Julia | ported |  |
| gpb:511 | julia_inherits_edge | Julia | ported | INHERITS edge of the index pipeline omitted (c); the base facts behind it are asserted |
| gpb:607 | matlab_function_nodes | MATLAB | ported |  |
| gpb:626 | matlab_multiple_functions | MATLAB | ported |  |
| gpb:718 | pascal_function_nodes | Pascal | ported |  |
| gpb:747 | pascal_record_node | Pascal | ported |  |
| gpb:774 | pascal_uses_import_extracted | Pascal | ported |  |
| gpb:797 | pascal_class_inheritance_extracted | Pascal | ported |  |
| gpb:832 | pascal_inherits_edge | Pascal | ported | INHERITS edge of the index pipeline omitted (c); the base facts behind it are asserted |
| gpc:314 | solidity_contract_node | Solidity | ported |  |
| gpc:334 | solidity_interface_node | Solidity | ported |  |
| gpc:350 | solidity_method_nodes | Solidity | ported |  |
| gpc:375 | solidity_import_extracted | Solidity | ported |  |
| gpc:395 | solidity_contract_inheritance | Solidity | ported |  |
| gpc:547 | sway_function_nodes | Sway | ported |  |
| gpc:564 | sway_struct_node | Sway | ported |  |
| gpc:585 | sway_use_import_extracted | Sway | ported |  |
| gpc:599 | sway_abi_node | Sway | ported |  |
| gpc:615 | sway_impl_node | Sway | ported |  |
| gpd:582 | probe_func_function | FunC | ported |  |
| gpd:599 | probe_func_imports_edge | FunC | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`m.imports >= 1`), expected RED upstream; the include import facts are ported in the branch tests |
| gpd:620 | probe_func_no_type_nodes | FunC | ported |  |
| gpd:804 | probe_magma_function | Magma | ported |  |
| gpd:820 | probe_magma_procedure | Magma | ported |  |
| gpd:832 | probe_magma_no_type_nodes | Magma | ported |  |
| gpd:854 | probe_move_function | Move | ported |  |
| gpd:873 | probe_move_imports_edge | Move | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`m.imports >= 1`), expected RED upstream; the `use` import facts are ported in the branch tests |
| gpd:897 | probe_move_struct_not_extracted | Move | ported |  |
| gpd:1725 | probe_wolfram_function | Wolfram | ported |  |
| gpd:1742 | probe_wolfram_set_definition | Wolfram | ported |  |
| gpd:1764 | probe_wolfram_get_import | Wolfram | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`m.imports >= 1`), expected RED upstream; the `<<` import facts are ported in the branch tests |
| gpd:1782 | probe_wolfram_no_type_nodes | Wolfram | ported |  |
| gpd:470 | probe_cobol_program_node | COBOL | ported |  |
| gpd:485 | probe_cobol_no_crash | COBOL | ported |  |
| gpg:969 | probe_form_variable_node | FORM | ported |  |
| gpg:982 | probe_form_procedure | FORM | ported |  |
| gpg:616 | probe_sql_table_node | SQL | ported |  |
| gpg:633 | probe_sql_insert_select | SQL | ported |  |
| ncp:1619 | probe_r_functions_calls | R | ported |  |
| ncp:1642 | probe_fortran_functions_calls | Fortran | ported |  |
| cv:381 | cv_pascal_ifdef | Pascal | ported | `variants` property and graph edges omitted (a) |
| cv:390 | cv_julia_static_if | Julia | ported | `variants` property and graph edges omitted (a) |
| cv:371 | cv_fortran_preprocessed | Fortran | ported | `variants` property and graph edges omitted (a) |
| pc:1997 | pascal_cyrillic_member_calls_not_partial_issue2211 | Pascal | ported | `error_region_count` and `error_ranges` omitted (a) |
| pc:2008 | pascal_cyrillic_procedure_name_extracted_issue2211 | Pascal | ported | `error_region_count` omitted (a) |
| pc:2019 | pascal_ascii_control_still_clean_issue2211 | Pascal | ported | `error_region_count` omitted (a) |
| pc:2029 | pascal_broken_source_still_flagged_issue2211 | Pascal | ported | `error_region_count` omitted (a) |
| pc:1273 | sql_dump_literal_rows_leave_the_graph_unchanged_issue1735 | SQL | ported | the result fingerprint compares the retained facts; `complexity`, `body_tokens`, `rw`, `type_refs`, and the site bytes are dropped (a); the full parse comes from a spec without `parse_ranges`, not from the C env seam |
| pc:1311 | sql_dump_tuple_with_subquery_or_call_is_still_parsed_issue1735 | SQL | ported | the value usage of `country` omitted (a); the `MAX` call of the subquery row is asserted |
| pc:1323 | sql_dump_parse_does_not_grow_with_the_row_count_issue1735 | SQL | ported | the tree nodes are counted by a walk of the parsed tree (`tree_nodes` is a C field) |
| pc:1343 | sql_dump_of_many_megabytes_is_indexed_not_timed_out_issue1735 | SQL | ported | the value usage of `country` omitted (a); a `MAX` call of the subquery rows is asserted; the tree nodes are counted by a walk of the parsed tree (`tree_nodes` is a C field); the port has no parse budget (G12) |
| pc:1387 | sql_values_scanner_excludes_only_literal_rows_issue1735 | SQL | ported |  |
| pc:1431 | sql_values_scanner_keeps_positions_of_kept_text_issue1735 | SQL | ported | the line of the table after the cut is asserted in the unit test `dump_cut_keeps_the_line_of_later_defs` |
| lc:834 | contract_calls_breadth r | R | ported | the CALLS edge of the index pipeline omitted (c); the caller and call facts are asserted |
| lc:836 | contract_calls_breadth julia | Julia | ported | the CALLS edge of the index pipeline omitted (c); the caller and call facts are asserted |
| lc:869 | contract_calls_breadth pascal | Pascal | ported | the CALLS edge of the index pipeline omitted (c); the caller and call facts are asserted |
| lc:877 | contract_calls_breadth solidity | Solidity | ported | the CALLS edge of the index pipeline omitted (c); upstream marks the row a known gap (`expect_calls=false`) |
| lc:894 | contract_calls_breadth ada | Ada | ported | the CALLS edge of the index pipeline omitted (c); upstream marks the row a known gap (`expect_calls=false`) |
| lc:907 | contract_calls_breadth cairo | Cairo | ported | the CALLS edge of the index pipeline omitted (c); the caller and call facts are asserted |
| lc:957 | contract_calls_breadth matlab | MATLAB | ported | the CALLS edge of the index pipeline omitted (c); the caller and call facts are asserted |
| lc:980 | contract_calls_breadth sway | Sway | ported | the CALLS edge of the index pipeline omitted (c); the caller and call facts are asserted |
| lc:864 | contract_calls_breadth fortran | Fortran | ported | the CALLS edge of the index pipeline omitted (c); the caller and call facts are asserted |
| lc:746 | contract_all_grammars_in_graph (rows of the 18 B6 languages) | all B6 | N/A(c) | indexes every `CBM_GRAMMAR_CASES` fixture through the pipeline and counts the graph nodes of each file; the definitions of the same fixtures are asserted in the gr and lbl rows |
| lang:207 | lang_ext_r | R | ported |  |
| lang:211 | lang_ext_R | R | ported |  |
| lang:241 | lang_ext_julia | Julia | ported |  |
| lang:315 | lang_ext_matlab | MATLAB | ported |  |
| lang:319 | lang_ext_mlx | MATLAB | ported |  |
| lang:327 | lang_ext_form | FORM | ported |  |
| lang:331 | lang_ext_prc | FORM | ported |  |
| lang:335 | lang_ext_magma | Magma | ported |  |
| lang:339 | lang_ext_magma2 | Magma | ported |  |
| lang:343 | lang_ext_wolfram | Wolfram | ported |  |
| lang:347 | lang_ext_wls | Wolfram | ported |  |
| lang:880 | lang_ext_solidity | Solidity | ported |  |
| lang:907 | lang_ext_pascal | Pascal | ported |  |
| lang:966 | lang_ext_ada | Ada | ported |  |
| lang:1049 | lang_ext_sway | Sway | ported |  |
| lang:1225 | lang_ext_cairo | Cairo | ported |  |
| lang:1230 | lang_ext_move | Move | ported |  |
| lang:1235 | lang_ext_mojo | Mojo | ported |  |
| lang:1268 | lang_ext_func | FunC | ported |  |
| lang:1245 | lang_ext_plsql | PL/SQL | ported | `.sql` is asserted with the SQL grammar linked (feature `lang-sql`) |
| lang:1473 | lang_classify_unreadable_content_keeps_the_name_default | MATLAB | ported | only the `.m` and `.frm` rows (the default of the name); the other rows belong to other batches and the content probe belongs to discover |
| lang:666 | lang_m_magma | Magma | N/A(c) | asserts `cbm_disambiguate_m` reads a `.m` file and tells Magma from MATLAB and Objective-C; content disambiguation belongs to file discovery, not to the extractor (PORTING.md, LangSpec rows) |
| lang:679 | lang_m_matlab | MATLAB | N/A(c) | asserts `cbm_disambiguate_m` reads a `.m` file and picks MATLAB; content disambiguation belongs to file discovery, not to the extractor |
| lang:692 | lang_m_default_on_read_fail | MATLAB | N/A(c) | asserts `cbm_disambiguate_m` on a file that does not exist; it reads the file system, and the registry keeps the name default `.m` to MATLAB (asserted in lang:1473) |
| lang:771 | lang_frm_form_stays_form | FORM | N/A(c) | asserts `cbm_disambiguate_frm` reads a `.frm` file and tells FORM from Visual Basic; content disambiguation belongs to file discovery, not to the extractor |
| lang:1402 | lang_classify_matches_every_content_rule (rows b.m, c.m, d.m, p.frm) | Magma | N/A(c) | asserts `cbm_language_classify` and the path probes on file content; content disambiguation belongs to file discovery, not to the extractor |
| lang:1512 | lang_classify_reads_only_its_probe (late.m) | MATLAB | N/A(c) | asserts how many leading bytes the `.m` content probe reads; content disambiguation belongs to file discovery, not to the extractor |
| lang:397 | lang_ext_sql | SQL | ported |  |
| lang:269 | lang_ext_fortran | Fortran | ported |  |
| lang:273 | lang_ext_f95 | Fortran | ported |  |
| lang:277 | lang_ext_f03 | Fortran | ported |  |
| lang:281 | lang_ext_f08 | Fortran | ported |  |
| lang:293 | lang_ext_cobol | COBOL | ported |  |
| lang:297 | lang_ext_cbl | COBOL | ported |  |
| tic:70 | test_impact_classify_gives_discovery_languages (b.m is MATLAB) | MATLAB | N/A(c) | asserts the language of a `.m` file in the test-impact ledger, which discovery classifies by content; the extractor selects the grammar from the path (asserted in lang:1473) |
| pl:4463 | pipeline_sql_lineage_and_relation_isolation | SQL | N/A(c) | indexes a repository through the C pipeline and asserts USAGE edges between Table and View nodes and the isolation of relations in the store; the facts behind them (Table, View, and relation usages) are ported in ext:2807, ext:2819, and ext:2838 |
| pl:4509 | pipeline_dbt_jinja_lineage | SQL | N/A(c) | indexes a dbt repository through the C pipeline and asserts the lineage edges of the store; the facts behind them (Model def and ref and source usages) are ported in ext:2871 and ext:2887 |
| pl:4549 | pipeline_incremental_sql_table_rename_drops_stale_lineage | SQL | N/A(c) | asserts the incremental index of the C store drops stale lineage edges after a table rename; no incremental store in the extractor |
| pl:476 | pipeline_sql_dump_graph_matches_the_full_parse_issue1735 | SQL | N/A(c) | indexes a SQL dump twice (with and without the C test seam) and compares the stored nodes and edges; the facts of the cut and the full parse are compared in pc:1273 |
| pl:18066 | pipeline_form_call_resolution | FORM | N/A(c) | asserts the CALLS edge of `#call callee(1)` in the index pipeline and store; the call fact is ported in ext:3198 |
## Batch B7

Batch B7 ports the per-language special cases of Assembly, AWK, Bash, Bicep, BitBake, CMake, Dockerfile, Fish, GN, HCL, Jinja2, Just, Kconfig, Makefile, Meson, NASM, Nickel, Nix, PowerShell, Puppet, Starlark, Tcl, and Zsh. Upstream is `d4980ad7570b`. The language modules are `src/lang/<language>.rs`. The helpers that several of them share are in `src/lang/b7_common.rs`.

Tests:

- `tests/parity_b7.rs` ports the upstream test cases (inventory below). Run `cargo test -p gg-extract --test parity_b7`. The case functions are in `tests/parity_b7/`.
- `tests/parity_b7_branches.rs` has one test for each special case that no upstream test pins.
- `tests/linked_rows.rs` keeps only the pair `("meson", "Function")` in `PENDING`. Upstream has no Meson function node, so upstream also yields no Meson Function (see "Divergences and quirks").
- `tests/fixtures/grammar.rs` has four larger fixtures (Bicep, NASM, Puppet, Tcl). The old fixtures held no function or class node, so the pair stayed in `PENDING` for the wrong reason.

### New `LangHooks` fields

Batch B7 reuses the shared hooks of the wave 1 consolidation (`func_name`, `class_name`, `bases`, `callee`, `call_skip`, `func_qn`, `import`, `vars`, `def`, `boundary`, `keywords`, `no_module_variables`). Two upstream branches have no field, so batch B7 adds two.

| Field | Upstream | Core call site |
|---|---|---|
| `module_vars` | `extract_variables` language branch (extract_defs.c:10664 HCL, 10691 Nix) | `defs::extract_variables` (defs.rs:737) |
| `pre_scope` | `push_pre_node_scope` (extract_unified.c:2285, NASM) | `unified::extract_unified` (unified.rs:255), before `handle_calls` |

`module_vars` replaces the generic loop over the children of the root. The HCL branch reads the attributes of the top-level `body`. The Nix branch walks past the header lambdas to the `let` bindings and the returned attribute set.

`pre_scope` runs before the handlers, so the call of an NASM instruction already belongs to the scope of its label. It gets the ancestors of the node, so the label search reads no `Node::parent`.

### Special cases by language

`ported` means a hook with a citation in the module. `N/A` gives the reason letter of design D4. A usage branch is N/A(a): the port keeps the call-reference candidates only (see "Usages"), and none of the 23 languages stamps a candidate (`language_may_stamp_exact_callable_value_candidate`, extract_usages.c:1465). A call-descriptor branch (`language_specific_callee_expr` and `language_specific_callee_leaf`, extract_calls.c:4163-4260) feeds the dropped call descriptor, so it is N/A(a) too.

| Language | Upstream branch | State |
|---|---|---|
| Assembly | extract_defs.c:1206 (`label` name is the `ident` child) | ported (`func_name`) |
| AWK | extract_usages.c:493 (`awk_binding_nodes`) | N/A(a) |
| Bash | extract_defs.c:10169, 10315 (`name` field, else `variable_name` or `word`) | ported (`vars`) |
| Bash | extract_imports.c:3828, 2924 (`parse_shell_source_imports`) | ported |
| Bash | helpers.c:1586 (module parent `program`) | ported (core loop; see quirks) |
| Bash | extract_usages.c:144; extract_unified.c:2188; helpers.c:914 | N/A(a) |
| Bicep | extract_defs.c:8057 (class name is the `identifier` child) | ported (`class_name`) |
| BitBake | extract_defs.c:1217 (task name is the `identifier` child) | ported (`func_name`) |
| BitBake | extract_imports.c:3907, 3172 (`parse_bitbake_imports`) | ported |
| CMake | extract_defs.c:1174 (name nested in `*_command`) | ported (`func_name`) |
| CMake | extract_imports.c:3904, 3145 (`include`, `add_subdirectory`) | ported |
| CMake | extract_usages.c:170, 896 | N/A(a) |
| Dockerfile | extract_defs.c:10324 (`ENV` pairs, `ARG` name) | ported (`vars`) |
| Dockerfile | helpers.c:1618 (module parent `source_file`) | ported (core loop) |
| Fish | extract_usages.c:145, 898 | N/A(a) |
| GN | extract_imports.c:3913, 3238 (`parse_gn_imports`) | ported |
| GN | extract_usages.c:503 (`gn_write_nodes`) | N/A(a) |
| HCL | extract_defs.c:7567, 7507 (top-level block Class, labelled name) | ported (`def`) |
| HCL | extract_defs.c:10664 (top-level attributes are Variables) | ported (`module_vars`) |
| HCL | extract_unified.c:2678 (no calls in `.tf` and `.tofu`) | ported (`call_skip`) |
| HCL | helpers.c:1605 (module parent `config_file`) | ported (not reached: the HCL branch returns first) |
| HCL | extract_unified.c:2076; extract_usages.c:479 | N/A(a) |
| Just | extract_defs.c:848 (recipe name in `recipe_header`) | ported (`func_name`) |
| Just | extract_calls.c:1469, 1662 (`extract_just_callee`) | ported (`callee`) |
| Just | extract_imports.c:3916, 3252 (`parse_just_imports`) | ported |
| Just | extract_calls.c:4216 | N/A(a) |
| Kconfig | extract_imports.c:3910, 3224 (`parse_kconfig_imports`) | ported |
| Makefile | extract_defs.c:454, 505 (rule name is the first target) | ported (`func_name`) |
| Makefile | extract_defs.c:6862, 6868, 6739 (dot target, target-specific variable) | ported (`def`) |
| Makefile | extract_defs.c:6797, 7127 (a def for each further target) | ported (`def`) |
| Makefile | extract_calls.c:1453, 1656 (`extract_make_callee`) | ported (`callee`) |
| Makefile | extract_imports.c:2969, 3831 (`parse_make_imports`) | ported |
| Makefile | helpers.c:1622 (module parent `makefile`) | ported (core loop) |
| Makefile | extract_calls.c:4199; extract_usages.c:168, 1707 | N/A(a) |
| Meson | extract_calls.c:1264, 1539 (`extract_meson_callee`) | ported (`callee`) |
| Meson | extract_imports.c:3192, 3919 (`subdir`) | ported |
| Meson | extract_usages.c:502 | N/A(a) |
| NASM | extract_calls.c:1329, 1626 (`extract_nasm_callee`) | ported (`callee`) |
| NASM | extract_unified.c:2285, 2298 (scope of the preceding label) | ported (`pre_scope`) |
| NASM | extract_calls.c:4163, 4245 | N/A(a) |
| Nickel | extract_defs.c:875 (lambda named by its `let_binding`) | ported (`func_name`) |
| Nickel | extract_calls.c:1159, 1531 (`extract_nickel_callee`) | ported (`callee`) |
| Nickel | extract_imports.c:3328, 3931 (`parse_nickel_imports`) | ported |
| Nickel | extract_calls.c:4260; extract_usages.c:191, 483 | N/A(a) |
| Nix | extract_defs.c:905, 6923, 6954, 6899, helpers.c:1213 (function def, attrpath name, scope, quotes, interpolation) | ported (`def`, `func_name`) |
| Nix | extract_defs.c:11879, 11889, 12620 (attrset scope, descent into functions) | ported (`def`) |
| Nix | extract_unified.c:1118, 1145, 2523 (call-scope QN, attrset class scope) | ported (`func_qn`, `boundary`) |
| Nix | extract_defs.c:10273, 10691 (module variables) | ported (`module_vars`) |
| Nix | extract_calls.c:1388, 1650 (`extract_nix_callee`) | ported (`callee`) |
| Nix | extract_imports.c:3268, 3922 (`import <path>`) | ported |
| Nix | extract_usages.c:488 | N/A(a) |
| PowerShell | extract_defs.c:799 (function name is `function_name`) | ported (`func_name`) |
| PowerShell | extract_defs.c:7937, 8060 (class name is the first `simple_name`) | ported (`class_name`) |
| PowerShell | extract_defs.c:4710 (bases after the `:`) | ported (`bases`) |
| PowerShell | extract_calls.c:920, 1577 (`command_name`) | ported (`callee`) |
| PowerShell | extract_imports.c:2530, 3880 (`using`) | ported |
| PowerShell | extract_usages.c:141, 1722, 2315; spawn_patterns.c:377 | N/A(a) |
| Puppet | extract_defs.c:1193 (function name) | ported (`func_name`) |
| Puppet | extract_defs.c:7993 (class name) | ported (`class_name`) |
| Puppet | helpers.c:160, 301 (`puppet_keywords`) | ported (`keywords`) |
| Puppet | extract_calls.c:1483, 1668 (`extract_puppet_callee`) | ported (`callee`) |
| Puppet | extract_calls.c:4222; extract_usages.c:86, 90, 140, 499 | N/A(a) |
| Starlark | extract_imports.c:3892, 2812 (`load`) | ported |
| Tcl | extract_defs.c:8100 (namespace name after `eval`) | ported (`class_name`) |
| Tcl | extract_imports.c:3895, 2852 (`source`) | ported |
| Tcl | extract_usages.c:177, 900, 1741; spawn_patterns.c:371, 668 | N/A(a) |
| Zsh | extract_imports.c:3901, 2924 (`parse_shell_source_imports`) | ported |
| Zsh | extract_usages.c:146 | N/A(a) |
| Jinja2 | none (0 references) | generic path |

Count: 98 references: 64 ported, 34 N/A(a).

A language without a module-parent table (helpers.c:1556) mints no module variable (helpers.c:1651). Each such row with variable node types sets `no_module_variables`: Assembly, AWK, Bicep, BitBake, Fish, Meson, NASM, Nickel, PowerShell, Puppet, Starlark, Tcl, and Zsh. Before this batch the generic loop minted Variables for them (for example a BitBake `DESCRIPTION = "x"`).

### Divergences and quirks

- The module-parent check of upstream tests the kind of the root (`cbm_is_module_level_p(root, lang)`). The port tests nothing: the generic loop always runs on the root. The root of a parse has the row's module node type (`program`, `source_file`, `makefile`), so the result is equal except for a file whose root is an `ERROR` node.
- Meson: the row lists `function_expression` as its function node and `assignment_statement` as its variable node. The vendored grammar has neither node (a call is `normal_command`, an assignment is `operatorunit`). Upstream yields no Meson Function or Variable, and so does the port. The pair stays in `PENDING`.
- Dockerfile name variants: upstream `cbm_language_for_filename` reads `Dockerfile.debug`, `Dockerfile-test`, `Containerfile.arm64`, and `pipeline.Dockerfile` as Dockerfile (test_language.c:553). The wave 2 consolidation ports the rule into `Registry::for_path`, and the cases lang:553 and lang:571 are ported. The QN rule for `Dockerfile.x` is in `helpers::fqn_compute`.
- PowerShell: `using module X` is a `command`, so it gives an import and also a call to `using`. Upstream does the same.
- Puppet and PowerShell class names: only the class def asks for the name (`ClassNameSite::Def`). The scope QN of the walks has no such branch (`compute_class_qn`, extract_defs.c:11885; extract_unified.c:1137). A call in a Puppet class body belongs to the module, and a nested class gets no class QN prefix.
- Puppet `resource_declaration` is a class node type. Its first `identifier` child is the resource type, so `file { '/tmp/x': }` gives the Class `file`. Upstream does the same.
- Makefile: a dot-prefixed rule gives no def, but the unified walk still opens a scope for it, named `<module>..PHONY`. Upstream does the same (the unified walk does not repeat the dot check).
- HCL: a block label with white space is slugified in the QN only (`qn_safe_segment`, extract_defs.c:7140): each white-space run is one `-`, leading white space is dropped. The def name keeps the label.
- Nix: the interpolated attribute gives no def, but the unified walk still opens a scope named after the text without quotes (`${dyn}`). Upstream does the same. The scope QN uses the enclosing attrset scope, not the module QN, as upstream does.
- BitBake `python () { ... }` has no `identifier` child, so it gives no def. A `python do_foo()` task gives the def `do_foo`.
- Nickel, Nix, and HCL name hooks call `Node::parent`. They run for the function and block nodes only, so the cost is not quadratic in the file size.
- The `import` helper `push_string_descendant_import` is also what upstream uses for the Jsonnet, Pkl, and Thrift import parsers (batch B9). It lives in `b7_common.rs`. A merge that needs it elsewhere moves it to `imports.rs`.

### Conflict points with other batches

- `spec.rs`: two fields in the `batch-b7` regions of `LangHooks` and `NONE`, and the alias `PreScopeHook` after `SourceViewsHook`.
- `defs.rs`: the `module_vars` call at the top of `extract_variables`. `no_module_variables` is now tested after it.
- `unified.rs`: the `pre_scope` call after `pop_expired` in `extract_unified`.
- `tests/fixtures/grammar.rs` and `tests/linked_rows.rs`: only the B7 rows.
- No other core file changes.

### Inventory

Count: 199. The id is `<file>:<line>` of the upstream `TEST`, or `<file>:<language>` for a table row. The prefixes are `ext` (`test_extraction.c`), `gi` (`test_grammar_imports.c`), `gr` (`test_grammar_regression.c`), `gpa` to `gpf` (`test_grammar_probe_*.c`), `ncp` (`test_node_creation_probe.c`), `pc` (`test_parse_coverage.c`), `lang` (`test_language.c`), `fqn` (`test_fqn.c`), `disc` (`test_discover.c`), and `reg` (`test_registry.c`). For an N/A row, the note is the justification. For a ported row, the note says what a partial port omits.

| Id | Test | Language | Disposition | Notes |
|---|---|---|---|---|
| ext:397 | extract_powershell_issue35 | PowerShell | ported |  |
| ext:1691 | bash_function | Bash | ported |  |
| ext:1821 | hcl_blocks | HCL | ported |  |
| ext:1848 | dockerfile_stages | Dockerfile | ported |  |
| ext:2170 | nix_function | Nix | ported |  |
| ext:2186 | nix_defs_in_let_rooted_file | Nix | ported |  |
| ext:2198 | nix_defs_in_attrset_rooted_file | Nix | ported |  |
| ext:2209 | nix_defs_in_nested_let | Nix | ported |  |
| ext:2223 | nix_defs_survive_function_header_let | Nix | ported |  |
| ext:2235 | nix_defs_survive_function_header_attrset | Nix | ported |  |
| ext:2248 | nix_defs_survive_curried_header | Nix | ported |  |
| ext:2262 | nix_attrset_scope_disambiguates_leaf_names | Nix | ported |  |
| ext:2279 | nix_dotted_attrpath_qualifies_like_nested | Nix | ported |  |
| ext:2300 | nix_quoted_attr_name_strips_quotes | Nix | ported |  |
| ext:2318 | nix_interpolated_attr_mints_no_def | Nix | ported |  |
| ext:2337 | nix_module_level_bindings_mint_variables | Nix | ported |  |
| ext:2361 | nix_nested_bindings_are_not_module_level | Nix | ported |  |
| ext:2385 | nix_lambda_binding_is_function_not_variable | Nix | ported |  |
| ext:2401 | nix_curried_lambda_mints_one_def | Nix | ported |  |
| ext:2955 | meson_project | Meson | ported |  |
| ext:3007 | cmake_function | CMake | ported |  |
| ext:3631 | makefile_rule_as_function | Makefile | ported |  |
| ext:3640 | makefile_multiple_targets | Makefile | ported |  |
| ext:3651 | makefile_variable_extraction | Makefile | ported |  |
| ext:3957 | bash_imports_are_sourced_files_only | Bash | ported |  |
| gi:bash | grammar_imports_extracted bash | Bash | ported |  |
| gr:bash | grammar_regression_all bash | Bash | ported |  |
| gr:zsh | grammar_regression_all zsh | Zsh | ported |  |
| gr:tcl | grammar_regression_all tcl | Tcl | ported |  |
| gr:powershell | grammar_regression_all powershell | PowerShell | ported |  |
| gr:awk | grammar_regression_all awk | AWK | ported |  |
| gr:fish | grammar_regression_all fish | Fish | ported |  |
| gr:starlark | grammar_regression_all starlark | Starlark | ported |  |
| gr:puppet | grammar_regression_all puppet | Puppet | ported |  |
| gr:assembly | grammar_regression_all assembly | Assembly | ported |  |
| gr:nasm | grammar_regression_all nasm | NASM | ported |  |
| gr:dockerfile | grammar_regression_all dockerfile | Dockerfile | ported |  |
| gr:makefile | grammar_regression_all makefile | Makefile | ported |  |
| gr:cmake | grammar_regression_all cmake | CMake | ported |  |
| gr:meson | grammar_regression_all meson | Meson | ported |  |
| gr:gn | grammar_regression_all gn | GN | ported |  |
| gr:just | grammar_regression_all just | Just | ported |  |
| gr:hcl | grammar_regression_all hcl | HCL | ported |  |
| gr:nix | grammar_regression_all nix | Nix | ported |  |
| gr:nickel | grammar_regression_all nickel | Nickel | ported |  |
| gr:bicep | grammar_regression_all bicep | Bicep | ported |  |
| gr:bitbake | grammar_regression_all bitbake | BitBake | ported |  |
| gr:kconfig | grammar_regression_all kconfig | Kconfig | ported |  |
| gr:jinja2 | grammar_regression_all jinja2 | Jinja2 | ported |  |
| ncp:1279 | probe_bash_functions_calls | Bash | ported | the CALLS edge is the resolver's; the call facts are asserted (a) |
| ncp:1303 | probe_bash_function_keyword | Bash | ported | the CALLS edge is the resolver's; the call facts are asserted (a) |
| gpa:274 | probe_awk_functions | AWK | ported | the store node count is the distinct QNs of the defs (a) |
| gpa:290 | probe_awk_three_functions | AWK | ported | the store node count is the distinct QNs of the defs (a) |
| gpa:302 | probe_awk_no_type_nodes | AWK | ported | the store node count is the distinct QNs of the defs (a) |
| gpa:848 | probe_fish_function_node | Fish | ported | the store node count is the distinct QNs of the defs (a) |
| gpa:863 | probe_fish_two_functions | Fish | ported | the store node count is the distinct QNs of the defs (a) |
| gpa:879 | probe_fish_no_type_nodes | Fish | ported | the store node count is the distinct QNs of the defs (a) |
| gpb:865 | powershell_function_nodes | PowerShell | ported | the store node count is the distinct QNs of the defs (a) |
| gpb:887 | powershell_class_node | PowerShell | ported | the store node count is the distinct QNs of the defs (a) |
| gpb:907 | powershell_using_import_extracted | PowerShell | ported |  |
| gpb:926 | powershell_class_inheritance_extracted | PowerShell | ported |  |
| gpb:957 | powershell_inherits_edge | PowerShell | ported | the INHERITS edge is graph::build's; the base names are asserted (a) |
| gpc:493 | starlark_function_nodes | Starlark | ported | the store node count is the distinct QNs of the defs (a) |
| gpc:514 | starlark_load_not_extracted | Starlark | ported |  |
| gpc:529 | starlark_star_extension_function_nodes | Starlark | ported | the store node count is the distinct QNs of the defs (a) |
| gpc:634 | tcl_proc_nodes | Tcl | ported | the store node count is the distinct QNs of the defs (a) |
| gpc:655 | tcl_namespace_node | Tcl | ported | the store node count is the distinct QNs of the defs (a) |
| gpc:671 | tcl_source_not_extracted | Tcl | ported |  |
| gpc:903 | zsh_function_nodes | Zsh | ported | the store node count is the distinct QNs of the defs (a) |
| gpc:926 | zsh_function_shorthand | Zsh | ported | the store node count is the distinct QNs of the defs (a) |
| gpc:943 | zsh_source_not_extracted | Zsh | ported |  |
| gpd:260 | probe_assembly_label_function | Assembly | ported | the store node count is the distinct QNs of the defs (a) |
| gpd:273 | probe_assembly_multiple_labels | Assembly | ported | the store node count is the distinct QNs of the defs (a) |
| gpd:291 | probe_assembly_no_type_nodes | Assembly | ported | the store node count is the distinct QNs of the defs (a) |
| gpd:313 | probe_bicep_function | Bicep | ported | the store node count is the distinct QNs of the defs (a) |
| gpd:327 | probe_bicep_resource_node | Bicep | ported | the store node count is the distinct QNs of the defs (a) |
| gpd:345 | probe_bicep_module_import | Bicep | ported | the IMPORTS edge is the resolver's; the import fact is asserted (a) |
| gpd:926 | probe_nasm_label_function | NASM | ported | the store node count is the distinct QNs of the defs (a) |
| gpd:942 | probe_nasm_struc_node | NASM | ported | the store node count is the distinct QNs of the defs (a) |
| gpd:961 | probe_nasm_include_edge | NASM | ported | the IMPORTS edge is the resolver's; the import fact and the call scope are asserted (a) |
| gpe:1184 | probe_jinja2_no_crash_j2 | Jinja2 | ported | the store node count is the distinct QNs of the defs (a) |
| gpe:1198 | probe_jinja2_extends_no_imports_edge | Jinja2 | ported |  |
| gpe:1220 | probe_jinja2_macro_no_crash | Jinja2 | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:189 | probe_hcl_resource_nodes | HCL | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:203 | probe_hcl_class_node | HCL | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:224 | probe_hcl_module_block_node | HCL | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:247 | probe_hcl_infra_maps_edge | HCL | N/A(a) | asserts an INFRA_MAPS edge to a Route node (`infra_maps`); routes and infrastructure bindings are dropped fields (design D4) |
| gpf:264 | probe_hcl_no_spurious_imports | HCL | ported |  |
| gpf:286 | probe_hcl_nested_blocks_are_not_classes | HCL | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:309 | probe_tofu_file_indexed | HCL | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:320 | probe_tfvars_file_indexed | HCL | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:911 | probe_tfvars_values_mint_no_route | HCL | N/A(a) | asserts the graph holds no Route for a `.tfvars` string value (`gpf_graph_mentions`); routes are a dropped field (design D4) |
| gpf:1726 | probe_mcp_trace_deploy | Bash | N/A(a) | asserts `trace_path mode=deploy` over DEPLOYS and SPAWNS edges; the MCP trace tool and the infrastructure passes are not in v1 (design D4) |
| gpf:2016 | probe_image_without_registry_host_stays_unknown | Dockerfile | N/A(a) | asserts Image nodes and their registry property built from FROM lines, K8s containers, and compose services; image nodes are a dropped infrastructure pass (design D4) |
| gpf:2052 | probe_dockerfile_variants_are_dockerfiles | Dockerfile | N/A(a) | asserts Image nodes (`GPF_ASSERT_IMAGES`) of variant-named build files; the variant name rule is in lang:553 and the QN rule is in the FQN tests |
| gpf:2074 | probe_dockerfile_entrypoint_runs | Dockerfile | N/A(a) | asserts SPAWNS edges from a Dockerfile entrypoint to scripts, Go mains, and Process nodes (`GPF_ASSERT_RUNS`); the process-spawn pass is dropped (design D4) |
| gpf:2288 | probe_shell_docker_builds_build_images | Bash | N/A(a) | asserts BUILDS edges from container build commands to Image nodes; process-spawn and image facts are dropped (design D4) |
| gpf:2467 | probe_container_env_sets_scoped_envvars | Dockerfile | N/A(a) | asserts EnvVar nodes and env_set edges of Dockerfile, K8s, and compose environments (`gpf_env_setters`); environment accesses are a dropped field (design D4) |
| gpf:2885 | probe_terraform_refs_resolve_in_their_module | HCL | N/A(a) | asserts USAGE and DEPENDS_ON edges between Terraform blocks (`gpf_tf_refs`); the Terraform pass (pass_terraform.c) is not in v1 (design D4) |
| gpf:2936 | probe_terraform_module_files_extract_no_generic_refs | HCL | ported | the usage counts are dropped value usages; the call counts and defs are asserted (a) |
| gpf:2997 | probe_terraform_module_calls_import_their_source | HCL | N/A(a) | asserts IMPORTS edges to a Folder and USAGE edges to outputs (`gpf_tf_modules`); the Terraform pass is not in v1 (design D4) |
| gpf:3072 | probe_terraform_tfvars_override_their_variables | HCL | N/A(a) | asserts OVERRIDES edges from `.tfvars` Variables to `variable` blocks; the Terraform pass is not in v1 (design D4) |
| gpf:3132 | probe_terragrunt_units_compose_their_files | HCL | N/A(a) | asserts Terragrunt IMPORTS and DEPENDS_ON edges between units; the Terraform pass is not in v1 (design D4) |
| gpf:3288 | probe_terraform_kubernetes_objects_are_resources | HCL | N/A(a) | asserts K8s Resource nodes and DEPLOYS edges minted from kubernetes_* blocks; the infrastructure pass is not in v1 (design D4) |
| gpf:3583 | probe_ansible_kube_tasks_deploy_their_templates | Bash | N/A(a) | asserts DEPLOYS edges from Ansible tasks to templates; an Ansible YAML pass, no B7 language branch (design D4) |
| gpf:3696 | probe_script_http_request_calls_its_route | Bash | N/A(a) | asserts HTTP_CALLS edges from curl and wget commands to Route nodes; routes and call arguments are dropped fields (design D4) |
| gpf:3855 | probe_shell_kubectl_deploys_what_it_applies | Bash | N/A(a) | asserts DEPLOYS edges from kubectl commands to manifests; the process-spawn and infrastructure passes are dropped (design D4) |
| gpf:3892 | probe_shell_helm_deploys_its_chart | Bash | N/A(a) | asserts DEPLOYS edges from helm commands to Chart nodes; the process-spawn and infrastructure passes are dropped (design D4) |
| gpf:3933 | probe_shell_paths_follow_the_script | Bash | N/A(a) | asserts constant propagation of shell paths into DEPLOYS edges; the process-spawn pass is dropped (design D4) |
| gpf:3976 | probe_shell_programs_by_path_spawn | Bash | N/A(a) | asserts SPAWNS edges to Process nodes (`GPF_ASSERT_SPAWNS`); the process-spawn pass is dropped (design D4) |
| gpf:4005 | probe_make_programs_by_path_spawn | Makefile | N/A(a) | asserts SPAWNS edges from Make recipes to Process nodes (`GPF_ASSERT_SPAWNS`); the process-spawn pass is dropped (design D4) |
| gpf:4055 | probe_ci_and_scripts_run_scripts | Bash | N/A(a) | asserts SPAWNS edges from scripts and CI steps to scripts; the process-spawn pass is dropped (design D4) |
| gpf:4183 | probe_make_rules_have_a_node_per_target | Makefile | ported | the `fn` and `import` model is asserted; the SPAWNS edges (`GPF_ASSERT_RUNS`) are a dropped pass (a) |
| gpf:4229 | probe_make_targets_spawn_their_rules | Makefile | N/A(a) | asserts only SPAWNS edges from `make TARGET` commands to rules (`GPF_ASSERT_RUNS`); the process-spawn pass is dropped (design D4) |
| gpf:4286 | probe_terraform_helm_release_deploys_its_chart | HCL | N/A(a) | asserts DEPLOYS edges from helm_release blocks to Chart nodes; the infrastructure pass is not in v1 (design D4) |
| gpf:4938 | probe_external_chart_identity_is_its_publisher | HCL | N/A(a) | asserts the QN of external Chart nodes across Chart.yaml, kustomize, Flux, and Terraform; the infrastructure pass is not in v1 (design D4) |
| gpf:5023 | probe_kustomize_remote_base_names_no_symbol | Bash | N/A(a) | asserts the import resolver links no symbol from a kustomize remote base; kustomize files and the resolver guess are not in v1 (design D4) |
| gpf:5132 | probe_nix_attrset_node | Nix | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:5152 | probe_nix_let_binding | Nix | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:5169 | probe_nix_import_edge | Nix | ported | the IMPORTS edge is the resolver's; the import fact is asserted (a) |
| gpf:5194 | probe_nickel_record_node | Nickel | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:5214 | probe_nickel_let_fn | Nickel | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:5227 | probe_nickel_import_edge | Nickel | ported | the IMPORTS edge is the resolver's; the import fact is asserted (a) |
| gpf:5620 | probe_cmake_function_node | CMake | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:5637 | probe_cmake_macro_node | CMake | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:5654 | probe_cmake_include_edge | CMake | ported | the IMPORTS edge is the resolver's; the import fact is asserted (a) |
| gpf:5675 | probe_cmake_subdirectory_edge | CMake | ported | the IMPORTS edge is the resolver's; the import fact is asserted (a) |
| gpf:5704 | probe_makefile_target_nodes | Makefile | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:5726 | probe_makefile_pattern_rule | Makefile | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:5744 | probe_makefile_include_edge | Makefile | ported | the IMPORTS edge is the resolver's; the import fact is asserted (a) |
| gpf:5775 | probe_meson_project_node | Meson | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:5806 | probe_meson_subdir_edge | Meson | ported | the IMPORTS edge is the resolver's; the import fact is asserted (a) |
| gpf:5831 | probe_gn_executable_node | GN | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:5848 | probe_gn_library_targets | GN | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:5865 | probe_gn_import_edge | GN | ported | the IMPORTS edge is the resolver's; the import fact is asserted (a) |
| gpf:5897 | probe_just_recipe_nodes | Just | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:5938 | probe_just_import_edge | Just | ported | the IMPORTS edge is the resolver's; the import fact is asserted (a) |
| gpf:5970 | probe_bitbake_recipe_node | BitBake | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:5995 | probe_bitbake_bbclass_node | BitBake | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:6017 | probe_bitbake_require_edge | BitBake | ported | the IMPORTS edge is the resolver's; the import fact is asserted (a) |
| gpf:6049 | probe_kconfig_config_entries | Kconfig | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:6069 | probe_kconfig_menu_block | Kconfig | ported | the store node count is the distinct QNs of the defs (a) |
| gpf:6090 | probe_kconfig_source_edge | Kconfig | ported | the IMPORTS edge is the resolver's; the import fact is asserted (a) |
| pc:371 | dockerfile_missing_final_newline_not_flagged_issue1610 | Dockerfile | ported |  |
| pc:387 | dockerfile_with_final_newline_still_clean_issue1610 | Dockerfile | ported |  |
| pc:402 | dockerfile_trailing_space_at_eof_not_flagged_issue1746 | Dockerfile | ported | the error range text is a dropped field (a) |
| pc:420 | dockerfile_trailing_space_with_final_newline_clean_issue1746 | Dockerfile | ported |  |
| pc:430 | dockerfile_without_trailing_space_at_eof_clean_issue1746 | Dockerfile | ported |  |
| pc:440 | dockerfile_crlf_trailing_space_at_eof_not_flagged_issue1746 | Dockerfile | ported |  |
| pc:451 | missing_final_newline_not_flagged_across_grammars_issue1610 | Tcl | ported | the Tcl and Fish rows; the go.mod and Hyprlang rows belong to other batches |
| pc:532 | makefile_unterminated_recipe_is_parsed_issue2078 | Makefile | ported |  |
| pc:587 | dockerfile_trailing_blank_at_eof_not_flagged_issue1746 | Dockerfile | ported |  |
| pc:891 | coverage_repeated_error_line_reports_one_range_issue963 | PowerShell | ported | `error_ranges` and `error_region_count` are dropped fields; `parse_incomplete` is asserted (a) |
| pc:905 | coverage_range_never_ends_past_the_last_line_issue963 | PowerShell | ported | `error_ranges` is a dropped field; `parse_incomplete` is asserted (a) |
| lang:147 | lang_ext_bash | Bash | ported |  |
| lang:151 | lang_ext_bash2 | Bash | ported |  |
| lang:249 | lang_ext_nix | Nix | ported |  |
| lang:381 | lang_ext_hcl | HCL | ported |  |
| lang:385 | lang_ext_hcl2 | HCL | ported |  |
| lang:392 | lang_ext_tofu_tfvars | HCL | ported |  |
| lang:401 | lang_ext_dockerfile | Dockerfile | ported |  |
| lang:463 | lang_ext_makefile | Makefile | ported |  |
| lang:467 | lang_ext_cmake | CMake | ported |  |
| lang:491 | lang_ext_meson | Meson | ported |  |
| lang:532 | lang_fn_makefile | Makefile | ported |  |
| lang:536 | lang_fn_gnumakefile | Makefile | ported |  |
| lang:540 | lang_fn_makefile_lower | Makefile | ported |  |
| lang:544 | lang_fn_cmake | CMake | ported |  |
| lang:548 | lang_fn_dockerfile | Dockerfile | ported |  |
| lang:553 | lang_fn_dockerfile_variants | Dockerfile | ported |  |
| lang:571 | lang_fn_short_names_read_in_bounds | Dockerfile | ported |  |
| lang:585 | lang_fn_meson_build | Meson | ported |  |
| lang:589 | lang_fn_meson_opts | Meson | ported |  |
| lang:593 | lang_fn_meson_opts_txt | Meson | ported |  |
| lang:900 | lang_ext_powershell | PowerShell | ported |  |
| lang:946 | lang_ext_fish | Fish | ported |  |
| lang:951 | lang_ext_awk | AWK | ported |  |
| lang:956 | lang_ext_zsh | Zsh | ported |  |
| lang:961 | lang_ext_tcl | Tcl | ported |  |
| lang:998 | lang_ext_nickel | Nickel | ported |  |
| lang:1054 | lang_ext_nasm | NASM | ported |  |
| lang:1059 | lang_ext_assembly | Assembly | ported |  |
| lang:1086 | lang_ext_jinja2 | Jinja2 | ported |  |
| lang:1155 | lang_ext_starlark | Starlark | ported |  |
| lang:1161 | lang_ext_bicep | Bicep | ported |  |
| lang:1197 | lang_ext_gn | GN | ported |  |
| lang:1203 | lang_ext_bitbake | BitBake | ported |  |
| lang:1289 | lang_ext_puppet | Puppet | ported |  |
| lang:1384 | lang_probe_bytes_follow_the_name | Makefile | N/A(c) | asserts `cbm_language_probe_bytes` per name (`Makefile` reads 0 bytes); the byte-probe IO of discovery is not ported (PORTING.md, LangSpec rows) |
| lang:1402 | lang_classify_matches_every_content_rule | BitBake | N/A(c) | asserts content classification (`.inc` as BitBake, a shebang as Bash) through a file probe; content disambiguation is not ported (PORTING.md, LangSpec rows) |
| lang:1473 | lang_classify_unreadable_content_keeps_the_name_default | BitBake | N/A(c) | asserts the default language of an unreadable `.inc` file; content disambiguation is not ported (PORTING.md, LangSpec rows) |
| lang:1489 | lang_classify_shebang_needs_the_whole_first_line | Bash | N/A(c) | asserts a shebang counts only when the whole first line was read, through the file probe; shebang detection is not ported (PORTING.md, LangSpec rows) |
| fqn:177 | fqn_compute_file_no_extension | Makefile | ported |  |
| fqn:384 | fqn_compute_no_ext | Makefile | ported |  |
| disc:2193 | shebang_bash_direct | Bash | N/A(c) | asserts discovery reads `#!/bin/bash` from a file named `bin/run`; the shebang probe is file IO of discovery and is not ported (PORTING.md, LangSpec rows) |
| disc:2223 | shebang_special_filename_authoritative | Makefile | N/A(c) | asserts a `Makefile` keeps its language beside a python shebang, through the file probe; shebang detection is not ported (PORTING.md, LangSpec rows) |
| reg:899 | cross_language_config_caller_drops_unique_name_too | Makefile | N/A(a) | asserts `cbm_suppress_cross_language_suffix_match` for Makefile and CMake callers; the registry strategies are replaced by the v1 resolvers (design D5) |
| reg:1185 | cross_language_suffix_match_drops_py_vs_js | Bash | N/A(a) | asserts `cbm_suppress_cross_language_suffix_match` with a Bash caller; the registry strategies are replaced by the v1 resolvers (design D5) |
| reg:1304 | call_onto_field_follows_language_and_shape | Bash | N/A(a) | asserts `cbm_call_onto_field_policy` for Bash callers; the registry call policy is replaced by the v1 resolvers (design D5) |
## Batch B10

Batch B10 ports the per-language special cases of GLSL, HLSL, Slang, WGSL, Verilog, SystemVerilog, VHDL, DeviceTree, Linker script, LLVM IR, TableGen, TLA+, QML, Pine, CFML, CFScript, ObjectScript (UDL and routine), and Beancount. Upstream is `d4980ad7570b`.

Tests:

- `tests/parity_b10.rs` ports the upstream test cases (inventory below). Run `cargo test -p gg-extract --features all-languages --test parity_b10`. The Verilog and ObjectScript cases need the heavy grammars.
- `tests/parity_b10_branches.rs` has one test for each special case that no upstream test pins.
- `tests/linked_rows.rs` keeps only the pair `("qml", "Class")` in `PENDING`. The fixture holds no `ui_inline_component`, and upstream names no class for a `ui_object_definition`.

### Design

- Owner of the C-family shader rows (GLSL, HLSL, Slang): `lang/c_family.rs`. The enum `Lang` gets three variants. `cbm_is_c_preprocessor_lang` (helpers.c:1176) excludes HLSL and Slang, while `cbm_conditional_block_types` (lang_specs.c:2764) includes them. So `Lang::preprocessor` (macro defs) and the new `Lang::conditional` (member walk) are two predicates. GLSL takes the C parameter and method-name branch (extract_defs.c:5511, 8622). The set of conditional kinds has one owner, `c_family::is_conditional`. `lang/b1.rs` exposes the module to the B10 rows.
- Owner of Verilog and SystemVerilog: `lang/hdl.rs`. The first-leaf-identifier helper of upstream (extract_calls.c:1276) lives there too, because LLVM IR shares it.
- Owner of ObjectScript: `lang/objectscript.rs` (calls, type map, flat routine scope), with the member code in `objectscript_udl.rs`.
- Discarded alternative for ObjectScript: a hook per upstream branch inside `defs.rs`. The class members need the method, the field, and the label rules at once. One `members` hook keeps them with the row.

### New `LangHooks` fields

| Field | Upstream | Core call site |
|---|---|---|
| `pre_node` | `push_pre_node_scope` (extract_unified.c:2300), `handle_objectscript_type_map` (extract_unified.c:2703) | `unified::extract_unified`, after `pop_expired` and before `handle_calls` |
| `callee_resolve` | `resolve_objectscript_callee` (extract_calls.c:3821) | `calls::handle_calls`, after `extract_callee_name` |

New core data: `unified::TypeMap` and the field `Walk::type_map` (`os_type_map_t`, extract_unified.h:36). Both stay empty for every other row. The wave 2 consolidation merges `pre_node` with the B7 field `pre_scope` (the same upstream point, extract_unified.c:2700).

### Special cases by language

| Language | Upstream branch | State |
|---|---|---|
| GLSL | extract_defs.c:723, 5319, 5511, 5578, 8622; helpers.c:1155, 1178 | ported (`c_family` with `Lang::Glsl`) |
| GLSL | cbm.c:4573 (`cbm_mark_def_variants`) | N/A(a): platform variants are dropped (design D4); upstream gates the second pass to C, C++, and CUDA (cbm.c:3999) |
| HLSL | extract_defs.c:723, 5578; helpers.c:1155 | ported (`c_family` with `Lang::Hlsl`) |
| Slang | extract_defs.c:724, 5579; helpers.c:1156 | ported (`c_family` with `Lang::Slang`) |
| WGSL | extract_calls.c:1592 (`extract_wgsl_callee`) | ported (`callee`) |
| WGSL | extract_defs.c:8177 (`Struct` label) | ported (`class_label`) |
| Verilog | extract_defs.c:1116, 8035 | ported (`func_name`, `class_name`) |
| Verilog | extract_calls.c:1614, 2199 | ported (`callee`, `call_skip`) |
| Verilog | extract_usages.c:492 | N/A(a): value usages |
| SystemVerilog | extract_defs.c:1116, 8035; extract_calls.c:1614 | ported |
| SystemVerilog | extract_usages.c:497 | N/A(a): value usages |
| VHDL | extract_defs.c:1128, 8008 | ported (`func_name`, `class_name`) |
| VHDL | extract_calls.c:1620; extract_imports.c:3967 | ported (`callee`, `import`) |
| VHDL | extract_calls.c:4146, 4271; extract_usages.c:249, 496, 1727 | N/A(a): call descriptor, value usages |
| LLVM IR | extract_calls.c:1632; extract_unified.c:2572 | ported (`callee`, `boundary`) |
| LLVM IR | extract_calls.c:4175, 4235; extract_unified.c:2454; extract_usages.c:138, 500 | N/A(a): call descriptor, lexical scope ids, value usages |
| Linker script | extract_calls.c:1552 | ported (`callee`) |
| Linker script | extract_usages.c:166, 504, 1272 | N/A(a): value usages |
| TableGen | extract_imports.c:3943 | ported (`import`) |
| TLA+ | extract_imports.c:3964 | ported (`import`) |
| TLA+ | extract_usages.c:180, 477 | N/A(a): value usages |
| QML | extract_usages.c:108 | N/A(a): value usages |
| CFScript | extract_usages.c:109 | N/A(a): value usages |
| Pine | extract_defs.c:1079 | ported (`func_name`) |
| Pine | extract_usages.c:498 | N/A(a): value usages |
| CFML | extract_defs.c:12521; extract_unified.c:978 | ported (`def`, `func_qn`) |
| CFML | extract_imports.c:3989 (`parse_embedded_imports`) | ported (`import`: `embedded::parse_embedded_imports`, wave 2 consolidation) |
| CFML | extract_usages.c:195, 902 | N/A(a): value usages, lexical bindings |
| DeviceTree, Beancount | none upstream | nothing to port |
| ObjectScript UDL | extract_defs.c:756, 768, 4579, 5501, 7890, 8663, 8674, 8735, 8941, 11060, 11089, 11899 | ported (`func_name`, `bases`, `func_params`, `class_name`, `members`) |
| ObjectScript UDL | extract_calls.c:1674, 3821; extract_unified.c:737, 948, 1138, 2465, 2517 | ported (`callee`, `callee_resolve`, `pre_node`, `func_qn`, `class_qn`, `boundary`) |
| ObjectScript routine | extract_defs.c:750, 5495, 5498; extract_calls.c:1674; extract_unified.c:737, 951, 2300, 2465 | ported (`func_name`, `func_params`, `callee`, `pre_node`, `func_qn`, `boundary`) |
| ObjectScript | extract_defs.c:5148 (parameter types), `docstring` JSON and `body_tokens` of Storage and Trigger members | N/A(a): dropped fields |
| ObjectScript | extract_calls.c:3856 (macro table), 4089, 4239, 4515, 4543; extract_usages.c:197, 198, 505, 507, 2735 | N/A: macro table is a cross-file pipeline input (D4); call descriptor, call arguments, value usages (a) |
| ObjectScript | `iris_export_xml.c` (Studio Export XML transcoder) | not ported: a pipeline pre-pass (`pass_definitions.c:864`), no extractor branch |

### Parity inventory

Count: see the table. The id is `<file>:<line>` of the upstream `TEST`, or `<file>:<language>` for a table row. The prefixes are `ext` (`test_extraction.c`), `gr` (`test_grammar_regression.c`), `lbl` (`test_grammar_labels.c`), `gpb`, `gpc`, `gpd`, `gpf`, `gpg` (`test_grammar_probe_*.c`), `cv` (`test_conditional_variants.c`), `lc` (`test_lang_contract.c`), `lang` (`test_language.c`), and `pipe` (`test_pipeline.c`). For an N/A row, the note is the justification.

| Id | Name | Language | Disposition | Note |
|---|---|---|---|---|
| ext:432 | extract_qml_issue42 | QML | ported |  |
| ext:461 | extract_cfscript_issue38 | CFScript | ported |  |
| ext:482 | extract_cfml_tag_issue38 | CFML | ported |  |
| ext:502 | extract_cfml_embedded_cfscript_defs | CFML | ported |  |
| ext:3084 | glsl_shader | GLSL | ported |  |
| ext:8699 | extract_c_macro_qn_is_fenced_c1 | GLSL | N/A(a) | asserts `Macro` defs, `#macro` QNs, and `variants`; macro defs and variants are dropped (D4); the C rows of the case are in `parity_b1.rs` |
| gr:glsl | grammar_regression_all glsl | GLSL | ported |  |
| gr:hlsl | grammar_regression_all hlsl | HLSL | ported |  |
| gr:slang | grammar_regression_all slang | Slang | ported |  |
| gr:systemverilog | grammar_regression_all systemverilog | SystemVerilog | ported |  |
| gr:verilog | grammar_regression_all verilog | Verilog | ported |  |
| gr:vhdl | grammar_regression_all vhdl | VHDL | ported |  |
| gr:wgsl | grammar_regression_all wgsl | WGSL | ported |  |
| gr:tlaplus | grammar_regression_all tlaplus | TLA+ | ported |  |
| gr:llvm_ir | grammar_regression_all llvm | LLVM IR | ported |  |
| gr:tablegen | grammar_regression_all tablegen | TableGen | ported |  |
| gr:cfml | grammar_regression_all cfml | CFML | ported |  |
| gr:cfscript | grammar_regression_all cfscript | CFScript | ported |  |
| gr:qml | grammar_regression_all qml | QML | ported |  |
| gr:pine | grammar_regression_all pine | Pine | ported |  |
| gr:beancount | grammar_regression_all beancount | Beancount | ported |  |
| gr:linkerscript | grammar_regression_all linkerscript | Linker script | ported |  |
| gr:devicetree | grammar_regression_all devicetree | DeviceTree | ported |  |
| lbl:glsl | grammar_label_goldens glsl | GLSL | ported |  |
| lbl:hlsl | grammar_label_goldens hlsl | HLSL | ported |  |
| lbl:slang | grammar_label_goldens slang | Slang | ported |  |
| lbl:systemverilog | grammar_label_goldens systemverilog | SystemVerilog | ported |  |
| lbl:verilog | grammar_label_goldens verilog | Verilog | ported |  |
| lbl:vhdl | grammar_label_goldens vhdl | VHDL | ported |  |
| lbl:wgsl | grammar_label_goldens wgsl | WGSL | ported |  |
| lbl:tlaplus | grammar_label_goldens tlaplus | TLA+ | ported |  |
| lbl:llvm_ir | grammar_label_goldens llvm | LLVM IR | ported |  |
| lbl:tablegen | grammar_label_goldens tablegen | TableGen | ported |  |
| lbl:cfml | grammar_label_goldens cfml | CFML | ported |  |
| lbl:cfscript | grammar_label_goldens cfscript | CFScript | ported |  |
| lbl:qml | grammar_label_goldens qml | QML | ported |  |
| lbl:pine | grammar_label_goldens pine | Pine | ported |  |
| lbl:beancount | grammar_label_goldens beancount | Beancount | ported |  |
| lbl:linkerscript | grammar_label_goldens linkerscript | Linker script | ported |  |
| lbl:devicetree | grammar_label_goldens devicetree | DeviceTree | ported |  |
| lbl:code_defs | grammar_code_extracts_defs (this batch's rows) | Pine | ported |  |
| gpb:163 | glsl_function_nodes | GLSL | ported |  |
| gpb:180 | glsl_struct_node | GLSL | ported |  |
| gpb:204 | glsl_vertex_shader_functions | GLSL | ported |  |
| gpb:288 | hlsl_function_nodes | HLSL | ported |  |
| gpb:308 | hlsl_struct_node | HLSL | ported |  |
| gpb:332 | hlsl_compute_shader_function | HLSL | ported |  |
| gpc:237 | slang_function_nodes | Slang | ported |  |
| gpc:256 | slang_struct_node | Slang | ported |  |
| gpc:274 | slang_shader_entry_point | Slang | ported |  |
| gpc:295 | slang_include_import | Slang | ported |  |
| gpc:818 | wgsl_function_nodes | WGSL | ported |  |
| gpc:837 | wgsl_entry_point_functions | WGSL | ported |  |
| gpc:865 | wgsl_struct_node | WGSL | ported |  |
| gpc:885 | wgsl_enable_directive_extracted | WGSL | ported |  |
| gpd:378 | probe_cfml_function_tag | CFML | ported |  |
| gpd:391 | probe_cfml_two_functions | CFML | ported |  |
| gpd:409 | probe_cfml_no_type_nodes | CFML | ported |  |
| gpd:429 | probe_cfscript_functions | CFScript | ported |  |
| gpd:447 | probe_cfscript_no_import_edges | CFScript | ported | the import facts, not the IMPORTS edges (c) |
| gpd:745 | probe_llvmir_function | LLVM IR | ported |  |
| gpd:759 | probe_llvmir_two_functions | LLVM IR | ported |  |
| gpd:779 | probe_llvmir_no_type_nodes | LLVM IR | ported |  |
| gpd:1266 | probe_pine_function | Pine | ported |  |
| gpd:1285 | probe_pine_type_node | Pine | ported |  |
| gpd:1314 | probe_qml_function | QML | ported |  |
| gpd:1338 | probe_qml_imports_edge | QML | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`) |
| gpd:1448 | probe_tablegen_def_node | TableGen | ported |  |
| gpd:1462 | probe_tablegen_class_node | TableGen | ported |  |
| gpd:1481 | probe_tablegen_include_edge | TableGen | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`); the import facts are in `parity_b10_branches.rs` |
| gpd:1511 | probe_tlaplus_operator | TLA+ | ported |  |
| gpd:1528 | probe_tlaplus_extends_edge | TLA+ | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`); the import facts are in `parity_b10_branches.rs` |
| gpd:1552 | probe_tlaplus_no_type_nodes | TLA+ | ported |  |
| gpd:1648 | probe_vhdl_entity_node | VHDL | ported |  |
| gpd:1668 | probe_vhdl_subprogram | VHDL | ported |  |
| gpd:1688 | probe_vhdl_use_imports_edge | VHDL | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`); the import facts are in `parity_b10_branches.rs` |
| gpf:5538 | probe_devicetree_root_node | DeviceTree | ported |  |
| gpf:5556 | probe_devicetree_child_nodes | DeviceTree | ported |  |
| gpf:5586 | probe_devicetree_include_edge | DeviceTree | N/A(c) | asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`) |
| gpg:1004 | probe_linkerscript_module_only | Linker script | ported |  |
| gpg:1020 | probe_linkerscript_memory_sections | Linker script | ported |  |
| lc:997 | contract_calls_breadth (this batch's rows) | GLSL | ported |  |
| lc:746 | contract_all_grammars_in_graph | GLSL | N/A(c) | indexes the fixture of every grammar through the production pipeline; the extraction half is `grammar_regression_all` |
| lang:302 | lang_* extension rows (.v, .sv, .glsl, .vert, .frag, .qml, .cfc, .cfm, .wgsl, .hlsl, .vhd, .dts, .ld) | GLSL | N/A(c) | tests `cbm_language_for_extension` of `language.c` and the `.cfc` and `.cls` content rules; the registry test of `plugin.rs` covers the extensions, the content rules are not ported |
| pipe:2063 | pipeline_objectscript_export_preserves_calls_sequential_parallel | ObjectScript UDL | N/A(c) | drives the sequential and parallel index pipeline over Studio Export XML (`cbm_iris_export_to_udl`, `src/pipeline/pass_definitions.c:864`) |
| ext:11068 | iris_export_xml_simple_class | ObjectScript UDL | N/A(c) | tests `cbm_iris_export_to_udl` (`iris_export_xml.c`), the Studio Export XML to UDL text transcoder that the index pipeline runs before extraction; it is no extractor branch and not ported (PORTING.md, Batch B10) |
| ext:11099 | iris_export_xml_classmethod | ObjectScript UDL | N/A(c) | tests `cbm_iris_export_to_udl` (`iris_export_xml.c`); the pipeline transcoder is not ported |
| ext:11133 | iris_export_xml_property_parameter_index | ObjectScript UDL | N/A(c) | tests `cbm_iris_export_to_udl` (`iris_export_xml.c`); the pipeline transcoder is not ported |
| ext:11165 | iris_export_xml_calls_extracted | ObjectScript UDL | N/A(c) | tests `cbm_iris_export_to_udl` and then extracts its output; the pipeline transcoder is not ported (the UDL extraction half is `objectscript_udl_calls_typed_new`) |
| ext:11193 | iris_export_xml_multi_class | ObjectScript UDL | N/A(c) | tests `cbm_iris_export_to_udl` (`iris_export_xml.c`); the pipeline transcoder is not ported |
| ext:10881 | objectscript_macro_expand_system | ObjectScript UDL | N/A(c) | needs the system macro table (`cbm_macro_table_init_system`, `macro_table.c`), a cross-file input of the index pipeline like `return_type_table` (D4) |
| ext:10978 | objectscript_macro_expand_local | ObjectScript UDL | N/A(c) | needs a macro table parsed from an `.inc` file (`cbm_parse_inc_file`); the macro table is a cross-file pipeline input (D4) |
| ext:11003 | objectscript_macro_constant_no_extra_call | ObjectScript UDL | N/A(c) | needs a macro table parsed from an `.inc` file (`cbm_parse_inc_file`); the macro table is a cross-file pipeline input (D4) |
| ext:2648 | verilog_module | Verilog | ported |  |
| gpd:1576 | probe_verilog_module_node | Verilog | ported |  |
| gpd:1599 | probe_verilog_function | Verilog | ported |  |
| gpd:1619 | probe_verilog_sv_extension | Verilog | ported |  |
| cv:408 | cv_verilog_ifdef | Verilog | ported | the identity only; the `variants` spans are a store feature (a) |
| ext:10443 | objectscript_udl_method_return_type | ObjectScript UDL | ported |  |
| ext:10467 | objectscript_udl_scalar_return_type_not_resolved | ObjectScript UDL | ported |  |
| ext:10492 | objectscript_udl_class | ObjectScript UDL | ported |  |
| ext:10502 | objectscript_udl_methods_after_goto_label | ObjectScript UDL | ported |  |
| ext:10531 | objectscript_udl_methods | ObjectScript UDL | ported |  |
| ext:10553 | objectscript_udl_base_classes | ObjectScript UDL | ported |  |
| ext:10575 | objectscript_udl_multiple_bases | ObjectScript UDL | ported |  |
| ext:10596 | objectscript_udl_properties | ObjectScript UDL | ported |  |
| ext:10632 | objectscript_udl_query_member | ObjectScript UDL | ported |  |
| ext:10647 | objectscript_udl_index_member | ObjectScript UDL | ported |  |
| ext:10661 | objectscript_udl_xdata_member | ObjectScript UDL | ported |  |
| ext:10674 | objectscript_udl_trigger_member | ObjectScript UDL | ported |  |
| ext:10687 | objectscript_udl_trigger_body_quit | ObjectScript UDL | ported | `docstring` JSON assertions omitted (a) |
| ext:10711 | objectscript_udl_trigger_body_tokens | ObjectScript UDL | ported | `docstring` and `body_tokens` assertions omitted (a) |
| ext:10740 | objectscript_udl_self_call_relative_dot_method | ObjectScript UDL | ported |  |
| ext:10763 | objectscript_udl_calls_typed_new | ObjectScript UDL | ported |  |
| ext:10781 | objectscript_udl_ensemble_production_def_parses_items | ObjectScript UDL | ported |  |
| ext:10803 | objectscript_udl_ensemble_production_def_hs_settings | ObjectScript UDL | ported |  |
| ext:10826 | objectscript_udl_ensemble_production_def_absent_no_error | ObjectScript UDL | ported |  |
| ext:10842 | objectscript_udl_calls_typed_param | ObjectScript UDL | ported |  |
| ext:10859 | objectscript_udl_calls_typed_property | ObjectScript UDL | ported |  |
| ext:10954 | objectscript_data_flows_class_method_args | ObjectScript UDL | ported | call argument assertions omitted (a) |
| ext:11028 | objectscript_data_flows_instance_method_args | ObjectScript UDL | ported | call argument assertions omitted (a) |
| ext:10612 | objectscript_routine_tags | ObjectScript routine | ported |  |

## Wave 2 consolidation

The batches B6 to B10 added hooks in parallel. The wave 2 consolidation gives each upstream behaviour of these batches one `LangHooks` field and one core call site, as the wave 1 consolidation did for B1 to B5. The top of `src/spec.rs` lists the shared hooks.

### Hook fields

| Former fields | Current field | Rule |
|---|---|---|
| B7 `pre_scope`, B10 `pre_node` | `pre_node(ctx, walk, node, ancestors, depth)` | One upstream point: `push_pre_node_scope` and `handle_objectscript_type_map` (extract_unified.c:2700-2703). NASM and ObjectScript use it. |
| B6 `call_skip_in(node, ancestors)`, wave 1 `call_skip(ctx, node)` | `call_skip(ctx, node, ancestors)` | One upstream function: `call_node_is_definition_container` (extract_calls.c:743). Julia and Wolfram read the ancestors. |
| B6 `ddl_class_def`, the B8 and B9 config class defs through `def` | `class_def(ctx, node) -> Flow` | One upstream branch point: the head of `extract_class_def` (extract_defs.c:7857-7862), `extract_config_class_def` and `extract_sql_ddl_class_def`. TOML, INI, XML, Markdown, HCL, and SQL use it. The class walk then names the scope and descends as for every class node (extract_defs.c:12654). |
| B6 `parse_ranges`, B5 `source_views` | unchanged | Two upstream points: the parse ranges before the first parse (cbm.c:3793) and the branch views after the raw extraction (cbm.c:3885). |
| none | `post_extract` (B1 region) | The passes after the raw extraction (cbm.c:3981-4432): the C, C++, and CUDA second pass and the projection rescue. |

Discarded alternative for `class_def`: keep the config defs on the per-node `def` hook. That hook copied the child descent of the generic class walk into three helpers (`b8_common`, `b9_common`, `hcl`), and the copies differed from upstream for a class node with a body.

### Shared helpers moved to the core

- `helpers::{walk_all, walk_named, first_leaf_identifier}`. The copies in `b4_common`, `b6_common` (deleted), `b7_common` (`walk_preorder`), and `hdl` are gone. `walk_preorder` returned `true` to descend; `walk_all` returns `true` to skip the children. `b5_common::preorder` collects through `walk_all`.
- `imports::{push_path_import, push_string_descendant_import}`. The copies in `b4_common`, `b7_common`, and `tablegen` are gone. `b7_common::push_module` was `imports::push_import`.
- `defs::{qn_safe_segment, push_simple_class_def}`. Four copies of `qn_safe_segment` and two of `push_simple_class_def` are gone.
- `defs::find_base_from_children`. The B2 copy is gone.
- The `#[path = "b4_common.rs"]` include of `lang/b9.rs` (`clippy::duplicate_mod`) is gone.

### Core paths that replace row compensations

| Core path | Upstream | Removed row compensation |
|---|---|---|
| `defs::extract_class_variables` skips a member that `extract_class_fields` made a Field | extract_defs.c:11466 | Solidity `vars` |
| `defs::extract_base_classes` ends with `find_base_from_children` | extract_defs.c:4191, 4846 | Solidity `bases`; the B2 copy of the fallback |
| `calls::callee_from_fields` reads an R `extract_operator` for every row | extract_calls.c:314 | R `callee_first` |

Upstream applies the three paths to every language without a gate, so the core does too. A probe of the generic rows that can reach the paths (Python, GDScript, D, QML, MATLAB, Ruby, Crystal, Mojo, ObjC, Go, Solidity, R, Pine, templ, Fortran) shows no output change. No row version changes.

### CFML embedded scripts

The CFML row sets `import: embedded::parse_embedded_imports` (extract_imports.c:3989). The `<cfscript>` bodies are parsed again with the CFScript grammar. The parity case ext:502 is ported. After wave 2, the CFML row version was 3.

### Preprocessed second pass (C, C++, CUDA)

Owner: `lang/c_preprocessed.rs`, a child module of `c_family`. Seam: the row hook `post_extract`. It runs after the raw definitions, imports, unified walk, and branch views, and before the coverage signal, in upstream order.

Data flow:

1. `gg_simplecpp::export_macro_candidates` collects the export-macro names of the raw source (#1989).
2. `gg_simplecpp::preprocess_with_map` expands the source. The file name is the repo-relative path. The header map is empty and the extra defines are none, as in the upstream test runs. The port reads no file.
3. The parser reads the expanded text without the virtual final newline (cbm.c:4024). The unified walk on the expanded tree appends its calls and usages to the facts: the macro-hidden calls. Their scopes are QNs, so they need no line map.
4. When the raw tree has an error or the source has export-macro candidates, the definitions pass runs on the expanded tree. `remap` (`cbm_remap_preprocessed_def`) gives each expanded def its original lines. `rescue` keeps a def under the #961 rules (it overlaps a raw error region) and the #1989 rules (it replaces a raw def named as a candidate, it corrects a raw misparse label, or it nests in a rescued def). The name-on-line, shape, and QN gates, the mis-nested twin rule, the phantom-base rule, and the requalify pass follow cbm.c:4095-4325. The raw `Macro` defs take part as upstream raw defs do, and the kept ones go back to `ExtractCtx::macros`.
5. When the expanded root is not an ERROR, the Phase 2 line map goes to `ExtractCtx::pp_line_map` (cbm.c:4352).
6. `rescue_from_projection` (cbm.c:4432) runs last. Its "QN already held" gate now sees the module variables and the second-pass defs.

Not ported: the C language-server pass on the expanded source (cbm.c:4074) and the source-origin stamps (design D4).

Discarded alternative: run the second pass in `defs_done`. The definitions pass ends before the imports and the unified walk, so the calls of the expanded tree and the module variables would come in a different order than upstream.

`gg-simplecpp` is a plain dependency of `gg-extract`. A `dep:` entry in a `lang-*` feature would mark the C++ grammar as crate-backed in `build.rs`. After wave 2, the C, C++, and CUDA row versions were 3.

### Coverage signal (B1-2)

Owner: `coverage.rs`. `extract_with` asks it once, after every pass, for every row (cbm.c:4518):

1. The top-most ERROR and MISSING regions of the raw tree, with the EOF terminator rule and the cap of 256 ranges.
2. The recovered-region subtraction (#963): the lines that a multi-line def starting in a region covers are not a miss.
3. The Phase 2 refinement, when the row gave a line map: a region keeps only the lines that the expanded parse did not explain, and the top-level calls of a file macro (#949).
4. The file-macro subtraction (#1071): a region inside a function body that holds a call of a function-like `Macro` def of the file is not a miss.

`parse_incomplete` is true when a range is left or the cap dropped one. A C preprocessor row keeps its `Macro` defs on `ExtractCtx::macros` for steps 2 to 4. Before wave 2, `parse_incomplete` was `root.has_error()`. The change is in the core. No parity result of another language changes, so B1-2 is closed. `parse_incomplete` is not graph output, so no row version changes for it.

### Routing by name and path

`Registry::for_path` ports `lang_for_filename` (language.c:1006). The most specific rule wins, in this order:

1. A key with a `/` that ends the path: `.ssh/config` selects `sshconfig` (language.c:756).
2. A key equal to the file name (`FILENAME_TABLE`, language.c:726).
3. A file name that starts with `.env.` selects `dotenv` (language.c:1022).
4. A Dockerfile or Containerfile name variant selects `dockerfile` (`lang_dockerfile_variant`, language.c:981): `Dockerfile.dev`, `Dockerfile-test`, `Containerfile_arm64`. A `.dockerignore` file and a name whose last extension is a known extension (`Dockerfile.j2`) are not variants.
5. A compound extension, from the first dot to the last (`COMPOUND_EXT_TABLE`, language.c:1046): `.blade.php` selects `blade`. The `diagram` entries select no plugin, because no row exists.
6. The last extension.

The rules name a row. A row that is not linked gives no plugin, as an upstream language with no parser does. Content probes (`.m`, `.cls`, `.inc`, `.cfc`, `.frm`, `.res`, shebangs, the ObjectScript export header) stay out of scope (design D4). `objc`, `systemverilog`, `gitignore`, `jsdoc`, `k8s`, and `objectscript_udl` have no route by name upstream, so they stay unrouted. The unit test `routing_by_name_and_path` in `plugin.rs` pins the rules. The parity cases lang:553, lang:571 (B7), and lang:605 (B3, B8) are ported. The rows `dockerfile`, `dotenv`, `blade`, and `sshconfig` bump their version, because the registry routes more files to them (design D3).

Known divergence: a whole-name key also matches as an extension (`x.Makefile` selects `makefile`). The rows keep one key list for both upstream tables, so the router cannot tell them apart. Upstream gives such a name no language.

### Tests

- The ignored `print_inventory` tests of the B2, B3, and B5 to B10 suites are deleted. The inventory meta-tests stay. The B10 meta-test now checks the note of a ported row.
- The B1 suite has no parity bug left: `parity_bug_b1_1` and `parity_bug_b1_2` are gone, and their 17 cases are ported.

## Signature type names (`signature-type-edges`)

Upstream records no type references of a signature. The change `signature-type-edges` adds the fact field `Def::type_refs` and the hook `LangHooks::type_refs`. `defs::new_def` calls the hook with the def node, so every def path fills the field. The graph builder turns each name into a `TYPE_REF` edge by name.

- `rust` and `rustai`: functions and methods (parameter types, return type, type-parameter bounds, `where` clause), named fields, tuple structs, enum variants, and type aliases. A path type gives its last segment. `Self` in an `impl` gives the head of the impl type. An associated type and the name of an associated-type binding give nothing.
- `typescript` and `tsx` (and a TypeScript block of `html`, `vue`, `svelte`, `astro`): functions and methods, interface bodies, class properties and signatures, and type aliases. A nested type keeps its dotted text. `arkts` copies the TypeScript hooks and sets `type_refs: None`.
- `python`: parameter and return annotations, and the annotations of direct attribute statements of a class body. A string annotation gives its content when the content is a dotted identifier. `Literal` arguments give nothing; `Annotated` gives its first argument.
- Every row drops primitive types, type parameters, its keywords, and its type-builtin list (`RUST_TYPE_BUILTINS`, `TS_TYPE_BUILTINS`, `PY_TYPE_BUILTINS`). The shared accumulator is `src/type_refs.rs`.
- Versions: `rust` 4, `rustai` 3, `typescript` 4, `tsx` 4, `python` 3, `html` 3, `vue` 3, `svelte` 3, `astro` 3.
