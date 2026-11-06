//! Parity cases from `test_extraction.c`, lines 1-5200: basic definitions,
//! imports, Python nesting (#1548), module QNs.

use super::support::*;
use Lang::*;

pub fn cases() -> Vec<Case> {
    vec![
        port("ext:163", "extract_ts_factory_object_methods_issue341", Ts, || {
            let r = x(
                "t",
                "item-actions.ts",
                "export function createItemActions(set, get) {\n  return {\n    addItem: (type, id) => { return 1; },\n    moveItem: (id, target) => { return 2; },\n    deleteItem: (id) => { return 3; },\n  };\n}\n",
            );
            for n in ["createItemActions", "addItem", "moveItem", "deleteItem"] {
                assert!(has_def_any(&r, n), "no def {n}");
            }
        }),
        // Upstream also asserts `arena.total_alloc < 128 KiB` (C memory internals, reason c). The def part is ported.
        port("ext:204", "traversal_stack_not_in_result_arena_issue2010", Ts, || {
            let r = x("t", "a.ts", "export const x = 1;\n");
            assert!(has_def_any(&r, "x"));
        }),
        port("ext:782", "python_class_base_extracted_bare", Py, || {
            let r = x(
                "t",
                "models.py",
                "class Base:\n    pass\n\n\nclass Animal(Base):\n    pass\n",
            );
            let cls = find_def_labeled(&r, "Class", "Animal").expect("class Animal");
            assert!(!cls.bases.is_empty(), "a subclass must record at least one base");
            assert!(cls.bases.iter().any(|b| b == "Base"), "bases: {:?}", cls.bases);
        }),
        // Upstream asserts `field_types` entries and count (dropped field, reason a). The retained
        // assertion (no def has label Field) is ported.
        port(
            "ext:1470",
            "python_annotated_instance_fields_exported_issue1277",
            Py,
            || {
                let src = "class Trainer(Base):\n    engine: Contract\n    limit: int = 3\n    plain = 5\n\n    def __init__(self, strategies: Contract, n, opt: 'Other' = None):\n        self.strategies = strategies\n        self.typed: Contract = strategies\n        self.count = n\n        self.made = make()\n        self.opt = opt\n        if n:\n            self.nested: Nested = n\n        def inner(other: Inner):\n            self.hidden = other\n\n    def later(self, x: Later):\n        self.late = x\n";
                let r = x("t", "trainer.py", src);
                assert!(r.defs.iter().all(|d| d.label != "Field"));
            },
        ),
        port("ext:1521", "python_type_checking_imports_flagged_issue1277", Py, || {
            let src = "from typing import TYPE_CHECKING\nimport typing\nif TYPE_CHECKING:\n    from trainer import Trainer\n    import contracts\nelse:\n    from fallback import Runtime\nif typing.TYPE_CHECKING:\n    from engine import Engine as Eng\nif FLAG:\n    from other import Conditional\n";
            let r = x("t", "loop.py", src);
            assert!(
                !import_by_local(&r, "TYPE_CHECKING")
                    .expect("TYPE_CHECKING")
                    .type_checking_only
            );
            assert!(import_by_local(&r, "Trainer").expect("Trainer").type_checking_only);
            assert!(import_by_local(&r, "contracts").expect("contracts").type_checking_only);
            assert!(import_by_local(&r, "Eng").expect("Eng").type_checking_only);
            assert!(import_by_local(&r, "Runtime").is_none());
            assert!(import_by_local(&r, "Conditional").is_none());
        }),
        port(
            "ext:1558",
            "python_type_checking_rebound_in_else_unrecorded_issue1277",
            Py,
            || {
                let src = "from typing import TYPE_CHECKING\nif TYPE_CHECKING:\n    from airflow.sdk.execution_time.secrets_masker import mask_secret\n    from airflow.sdk.types import OnlyTyped\nelse:\n    try:\n        from airflow.sdk.log import mask_secret\n    except ImportError:\n        mask_secret = None\nif TYPE_CHECKING:\n    from compat.types import Starred\nelif SOMETHING:\n    from compat import *\n";
                let r = x("t", "hook.py", src);
                assert!(import_by_local(&r, "OnlyTyped").expect("OnlyTyped").type_checking_only);
                assert!(import_by_local(&r, "mask_secret").is_none());
                assert!(import_by_local(&r, "Starred").is_none());
                assert!(import_by_local(&r, "compat").is_none());
                assert!(import_by_local(&r, "TYPE_CHECKING").is_some());
            },
        ),
        port("ext:1585", "python_function", Py, || {
            let r = x(
                "t",
                "main.py",
                "def greet(name):\n    return f\"Hello {name}\"\n\ndef main():\n    greet(\"World\")\n",
            );
            assert!(has_def(&r, "Function", "greet"));
            assert!(has_def(&r, "Function", "main"));
        }),
        port("ext:1597", "python_class", Py, || {
            let r = x(
                "t",
                "dog.py",
                "class Dog:\n    def __init__(self, name):\n        self.name = name\n    def speak(self):\n        return f\"Woof from {self.name}\"\n",
            );
            assert!(has_def(&r, "Class", "Dog"));
            assert!(has_def(&r, "Method", "speak"));
        }),
        port("ext:1636", "ts_function", Ts, || {
            let r = x(
                "t",
                "util.ts",
                "export function greet(name: string): string { return `Hello ${name}`; }\nfunction helper(): void {}\n",
            );
            assert!(has_def(&r, "Function", "greet"));
        }),
        port("ext:1647", "ts_class", Ts, || {
            let r = x(
                "t",
                "service.ts",
                "class Service {\n  private name: string;\n  constructor(name: string) { this.name = name; }\n  getName(): string { return this.name; }\n}\n",
            );
            assert!(has_def(&r, "Class", "Service"));
        }),
        na(
            "ext:1659",
            "body_tokens_type_identifier",
            Ts,
            'a',
            "asserts only `defs.items[i].body_tokens` contains \"SerializedResult\"; body_tokens is dropped (design D4 table)",
        ),
        port("ext:2673", "python_decorator", Py, || {
            let r = x(
                "t",
                "router.py",
                "class Router:\n    @staticmethod\n    def route(path: str):\n        def decorator(func): return func\n        return decorator\n",
            );
            assert!(has_def(&r, "Class", "Router"));
        }),
        port("ext:2685", "ts_interface", Ts, || {
            let r = x(
                "t",
                "repo.ts",
                "export interface Repository<T> { findById(id: number): T; save(entity: T): void; delete(id: number): void; }\n",
            );
            assert!(!r.defs.is_empty());
        }),
        port("ext:2697", "tsx_component", Tsx, || {
            let r = x(
                "t",
                "Greeting.tsx",
                "import React from 'react';\ninterface Props { name: string; }\nexport function Greeting({ name }: Props) {\n    return <div>Hello {name}</div>;\n}\nexport default Greeting;\n",
            );
            assert!(has_def(&r, "Function", "Greeting"));
        }),
        // Upstream also asserts a non-empty `docstring` (dropped field, reason a). The def part is ported.
        port("ext:3450", "python_docstring", Py, || {
            let r = x(
                "test",
                "test.py",
                "def compute(x, y):\n    \"\"\"Compute the sum of x and y.\"\"\"\n    return x + y\n",
            );
            assert!(has_def(&r, "Function", "compute"));
        }),
        port("ext:3734", "python_calls", Py, || {
            let r = x(
                "t",
                "main.py",
                "import os\ndef main():\n    os.path.exists('/tmp')\n    print('hello')\n",
            );
            assert!(!r.calls.is_empty());
        }),
        port("ext:3746", "python_iris_classMethodValue", Py, || {
            let r = x(
                "t",
                "store.py",
                "import iris\niris_obj = iris.cls('%Library.ObjectScript')\ndef call_bfs(n):\n    return iris_obj.classMethodValue('Graph.KG.TraversalBFS', 'BFSFastJson', n)\n",
            );
            assert!(has_call(&r, "Graph.KG.TraversalBFS.BFSFastJson"));
        }),
        port("ext:3802", "python_iris_cls_receiver_is_class_aware", Py, || {
            let src = "import iris\ndef want_a():\n    return iris.cls(\"Pkg.A\").Run(\"x\")\ndef want_b():\n    return iris.cls('Pkg.B').Run('x')\ndef dynamic(name):\n    return iris.cls(name).Run('x')\ndef fstring(n):\n    return iris.cls(f'Pkg.{n}').Run('x')\ndef unrelated_receiver():\n    return some_random_thing.Run('x')\n";
            let r = x("t", "caller.py", src);
            let run_in = |func: &str| {
                r.calls
                    .iter()
                    .filter(|c| {
                        (c.callee_name == "Run" || c.callee_name.ends_with(".Run"))
                            && c.enclosing_func_qn.ends_with(&format!(".{func}"))
                    })
                    .count()
            };
            assert_eq!(count_calls_in_func(&r, "Pkg.A.Run", "want_a"), 1);
            assert_eq!(count_calls_in_func(&r, "Pkg.B.Run", "want_b"), 1);
            assert_eq!(count_calls_in_func(&r, "Pkg.A.Run", "want_b"), 0);
            assert_eq!(run_in("want_a"), 1);
            assert_eq!(run_in("want_b"), 1);
            assert_eq!(run_in("dynamic"), 1);
            assert_eq!(count_calls_in_func(&r, "name.Run", "dynamic"), 0);
            assert_eq!(count_calls_in_func(&r, "f'Pkg.{n}'.Run", "fstring"), 0);
            assert_eq!(count_calls_in_func(&r, "Pkg.{n}.Run", "fstring"), 0);
            assert_eq!(count_calls_in_func(&r, "Pkg.A.Run", "unrelated_receiver"), 0);
            assert_eq!(count_calls_in_func(&r, "Pkg.B.Run", "unrelated_receiver"), 0);
        }),
        port("ext:3835", "python_iris_invokeClassMethod", Py, || {
            let r = x(
                "t",
                "svc.py",
                "def call(db):\n    return db.invokeClassMethod('MyApp.Service', 'SomeClassMethod', 1)\n",
            );
            assert_eq!(count_calls_in_func(&r, "MyApp.Service.SomeClassMethod", "call"), 1);
        }),
        port("ext:3858", "python_imports", Py, || {
            let r = x(
                "t",
                "main.py",
                "import os\nfrom sys import argv\nfrom collections import defaultdict\n",
            );
            assert!(!r.imports.is_empty());
        }),
        port("ext:3883", "python_package_relative_import_paths", Py, || {
            let r = x(
                "t",
                "comp/web/sub/mod.py",
                "from . import async_register\nfrom .. import shared\nfrom . import local_fn as lf\nfrom .helpers import helper_fn\nfrom pkg.db import get_row\n",
            );
            let path = |l: &str| {
                import_by_local(&r, l)
                    .unwrap_or_else(|| panic!("import {l}"))
                    .module_path
                    .clone()
            };
            assert_eq!(path("async_register"), ".async_register");
            assert_eq!(path("shared"), "..shared");
            assert_eq!(path("lf"), ".local_fn");
            assert_eq!(path("helper_fn"), ".helpers.helper_fn");
            assert_eq!(path("get_row"), "pkg.db.get_row");
        }),
        // Upstream also runs Svelte, HTML, and Astro hosts (no linked grammar, out of scope). The
        // plain `.ts` part is ported.
        port("ext:4286", "embedded_structure_sibling_hosts_issue1807", Ts, || {
            let r = x("t", "plain.ts", "function plainTs(): void { target(); }\n");
            assert_eq!(count_defs_named(&r, "Function", "plainTs"), 1);
            assert_eq!(count_calls_named(&r, "target"), 1);
        }),
        port("ext:4797", "python_init_module_qn_not_collide_with_folder", Py, || {
            let r = x(
                "proj",
                "mypackage/__init__.py",
                "class Config:\n    DEBUG = True\n\ndef setup():\n    pass\n",
            );
            assert_eq!(r.defs[0].label, "Module");
            assert!(r.module_qn.contains("__init__"), "module_qn {}", r.module_qn);
            let cfg: Vec<_> = r.defs.iter().filter(|d| d.name == "Config").collect();
            assert_eq!(cfg.len(), 1);
            assert_eq!(cfg[0].qn, "proj.mypackage.Config");
        }),
        port("ext:4831", "python_init_nested_module_qn", Py, || {
            let r = x(
                "proj",
                "docker-images/cloud-runs/bq-sync-api/__init__.py",
                "def greet():\n    return 'hello'\n",
            );
            assert!(r.module_qn.contains("__init__"), "module_qn {}", r.module_qn);
        }),
        port(
            "ext:4901",
            "extract_python_nested_def_qualified_by_enclosing_def_issue1548",
            Py,
            || {
                let src = "def target():\n    return 0\n\n\ndef module_level():\n    return target()\n\n\nif True:\n    def inside_if():\n        return target()\n\n\ndef factory():\n    def nested():\n        return target()\n    return nested\n\n\ndef outer():\n    def middle():\n        def inner():\n            return target()\n        return inner\n    return middle\n";
                let r = x("t", "app.py", src);
                let nested = pyn_def(&r, "t.app.factory.nested").expect("nested");
                assert_eq!(nested.label, "Function");
                assert_eq!(nested.start_line, 15);
                assert!(pyn_def(&r, "t.app.outer.middle").is_some());
                assert!(pyn_def(&r, "t.app.outer.middle.inner").is_some());
                assert_eq!(pyn_def_count(&r, "t.app.nested"), 0);
                assert_eq!(pyn_def_count(&r, "t.app.inner"), 0);
                for q in ["t.app.target", "t.app.module_level", "t.app.inside_if", "t.app.factory"] {
                    assert!(pyn_def(&r, q).is_some(), "{q}");
                }
                assert!(pyn_defs_unique(&r));
            },
        ),
        port(
            "ext:4953",
            "extract_python_nested_def_calls_attributed_to_it_issue1548",
            Py,
            || {
                let src = "def target():\n    return 0\n\ndef factory():\n    def nested():\n        return target()\n    return nested\n\ndef outer():\n    def middle():\n        def inner():\n            return target()\n        return inner\n    return middle\n";
                let r = x("t", "app.py", src);
                assert_eq!(pyn_calls(&r, "target", "t.app.factory.nested"), 1);
                assert_eq!(pyn_calls(&r, "target", "t.app.outer.middle.inner"), 1);
                assert_eq!(pyn_calls(&r, "target", "t.app.factory"), 0);
                assert_eq!(pyn_calls(&r, "target", "t.app.nested"), 0);
                assert_eq!(pyn_calls(&r, "target", "t.app.inner"), 0);
            },
        ),
        // Upstream also asserts `route_path` and `route_method` (dropped fields, reason a). The defs,
        // decorators, and calls are ported.
        port(
            "ext:4984",
            "extract_python_decorated_nested_route_handler_issue1548",
            Py,
            || {
                let src = "from flask import Flask\n\ndef create_app():\n    app = Flask(__name__)\n\n    @app.route(\"/users/<uid>\")\n    def show_user(uid):\n        return render(uid)\n\n    @app.get(\"/health\")\n    async def health():\n        return render(\"ok\")\n\n    return app\n";
                let r = x("t", "web.py", src);
                let show = pyn_def(&r, "t.web.create_app.show_user").expect("show_user");
                assert!(!show.decorators.is_empty());
                assert!(pyn_def(&r, "t.web.create_app.health").is_some());
                assert_eq!(pyn_calls(&r, "render", "t.web.create_app.show_user"), 1);
                assert_eq!(pyn_calls(&r, "render", "t.web.create_app.health"), 1);
                assert!(pyn_defs_unique(&r));
            },
        ),
        port("ext:5019", "extract_python_nested_class_issue1548", Py, || {
            let src = "def create_app():\n    class Settings:\n        debug = False\n\n        def value(self):\n            return load(self)\n\n    return Settings().value()\n";
            let r = x("t", "web.py", src);
            assert_eq!(
                pyn_def(&r, "t.web.create_app.Settings").expect("Settings").label,
                "Class"
            );
            let value = pyn_def(&r, "t.web.create_app.Settings.value").expect("value");
            assert_eq!(value.label, "Method");
            assert_eq!(value.parent.as_deref(), Some("t.web.create_app.Settings"));
            assert_eq!(pyn_calls(&r, "load", "t.web.create_app.Settings.value"), 1);
            assert_eq!(pyn_def_count(&r, "t.web.Settings"), 0);
            assert!(pyn_defs_unique(&r));
        }),
        // Upstream also asserts `nested->is_recursive` (complexity, dropped field, reason a).
        port(
            "ext:5051",
            "extract_python_nested_def_named_like_its_method_issue1548",
            Py,
            || {
                let src = "class Tree:\n    def visit(self, node):\n        def visit(n):\n            if n:\n                visit(n.child)\n                render(n)\n\n        visit(node)\n";
                let r = x("t", "m.py", src);
                assert_eq!(pyn_def(&r, "t.m.Tree.visit").expect("method").label, "Method");
                let nested = pyn_def(&r, "t.m.Tree.visit.visit").expect("nested");
                assert_eq!(nested.label, "Function");
                assert_eq!(nested.start_line, 3);
                assert_eq!(pyn_calls(&r, "visit", "t.m.Tree.visit.visit"), 1);
                assert_eq!(pyn_calls(&r, "render", "t.m.Tree.visit.visit"), 1);
                assert_eq!(pyn_calls(&r, "visit", "t.m.Tree.visit"), 1);
                assert_eq!(pyn_calls(&r, "render", "t.m.Tree.visit"), 0);
                assert!(pyn_defs_unique(&r));
            },
        ),
        port(
            "ext:5082",
            "extract_python_lambda_and_comprehension_stay_in_enclosing_def_issue1548",
            Py,
            || {
                let src = "def work(items):\n    double = lambda x: scale(x)\n    squares = [scale(i) for i in items]\n    table = {k: scale(k) for k in items}\n    return double(squares), table\n";
                let r = x("t", "c.py", src);
                assert!(pyn_def(&r, "t.c.work").is_some());
                assert!(r.defs.iter().all(|d| !d.qn.starts_with("t.c.work.")));
                assert_eq!(pyn_calls(&r, "scale", "t.c.work"), 3);
                assert!(pyn_defs_unique(&r));
            },
        ),
        na(
            "ext:5106",
            "extract_python_nested_def_env_access_attributed_to_it_issue1548",
            Py,
            'a',
            "asserts only `r->env_accesses` entries (`env_key`, `enclosing_func_qn`); env accesses are dropped (PORTING.md: env_access not ported)",
        ),
        port("ext:5136", "js_index_module_qn_not_collide_with_folder", Ts, || {
            let r = x(
                "proj",
                "src/components/index.ts",
                "export function App() { return null; }\n",
            );
            assert!(r.module_qn.contains("index"), "module_qn {}", r.module_qn);
        }),
        port("ext:5149", "python_regular_module_qn_unchanged", Py, || {
            let r = x("proj", "mypackage/utils.py", "def helper():\n    pass\n");
            assert_eq!(r.module_qn, "proj.mypackage.utils");
        }),
    ]
}
