//! Hand-written ports for ArkTS, PHP, Ruby, Perl, Lua, Luau, Teal, Squirrel, and GDScript (the
//! upstream `TEST` blocks of `test_extraction.c`, `test_extraction_imports.c`,
//! `test_grammar_probe_b.c`, `test_grammar_probe_c.c`, `test_parse_coverage.c`,
//! `test_stack_overflow.c`, `test_lang_contract.c`, and `test_language.c`).

use gg_extract::{Def, FileFacts, QnCtx, extract, registry};

use super::support::*;
use super::{B3Case, port, port_note};

fn count_calls_exact(f: &FileFacts, name: &str) -> usize {
    f.calls.iter().filter(|c| c.callee_name == name).count()
}

fn decorators_contain(d: Option<&Def>, name: &str) -> bool {
    d.is_some_and(|d| d.decorators.iter().any(|x| x.contains(name)))
}

fn count_label(f: &FileFacts, labels: &[&str]) -> usize {
    f.defs.iter().filter(|d| labels.contains(&d.label.as_str())).count()
}

/// `cbm_language_for_extension` of upstream: the row that claims a file name.
fn plugin_name(path: &str) -> &'static str {
    registry()
        .for_path(path)
        .unwrap_or_else(|| panic!("no plugin claims {path}"))
        .name()
}

/// A source with a bracket-nested call chain `f(f(...f(1)...))` of `depth` levels.
fn deep_calls(head: &str, tail: &str, depth: usize) -> String {
    format!("{head}{}1{}{tail}", "f(".repeat(depth), ")".repeat(depth))
}

pub fn cases() -> Vec<B3Case> {
    let mut v = Vec::new();
    v.extend(gdscript());
    v.extend(luau());
    v.extend(lua());
    v.extend(ruby());
    v.extend(php());
    v.extend(perl());
    v.extend(arkts());
    v.extend(squirrel());
    v.extend(teal());
    v.extend(extensions());
    v.extend(graph_level());
    v
}

fn gdscript() -> Vec<B3Case> {
    const L: &str = "gdscript";
    vec![
        port("ext:370", "extract_gdscript_issue186", L, || {
            let r = x(
                "game",
                "player.gd",
                "extends Node\nclass_name Player\n\nvar health = 100\n\nfunc _ready():\n    take_damage(10)\n\nfunc take_damage(amount):\n    health -= amount\n\nclass Inner:\n    func helper():\n        pass\n",
            );
            assert!(has_def(&r, "Function", "_ready"));
            assert!(has_def(&r, "Function", "take_damage"));
            assert!(has_def(&r, "Class", "Inner"));
            assert!(has_call(&r, "take_damage"));
        }),
        port_note(
            "ext:602",
            "class_field_is_one_field_not_also_a_variable",
            L,
            "GDScript part only; the other languages of the block belong to other batches",
            || {
                let r = x("t", "q.gd", "extends Node\nclass Inner:\n    var x = 1\n");
                assert_eq!(count_defs_named(&r, "Variable", "x"), 1);
            },
        ),
    ]
}

fn luau() -> Vec<B3Case> {
    const L: &str = "luau";
    vec![
        port("ext:415", "extract_luau_issue39", L, || {
            let r = x(
                "game",
                "math.luau",
                "local function add(a, b)\n    return a + b\nend\n\nfunction multiply(a, b)\n    return add(a, a) * b\nend\n",
            );
            assert!(count_defs_with_label(&r, "Function") >= 2);
        }),
        port_note(
            "gpb:535",
            "luau_function_nodes",
            L,
            "graph Function and Method nodes (store) replaced by the Function and Method defs",
            || {
                let r = x(
                    "gpb",
                    "utils.luau",
                    "local function clamp(value: number, min: number, max: number): number\n    if value < min then return min end\n    if value > max then return max end\n    return value\nend\n\nlocal function lerp(a: number, b: number, t: number): number\n    return a + (b - a) * clamp(t, 0, 1)\nend\n\nreturn { clamp = clamp, lerp = lerp }\n",
                );
                assert!(count_label(&r, &["Function", "Method"]) >= 1);
            },
        ),
        port_note(
            "gpb:554",
            "luau_type_nodes",
            L,
            "graph nodes (store) replaced by the defs of the callable and type-like labels",
            || {
                let r = x(
                    "gpb",
                    "types.luau",
                    "type Vector2 = {\n    x: number,\n    y: number,\n}\n\ntype Entity = {\n    id: number,\n    name: string,\n    position: Vector2,\n}\n\nlocal function make_entity(id: number, name: string): Entity\n    return { id = id, name = name, position = { x = 0, y = 0 } }\nend\n\nreturn { make_entity = make_entity }\n",
                );
                let labels = [
                    "Function",
                    "Method",
                    "Class",
                    "Struct",
                    "Interface",
                    "Enum",
                    "Trait",
                    "Type",
                ];
                assert!(count_label(&r, &labels) >= 1);
            },
        ),
        port_note(
            "gpb:578",
            "luau_class_style_functions",
            L,
            "graph Function and Method nodes (store) replaced by the Function and Method defs",
            || {
                let r = x(
                    "gpb",
                    "player.luau",
                    "local Player = {}\nPlayer.__index = Player\n\nfunction Player.new(name: string): Player\n    return setmetatable({ name = name, health = 100 }, Player)\nend\n\nfunction Player:takeDamage(amount: number): ()\n    self.health = self.health - amount\nend\n\nfunction Player:isAlive(): boolean\n    return self.health > 0\nend\n\nreturn Player\n",
                );
                assert!(count_label(&r, &["Function", "Method"]) >= 1);
            },
        ),
    ]
}

fn lua() -> Vec<B3Case> {
    const L: &str = "lua";
    vec![
        port("ext:1679", "lua_function", L, || {
            let r = x(
                "t",
                "main.lua",
                "function greet(name)\n  return \"Hello \" .. name\nend\nlocal function helper() end\n",
            );
            assert!(has_def(&r, "Function", "greet"));
        }),
        port("ext:2710", "lua_table_method", L, || {
            let r = x(
                "t",
                "module.lua",
                "local M = {}\nfunction M.create(name)\n    return { name = name }\nend\nfunction M.greet(self)\n    return 'Hi ' .. self.name\nend\nreturn M\n",
            );
            assert!(count_defs_with_label(&r, "Function") >= 1);
        }),
        port("ext:4126", "lua_imports", L, || {
            let r = x(
                "t",
                "main.lua",
                "local json = require(\"dkjson\")\nlocal http = require(\"socket.http\")\n\nlocal function greet() end\n",
            );
            assert!(!r.imports.is_empty());
            assert!(has_import(&r, "dkjson"));
        }),
    ]
}

fn ruby() -> Vec<B3Case> {
    const L: &str = "ruby";
    vec![
        port("ext:837", "ruby_class", L, || {
            let r = x(
                "t",
                "animal.rb",
                "class Animal\n  def initialize(name)\n    @name = name\n  end\n  def speak\n    puts @name\n  end\nend\n",
            );
            assert!(has_def(&r, "Class", "Animal"));
            assert!(has_def(&r, "Method", "speak"));
        }),
        port("ext:849", "ruby_module", L, || {
            let r = x(
                "t",
                "greetable.rb",
                "module Greetable\n  def greet\n    \"Hello\"\n  end\nend\n",
            );
            assert!(has_def_any(&r, "Greetable"));
        }),
        port("ext:4114", "ruby_imports", L, || {
            let r = x(
                "t",
                "app.rb",
                "require 'json'\nrequire 'net/http'\nrequire_relative 'helpers'\n\nclass Foo; end\n",
            );
            assert!(!r.imports.is_empty());
            assert!(has_import(&r, "json"));
        }),
    ]
}

fn php() -> Vec<B3Case> {
    const L: &str = "php";
    vec![
        port("ext:813", "php_class", L, || {
            let r = x(
                "t",
                "User.php",
                "<?php\nclass User { public string $name; public function getName(): string { return $this->name; } }",
            );
            assert!(has_def(&r, "Class", "User"));
            assert!(has_def(&r, "Method", "getName"));
        }),
        port("ext:825", "php_function", L, || {
            let r = x(
                "t",
                "helpers.php",
                "<?php\nfunction greet(string $name): string { return 'Hello ' . $name; }",
            );
            assert!(has_def(&r, "Function", "greet"));
        }),
        port_note(
            "imp:1167",
            "php_require_only_extracted",
            L,
            "the upstream count assertion is informational (`PASS` in both branches)",
            || {
                let r = x(
                    "testproj",
                    "a.php",
                    "<?php\nrequire_once 'vendor/autoload.php';\n$x = 1;\n",
                );
                // The expression statement `require_once ...;` is an import (parse_php_imports).
                assert!(!r.imports.is_empty());
            },
        ),
        port_note(
            "imp:1183",
            "php_namespace_use_zero",
            L,
            "the upstream count assertion is informational (`PASS` in both branches)",
            || {
                let r = x(
                    "testproj",
                    "a.php",
                    "<?php\nuse App\\Http\\Controllers\\Controller;\nclass A extends Controller {}\n",
                );
                // `emit_php_use_decl` handles the declaration: the bug upstream names is fixed.
                assert!(
                    r.imports
                        .iter()
                        .any(|i| i.module_path == "App\\Http\\Controllers\\Controller")
                );
            },
        ),
        port_note(
            "lc:410",
            "contract_php_methods",
            L,
            "graph CALLS edge and type node replaced by their extraction inputs",
            || {
                let r = x(
                    "lc",
                    "Calc.php",
                    "<?php\nclass Calc {\n    public function helper($x) { return $x + 1; }\n    public function run($y) { return $this->helper($y); }\n}\n",
                );
                let run = find_def_labeled(&r, "Method", "run").expect("Method run");
                assert!(
                    r.calls
                        .iter()
                        .any(|c| c.callee_name.ends_with("helper") && c.enclosing_func_qn == run.qn)
                );
                assert!(count_defs_with_label(&r, "Class") >= 1);
            },
        ),
        port_note(
            "ext:11988",
            "extract_deep_callee_chain_completes",
            L,
            "the usage site bytes are omitted (a); the forked child is a thread of the worker stack size",
            || {
                // `$x = ((...((f))...))(...);` under 200,000 parentheses, on an 8 MiB stack.
                const LEVELS: usize = 200_000;
                let src = format!("<?php\n$x = {}f{}(...);\n", "(".repeat(LEVELS), ")".repeat(LEVELS));
                let r = std::thread::Builder::new()
                    .stack_size(8 * 1024 * 1024)
                    .spawn(move || extract("deep_callee.php", src.as_bytes(), &QnCtx { project: "t" }))
                    .unwrap()
                    .join()
                    .expect("extraction did not overflow the worker stack")
                    .expect("extraction failed");
                assert!(!r.parse_incomplete, "the parse was not clean");
                let refs = r.usages.iter().filter(|u| u.ref_name == "f").count();
                assert_eq!(refs, 1, "{} usages of f, expected 1", refs);
                assert!(r.calls.iter().all(|c| c.callee_name != "f"), "`f(...)` is no call");
            },
        ),
        port_note(
            "so:732",
            "lsp_php_deep_nesting_no_crash",
            L,
            "the PHP language-server walk is not ported (b); the extraction of the deep file must not crash",
            || {
                let src = deep_calls(
                    "<?php\nfunction f($a) { return $a; }\nfunction g() { return ",
                    "; }\n",
                    30_000,
                );
                let r = extract("deep.php", src.as_bytes(), &QnCtx { project: "so" });
                assert!(r.is_ok());
            },
        ),
    ]
}

fn perl() -> Vec<B3Case> {
    const L: &str = "perl";
    vec![
        port("ext:1703", "perl_function", L, || {
            let r = x(
                "t",
                "main.pl",
                "sub greet {\n    my ($name) = @_;\n    return \"Hello $name\";\n}\nsub main { greet(\"World\"); }\n",
            );
            assert!(has_def(&r, "Function", "greet"));
        }),
        port("ext:7220", "extract_perl_config_string_not_a_callee", L, || {
            let r = x(
                "t",
                "app.pl",
                "package C;\nsub run {\n  my $cfg = { \"log4perl.appender.File.utf8\" => 1 };\n  helper();\n}\nsub helper { return 1; }\n1;\n",
            );
            assert!(r.calls.iter().all(|c| !c.callee_name.contains('.')));
            assert!(count_calls_exact(&r, "helper") >= 1);
        }),
        port(
            "ext:7244",
            "extract_perl_builtin_call_is_function_not_method",
            L,
            || {
                let r = x(
                    "t",
                    "b.pl",
                    "package B;\nsub run {\n  my @x;\n  push @x, 1;\n  keys %h;\n}\n1;\n",
                );
                assert!(has_call(&r, "push"));
                assert!(r.calls.iter().all(|c| !c.is_method));
            },
        ),
        port("ext:7267", "extract_perl_method_call_flags_is_method", L, || {
            let r = x(
                "t",
                "m.pl",
                "package M;\nsub run {\n  my $self = shift;\n  $self->commit();\n  $dbh->commit();\n  helper();\n}\nsub helper { return 1; }\n1;\n",
            );
            let mut commits = 0;
            for c in &r.calls {
                if c.callee_name == "commit" {
                    commits += 1;
                    assert!(c.is_method);
                }
                if c.callee_name == "helper" {
                    assert!(!c.is_method);
                }
            }
            assert!(commits >= 1);
            assert!(count_calls_exact(&r, "helper") >= 1);
        }),
        port_note(
            "pcov:549",
            "perl_format_followed_by_named_sub_is_complete_issue1838",
            L,
            "`error_region_count` and `error_ranges` omitted (a)",
            || {
                let r = x(
                    "t",
                    "report.pl",
                    "package Report;\nformat REPORT =\n@<<<<<<<<<<<<<<<<<<<<<<<<<<<<<<\n$headline\n.\nsub after_format { return 1; }\n",
                );
                assert!(!r.parse_incomplete && has_def_any(&r, "after_format"));
            },
        ),
        port_note(
            "pcov:568",
            "perl_malformed_source_remains_partial_issue1838",
            L,
            "`error_region_count` and `error_ranges` omitted (a)",
            || {
                let r = x(
                    "t",
                    "broken.pl",
                    "package Broken;\nsub before_error { return 1; }\n} ] } ]\nsub after_error { return 2; }\n",
                );
                assert!(r.parse_incomplete);
            },
        ),
        port_note(
            "so:588",
            "lsp_perl_deep_expression_no_crash",
            L,
            "the Perl language-server walk is not ported (b); the pre-parse nesting guard answers `Err`",
            || {
                let src = deep_calls("sub f { return $_[0]; }\nsub g { return ", "; }\n", 30_000);
                let r = extract("deep.pl", src.as_bytes(), &QnCtx { project: "so" });
                assert_eq!(r.err(), Some(gg_extract::ExtractError::Parse));
            },
        ),
    ]
}

fn arkts() -> Vec<B3Case> {
    const L: &str = "arkts";
    vec![
        port("ext:5275", "arkts_component_struct", L, || {
            let r = x(
                "t",
                "Index.ets",
                "@Entry\n@Component\nstruct Index {\n  @State message: string = 'Hello'\n\n  build() {\n    Column() {\n      Text(this.message).fontSize(20)\n    }\n    .width('100%')\n  }\n}\n",
            );
            assert!(has_def(&r, "Struct", "Index"));
            assert!(has_def(&r, "Method", "build"));
            assert!(has_def(&r, "Field", "message"));
            let s = find_def(&r, "Index");
            assert!(decorators_contain(s, "Component"));
            assert!(decorators_contain(s, "Entry"));
        }),
        port("ext:5296", "arkts_exported_struct_decorators", L, || {
            let r = x(
                "t",
                "TitleBar.ets",
                "@Component\nexport struct TitleBar {\n  @Prop title: string\n\n  build() {\n    Row() {\n      Text(this.title)\n    }\n  }\n}\n",
            );
            assert!(has_def(&r, "Struct", "TitleBar"));
            assert!(decorators_contain(find_def(&r, "TitleBar"), "Component"));
            assert!(has_def(&r, "Field", "title"));
        }),
        port("ext:5310", "arkts_member_decorators", L, || {
            let r = x(
                "t",
                "S.ets",
                "@Component\nstruct S {\n  @State a: number = 0\n  @Prop b: string\n  @Link c: boolean\n  @Provide('k') d: string = ''\n  @Consume('k') e: string\n  @StorageLink('s') f: number = 1\n  @State @Watch('onW') g: boolean = false\n\n  build() {\n  }\n}\n",
            );
            for (n, d) in [
                ("a", "State"),
                ("b", "Prop"),
                ("c", "Link"),
                ("d", "Provide"),
                ("e", "Consume"),
                ("f", "StorageLink"),
                ("g", "Watch"),
            ] {
                assert!(decorators_contain(find_def(&r, n), d), "{n} carries @{d}");
            }
        }),
        port("ext:5335", "arkts_no_phantom_builtin_defs", L, || {
            let r = x(
                "t",
                "S.ets",
                "@Component\nstruct S {\n  build() {\n    Column() {\n      Row() {\n        Text('x').fontSize(10)\n      }\n      List() {\n        ListItem() {\n          Text('y')\n        }\n      }\n      ForEach(this.items, (i: string) => {\n        Text(i)\n      })\n    }\n    .width('100%')\n  }\n}\n",
            );
            for b in ["Column", "Row", "Text", "List", "ListItem", "ForEach"] {
                assert!(!has_def_any(&r, b), "phantom def {b}");
            }
            assert!(has_call(&r, "Column"));
            assert!(has_call(&r, "ListItem"));
            assert!(has_call(&r, "ForEach"));
        }),
        port("ext:5355", "arkts_builder_extend_styles", L, || {
            let r = x(
                "t",
                "b.ets",
                "@Builder\nfunction card(t: string) {\n  Column() {\n    Text(t)\n  }\n}\n\n@Extend(Text)\nfunction fancy(size: number) {\n  .fontSize(size)\n}\n\n@Styles\nfunction pressed() {\n  .backgroundColor('#eee')\n}\n",
            );
            assert!(has_def(&r, "Function", "card"));
            assert!(has_def(&r, "Function", "fancy"));
            assert!(has_def(&r, "Function", "pressed"));
            assert!(decorators_contain(find_def(&r, "card"), "Builder"));
            assert!(decorators_contain(find_def(&r, "fancy"), "Extend"));
        }),
        port("ext:5372", "arkts_lazy_import", L, || {
            let r = x(
                "t",
                "i.ets",
                "import lazy { HeavyModule, Other } from './heavy'\nimport { router } from '@kit.ArkUI'\nimport lazy from './lazymod'\n",
            );
            assert!(has_import(&r, "./heavy"));
            assert!(has_import(&r, "@kit.ArkUI"));
            assert!(has_import(&r, "./lazymod"));
            assert!(import_by_local(&r, "HeavyModule").is_some());
            assert!(import_by_local(&r, "Other").is_some());
        }),
        port("ext:5399", "arkts_ts_compat", L, || {
            let r = x(
                "t",
                "m.ets",
                "@Observed\nclass Model {\n  count: number = 0\n  bump(): void { this.count++ }\n}\n\ninterface Props {\n  title: string\n}\n\nexport function helper(x: number): number {\n  return x * 2\n}\n",
            );
            assert!(has_def(&r, "Class", "Model"));
            assert!(has_def(&r, "Method", "bump"));
            assert!(has_def(&r, "Interface", "Props"));
            assert!(has_def(&r, "Function", "helper"));
        }),
    ]
}

fn squirrel() -> Vec<B3Case> {
    const L: &str = "squirrel";
    vec![
        port_note(
            "gpc:420",
            "squirrel_function_nodes",
            L,
            "graph Function nodes (store) replaced by the Function defs",
            || {
                let r = x(
                    "gpc",
                    "util.nut",
                    "function greet(name) {\n    return \"Hello, \" + name\n}\n\nfunction farewell(name) {\n    return \"Goodbye, \" + name\n}\n",
                );
                assert!(count_defs_with_label(&r, "Function") >= 2);
            },
        ),
        port("gpc:438", "squirrel_class_node", L, || {
            let r = x(
                "gpc",
                "animal.nut",
                "class Animal {\n    name = null\n    constructor(n) { name = n }\n    function speak() { return name + \" speaks\" }\n}\n",
            );
            assert!(count_defs_with_label(&r, "Class") >= 1);
        }),
        port("gpc:455", "squirrel_class_methods", L, || {
            let r = x(
                "gpc",
                "calc.nut",
                "class Calculator {\n    function add(a, b) { return a + b }\n    function sub(a, b) { return a - b }\n}\n",
            );
            assert!(count_defs_with_label(&r, "Method") >= 2);
        }),
        port("gpc:471", "squirrel_class_inheritance", L, || {
            let r = x(
                "gpc",
                "dog.nut",
                "class Animal {\n    function speak() { return \"...\" }\n}\n\nclass Dog extends Animal {\n    function speak() { return \"Woof\" }\n}\n",
            );
            assert!(r.defs.iter().any(|d| !d.bases.is_empty()));
        }),
    ]
}

fn teal() -> Vec<B3Case> {
    const L: &str = "teal";
    vec![
        port_note(
            "gpc:690",
            "teal_function_nodes",
            L,
            "graph Function nodes (store) replaced by the Function defs",
            || {
                let r = x(
                    "gpc",
                    "math.tl",
                    "local function add(a: number, b: number): number\n   return a + b\nend\n\nlocal function multiply(a: number, b: number): number\n   return a * b\nend\n\nlocal function square(x: number): number\n   return multiply(x, x)\nend\n",
                );
                assert!(count_defs_with_label(&r, "Function") >= 3);
            },
        ),
        port("gpc:711", "teal_record_node", L, || {
            let r = x(
                "gpc",
                "types.tl",
                "local record Point\n   x: number\n   y: number\nend\n\nlocal record Color\n   r: number\n   g: number\n   b: number\nend\n",
            );
            assert!(count_defs_with_label(&r, "Class") >= 2);
        }),
        port("gpc:731", "teal_require_not_extracted", L, || {
            let r = x(
                "gpc",
                "main.tl",
                "local json = require(\"dkjson\")\nlocal socket = require(\"socket\")\n\nlocal function run()\n   return json.encode({x = 1})\nend\n",
            );
            assert!(r.imports.len() >= 2);
        }),
        port("gpc:747", "teal_interface_node", L, || {
            let r = x(
                "gpc",
                "drawable.tl",
                "local interface Drawable\n   draw: function(self: Drawable)\nend\n",
            );
            assert!(count_defs_with_label(&r, "Interface") >= 1);
        }),
    ]
}

/// `lang_ext_*` of test_language.c: the file name selects the row.
fn extensions() -> Vec<B3Case> {
    let table: &[(&str, &str, &[&str], &'static str)] = &[
        ("lang:21", "lang_ext_javascript", &["a.js"], "javascript"),
        ("lang:25", "lang_ext_jsx", &["a.jsx"], "javascript"),
        ("lang:31", "lang_ext_mjs_cjs", &["a.mjs", "a.cjs"], "javascript"),
        ("lang:107", "lang_ext_php", &["a.php"], "php"),
        ("lang:111", "lang_ext_lua", &["a.lua"], "lua"),
        ("lang:131", "lang_ext_ruby", &["a.rb"], "ruby"),
        ("lang:135", "lang_ext_rake", &["a.rake"], "ruby"),
        ("lang:139", "lang_ext_gemspec", &["a.gemspec"], "ruby"),
        ("lang:187", "lang_ext_perl", &["a.pl"], "perl"),
        ("lang:191", "lang_ext_pm", &["a.pm"], "perl"),
        ("lang:890", "lang_ext_gdscript", &["a.gd"], "gdscript"),
        ("lang:1008", "lang_ext_teal", &["a.tl"], "teal"),
        ("lang:1023", "lang_ext_luau", &["a.luau"], "luau"),
        ("lang:1240", "lang_ext_arkts", &["a.ets"], "arkts"),
        ("lang:1263", "lang_ext_squirrel", &["a.nut"], "squirrel"),
    ];
    let mut v: Vec<B3Case> = table
        .iter()
        .map(|&(id, name, paths, lang)| {
            port_note(
                id,
                name,
                lang,
                "`cbm_language_for_extension` replaced by `Registry::for_path`",
                move || {
                    for p in paths {
                        assert_eq!(plugin_name(p), lang, "{p}");
                    }
                },
            )
        })
        .collect();
    // The compound extension `.blade.php` is Blade; plain `.php` stays PHP.
    v.push(port("lang:605", "lang_fn_blade_php_compound_issue258", "php", || {
        assert_eq!(plugin_name("login.blade.php"), "blade");
        assert_eq!(plugin_name("alert.blade.php"), "blade");
        assert_eq!(plugin_name("index.php"), "php");
    }));
    v
}

/// Upstream tests that index a fixture through the graph pipeline. The port keeps the extraction
/// facts that feed the asserted edge or node.
fn graph_level() -> Vec<B3Case> {
    let call_in = |f: &FileFacts, caller: &str, callee: &str| {
        let c = f
            .defs
            .iter()
            .find(|d| d.name == caller && matches!(d.label.as_str(), "Function" | "Method"))
            .unwrap_or_else(|| panic!("no Function or Method {caller}"));
        assert!(
            f.calls
                .iter()
                .any(|k| k.callee_name == callee && k.enclosing_func_qn == c.qn),
            "no call of {callee} inside {caller}: {:?}",
            f.calls
        );
    };
    vec![
        port_note(
            "mkc:264",
            "mkc_c1_ruby_type_new",
            "ruby",
            "CALLS edge of the graph pass replaced by its extraction input: a Call of `Widget` inside `make`",
            move || {
                let r = x(
                    "mkc",
                    "widget.rb",
                    "class Widget\n  def initialize(name)\n    @name = name\n  end\n\n  def label\n    @name\n  end\nend\n\ndef make(name)\n  Widget.new(name)\nend\n",
                );
                call_in(&r, "make", "Widget");
            },
        ),
        port_note(
            "mkc:904",
            "mkc_c5_ruby_duck_typed_call",
            "ruby",
            "CALLS edge of the graph pass replaced by its extraction input",
            move || {
                let r = x(
                    "mkc",
                    "algo.rb",
                    "def first(collection)\n  collection.empty? ? nil : collection.first\nend\n\ndef run(items)\n  first(items)\nend\n",
                );
                call_in(&r, "run", "first");
            },
        ),
        port_note(
            "mkc:967",
            "mkc_c6_ruby_class_method",
            "ruby",
            "CALLS edge of the graph pass replaced by its extraction input: the callee spelling is `Config.version`",
            move || {
                let r = x(
                    "mkc",
                    "config.rb",
                    "class Config\n  def self.version\n    '1.0'\n  end\n\n  def self.default\n    new\n  end\nend\n\ndef run\n  Config.version\nend\n",
                );
                call_in(&r, "run", "Config.version");
                assert!(has_def(&r, "Method", "version"));
            },
        ),
        port_note(
            "mkc:1054",
            "mkc_c7_ruby_inherited_method",
            "ruby",
            "CALLS edge of the graph pass replaced by its extraction input",
            move || {
                let r = x(
                    "mkc",
                    "zoo.rb",
                    "class Animal\n  def describe\n    'animal'\n  end\n\n  def speak\n    '...'\n  end\nend\n\nclass Dog < Animal\n  def speak\n    'woof'\n  end\n\n  def run\n    describe()\n  end\nend\n",
                );
                call_in(&r, "run", "describe");
            },
        ),
        port_note(
            "mkc:614",
            "mkc_c3_php8_attribute",
            "php",
            "DECORATES edge of the graph pass replaced by its extraction input: the decorators of the Function",
            || {
                let r = x(
                    "mkc",
                    "routes.php",
                    "<?php\nfunction Route(string $path): callable {\n    return function() use ($path) { return $path; };\n}\n\n#[Route('/users')]\nfunction listUsers(): array {\n    return [];\n}\n\n#[Route('/items')]\nfunction listItems(): array {\n    return [];\n}\n",
                );
                assert!(decorators_contain(
                    find_def_labeled(&r, "Function", "listUsers"),
                    "Route"
                ));
                assert!(decorators_contain(
                    find_def_labeled(&r, "Function", "listItems"),
                    "Route"
                ));
                assert!(find_def_labeled(&r, "Function", "Route").is_some_and(|d| d.decorators.is_empty()));
            },
        ),
        port_note(
            "mnc:1564",
            "mn_module_php_namespace",
            "php",
            "graph type and CALLS counts replaced by their extraction inputs",
            move || {
                let r = x(
                    "mn",
                    "Calc.php",
                    "<?php\nnamespace App\\Util;\n\nclass Calc {\n    public function add(int $a, int $b): int {\n        return $a + $b;\n    }\n    public function double(int $n): int {\n        return $this->add($n, $n);\n    }\n}\n",
                );
                assert!(count_defs_with_label(&r, "Class") >= 1);
                assert!(!r.calls.is_empty());
            },
        ),
        port_note(
            "crc:128",
            "call_reference_javascript_use_before_local_shadow_is_not_global",
            "javascript",
            "graph edges and the lexical shadow check omitted (a): the lexical binding table is dropped; the Call and the call-reference usage are kept",
            move || {
                let r = x(
                    "crc",
                    "shadow.js",
                    "function handler() {}\nfunction accept(callback) {}\nfunction caller() {\n  accept(handler);\n  const handler = () => {};\n}\n",
                );
                call_in(&r, "caller", "accept");
                assert!(count_defs_named(&r, "Function", "handler") >= 1);
                let caller = find_def_labeled(&r, "Function", "caller").expect("caller");
                assert!(
                    r.usages
                        .iter()
                        .any(|u| u.ref_name == "handler" && u.enclosing_func_qn == caller.qn)
                );
            },
        ),
        port_note(
            "pipe:17925",
            "pipeline_lua_anonymous_functions",
            "lua",
            "graph Function nodes replaced by the Function defs",
            || {
                let r = x(
                    "pipe",
                    "app.lua",
                    "local run_before_filter\nrun_before_filter = function(filter, r)\n  return filter(r)\nend\n\nlocal validate = function(data)\n  return data ~= nil\nend\n\nfunction named_func(x)\n  return x + 1\nend\n",
                );
                assert!(count_defs_with_label(&r, "Function") >= 3);
                for n in ["run_before_filter", "validate", "named_func"] {
                    assert!(has_def(&r, "Function", n), "{n}");
                }
            },
        ),
        port_note(
            "pipe:2928#javascript",
            "pipeline_call_reference_sequential_parallel_edge_set_parity",
            "javascript",
            "JavaScript row only; edge-set parity of the two drivers and the shadow rows omitted (c)",
            move || {
                let r = x(
                    "pipe",
                    "parity.js",
                    "function javascriptReferenceTarget() {}\nfunction javascriptReferenceAccept(callback) {}\nfunction javascriptReferenceSite() {\n  javascriptReferenceAccept(javascriptReferenceTarget);\n}\n",
                );
                call_in(&r, "javascriptReferenceSite", "javascriptReferenceAccept");
                let site = find_def_labeled(&r, "Function", "javascriptReferenceSite").expect("site");
                assert!(
                    r.usages
                        .iter()
                        .any(|u| u.ref_name == "javascriptReferenceTarget" && u.enclosing_func_qn == site.qn)
                );
            },
        ),
        port_note(
            "pipe:2928#php",
            "pipeline_call_reference_sequential_parallel_edge_set_parity",
            "php",
            "PHP row only; edge-set parity of the two drivers omitted (c)",
            move || {
                let r = x(
                    "pipe",
                    "parity.php",
                    "<?php\nfunction phpReferenceTarget(): void {}\nfunction phpReferenceAccept(callable $callback): void {}\nfunction phpReferenceSite(): void { phpReferenceAccept(phpReferenceTarget(...)); }\n",
                );
                call_in(&r, "phpReferenceSite", "phpReferenceAccept");
                let site = find_def_labeled(&r, "Function", "phpReferenceSite").expect("site");
                assert!(
                    r.usages
                        .iter()
                        .any(|u| u.ref_name == "phpReferenceTarget" && u.enclosing_func_qn == site.qn)
                );
                // `f(...)` is a reference to `f`, not a call of it.
                assert!(!r.calls.iter().any(|c| c.callee_name == "phpReferenceTarget"));
            },
        ),
        port_note(
            "pipe:2928#perl",
            "pipeline_call_reference_sequential_parallel_edge_set_parity",
            "perl",
            "Perl row only; edge-set parity of the two drivers omitted (c)",
            move || {
                let r = x(
                    "pipe",
                    "parity.pl",
                    "sub perlReferenceTarget {}\nsub perlReferenceAccept { my ($callback) = @_; }\nsub perlReferenceSite { perlReferenceAccept(\\&perlReferenceTarget); }\n",
                );
                call_in(&r, "perlReferenceSite", "perlReferenceAccept");
                let site = find_def_labeled(&r, "Function", "perlReferenceSite").expect("site");
                assert!(
                    r.usages
                        .iter()
                        .any(|u| u.ref_name == "perlReferenceTarget" && u.enclosing_func_qn == site.qn)
                );
            },
        ),
        port_note(
            "ei:1768",
            "ei_php_declared_functions_and_alias_issue1186",
            "php",
            "import kind (function, const) omitted (a); the IMPORTS edge targets of the store omitted (c)",
            || {
                let r = x(
                    "php_import_test",
                    "main.php",
                    "<?php\nnamespace Main;\nuse Lib\\Util\\{function render as fmt, function encode as enc, Helper as H};\nuse Lib\\Extra as Tools;\nuse \\Lib\\Other\\Other as FullyQualified;\nclass Main {\n}\n",
                );
                for (local, module) in [
                    ("fmt", "Lib\\Util\\render"),
                    ("enc", "Lib\\Util\\encode"),
                    ("H", "Lib\\Util\\Helper"),
                    ("Tools", "Lib\\Extra"),
                ] {
                    let i = import_by_local(&r, local).unwrap_or_else(|| panic!("no import {local}: {:?}", r.imports));
                    assert_eq!(i.module_path, module, "{local}");
                    assert!(!i.is_default);
                }
                assert!(import_by_local(&r, "FullyQualified").is_some());
            },
        ),
    ]
}
