//! Batch B4: upstream test files that exercise Go, Rust, Zig, Elixir, Erlang, Gleam, Hare,
//! Odin, Pony, Crystal, go.mod, Go templates, or templ only through a pass the port drops.
//! One N/A entry per file (the count is the number of `TEST` blocks of the file). The
//! per-case rows of the extraction-level files are in `cases_ext.rs` and `cases_tables.rs`.

use super::support::*;

pub fn cases() -> Vec<Case> {
    vec![
        na(
            "grp:test_go_lsp.c",
            "52 tests of the Go language-server pass",
            "go",
            'b',
            "every test drives `cbm_run_go_lsp` and asserts `resolved_calls` (cbm.c:3921)",
        ),
        na(
            "grp:test_rust_lsp.c",
            "522 tests of the Rust language-server pass",
            "rust",
            'b',
            "every test drives `cbm_run_rust_lsp` and asserts `resolved_calls` (cbm.c:3977)",
        ),
        na(
            "grp:test_lsp_resolution_probe.c",
            "88 tests of the cross-file language-server resolution",
            "rust",
            'b',
            "asserts edges that the language-server pass resolves (`lsp_cross`)",
        ),
        na(
            "grp:test_parallel.c#3372",
            "parallel_rust_known_macro_does_not_fallback_to_local_function",
            "rust",
            'b',
            "asserts `resolved_calls` with strategy `lsp_macro` and the `requires_lsp_resolution` carrier",
        ),
        na(
            "grp:test_parallel.c",
            "85 tests of the parallel pipeline (the rest of the file)",
            "go",
            'c',
            "tests the worker pool and the graph pipeline over a temp directory (IO), not the extractor",
        ),
        na(
            "grp:test_doc_mentions_go.c",
            "23 tests of Go doc-comment mentions",
            "go",
            'a',
            "asserts doc-comment mention edges derived from the dropped `docstring`",
        ),
        na(
            "grp:test_doc_mentions_rs.c",
            "17 tests of Rust doc-comment mentions",
            "rust",
            'a',
            "asserts doc-comment mention edges derived from the dropped `docstring`",
        ),
        na(
            "grp:test_complexity.c",
            "9 tests of complexity metrics (Go row)",
            "go",
            'a',
            "asserts complexity fields only",
        ),
        na(
            "grp:test_spawns.c",
            "6 tests of process-spawn patterns (Go, Rust, Elixir rows)",
            "go",
            'a',
            "asserts spawn sites derived from call arguments (`spawn_patterns.c`), dropped",
        ),
        na(
            "grp:test_simhash.c",
            "26 tests of the MinHash fingerprint (Go rows)",
            "go",
            'a',
            "asserts `fingerprint` fields only",
        ),
        na(
            "grp:test_mem.c",
            "72 tests of arena and parser memory (Go rows)",
            "go",
            'c',
            "tests C arenas and tree-sitter parser reuse",
        ),
        na(
            "grp:test_pipeline.c",
            "461 tests of the indexing pipeline (Go rows)",
            "go",
            'c',
            "indexes a temp project into the store (IO); no extraction assertion on its own",
        ),
        na(
            "grp:test_registry.c",
            "96 tests of the symbol registry (Go rows)",
            "go",
            'c',
            "tests cross-file name resolution of the pipeline (`registry.c`), not the extractor",
        ),
        na(
            "grp:test_discover.c",
            "131 tests of file discovery (Go rows)",
            "go",
            'c',
            "walks a directory tree (IO); language choice is covered by the `lang:` rows",
        ),
        na(
            "grp:test_test_impact_classify.c",
            "7 tests of test-impact classification (Go row)",
            "go",
            'c',
            "tests the test-impact ledger over a temp tree (IO)",
        ),
        na(
            "grp:test_lang_contract.c",
            "graph contract of every grammar fixture",
            "go",
            'c',
            "indexes each fixture through the full pipeline into the store; the extraction floor is `greg:`",
        ),
        na(
            "grp:test_grammar_probe_a-g.c",
            "grammar probes (Hare, Odin, Pony, Go, Rust rows)",
            "pony",
            'c',
            "graph-level probes over the pipeline and store (the suite is not registered upstream)",
        ),
        na(
            "grp:test_matrix_and_node_probes",
            "test_matrix_known_classes.c, test_matrix_new_constructs.c, test_node_creation_probe.c",
            "go",
            'c',
            "graph-level probes over the pipeline and store",
        ),
    ]
}
