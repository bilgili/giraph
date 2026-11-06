//! Parity cases from `test_extraction.c`, lines 5200-12700: routes and URL
//! folding (dropped fields), call flags, complexity, doc, memory seams, and
//! the Python namespace facts.

use super::support::*;
use Lang::*;

/// A source of `n` copies of `(` around `core`, as upstream `build_nested_source`.
fn nested(head: &str, core: &str, tail: &str, n: usize) -> String {
    format!("{head}{}{core}{}{tail}", "(".repeat(n), ")".repeat(n))
}

/// Upstream runs the deep probes on a worker-sized stack (`CBM_WORKER_STACK_SIZE`, 8 MiB) in a
/// forked child. The port runs them on a thread with the same stack. Crash isolation by fork is
/// not ported (reason c).
fn on_worker_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(f)
        .expect("spawn")
        .join()
        .unwrap_or_else(|_| panic!("deep probe failed"));
}

fn route_na(id: &str, name: &'static str, lang: Lang, why: &'static str) -> Case {
    na(id, name, lang, 'a', why)
}

pub fn cases() -> Vec<Case> {
    let mut v = vec![
        route_na(
            "ext:5207",
            "extract_python_mock_patch_is_not_route",
            Py,
            "asserts only `route_path` / `route_method` (`ASSERT_STR_EQ(route->route_path, \"/items/{id}\")`); route fields are dropped",
        ),
        route_na(
            "ext:5238",
            "extract_python_bare_decorator_route_rules",
            Py,
            "asserts only `route_path` / `route_method` (`ASSERT_STR_EQ(index->route_method, \"ANY\")`); route fields are dropped",
        ),
        route_na(
            "ext:5551",
            "extract_ts_nestjs_controller_routes_issue1428",
            Ts,
            "asserts only `route_path` / `route_method` per method (`ASSERT_STR_EQ(d->route_path, want[i].path)`); route fields are dropped",
        ),
        port(
            "ext:5716",
            "extract_ts_decorators_survive_interleaved_comment",
            Ts,
            || {
                let r = x(
                    "t",
                    "auth.controller.ts",
                    "class AuthController {\n  @Post('login')\n  @HttpCode(HttpStatus.OK)\n  // throttled per IP and per account\n  @Throttle({ default: { ttl: 900_000, limit: 5 } })\n  async login(dto: LoginDto) { return 1; }\n}\n",
                );
                let m = find_def(&r, "login").expect("login");
                for d in ["Throttle", "HttpCode", "Post"] {
                    assert!(
                        m.decorators.iter().any(|x| x.contains(d)),
                        "decorator {d} in {:?}",
                        m.decorators
                    );
                }
            },
        ),
        port("ext:5831", "extract_ts_await_generic_call_issue2210", Ts, || {
            let r = x(
                "t",
                "await.ts",
                "function parseJsonBody<T>() { return {} as T; }\nasync function plain() { return await parseJsonBody(); }\nasync function generic() { return await parseJsonBody<string>(); }\n",
            );
            assert_eq!(count_calls_named(&r, "parseJsonBody"), 2);
        }),
        route_na(
            "ext:5844",
            "extract_ts_url_builder_issue1009",
            Ts,
            "asserts only `first_string_arg` (`ASSERT_STR_EQ(c1->first_string_arg, \"/api/v1/things/{}/detail\")`); call arguments are dropped",
        ),
        route_na(
            "ext:5874",
            "extract_ts_route_handler_after_named_middleware",
            Ts,
            "asserts only `first_string_arg` and `second_arg_name` (`ASSERT_STR_EQ(c->second_arg_name, \"listUsers\")`); call arguments are dropped",
        ),
        route_na(
            "ext:5894",
            "extract_ts_route_handler_after_inline_middleware",
            Ts,
            "asserts only `first_string_arg` and `second_arg_name` (`ASSERT_STR_EQ(c->second_arg_name, \"listOrders\")`); call arguments are dropped",
        ),
        route_na(
            "ext:5917",
            "extract_ts_url_builder_composed_issue1009",
            Ts,
            "asserts only `first_string_arg` (`ASSERT_STR_EQ(c->first_string_arg, \"/api/v1/team-members/{}/activity\")`); call arguments are dropped",
        ),
        route_na(
            "ext:5973",
            "extract_ts_url_builder_mixed_returns_issue1009",
            Ts,
            "asserts only `any_call_arg_resolves_to(r, \"/api/users\")` over call args; call arguments are dropped",
        ),
        route_na(
            "ext:5991",
            "extract_ts_url_builder_ambiguous_issue1009",
            Ts,
            "asserts only `any_call_arg_resolves_to(r, \"/api/teams\")` over call args; call arguments are dropped",
        ),
        route_na(
            "ext:6011",
            "extract_ts_url_builder_reference_issue1009",
            Ts,
            "asserts only `any_call_arg_resolves_to(r, \"/api/v1/things/{}\")` over call args; call arguments are dropped",
        ),
        route_na(
            "ext:6028",
            "extract_ts_url_builder_non_url_issue1009",
            Ts,
            "asserts only `ASSERT_NULL(c->first_string_arg)` and `any_call_arg_resolves_to`; call arguments are dropped",
        ),
        route_na(
            "ext:6049",
            "extract_ts_template_string_url_issue1006",
            Ts,
            "asserts only `first_string_arg` and `r->string_refs`; call arguments and string refs are dropped",
        ),
        route_na(
            "ext:6083",
            "extract_ts_config_object_url_issue2235",
            Ts,
            "asserts only `args[0].value` and `first_string_arg` (`ASSERT_STR_EQ(c->args[0].value, \"/api/customers/{}\")`); call arguments are dropped",
        ),
        route_na(
            "ext:6189",
            "extract_ts_template_base_url_issue2291",
            Ts,
            "asserts only `first_string_arg` and `args[0].url_value` (`ASSERT_STR_EQ(h->args[0].url_value, \"/orders/{}/items\")`); call arguments are dropped",
        ),
        route_na(
            "ext:6231",
            "extract_ts_template_base_url_no_literal_path_issue2291",
            Ts,
            "asserts only `first_string_arg` and `ASSERT_NULL(h->args[0].url_value)`; call arguments are dropped",
        ),
        route_na(
            "ext:6302",
            "extract_py_concat_const_url_issue706",
            Py,
            "asserts only `url_in(r, \"requests.post\", \"send\") == \"/some/path\"` and `args[0].value`; call arguments are dropped",
        ),
        route_na(
            "ext:6365",
            "extract_py_url_fold_no_fabrication_issue706",
            Py,
            "asserts only `url_not_claimed(r, \"requests.get\", \"dyn\")` over `first_string_arg` and `args`; call arguments are dropped",
        ),
        route_na(
            "ext:6404",
            "extract_ts_const_template_url_issue1147",
            Ts,
            "asserts only `url_in(r, \"fetch\", \"launch\") == \"/api/games/launch\"` and `args[0].url_value`; call arguments are dropped",
        ),
        route_na(
            "ext:6457",
            "extract_ts_url_fold_no_fabrication_issue1147",
            Ts,
            "asserts only `url_not_claimed(r, \"fetch\", \"dynamic\")` over `first_string_arg` and `args`; call arguments are dropped",
        ),
        route_na(
            "ext:6480",
            "extract_ts_folded_topics_keep_raw_identity",
            Ts,
            "asserts only `first_string_arg` and `args[0].value` / `url_value` of `mqtt.publish`; call arguments are dropped",
        ),
        route_na(
            "ext:6537",
            "extract_py_folded_topic_keywords_keep_raw_identity",
            Py,
            "asserts only `first_string_arg` and `args[0].value` / `url_value` of `mqtt.publish`; call arguments are dropped",
        ),
        route_na(
            "ext:6578",
            "extract_ts_folded_config_url_and_exclusions",
            Ts,
            "asserts only `first_string_arg` and `args[0].url_value` (`ASSERT_STR_EQ(c->args[0].url_value, \"/api/users/me\")`); call arguments are dropped",
        ),
        port("ext:6702", "extract_large_ts_has_functions_issue213", Ts, || {
            let src: String = (0..4000)
                .map(|i| format!("export function fn{i}(a: number): number {{ return a + {i}; }}\n"))
                .collect();
            let r = x("t", "big.ts", &src);
            assert!(count_defs_with_label(&r, "Function") > 0);
        }),
        na(
            "ext:6871",
            "complexity_super_only_not_recursive",
            Py,
            'a',
            "asserts only `ASSERT_FALSE(d->is_recursive)` and `unguarded_recursion`; complexity fields are dropped",
        ),
        na(
            "ext:6905",
            "complexity_self_receiver_still_recursive",
            Py,
            'a',
            "asserts only `ASSERT_TRUE(d->is_recursive)` and `unguarded_recursion` (Python and JavaScript halves); complexity fields are dropped",
        ),
        na(
            "ext:6940",
            "complexity_chained_receiver_not_self",
            Py,
            'a',
            "asserts only `ASSERT_FALSE(d->is_recursive)` for `self.obj.recur(n)`; complexity fields are dropped",
        ),
        na(
            "ext:6999",
            "complexity_delegation_receivers_not_recursive_issue876",
            Py,
            'a',
            "asserts only `is_recursive`, `unguarded_recursion`, `recursion_in_loop`; complexity fields are dropped",
        ),
        port("ext:7376", "extract_python_member_call_flags_is_method", Py, || {
            let r = x(
                "t",
                "x.py",
                "from pkg import helper\nimport tools as toolkit\n\nclass C(Base):\n    def run(self, external):\n        external.commit()\n        self.client.send()\n        self.helper()\n        super ( ).render()\n        helper.compute()\n        toolkit.format()\n        helper()\n",
            );
            let mut seen = [0usize; 7];
            for c in &r.calls {
                let cn = c.callee_name.as_str();
                let (slot, want) = if cn == "external.commit" {
                    (0, true)
                } else if cn == "self.client.send" {
                    (1, true)
                } else if cn == "self.helper" {
                    (2, false)
                } else if cn.contains("render") {
                    (3, false)
                } else if cn == "helper.compute" {
                    (4, false)
                } else if cn == "toolkit.format" {
                    (5, false)
                } else if cn == "helper" {
                    (6, false)
                } else {
                    continue;
                };
                seen[slot] += 1;
                assert_eq!(c.is_method, want, "is_method of {cn}");
            }
            assert_eq!(seen, [1; 7]);
        }),
        port(
            "ext:7447",
            "extract_python_bare_call_flags_locally_bound_callee",
            Py,
            || {
                let r = x(
                    "t",
                    "x.py",
                    "from pkg import helper\n\ndef outer(run, *rest, timeout=5, label: str = 'x', **opts):\n    def inner():\n        return run()\n    rest()\n    timeout()\n    label()\n    opts()\n    module_level()\n    helper()\n    return inner()\n\ndef typed(cb: Callable):\n    return cb()\n\napply_it = lambda fn: fn()\n",
                );
                let cases = [
                    ("run", true),
                    ("rest", true),
                    ("timeout", true),
                    ("label", true),
                    ("opts", true),
                    ("cb", true),
                    ("fn", true),
                    ("module_level", false),
                    ("helper", false),
                    ("inner", false),
                ];
                for (callee, bound) in cases {
                    let hits: Vec<_> = r.calls.iter().filter(|c| c.callee_name == callee).collect();
                    assert_eq!(hits.len(), 1, "{callee}() extracted {} times", hits.len());
                    assert_eq!(hits[0].callee_is_locally_bound, bound, "bound flag of {callee}()");
                }
            },
        ),
        port(
            "ext:7534",
            "extract_python_bare_call_flag_is_depth_independent",
            Py,
            || {
                let flagged = |f: &gg_extract::FileFacts, name: &str| -> Vec<bool> {
                    f.calls
                        .iter()
                        .filter(|c| c.callee_name == name)
                        .map(|c| c.callee_is_locally_bound)
                        .collect()
                };
                let shallow = x("t", "s.py", "def shallow(handler):\n    return handler()\n");
                assert_eq!(flagged(&shallow, "handler"), [true]);
                let src = nested("def deep(handler):\n    return ", "handler()", "\n", 200);
                let deep = x("t", "d.py", &src);
                assert_eq!(flagged(&deep, "handler"), [true]);
                let unwound = x(
                    "t",
                    "u.py",
                    "def handler():\n    return 1\n\ndef shadowed(handler):\n    def inner(handler):\n        return handler()\n    return inner(handler) or handler()\n\ndef sibling():\n    return handler()\n",
                );
                let all = flagged(&unwound, "handler");
                assert_eq!(all.iter().filter(|b| **b).count(), 2);
                assert_eq!(all.iter().filter(|b| !**b).count(), 1);
            },
        ),
        port("ext:7628", "extract_ts_member_call_flags_is_method", Ts, || {
            let r = x(
                "t",
                "a.ts",
                "const re = /^a+$/;\nexport function checkFormat(s: string) { return re.test(s); }\nfunction helper() { return 1; }\nexport function run() { return helper(); }\n",
            );
            let mut member = 0;
            let mut bare = 0;
            for c in &r.calls {
                if c.callee_name == "re.test" {
                    member += 1;
                    assert!(c.is_method);
                }
                if c.callee_name == "helper" {
                    bare += 1;
                    assert!(!c.is_method);
                }
            }
            assert!(member >= 1 && bare >= 1);
        }),
        port("ext:7658", "extract_ts_this_super_receiver_not_flagged", Ts, || {
            let r = x(
                "t",
                "b.ts",
                "class A extends B {\n  m() { this.helper(); super.render(); return new A(); }\n  helper() {}\n}\n",
            );
            assert!(r.calls.iter().all(|c| !c.is_method));
            assert!(has_call(&r, "helper"));
            assert!(has_call(&r, "render"));
        }),
        // Upstream asserts `variants == NULL` (dropped field) and, for the JSON row, a grammar with
        // no linked crate (out of scope). The retained part, a repeated (QN, label) on distinct
        // lines, is ported for the Python row.
        port(
            "ext:9019",
            "extract_variants_only_in_c_preprocessor_languages_c1",
            Py,
            || {
                let r = x(
                    "p",
                    "mod.py",
                    "def pick(a):\n    return a\n\n\ndef pick(a):\n    return a + 1\n",
                );
                let distinct = r.defs.iter().enumerate().any(|(i, a)| {
                    r.defs[..i]
                        .iter()
                        .any(|b| a.qn == b.qn && a.label == b.label && a.start_line != b.start_line)
                });
                assert!(distinct);
            },
        ),
        port("ext:9482", "walk_defs_no_truncation_over_4096_issue668", Py, || {
            let src: String = (0..5000).map(|i| format!("def f{i}(): pass\n")).collect();
            let r = x("t", "big.py", &src);
            assert!(count_defs_with_label(&r, "Function") >= 5000);
        }),
        // Upstream asserts `is_test` (test roles, dropped field, reason a). The method defs are ported.
        port(
            "ext:9612",
            "extract_python_method_test_dir_marks_is_test_issue1294",
            Py,
            || {
                let src = "class Foo:\n    def helper(self):\n        pass\n";
                assert!(has_def(&x("t", "tests/helpers/base.py", src), "Method", "helper"));
                assert!(has_def(&x("t", "app/models/base.py", src), "Method", "helper"));
            },
        ),
        na(
            "ext:9794",
            "doc_python_comment_run_and_detached",
            Py,
            'a',
            "asserts only `docstring` (`ASSERT_STR_EQ(turn->docstring, \"# Turns the knob.\\n# One step per call.\")`); docstring is dropped",
        ),
        na(
            "ext:9848",
            "doc_ts_export_and_arrow_wrapper",
            Ts,
            'a',
            "asserts only `docstring` (`ASSERT_STR_EQ(helper->docstring, \"/** Exported helper. */\")`); docstring is dropped",
        ),
        na(
            "ext:11385",
            "non_config_language_module_has_no_promoted_description_issue519",
            Py,
            'a',
            "asserts only `ASSERT_NULL(mod->docstring)` of the Module def; docstring is dropped",
        ),
        na(
            "ext:11452",
            "extract_compact_keeps_every_field_and_shrinks_the_arena",
            Py,
            'c',
            "tests `cbm_result_compact` and arena blocks (`ASSERT_EQ(r->arena.nblocks, 1)`); C memory internals",
        ),
        na(
            "ext:11597",
            "extract_compact_is_idempotent_and_survives_empty_results",
            Py,
            'c',
            "tests `cbm_result_compact` idempotence on the arena (`ASSERT_EQ(cbm_arena_total(&r->arena), once)`); C memory internals",
        ),
        na(
            "ext:11622",
            "extract_spill_round_trip_keeps_every_field",
            Py,
            'c',
            "tests `cbm_result_spill_park` / `cbm_result_spill_load` to disk (`ASSERT_TRUE(cbm_result_spill_park(sp, 1, 1, r))`); C memory and IO internals",
        ),
        na(
            "ext:11778",
            "extract_lsp_skipped_file_gets_no_walk",
            Py,
            'c',
            "drives the env test seam `CBM_TEST_LSP_SKIP_ON` (`cbm_setenv`) and asserts `lsp_skipped` and `resolved_calls.count`; environment test seam",
        ),
        na(
            "ext:11808",
            "extract_walk_truncated_when_a_node_budget_is_set",
            Py,
            'c',
            "drives the env test seam `CBM_TEST_WALK_BUDGET_NODES` and asserts `walk_truncated`; environment test seam (design D4 drops it)",
        ),
        // Upstream also asserts `error_region_count == 1`, `error_ranges == "3-3"` (dropped) and
        // `parse_unusable`. The parse flag and the neighbouring def are ported.
        port("ext:12039", "extract_deep_error_regions_complete", Py, || {
            on_worker_stack(|| {
                let src = nested("def ok():\n    return 1\nx = ", "1 2", "\ny = ok()\n", 200_000);
                let r = x("t", "deep_error.py", &src);
                assert!(r.parse_incomplete);
                assert!(
                    has_def(&r, "Function", "ok"),
                    "the definition next to the nest was lost"
                );
            });
        }),
        // Upstream also asserts the usage site bytes (dropped from `Usage`). The `handler`
        // candidate and the absence of a `cb` usage are ported.
        port("ext:12126", "extract_deep_argument_nesting_completes", Py, || {
            on_worker_stack(|| {
                let wrapped = nested("f(cb=", "obj.handler", ")\n", 2000);
                for (path, src) in [
                    ("deep_arg.py", wrapped.as_str()),
                    ("bare_arg.py", "f(cb=obj.handler)\n"),
                ] {
                    let r = x("t", path, src);
                    assert!(!r.parse_incomplete, "{path}: parse was not clean");
                    assert!(
                        r.usages.iter().all(|u| u.ref_name != "cb"),
                        "{path}: the keyword label became a usage"
                    );
                    assert_eq!(r.usages.iter().filter(|u| u.ref_name == "handler").count(), 1, "{path}");
                }
            });
        }),
    ];
    v.extend(namespace_cases());
    v
}

fn namespace_cases() -> Vec<Case> {
    vec![
        port(
            "ext:12252",
            "python_namespace_facts_preserve_order_and_import_provenance",
            Py,
            || {
                let src = "def item():\n    return 1\nfrom first import item\nfrom second import item as item\nitem = unknown\ndel item\nimport pkg.mod\nimport pkg.mod as alias\nfrom . import child as local\nfrom ..outer import member\nfrom one.shared import *\nfrom two.shared import *\nclass Local:\n    pass\n";
                let r = x("t", "pkg/__init__.py", src);
                assert!(!r.parse_incomplete);
                assert!(has_def(&r, "Function", "item") && has_def(&r, "Class", "Local"));
                assert_eq!(r.module_qn, "t.pkg.__init__");
                expect_ns(
                    &r,
                    &[
                        ("OWN_DEF", "item", "*", "*", "def=function"),
                        ("IMPORT_NAME", "item", "first", "item", "*"),
                        ("IMPORT_NAME", "item", "second", "*", "*"),
                        ("SHADOW", "item", "*", "*", "*"),
                        ("DELETE", "item", "*", "*", "*"),
                        ("IMPORT_MODULE", "pkg", "pkg.mod", "*", "flags=binds_root"),
                        ("IMPORT_MODULE", "alias", "pkg.mod", "*", "flags=0"),
                        ("*", "local", "", "child", "rel=1"),
                        ("*", "*", "outer", "member", "rel=2"),
                        ("IMPORT_STAR", "*", "one.shared", "*", "*"),
                        ("IMPORT_STAR", "*", "two.shared", "*", "*"),
                        ("OWN_DEF", "Local", "*", "*", "def=class"),
                    ],
                );
            },
        ),
        port(
            "ext:12290",
            "python_namespace_facts_type_checking_alternatives",
            Py,
            || {
                let lazy = x(
                    "t",
                    "lz/__init__.py",
                    "from typing import TYPE_CHECKING\nif TYPE_CHECKING:\n    from .lazy_mod import Lazy\nelse:\n    import sys\n",
                );
                let compat = x(
                    "t",
                    "cmp/__init__.py",
                    "from typing import TYPE_CHECKING\nif TYPE_CHECKING:\n    from .types_only import Shim\nelse:\n    try:\n        from .runtime_impl import Shim\n    except ImportError:\n        Shim = None\n",
                );
                expect_ns(
                    &lazy,
                    &[
                        ("*", "*", "*", "*", "*"),
                        ("IMPORT_NAME", "Lazy", "*", "*", "*"),
                        ("SHADOW", "sys", "*", "*", "*"),
                    ],
                );
                expect_ns(
                    &compat,
                    &[
                        ("*", "*", "*", "*", "*"),
                        ("IMPORT_NAME", "Shim", "*", "*", "*"),
                        ("SHADOW", "Shim", "*", "*", "*"),
                    ],
                );
            },
        ),
        port(
            "ext:12321",
            "python_namespace_facts_distinguish_all_operations_and_unknowns",
            Py,
            || {
                let src = "__all__ = ['old']; __all__ = []\n__all__ = dynamic\n__all__ = ('new', '_private', 'a,b', '')\n__all__ += ('new',)\n__all__ -= []\ndel __all__\n";
                let r = x("t", "main.py", src);
                assert!(!r.parse_incomplete);
                expect_ns(
                    &r,
                    &[
                        ("ALL_SET", "*", "*", "*", "names=old"),
                        ("ALL_SET", "*", "*", "*", "seq=list;names="),
                        ("ALL_UNKNOWN", "*", "*", "*", "*"),
                        ("ALL_SET", "*", "*", "*", "seq=tuple;names=new|_private|a,b|"),
                        ("ALL_APPEND", "*", "*", "*", "names=new"),
                        ("ALL_UNKNOWN", "*", "*", "*", "*"),
                        ("ALL_DELETE", "*", "*", "*", "*"),
                    ],
                );
                expect_ns(&x("t", "empty.py", "# no bindings\n"), &[]);
            },
        ),
        port(
            "ext:12355",
            "python_namespace_facts_unknown_effects_and_body_stability",
            Py,
            || {
                let a = x("t", "main.py", "from pkg import Item\ndef f():\n    return 1\n");
                let b = x(
                    "t",
                    "main.py",
                    "from pkg import Item\ndef f():\n    from elsewhere import Other\n    return Other()\n",
                );
                assert!(!a.parse_incomplete && !b.parse_incomplete);
                assert_eq!(py_namespace(&a).map(|f| f.len()), Some(2));
                assert_eq!(
                    py_namespace(&a),
                    py_namespace(&b),
                    "a def body must not change the namespace facts"
                );
                let src = "from pkg import Item\nif enabled:\n    from other import Item\n@deco\ndef wrapped():\n    pass\nclass Derived(Base):\n    pass\nItem = factory()\n";
                let r = x("t", "main.py", src);
                assert!(!r.parse_incomplete);
                expect_ns(
                    &r,
                    &[
                        ("IMPORT_NAME", "*", "*", "*", "*"),
                        ("UNKNOWN", "*", "*", "*", "reason=compound"),
                        ("UNKNOWN", "*", "*", "*", "*"),
                        ("SHADOW", "wrapped", "*", "*", "reason=decorated"),
                        ("UNKNOWN", "*", "*", "*", "*"),
                        ("SHADOW", "*", "*", "*", "reason=unproven_class"),
                        ("UNKNOWN", "*", "*", "*", "*"),
                        ("SHADOW", "*", "*", "*", "*"),
                    ],
                );
            },
        ),
        // The JavaScript half (`__init__.js`, status NOT_APPLICABLE) has no linked grammar (out of
        // scope). The fallback context built by hand is C memory internals (reason c).
        port(
            "ext:12390",
            "python_namespace_facts_parse_errors_are_complete_unknown",
            Py,
            || {
                let r = x("t", "main.py", "from pkg import Before\ndef broken(:\n");
                assert!(r.parse_incomplete);
                expect_ns(&r, &[("UNKNOWN", "*", "*", "*", "reason=parse")]);
            },
        ),
        na(
            "ext:12419",
            "python_namespace_facts_capture_and_copy_fail_atomically",
            Py,
            'c',
            "injects allocation failures with `cbm_py_namespace_test_capture_fail_after` and `cbm_py_namespace_test_copy_fail_after`; C memory internals and test seams",
        ),
        na(
            "ext:12489",
            "python_namespace_facts_validation_rejects_partial_and_unknown_schema",
            Py,
            'c',
            "tests `cbm_py_namespace_facts_valid` / `_copy` on hand-built C structs (`bad.version++`); C memory internals",
        ),
        na(
            "ext:12533",
            "python_namespace_facts_compact_spill_and_copy_keep_owned_payload",
            Py,
            'c',
            "tests arena ownership through `cbm_result_compact` and `cbm_result_spill_park` (`py_facts_owned`); C memory and IO internals",
        ),
        na(
            "ext:12595",
            "python_namespace_facts_unavailable_and_empty_survive_spill",
            Py,
            'c',
            "tests hand-built `CBMPyNamespaceFacts` states through `cbm_result_spill_park` / `_load`; C memory and IO internals",
        ),
        port(
            "ext:12656",
            "python_namespace_facts_multiple_bindings_and_unsupported_effects",
            Py,
            || {
                let src = "import alpha, beta.mod as Beta\nfrom pkg import (One, Two as Local)\nfrom pkg import later\ndef later():\n    pass\nfrom pkg import __all__\ndef __all__():\n    pass\nvalues = {obj: 1}\nclass HasDescriptor:\n    field = descriptor\n__all__ = ['escaped\\n']\n";
                let r = x("t", "main.py", src);
                assert!(!r.parse_incomplete);
                assert!(has_def(&r, "Function", "later") && has_def(&r, "Class", "HasDescriptor"));
                expect_ns(
                    &r,
                    &[
                        ("IMPORT_MODULE", "alpha", "*", "*", "*"),
                        ("IMPORT_MODULE", "Beta", "beta.mod", "*", "*"),
                        ("IMPORT_NAME", "*", "*", "One", "*"),
                        ("IMPORT_NAME", "Local", "*", "Two", "*"),
                        ("IMPORT_NAME", "*", "*", "*", "*"),
                        ("OWN_DEF", "later", "*", "*", "*"),
                        ("IMPORT_NAME", "__all__", "*", "*", "*"),
                        ("OWN_DEF", "__all__", "*", "*", "*"),
                        ("UNKNOWN", "*", "*", "*", "*"),
                        ("SHADOW", "values", "*", "*", "*"),
                        ("UNKNOWN", "*", "*", "*", "*"),
                        ("SHADOW", "*", "*", "*", "reason=unproven_class"),
                        ("UNKNOWN", "*", "*", "*", "*"),
                        ("ALL_UNKNOWN", "*", "*", "*", "*"),
                    ],
                );
            },
        ),
    ]
}
