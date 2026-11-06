# Upstream parity (AC-18)

This file records the parity of `gg-extract` with the pinned upstream tests. It covers task slice 6 of `openspec/changes/add-giraph-v1/tasks.md` and design D4.

- Upstream: codebase-memory-mcp, MIT License, pinned commit `d4980ad7570b`.
- Upstream test files: `tests/test_extraction.c`, `tests/test_extraction_imports.c`, `tests/test_extraction_inheritance.c`, `tests/test_grammar_imports.c`, `tests/test_grammar_regression.c`, and `tests/grammar_cases.h`.
- The suite is `crates/gg-extract/tests/parity.rs` with the cases in `crates/gg-extract/tests/parity/`.
- Run it with `cargo test -p gg-extract --test parity`.
- The cases call `extract` with the project that the upstream test passes to `QnCtx`. Most cases use `t`. A few use `proj`, `test`, `testproj`, `reg`, or `imp`, as the upstream test does.

## Result

Inventory count: 169

| Disposition | Count |
|---|---|
| Ported and passing | 129 |
| N/A (a) dropped field | 31 |
| N/A (b) upstream `lsp/` pass | 0 |
| N/A (c) C memory, IO, or environment seam | 9 |
| FAIL (parity bug, test ignored) | 0 |
| Total | 169 |

JavaScript: 22 items. The batch B3 suite covers them (20 ported, 2 N/A(a)). They are listed at the end and are not in the inventory count.

## How the inventory is built

- The inventory covers every upstream `TEST` block that uses Python, TypeScript, or TSX. This includes blocks that mix one of them with JavaScript or another language: the port keeps the Python, TypeScript, and TSX part.
- A table-driven `TEST` block has no snippet of its own. The inventory lists its Python, TypeScript, and TSX rows instead, one entry per row. The row line is the line of the row in the upstream file. The rows come from `python_import_table`, `typescript_import_table`, `zero_imports_guard`, `inherit_python`, `inherit_typescript`, `inherit_tsx`, `grammar_regression_all`, and `grammar_imports_extracted`.
- Counts: 93 `TEST` blocks with their own snippet, and 76 table rows.
- The upstream tests call `cbm_extract_file` with an explicit language. The port selects the grammar from the file extension. Every case uses a path with the extension of its language.
- Upstream `ASSERT_FALSE(r->has_error)` has no counterpart. `extract` returns `Ok` or `Err`, and every case unwraps it.
- A case is ported when it asserts a retained field (design D4 table): the definitions, calls, imports, and usages. When a case also asserts a dropped field or C internals, the port keeps the retained assertions only. The Notes column names what the port omits.
- A case is N/A when every assertion that remains after the omissions is a precondition of a dropped-field assertion, such as "the definition exists, so its route can be read". Each N/A row names one reason letter and quotes the upstream assertion that justifies it.
- The reason letters are the ones of design D4: (a) the case asserts only dropped fields, (b) the case depends on the upstream `lsp/` pass, (c) the case tests C memory or IO internals, or an environment test seam. No case needs reason (b) alone: the cases that touch the `lsp/` pass (`ext:11778`) are also environment seams, so they carry (c).
- A case that fails is marked FAIL with a bug id. Its test is `#[ignore = "parity bug: <id>"]`.
- One scanned block is outside the inventory: `defs_push_cuts_multiline_names_and_rejects_js_literal_names` (`test_extraction.c:3535`). It calls the C helper `cbm_defs_push` on hand-built definitions and uses no grammar.

## Parity bugs

### PB-1: the extractor has no Python namespace facts (RESOLVED)

- Status: resolved by slice 5 (commit 57c02fb). `FileFacts.py_namespace` holds the full port of `cbm_extract_python_namespace_facts`. The six cases are ported and pass.

- Cases: `ext:12252`, `ext:12290`, `ext:12321`, `ext:12355`, `ext:12390`, `ext:12656`.
- Upstream: `CBMPyNamespaceFacts` (the ordered facts of one Python module: own definitions, imports, star imports, shadows, deletes, unknown effects, and the `__all__` operations).
- Design D4 lists this field as retained: `CBMPyNamespaceFacts` to `PyNamespace`, "Python export table (`__all__`, star imports)". The Python resolver of task 5.2 needs it.
- The port: `FileFacts` has no `py_namespace` field. `facts.rs` defines `Def`, `Call`, `Import`, and `Usage` only.
- Diff for `ext:12252`: upstream asserts 12 facts for `pkg/__init__.py`, from `OWN_DEF item` to `OWN_DEF Local`. The port gives none.
- Diff for `ext:12321`: upstream asserts 7 facts for the `__all__` source (`ALL_SET`, `ALL_SET`, `ALL_UNKNOWN`, `ALL_SET`, `ALL_APPEND`, `ALL_UNKNOWN`, `ALL_DELETE`). The port gives none.
- The retained assertions of these cases pass (definitions, `module_qn`, `parse_incomplete`).
- The expected facts are in the cases as data. The swap point is `py_namespace` in `tests/parity/support.rs`: render each fact of the new field there, and remove the ignore of `parity_bug_pb1`.

## Inventory

| Id | Upstream | Test | Language | Disposition | Notes |
|---|---|---|---|---|---|
| ext:163 | test_extraction.c:163 | extract_ts_factory_object_methods_issue341 | TypeScript | ported |  |
| ext:204 | test_extraction.c:204 | traversal_stack_not_in_result_arena_issue2010 | TypeScript | ported | arena byte budget omitted (c) |
| ext:782 | test_extraction.c:782 | python_class_base_extracted_bare | Python | ported |  |
| ext:1470 | test_extraction.c:1470 | python_annotated_instance_fields_exported_issue1277 | Python | ported | `field_types` assertions omitted (a) |
| ext:1521 | test_extraction.c:1521 | python_type_checking_imports_flagged_issue1277 | Python | ported |  |
| ext:1558 | test_extraction.c:1558 | python_type_checking_rebound_in_else_unrecorded_issue1277 | Python | ported |  |
| ext:1585 | test_extraction.c:1585 | python_function | Python | ported |  |
| ext:1597 | test_extraction.c:1597 | python_class | Python | ported |  |
| ext:1636 | test_extraction.c:1636 | ts_function | TypeScript | ported |  |
| ext:1647 | test_extraction.c:1647 | ts_class | TypeScript | ported |  |
| ext:1659 | test_extraction.c:1659 | body_tokens_type_identifier | TypeScript | N/A(a) | asserts only `defs.items[i].body_tokens` contains "SerializedResult"; body_tokens is dropped (design D4 table) |
| ext:2673 | test_extraction.c:2673 | python_decorator | Python | ported |  |
| ext:2685 | test_extraction.c:2685 | ts_interface | TypeScript | ported |  |
| ext:2697 | test_extraction.c:2697 | tsx_component | TSX | ported |  |
| ext:3450 | test_extraction.c:3450 | python_docstring | Python | ported | `docstring` assertion omitted (a) |
| ext:3734 | test_extraction.c:3734 | python_calls | Python | ported |  |
| ext:3746 | test_extraction.c:3746 | python_iris_classMethodValue | Python | ported |  |
| ext:3802 | test_extraction.c:3802 | python_iris_cls_receiver_is_class_aware | Python | ported |  |
| ext:3835 | test_extraction.c:3835 | python_iris_invokeClassMethod | Python | ported |  |
| ext:3858 | test_extraction.c:3858 | python_imports | Python | ported |  |
| ext:3883 | test_extraction.c:3883 | python_package_relative_import_paths | Python | ported |  |
| ext:4286 | test_extraction.c:4286 | embedded_structure_sibling_hosts_issue1807 | TypeScript | ported | Svelte, HTML, Astro hosts omitted (no grammar) |
| ext:4797 | test_extraction.c:4797 | python_init_module_qn_not_collide_with_folder | Python | ported |  |
| ext:4831 | test_extraction.c:4831 | python_init_nested_module_qn | Python | ported |  |
| ext:4901 | test_extraction.c:4901 | extract_python_nested_def_qualified_by_enclosing_def_issue1548 | Python | ported |  |
| ext:4953 | test_extraction.c:4953 | extract_python_nested_def_calls_attributed_to_it_issue1548 | Python | ported |  |
| ext:4984 | test_extraction.c:4984 | extract_python_decorated_nested_route_handler_issue1548 | Python | ported | `route_path`, `route_method` assertions omitted (a) |
| ext:5019 | test_extraction.c:5019 | extract_python_nested_class_issue1548 | Python | ported |  |
| ext:5051 | test_extraction.c:5051 | extract_python_nested_def_named_like_its_method_issue1548 | Python | ported | `is_recursive` assertion omitted (a) |
| ext:5082 | test_extraction.c:5082 | extract_python_lambda_and_comprehension_stay_in_enclosing_def_issue1548 | Python | ported |  |
| ext:5106 | test_extraction.c:5106 | extract_python_nested_def_env_access_attributed_to_it_issue1548 | Python | N/A(a) | asserts only `r->env_accesses` entries (`env_key`, `enclosing_func_qn`); env accesses are dropped (PORTING.md: env_access not ported) |
| ext:5136 | test_extraction.c:5136 | js_index_module_qn_not_collide_with_folder | TypeScript | ported |  |
| ext:5149 | test_extraction.c:5149 | python_regular_module_qn_unchanged | Python | ported |  |
| ext:5207 | test_extraction.c:5207 | extract_python_mock_patch_is_not_route | Python | N/A(a) | asserts only `route_path` / `route_method` (`ASSERT_STR_EQ(route->route_path, "/items/{id}")`); route fields are dropped |
| ext:5238 | test_extraction.c:5238 | extract_python_bare_decorator_route_rules | Python | N/A(a) | asserts only `route_path` / `route_method` (`ASSERT_STR_EQ(index->route_method, "ANY")`); route fields are dropped |
| ext:5551 | test_extraction.c:5551 | extract_ts_nestjs_controller_routes_issue1428 | TypeScript | N/A(a) | asserts only `route_path` / `route_method` per method (`ASSERT_STR_EQ(d->route_path, want[i].path)`); route fields are dropped |
| ext:5716 | test_extraction.c:5716 | extract_ts_decorators_survive_interleaved_comment | TypeScript | ported |  |
| ext:5831 | test_extraction.c:5831 | extract_ts_await_generic_call_issue2210 | TypeScript | ported |  |
| ext:5844 | test_extraction.c:5844 | extract_ts_url_builder_issue1009 | TypeScript | N/A(a) | asserts only `first_string_arg` (`ASSERT_STR_EQ(c1->first_string_arg, "/api/v1/things/{}/detail")`); call arguments are dropped |
| ext:5874 | test_extraction.c:5874 | extract_ts_route_handler_after_named_middleware | TypeScript | N/A(a) | asserts only `first_string_arg` and `second_arg_name` (`ASSERT_STR_EQ(c->second_arg_name, "listUsers")`); call arguments are dropped |
| ext:5894 | test_extraction.c:5894 | extract_ts_route_handler_after_inline_middleware | TypeScript | N/A(a) | asserts only `first_string_arg` and `second_arg_name` (`ASSERT_STR_EQ(c->second_arg_name, "listOrders")`); call arguments are dropped |
| ext:5917 | test_extraction.c:5917 | extract_ts_url_builder_composed_issue1009 | TypeScript | N/A(a) | asserts only `first_string_arg` (`ASSERT_STR_EQ(c->first_string_arg, "/api/v1/team-members/{}/activity")`); call arguments are dropped |
| ext:5973 | test_extraction.c:5973 | extract_ts_url_builder_mixed_returns_issue1009 | TypeScript | N/A(a) | asserts only `any_call_arg_resolves_to(r, "/api/users")` over call args; call arguments are dropped |
| ext:5991 | test_extraction.c:5991 | extract_ts_url_builder_ambiguous_issue1009 | TypeScript | N/A(a) | asserts only `any_call_arg_resolves_to(r, "/api/teams")` over call args; call arguments are dropped |
| ext:6011 | test_extraction.c:6011 | extract_ts_url_builder_reference_issue1009 | TypeScript | N/A(a) | asserts only `any_call_arg_resolves_to(r, "/api/v1/things/{}")` over call args; call arguments are dropped |
| ext:6028 | test_extraction.c:6028 | extract_ts_url_builder_non_url_issue1009 | TypeScript | N/A(a) | asserts only `ASSERT_NULL(c->first_string_arg)` and `any_call_arg_resolves_to`; call arguments are dropped |
| ext:6049 | test_extraction.c:6049 | extract_ts_template_string_url_issue1006 | TypeScript | N/A(a) | asserts only `first_string_arg` and `r->string_refs`; call arguments and string refs are dropped |
| ext:6083 | test_extraction.c:6083 | extract_ts_config_object_url_issue2235 | TypeScript | N/A(a) | asserts only `args[0].value` and `first_string_arg` (`ASSERT_STR_EQ(c->args[0].value, "/api/customers/{}")`); call arguments are dropped |
| ext:6189 | test_extraction.c:6189 | extract_ts_template_base_url_issue2291 | TypeScript | N/A(a) | asserts only `first_string_arg` and `args[0].url_value` (`ASSERT_STR_EQ(h->args[0].url_value, "/orders/{}/items")`); call arguments are dropped |
| ext:6231 | test_extraction.c:6231 | extract_ts_template_base_url_no_literal_path_issue2291 | TypeScript | N/A(a) | asserts only `first_string_arg` and `ASSERT_NULL(h->args[0].url_value)`; call arguments are dropped |
| ext:6302 | test_extraction.c:6302 | extract_py_concat_const_url_issue706 | Python | N/A(a) | asserts only `url_in(r, "requests.post", "send") == "/some/path"` and `args[0].value`; call arguments are dropped |
| ext:6365 | test_extraction.c:6365 | extract_py_url_fold_no_fabrication_issue706 | Python | N/A(a) | asserts only `url_not_claimed(r, "requests.get", "dyn")` over `first_string_arg` and `args`; call arguments are dropped |
| ext:6404 | test_extraction.c:6404 | extract_ts_const_template_url_issue1147 | TypeScript | N/A(a) | asserts only `url_in(r, "fetch", "launch") == "/api/games/launch"` and `args[0].url_value`; call arguments are dropped |
| ext:6457 | test_extraction.c:6457 | extract_ts_url_fold_no_fabrication_issue1147 | TypeScript | N/A(a) | asserts only `url_not_claimed(r, "fetch", "dynamic")` over `first_string_arg` and `args`; call arguments are dropped |
| ext:6480 | test_extraction.c:6480 | extract_ts_folded_topics_keep_raw_identity | TypeScript | N/A(a) | asserts only `first_string_arg` and `args[0].value` / `url_value` of `mqtt.publish`; call arguments are dropped |
| ext:6537 | test_extraction.c:6537 | extract_py_folded_topic_keywords_keep_raw_identity | Python | N/A(a) | asserts only `first_string_arg` and `args[0].value` / `url_value` of `mqtt.publish`; call arguments are dropped |
| ext:6578 | test_extraction.c:6578 | extract_ts_folded_config_url_and_exclusions | TypeScript | N/A(a) | asserts only `first_string_arg` and `args[0].url_value` (`ASSERT_STR_EQ(c->args[0].url_value, "/api/users/me")`); call arguments are dropped |
| ext:6702 | test_extraction.c:6702 | extract_large_ts_has_functions_issue213 | TypeScript | ported |  |
| ext:6871 | test_extraction.c:6871 | complexity_super_only_not_recursive | Python | N/A(a) | asserts only `ASSERT_FALSE(d->is_recursive)` and `unguarded_recursion`; complexity fields are dropped |
| ext:6905 | test_extraction.c:6905 | complexity_self_receiver_still_recursive | Python | N/A(a) | asserts only `ASSERT_TRUE(d->is_recursive)` and `unguarded_recursion` (Python and JavaScript halves); complexity fields are dropped |
| ext:6940 | test_extraction.c:6940 | complexity_chained_receiver_not_self | Python | N/A(a) | asserts only `ASSERT_FALSE(d->is_recursive)` for `self.obj.recur(n)`; complexity fields are dropped |
| ext:6999 | test_extraction.c:6999 | complexity_delegation_receivers_not_recursive_issue876 | Python | N/A(a) | asserts only `is_recursive`, `unguarded_recursion`, `recursion_in_loop`; complexity fields are dropped |
| ext:7376 | test_extraction.c:7376 | extract_python_member_call_flags_is_method | Python | ported |  |
| ext:7447 | test_extraction.c:7447 | extract_python_bare_call_flags_locally_bound_callee | Python | ported |  |
| ext:7534 | test_extraction.c:7534 | extract_python_bare_call_flag_is_depth_independent | Python | ported |  |
| ext:7628 | test_extraction.c:7628 | extract_ts_member_call_flags_is_method | TypeScript | ported |  |
| ext:7658 | test_extraction.c:7658 | extract_ts_this_super_receiver_not_flagged | TypeScript | ported |  |
| ext:9019 | test_extraction.c:9019 | extract_variants_only_in_c_preprocessor_languages_c1 | Python | ported | `variants` assertion omitted (a), JSON row omitted (no grammar) |
| ext:9482 | test_extraction.c:9482 | walk_defs_no_truncation_over_4096_issue668 | Python | ported |  |
| ext:9612 | test_extraction.c:9612 | extract_python_method_test_dir_marks_is_test_issue1294 | Python | ported | `is_test` assertions omitted (a) |
| ext:9794 | test_extraction.c:9794 | doc_python_comment_run_and_detached | Python | N/A(a) | asserts only `docstring` (`ASSERT_STR_EQ(turn->docstring, "# Turns the knob.\n# One step per call.")`); docstring is dropped |
| ext:9848 | test_extraction.c:9848 | doc_ts_export_and_arrow_wrapper | TypeScript | N/A(a) | asserts only `docstring` (`ASSERT_STR_EQ(helper->docstring, "/** Exported helper. */")`); docstring is dropped |
| ext:11385 | test_extraction.c:11385 | non_config_language_module_has_no_promoted_description_issue519 | Python | N/A(a) | asserts only `ASSERT_NULL(mod->docstring)` of the Module def; docstring is dropped |
| ext:11452 | test_extraction.c:11452 | extract_compact_keeps_every_field_and_shrinks_the_arena | Python | N/A(c) | tests `cbm_result_compact` and arena blocks (`ASSERT_EQ(r->arena.nblocks, 1)`); C memory internals |
| ext:11597 | test_extraction.c:11597 | extract_compact_is_idempotent_and_survives_empty_results | Python | N/A(c) | tests `cbm_result_compact` idempotence on the arena (`ASSERT_EQ(cbm_arena_total(&r->arena), once)`); C memory internals |
| ext:11622 | test_extraction.c:11622 | extract_spill_round_trip_keeps_every_field | Python | N/A(c) | tests `cbm_result_spill_park` / `cbm_result_spill_load` to disk (`ASSERT_TRUE(cbm_result_spill_park(sp, 1, 1, r))`); C memory and IO internals |
| ext:11778 | test_extraction.c:11778 | extract_lsp_skipped_file_gets_no_walk | Python | N/A(c) | drives the env test seam `CBM_TEST_LSP_SKIP_ON` (`cbm_setenv`) and asserts `lsp_skipped` and `resolved_calls.count`; environment test seam |
| ext:11808 | test_extraction.c:11808 | extract_walk_truncated_when_a_node_budget_is_set | Python | N/A(c) | drives the env test seam `CBM_TEST_WALK_BUDGET_NODES` and asserts `walk_truncated`; environment test seam (design D4 drops it) |
| ext:12039 | test_extraction.c:12039 | extract_deep_error_regions_complete | Python | ported | `error_ranges`, `error_region_count` omitted (a); fork isolation omitted (c) |
| ext:12126 | test_extraction.c:12126 | extract_deep_argument_nesting_completes | Python | ported | usage site bytes omitted (a); fork isolation omitted (c) |
| ext:12252 | test_extraction.c:12252 | python_namespace_facts_preserve_order_and_import_provenance | Python | ported |  |
| ext:12290 | test_extraction.c:12290 | python_namespace_facts_type_checking_alternatives | Python | ported |  |
| ext:12321 | test_extraction.c:12321 | python_namespace_facts_distinguish_all_operations_and_unknowns | Python | ported |  |
| ext:12355 | test_extraction.c:12355 | python_namespace_facts_unknown_effects_and_body_stability | Python | ported |  |
| ext:12390 | test_extraction.c:12390 | python_namespace_facts_parse_errors_are_complete_unknown | Python | ported | hand-built C context omitted (c); JavaScript half omitted (no grammar) |
| ext:12419 | test_extraction.c:12419 | python_namespace_facts_capture_and_copy_fail_atomically | Python | N/A(c) | injects allocation failures with `cbm_py_namespace_test_capture_fail_after` and `cbm_py_namespace_test_copy_fail_after`; C memory internals and test seams |
| ext:12489 | test_extraction.c:12489 | python_namespace_facts_validation_rejects_partial_and_unknown_schema | Python | N/A(c) | tests `cbm_py_namespace_facts_valid` / `_copy` on hand-built C structs (`bad.version++`); C memory internals |
| ext:12533 | test_extraction.c:12533 | python_namespace_facts_compact_spill_and_copy_keep_owned_payload | Python | N/A(c) | tests arena ownership through `cbm_result_compact` and `cbm_result_spill_park` (`py_facts_owned`); C memory and IO internals |
| ext:12595 | test_extraction.c:12595 | python_namespace_facts_unavailable_and_empty_survive_spill | Python | N/A(c) | tests hand-built `CBMPyNamespaceFacts` states through `cbm_result_spill_park` / `_load`; C memory and IO internals |
| ext:12656 | test_extraction.c:12656 | python_namespace_facts_multiple_bindings_and_unsupported_effects | Python | ported |  |
| inh:242 | test_extraction_inheritance.c:242 | Dog | Python | ported |  |
| inh:250 | test_extraction_inheritance.c:250 | C | Python | ported |  |
| inh:258 | test_extraction_inheritance.c:258 | Service | Python | ported |  |
| inh:266 | test_extraction_inheritance.c:266 | Stack | Python | ported |  |
| inh:275 | test_extraction_inheritance.c:275 | MyModel | Python | ported |  |
| inh:283 | test_extraction_inheritance.c:283 | Shape | Python | ported |  |
| inh:292 | test_extraction_inheritance.c:292 | Point3D | Python | ported |  |
| inh:301 | test_extraction_inheritance.c:301 | AppError | Python | ported |  |
| inh:309 | test_extraction_inheritance.c:309 | Multi | Python | ported |  |
| inh:317 | test_extraction_inheritance.c:317 | MyClass | Python | ported |  |
| inh:877 | test_extraction_inheritance.c:877 | Dog | TypeScript | ported |  |
| inh:885 | test_extraction_inheritance.c:885 | Repo | TypeScript | ported |  |
| inh:893 | test_extraction_inheritance.c:893 | Service | TypeScript | ported |  |
| inh:901 | test_extraction_inheritance.c:901 | Codec | TypeScript | ported |  |
| inh:909 | test_extraction_inheritance.c:909 | Mega | TypeScript | ported |  |
| inh:917 | test_extraction_inheritance.c:917 | Stack | TypeScript | ported |  |
| inh:925 | test_extraction_inheritance.c:925 | ReadWriteRepo | TypeScript | ported |  |
| inh:933 | test_extraction_inheritance.c:933 | AbstractSvc | TypeScript | ported |  |
| inh:941 | test_extraction_inheritance.c:941 | AppError | TypeScript | ported |  |
| inh:949 | test_extraction_inheritance.c:949 | Bus | TypeScript | ported |  |
| inh:958 | test_extraction_inheritance.c:958 | Pair | TypeScript | ported |  |
| inh:967 | test_extraction_inheritance.c:967 | Handler | TypeScript | ported |  |
| inh:976 | test_extraction_inheritance.c:976 | OrderService | TypeScript | ported |  |
| inh:984 | test_extraction_inheritance.c:984 | Logger | TypeScript | ported |  |
| inh:993 | test_extraction_inheritance.c:993 | UserService | TypeScript | ported |  |
| inh:1002 | test_extraction_inheritance.c:1002 | BinaryTree | TypeScript | ported |  |
| inh:1011 | test_extraction_inheritance.c:1011 | MyComponent | TypeScript | ported |  |
| inh:1020 | test_extraction_inheritance.c:1020 | NetworkError | TypeScript | ported |  |
| inh:1040 | test_extraction_inheritance.c:1040 | App | TSX | ported |  |
| inh:1049 | test_extraction_inheritance.c:1049 | Widget | TSX | ported |  |
| inh:1058 | test_extraction_inheritance.c:1058 | Form | TSX | ported |  |
| inh:1068 | test_extraction_inheritance.c:1068 | BaseView | TSX | ported |  |
| inh:1077 | test_extraction_inheritance.c:1077 | UserStore | TSX | ported |  |
| inh:1085 | test_extraction_inheritance.c:1085 | List | TSX | ported |  |
| inh:1094 | test_extraction_inheritance.c:1094 | IAdvanced | TSX | ported |  |
| inh:1102 | test_extraction_inheritance.c:1102 | MegaComponent | TSX | ported |  |
| inh:1111 | test_extraction_inheritance.c:1111 | ErrorBoundary | TSX | ported |  |
| inh:1121 | test_extraction_inheritance.c:1121 | AdvancedHook | TSX | ported |  |
| imp:253 | test_extraction_imports.c:253 | py_simple | Python | ported |  |
| imp:258 | test_extraction_imports.c:258 | py_from | Python | ported |  |
| imp:263 | test_extraction_imports.c:263 | py_from_multiple | Python | ported |  |
| imp:268 | test_extraction_imports.c:268 | py_aliased | Python | ported |  |
| imp:273 | test_extraction_imports.c:273 | py_from_aliased | Python | ported |  |
| imp:278 | test_extraction_imports.c:278 | py_wildcard | Python | ported |  |
| imp:283 | test_extraction_imports.c:283 | py_relative_dot | Python | ported |  |
| imp:288 | test_extraction_imports.c:288 | py_relative_models | Python | ported |  |
| imp:293 | test_extraction_imports.c:293 | py_nested_module | Python | ported |  |
| imp:298 | test_extraction_imports.c:298 | py_multi | Python | ported |  |
| imp:303 | test_extraction_imports.c:303 | py_stdlib_thirdparty | Python | ported |  |
| imp:308 | test_extraction_imports.c:308 | py_future | Python | ported |  |
| imp:313 | test_extraction_imports.c:313 | py_from_parens | Python | ported |  |
| imp:318 | test_extraction_imports.c:318 | py_deep_nested | Python | ported |  |
| imp:323 | test_extraction_imports.c:323 | py_double_relative | Python | ported |  |
| imp:343 | test_extraction_imports.c:343 | ts_default | TypeScript | ported |  |
| imp:348 | test_extraction_imports.c:348 | ts_named | TypeScript | ported |  |
| imp:353 | test_extraction_imports.c:353 | ts_namespace | TypeScript | ported |  |
| imp:358 | test_extraction_imports.c:358 | ts_named_alias | TypeScript | ported |  |
| imp:363 | test_extraction_imports.c:363 | ts_side_effect | TypeScript | ported |  |
| imp:368 | test_extraction_imports.c:368 | ts_relative | TypeScript | ported |  |
| imp:373 | test_extraction_imports.c:373 | ts_deep_relative | TypeScript | ported |  |
| imp:378 | test_extraction_imports.c:378 | ts_mixed_default_named | TypeScript | ported |  |
| imp:383 | test_extraction_imports.c:383 | ts_scoped_package | TypeScript | ported |  |
| imp:388 | test_extraction_imports.c:388 | ts_multiple | TypeScript | ported |  |
| imp:393 | test_extraction_imports.c:393 | tsx_component | TSX | ported |  |
| imp:398 | test_extraction_imports.c:398 | ts_type_only | TypeScript | ported |  |
| imp:403 | test_extraction_imports.c:403 | ts_re_export | TypeScript | ported |  |
| imp:408 | test_extraction_imports.c:408 | ts_subpath | TypeScript | ported |  |
| imp:413 | test_extraction_imports.c:413 | ts_fs_readfile | TypeScript | ported |  |
| zero:1038 | test_extraction_imports.c:1038 | py_no_imports | Python | ported |  |
| zero:1040 | test_extraction_imports.c:1040 | ts_no_imports | TypeScript | ported |  |
| greg:54 | test_grammar_regression.c:54 | python | Python | ported |  |
| greg:66 | test_grammar_regression.c:66 | typescript | TypeScript | ported |  |
| greg:72 | test_grammar_regression.c:72 | tsx | TSX | ported |  |
| gimp:92 | test_grammar_imports.c:92 | python | Python | ported |  |
| gimp:110 | test_grammar_imports.c:110 | tsx | TSX | ported |  |
| gimp:113 | test_grammar_imports.c:113 | typescript | TypeScript | ported |  |
| imp:1091 | test_extraction_imports.c:1091 | import_count_python_exact | Python | ported |  |
| imp:1102 | test_extraction_imports.c:1102 | import_count_ts_exact | TypeScript | ported |  |
| imp:1274 | test_extraction_imports.c:1274 | es_named_import_member_survives_compaction | TypeScript | ported | compaction and arena address checks omitted (c) |

## JavaScript: covered by the batch B3 suite

JavaScript has a linked grammar since batch B3 (`third_party/grammars/javascript`). The suite `tests/parity_b3.rs` owns these upstream items; `PORTING.md` ("Batch B3", "Inventory") holds their dispositions. They are not in the inventory count of this file. The test `bugs_have_ignored_tests_and_js_is_counted` checks each row against the B3 inventory.

JavaScript items in the B3 suite: 22

| Upstream | Test | B3 id | B3 disposition |
|---|---|---|---|
| test_extraction.c:1611 | js_function | ext:1611 | ported |
| test_extraction.c:1622 | js_class | ext:1622 | ported |
| test_extraction.c:3485 | js_arrow_function | ext:3485 | ported |
| test_extraction.c:3911 | js_imports | ext:3911 | ported |
| test_extraction.c:6888 | complexity_same_name_other_receiver_not_recursive | ext:6888 | N/A(a) |
| test_extraction.c:7680 | extract_js_member_call_flags_is_method | ext:7680 | ported |
| test_extraction.c:10156 | extract_wide_flat_file_is_linear | ext:10156 | ported |
| test_extraction.c:10249 | extract_wide_flat_reference_fields_are_linear | ext:10249 | N/A(a) |
| test_extraction_imports.c:433 | js_es_default | imp:433 | ported |
| test_extraction_imports.c:438 | js_es_named | imp:438 | ported |
| test_extraction_imports.c:443 | js_cjs_require | imp:443 | ported |
| test_extraction_imports.c:448 | js_cjs_destructure | imp:448 | ported |
| test_extraction_imports.c:453 | js_es_namespace | imp:453 | ported |
| test_extraction_imports.c:458 | js_cjs_relative | imp:458 | ported |
| test_extraction_imports.c:463 | js_cjs_scoped | imp:463 | ported |
| test_extraction_imports.c:468 | js_mixed_es_cjs | imp:468 | ported |
| test_extraction_imports.c:473 | js_side_effect | imp:473 | ported |
| test_extraction_imports.c:478 | js_cjs_multiple | imp:478 | ported |
| test_extraction_imports.c:483 | js_named_alias | imp:483 | ported |
| test_extraction_imports.c:1042 | js_no_imports (zero_imports_guard row) | imp:1042 | ported |
| test_grammar_regression.c:60 | javascript (grammar_regression_all row) | reg:60 | ported |
| test_grammar_imports.c:71 | javascript (grammar_imports_extracted row) | gimp:71 | ported |
