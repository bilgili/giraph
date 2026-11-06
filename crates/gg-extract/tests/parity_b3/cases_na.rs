//! Upstream tests that the port does not run, each with a reason letter (design D4):
//! (a) the test asserts only dropped fields, (b) the test depends on the upstream `lsp/` pass,
//! (c) the test needs C memory internals, IO, environment seams, or the C store and pipeline
//! (`pass_*.c`, MCP server, discover), which `gg-extract` does not have; graph passes are
//! `giraph::graph` (design D5, D6).

use super::{B3Case, na};

pub fn cases() -> Vec<B3Case> {
    let mut v = vec![
        // ---- test_extraction.c ----
        na(
            "ext:6888",
            "complexity_same_name_other_receiver_not_recursive",
            "javascript",
            'a',
            "asserts only `ASSERT_FALSE(d->is_recursive)` and `unguarded_recursion` of the def `get`; complexity fields are dropped",
        ),
        na(
            "ext:6905#js",
            "complexity_self_receiver_still_recursive",
            "javascript",
            'a',
            "JavaScript half asserts only `ASSERT_TRUE(d->is_recursive)` and `unguarded_recursion` of the def `step`; complexity fields are dropped",
        ),
        na(
            "ext:9947",
            "doc_perl_pod_section_by_sub_name",
            "perl",
            'a',
            "asserts only `ASSERT_STR_EQ(d->docstring, \"=head2 turn...\")`; docstrings are dropped",
        ),
        na(
            "ext:9974",
            "doc_perl_module_doc_is_the_pod_no_sub_holds",
            "perl",
            'a',
            "asserts only `r->module_doc` and `d->docstring`; docstrings and module docs are dropped",
        ),
        na(
            "ext:10249",
            "extract_wide_flat_reference_fields_are_linear",
            "javascript",
            'a',
            "asserts the count of plain value usages of `target` (`ASSERT_EQ(small_usages, SMALL)`) and internal lookup work counters; v1 keeps only call-reference candidates",
        ),
        na(
            "ext:12595",
            "python_namespace_facts_unavailable_and_empty_survive_spill",
            "javascript",
            'c',
            "round-trips `CBMPyNamespaceFacts` states through `cbm_result_spill_park`; the JavaScript state is only a value of the record (result spill is C memory)",
        ),
        // ---- test_grammar_probe_f.c, test_pipeline.c, other pipeline suites ----
        na(
            "gpf:2074",
            "probe_dockerfile_entrypoint_runs",
            "javascript",
            'c',
            "indexes a Dockerfile repo through the store; the `node/index.js` file is a fixture of the infra scan",
        ),
        na(
            "gpf:3768",
            "probe_container_env_joins_its_own_image_readers",
            "javascript",
            'a',
            "asserts environment-variable join edges of `process.env` reads; env accesses are dropped",
        ),
        na(
            "pipe:527",
            "pipeline_spill_resolves_namespace_imports_like_memory",
            "php",
            'c',
            "runs the full pipeline with `CBM_MEM_SPILL` and compares the store; the namespace map is `pass_*.c`",
        ),
        na(
            "pipe:2506",
            "pipeline_js_route_not_bound_to_python_builtin_incremental",
            "javascript",
            'c',
            "asserts the incremental pipeline edge set of a JavaScript and a Python file through the store",
        ),
        na(
            "pipe:5210",
            "incremental_env_join_repair_keeps_unchanged_pairs",
            "javascript",
            'a',
            "asserts environment-variable join edges of `process.env` reads; env accesses are dropped",
        ),
        na(
            "pipe:8720",
            "pipeline_html_embedded_member_call_stays_unbound",
            "javascript",
            'c',
            "indexes an HTML file with an embedded script through the store and asserts the CALLS edges",
        ),
        na(
            "pipe:9024",
            "pipeline_go_rw_usage_never_cross_into_c",
            "perl",
            'c',
            "asserts read and write usage edges across languages through the store (`perlsrc/Lib.pm` is a fixture)",
        ),
        na(
            "pipe:11251",
            "pipeline_arg_url_rejects_non_http_slash_arguments",
            "javascript",
            'a',
            "asserts URL arguments of calls (`regex.js` fixture); call arguments are dropped",
        ),
        na(
            "pipe:12597",
            "githistory_is_trackable",
            "javascript",
            'c',
            "tests `cbm_is_trackable_file` of the git-history pass",
        ),
        na(
            "pipe:12762",
            "testdetect_is_test_file",
            "php",
            'a',
            "asserts `cbm_is_test_path` for `.js`, `.php`, and `.lua` names; test roles are dropped",
        ),
        na(
            "pipe:17700",
            "pipeline_cross_language_same_name_does_not_share_calls_issue725",
            "javascript",
            'c',
            "asserts that a Python and a JavaScript file share no CALLS edge in the store",
        ),
        na(
            "pipe:21000",
            "githistory_is_trackable_file",
            "javascript",
            'c',
            "tests `cbm_is_trackable_file` (`node_modules/foo/bar.js`) of the git-history pass",
        ),
        na(
            "pipe:22458",
            "trackable_source_files",
            "javascript",
            'c',
            "tests `cbm_is_trackable_file` (`lib/server.js`) of the git-history pass",
        ),
        na(
            "pipe:22478",
            "trackable_rejects_minified",
            "javascript",
            'c',
            "tests `cbm_is_trackable_file` (`bundle.min.js`) of the git-history pass",
        ),
        na(
            "pipe:22485",
            "trackable_rejects_vendor_dirs",
            "javascript",
            'c',
            "tests `cbm_is_trackable_file` (`node_modules/lodash/index.js`) of the git-history pass",
        ),
        na(
            "pipe:22502",
            "test_path_directory_patterns",
            "javascript",
            'a',
            "asserts `cbm_is_test_path` for `__tests__/Component.js` and `spec/handler_spec.rb`; test roles are dropped",
        ),
        // ---- test_call_reference_contract.c ---- (the JavaScript test is ported in cases_langs.rs)
        // ---- test_conditional_variants.c ----
        na(
            "cv:319",
            "cv_ruby_if",
            "ruby",
            'a',
            "asserts `variants` of definitions in conditional branches; definition variants are dropped",
        ),
        na(
            "cv:327",
            "cv_php_if",
            "php",
            'a',
            "asserts `variants` of definitions in conditional branches; definition variants are dropped",
        ),
        // ---- test_matrix_*.c ----
        na(
            "mkc:531",
            "mkc_c2_ruby_operator_plus",
            "ruby",
            'c',
            "asserts a CALLS edge to the operator method `Vec2#+` through the store; the `binary` node is no call node",
        ),
        na(
            "mkc:1160",
            "mkc_c8_php_constructor_samefile",
            "php",
            'b',
            "asserts CALLS edges of `new Widget($name)` to the constructor; the edge comes from the PHP language server (`php_lsp.c`)",
        ),
        // ---- test_infrascan.c, test_discover.c, test_registry.c, test_userconfig.c ----
        na(
            "infra:54",
            "infrascan_client_navigation_is_js_family_only",
            "javascript",
            'c',
            "tests the infra scan over repository files",
        ),
        na(
            "disc:2200",
            "shebang_env_node_javascript",
            "javascript",
            'c',
            "tests `cbm_discover` shebang detection over files on disk",
        ),
        na(
            "reg2:1078",
            "lang_resolution_compatible_families",
            "javascript",
            'c',
            "tests `cbm_lang_resolution_compatible` of the cross-language registry (`pass_calls.c`)",
        ),
        na(
            "reg2:1116",
            "name_guess_vetoed_across_languages",
            "javascript",
            'c',
            "tests the name-guess veto of the cross-language registry",
        ),
        na(
            "reg2:1185",
            "cross_language_suffix_match_drops_py_vs_js",
            "javascript",
            'c',
            "tests `cbm_suppress_cross_language_suffix_match` of the registry",
        ),
        na(
            "reg2:1213",
            "cross_language_ref_drops_go_vs_c",
            "javascript",
            'c',
            "tests the cross-language reference drop of the registry (JavaScript is a bystander)",
        ),
        na(
            "ucfg:33",
            "userconfig_project_basic",
            "javascript",
            'c',
            "tests the `.codebase-memory.json` extension override file (`.mjs`); the user config is not ported",
        ),
        na(
            "ucfg:144",
            "userconfig_unknown_lang_skipped",
            "javascript",
            'c',
            "tests the user config file; the user config is not ported",
        ),
        na(
            "ucfg:183",
            "userconfig_integration_override",
            "javascript",
            'c',
            "tests the user config file through the pipeline; the user config is not ported",
        ),
        na(
            "spawn:50",
            "spawn_match_through_go_rust_js_imports",
            "javascript",
            'a',
            "asserts spawn edges of process-spawn calls; the spawn table is dropped",
        ),
        na(
            "spawn:76",
            "spawn_match_bare_names",
            "javascript",
            'a',
            "asserts spawn edges of process-spawn calls; the spawn table is dropped",
        ),
        // ---- test_language.c ----
        na(
            "lang:1402",
            "lang_classify_matches_every_content_rule",
            "php",
            'c',
            "tests the content-based language rules of `language.c`; they are not ported",
        ),
        // ---- test_lang_contract.c ----
        na(
            "lc:746",
            "contract_all_grammars_in_graph",
            "javascript",
            'c',
            "indexes the fixture of every grammar through the production pipeline; the extraction half is `grammar_regression_all`",
        ),
        na(
            "lc:1687",
            "contract_edge_commonjs_require_call_resolves_issue871",
            "javascript",
            'c',
            "asserts a CALLS edge that the import resolution of the store pipeline makes",
        ),
        // ---- test_stack_overflow.c ----
        na(
            "so:617",
            "perl_glr_deep_parse_recursion_capped",
            "perl",
            'c',
            "parses with the grammar directly to test the `CBM_TS_STACK_MERGE_MAX_DEPTH` patch of the vendored tree-sitter runtime; the crate links the unmodified runtime, and `b3_skip_source` guards the extraction",
        ),
        // ---- test_php_lsp.c, test_perl_lsp.c, test_ts_lsp.c ----
        na(
            "plsp:76",
            "phplsp_* (289 tests)",
            "php",
            'b',
            "every test of the file drives `cbm_run_php_lsp` (`lsp/php_lsp.c`)",
        ),
        na(
            "perllsp:86",
            "perllsp_* (17 tests)",
            "perl",
            'b',
            "every test of the file drives `cbm_run_perl_lsp` (`lsp/perl_lsp.c`)",
        ),
        na(
            "tlsp:45",
            "JavaScript tests of test_ts_lsp.c (JSDoc inference, js_mode)",
            "javascript",
            'b',
            "the helper `extract_with(..., CBM_LANG_JAVASCRIPT, ...)` runs `cbm_run_ts_lsp` in `js_mode`",
        ),
        // ---- test_doc_mentions_*.c ----
        na(
            "dmp:68",
            "doc_mentions_php_tokens",
            "php",
            'a',
            "asserts doc-comment mention tokens; docstrings and doc links are dropped",
        ),
        na(
            "dmp:105",
            "doc_mentions_php_scope_blob",
            "php",
            'a',
            "asserts doc-comment mention scopes; docstrings and doc links are dropped",
        ),
        na(
            "dmp:150",
            "doc_mentions_php_scope_blocks",
            "php",
            'a',
            "asserts doc-comment mention scopes; docstrings and doc links are dropped",
        ),
        na(
            "dmperl:64",
            "doc_mentions_perl_tokens",
            "perl",
            'a',
            "asserts POD mention tokens; docstrings and doc links are dropped",
        ),
        // ---- test_edge_structural.c, test_parallel.c ----
        na(
            "es:585",
            "es_inherits_crossfile_php_red",
            "php",
            'c',
            "asserts an INHERITS edge across files in the store; the extraction input (`bases` of the class) is in the `inherit_php` rows",
        ),
        na(
            "par:5156",
            "parallel_php_vendor_types_never_bind_by_name_issue1186",
            "php",
            'c',
            "runs the parallel pipeline over composer vendor fixtures and asserts the IMPORTS edges",
        ),
        na(
            "par:5406",
            "parallel_php_external_row_replaces_only_its_exact_occurrence",
            "php",
            'b',
            "feeds an external PHP language-server row into the parallel resolve (`cbm_pxc_run_one_with_php_bindings`)",
        ),
    ];

    // ---- test_edge_imports.c: the PHP IMPORTS edges of the store pipeline ----
    const EI_C: &str = "indexes PHP files through the store pipeline and asserts the IMPORTS edges (namespace map, composer PSR-4, `pass_imports.c`); the import facts are in the `php_import_table` rows";
    const EI_B: &str = "asserts the PHP binding snapshot that the PHP language server (`php_lsp.c`) builds";
    for (id, name, letter) in [
        ("ei:1334", "ei_php_basic_use", 'c'),
        ("ei:1345", "ei_php_aliased_use", 'c'),
        ("ei:1356", "ei_php_grouped_use", 'c'),
        ("ei:1370", "ei_php_function_use", 'c'),
        ("ei:1381", "ei_php_const_use", 'c'),
        ("ei:1391", "ei_php_multiple_use_statements", 'c'),
        ("ei:1403", "ei_php_interface_use", 'c'),
        ("ei:1532", "ei_php_psr4_class_per_file_issue1186", 'c'),
        ("ei:1554", "ei_php_psr4_nested_subnamespace_issue1186", 'c'),
        ("ei:1578", "ei_php_psr4_multiple_roots_longest_prefix_issue1186", 'c'),
        ("ei:1608", "ei_php_psr4_use_function_not_class_mapped_issue1186", 'c'),
        ("ei:1631", "ei_php_psr4_missing_class_file_unresolved_issue1186", 'c'),
        ("ei:1659", "ei_php_vendor_use_same_name_no_edge_issue1186", 'c'),
        ("ei:1683", "ei_php_vendor_use_cross_language_no_edge_issue1186", 'c'),
        (
            "ei:1704",
            "ei_php_undeclared_namespace_no_composer_no_edge_issue1186",
            'c',
        ),
        ("ei:1721", "ei_php_declared_namespace_per_class_file_issue1186", 'c'),
        ("ei:1740", "ei_php_vendor_use_empty_namespace_map_issue1186", 'c'),
        ("ei:1756", "ei_php_global_use_keeps_php_candidate_issue1186", 'c'),
        (
            "ei:1840",
            "ei_php_null_namespace_map_keeps_php_candidate_issue1186",
            'c',
        ),
        ("ei:1848", "ei_php_require_path_keeps_generic_resolution_issue1186", 'c'),
        ("ei:1956", "ei_php_vendor_types_never_bind_by_name_issue1186", 'c'),
        (
            "ei:2033",
            "ei_php_binding_snapshot_requires_current_complete_evidence",
            'b',
        ),
        (
            "ei:2124",
            "ei_php_binding_snapshot_groups_kinds_and_invalidates_failed_rebuild",
            'b',
        ),
        ("ei:2235", "ei_php_psr4_missing_class_leaves_type_evidence_unknown", 'b'),
    ] {
        v.push(na(id, name, "php", letter, if letter == 'b' { EI_B } else { EI_C }));
    }
    v
}
