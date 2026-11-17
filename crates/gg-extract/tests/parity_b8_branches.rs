//! Batch B8: one test per ported upstream special-case branch (US-006), for
//! the branches that the upstream test files do not reach directly. Each test
//! cites the upstream branch (codebase-memory-mcp @ d4980ad7570b). The
//! expected values follow the upstream code, not the output of the port.

use gg_extract::{FileFacts, QnCtx, extract};

fn x(path: &str, src: &str) -> FileFacts {
    extract(path, src.as_bytes(), &QnCtx { project: "t" }).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn names(f: &FileFacts, label: &str) -> Vec<String> {
    f.defs
        .iter()
        .filter(|d| d.label == label)
        .map(|d| d.name.clone())
        .collect()
}

fn callees(f: &FileFacts) -> Vec<&str> {
    f.calls.iter().map(|c| c.callee_name.as_str()).collect()
}

fn paths(f: &FileFacts) -> Vec<&str> {
    f.imports.iter().map(|i| i.module_path.as_str()).collect()
}

// ---------------------------------------------------------------- embedded

/// `apply_script_attribute` (extract_imports.c:2268): `lang=` names the
/// grammar after ASCII trimming and case folding; another value rules the block out.
#[test]
fn embedded_lang_attribute_selects_the_grammar() {
    let f = x(
        "a.html",
        "<script lang=\" TS \">function t(): void { u(); }</script>\n<script lang=\"JavaScript\">function j() { k(); }</script>\n<script lang=\"coffee\">function c() { z(); }</script>\n",
    );
    assert_eq!(names(&f, "Function"), ["t", "j"]);
    assert_eq!(callees(&f), ["u", "k"]);
}

/// `src=` rules a block out for every host, whatever the case of the name
/// (`ascii_trimmed_equals`, extract_imports.c:2223).
#[test]
fn embedded_src_attribute_rules_the_block_out() {
    let f = x("a.vue", "<script SRC=\"./x.js\">function hidden() {}</script>\n");
    assert!(names(&f, "Function").is_empty());
}

/// `type=` passes only the JavaScript forms (extract_imports.c:2292); a `type`
/// attribute with no value counts as empty and passes.
#[test]
fn embedded_type_attribute_forms() {
    let f = x(
        "a.html",
        "<script type>function a() {}</script>\n<script type=\"\">function b() {}</script>\n<script type=\"MODULE\">function c() {}</script>\n<script type=\"text/typescript\">function d() {}</script>\n",
    );
    assert_eq!(names(&f, "Function"), ["a", "b", "c"]);
}

/// An attribute that is none of `src`, `lang`, `type` passes
/// (extract_imports.c:2296): `setup`, `context="module"`, `defer`.
#[test]
fn embedded_other_attributes_pass() {
    let f = x("a.vue", "<script setup defer data-x=\"1\">function a() {}</script>\n");
    assert_eq!(names(&f, "Function"), ["a"]);
}

/// `MAX_EMBEDDED_BLOCKS` (extract_imports.c:2392): sixteen blocks per embedded spec.
#[test]
fn embedded_block_cap_is_sixteen() {
    let src: String = (0..20)
        .map(|i| format!("<script>function f{i}() {{}}</script>\n"))
        .collect();
    let f = x("a.html", &src);
    assert_eq!(names(&f, "Function").len(), 16);
    assert_eq!(names(&f, "Function")[15], "f15");
}

/// `SCRIPT_ATTR_STACK_CAP` (extract_imports.c:2304): a start tag with more than
/// 128 named children on the attribute walk rules the block out.
#[test]
fn embedded_attribute_stack_cap() {
    let attrs: String = (0..200).map(|i| format!(" a{i}=\"1\"")).collect();
    let f = x("a.html", &format!("<script{attrs}>function many() {{}}</script>\n"));
    assert!(names(&f, "Function").is_empty());
}

/// Astro: the frontmatter fence is TypeScript with no attribute to read, a
/// `<script>` body is TypeScript unless `lang=` says JavaScript
/// (lang_specs.c:919, extract_imports.c:2303).
#[test]
fn astro_blocks_default_to_typescript() {
    let f = x(
        "a.astro",
        "---\nfunction a(x: number): number { return x; }\n---\n<script lang=\"js\">function b() {}</script>\n<script>function c(y: string): void {}</script>\n",
    );
    assert_eq!(names(&f, "Function"), ["a", "b", "c"]);
}

/// `embedded_collect_content_nodes` (extract_imports.c:2190): a script node
/// holds one block, and the walk does not search inside it. The imports of the
/// block come before the tag imports of HTML (`parse_html_imports`, extract_imports.c:3070).
#[test]
fn html_block_imports_come_before_tag_imports() {
    let f = x(
        "a.html",
        "<link href=\"s.css\"><script>import a from './a.js';</script><img src=\"i.png\"/>",
    );
    assert_eq!(paths(&f), ["./a.js", "s.css", "i.png"]);
}

/// `html_extract_tag_src` (extract_imports.c:3050): `src` and `href` are
/// matched case-sensitively and need an `attribute_value`.
#[test]
fn html_tag_src_and_href() {
    let f = x(
        "a.html",
        "<a href=\"x.html\">y</a><img SRC=\"no.png\"><img src=\"\"><img src><script src=\"app.js\"></script>",
    );
    assert_eq!(paths(&f), ["x.html", "app.js"]);
}

/// Vue, Svelte, and Astro run the embedded walker only: no tag imports.
#[test]
fn markup_hosts_other_than_html_read_no_tag_attributes() {
    let f = x(
        "a.vue",
        "<template><img src=\"i.png\"></template>\n<script src=\"./x.js\"></script>\n",
    );
    assert!(f.imports.is_empty());
}

// --------------------------------------------------------------------- css

/// `extract_css_callee` (extract_calls.c:896): a `call_expression` names its
/// `function_name` child. `var` is a keyword that the `function_name` role
/// overrides (`primary_callee_name_is_allowed`, extract_calls.c:4323).
#[test]
fn css_call_expression_callee_and_var() {
    let f = x(
        "a.css",
        ".a { background: url(\"b.png\"); color: var(--c, red); width: calc(1px + 2px); }\n",
    );
    assert_eq!(callees(&f), ["url", "var", "calc"]);
}

/// Only CSS overrides the keyword table: an SCSS `var(...)` is no call.
#[test]
fn scss_var_is_still_a_keyword() {
    let f = x("a.scss", ".a { color: var(--c); width: calc(1px); }\n");
    assert_eq!(callees(&f), ["calc"]);
}

/// `css_push_import_from_stmt` (extract_imports.c:3000): the `string_value`,
/// unquoted through its `string_content`; no string, no import (`@import url(x)`).
#[test]
fn css_imports_need_a_string() {
    let f = x(
        "a.css",
        "@import url(x.css);\n@import 'single.css' screen;\n@import \"double.css\";\n.a { b: c }\n",
    );
    assert_eq!(paths(&f), ["single.css", "double.css"]);
    assert_eq!(f.imports[0].local_name, "css");
}

/// `parse_css_imports` (extract_imports.c:3028) reads the root children only.
#[test]
fn css_imports_ignore_nested_statements() {
    let f = x("a.css", "@media print { @import \"nested.css\"; }\n");
    assert!(f.imports.is_empty());
}

// -------------------------------------------------------------------- scss

/// `cbm_resolve_func_name` (extract_defs.c:1013): the name of a mixin or a
/// function is a `name` child; the scope QN of the unified walk uses it too.
#[test]
fn scss_mixin_and_function_defs_and_scope() {
    let f = x(
        "a.scss",
        "@mixin box($a) { width: $a; }\n@function double($x) { @return $x * 2; }\n.b { @include box(1); width: double(2); }\n",
    );
    assert_eq!(names(&f, "Function"), ["box", "double"]);
    assert_eq!(callees(&f), ["box", "double"]);
}

/// `extract_scss_callee` (extract_calls.c:1060): `@include name` names its
/// `identifier` child, with or without arguments.
#[test]
fn scss_include_callee() {
    let f = x(
        "a.scss",
        "@mixin m { a: b }\n.a { @include m; @include m(); }\n@include top;\n",
    );
    assert_eq!(callees(&f), ["m", "m", "top"]);
}

/// `extract_scss_var` (extract_defs.c:10119): a module-level `declaration` is a
/// variable named by its `variable_name` child; a declaration inside a rule is not.
#[test]
fn scss_variables_are_module_level() {
    let f = x(
        "a.scss",
        "$primary: #fff;\n$gap: 2px;\n.a { $local: 1; color: $primary; }\n",
    );
    assert_eq!(names(&f, "Variable"), ["$primary", "$gap"]);
}

/// `parse_css_imports` for SCSS (extract_imports.c:3847): `@use` and `@forward`
/// read their string; an `@include` with a string argument reads that string too
/// (`include_statement` is in the list, extract_imports.c:3041).
#[test]
fn scss_use_forward_include_imports() {
    let f = x(
        "a.scss",
        "@use \"sass:math\";\n@forward \"src/list\";\n@import \"vars\";\n@include foo(\"arg\");\n",
    );
    assert_eq!(paths(&f), ["sass:math", "src/list", "vars", "arg"]);
}

// ------------------------------------------------------------------- typst

/// `cbm_resolve_func_name` (extract_defs.c:1039): a `let` whose pattern is a
/// `call` is a function named by the `item`; a value `let` and a lambda are not.
#[test]
fn typst_let_function_names() {
    let f = x(
        "a.typ",
        "#let greet(name) = [Hello #name]\n#let x = 1\n#let g = (y) => y\n",
    );
    assert_eq!(names(&f, "Function"), ["greet"]);
    assert!(names(&f, "Variable").is_empty());
}

/// `typst_call_is_let_pattern` (extract_calls.c:678): a call inside the pattern
/// of a `let` is no call, a call in its value is one (`extract_typst_callee`, extract_calls.c:1254).
#[test]
fn typst_let_pattern_calls_are_no_calls() {
    let f = x("a.typ", "#let f(a: g()) = h(a)\n#f(1)\n");
    assert_eq!(callees(&f), ["h", "f"]);
}

/// The call scope of a function body is the function (`compute_func_qn`
/// through `cbm_resolve_func_name`, extract_unified.c:935).
#[test]
fn typst_call_scope_is_the_let_function() {
    let f = x("a.typ", "#let f(a) = g(a)\n");
    assert_eq!(f.calls[0].enclosing_func_qn, "t.a.f");
}

// ---------------------------------------------------------------- vimscript

/// `resolve_vimscript_func_name` (extract_defs.c:351): the first named child of
/// the `function_declaration`; scoped and autoload names keep their prefix.
#[test]
fn vimscript_function_names() {
    let f = x(
        "a.vim",
        "function! s:Priv(a) abort\nendfunction\nfunction g:Glob()\nendfunction\nfunction Plain#auto()\nendfunction\n",
    );
    assert_eq!(names(&f, "Function"), ["s:Priv", "g:Glob", "Plain#auto"]);
}

/// VimScript has no module-parent table (helpers.c:1556): `let` at the top
/// level mints no variable.
#[test]
fn vimscript_has_no_module_variables() {
    let f = x("a.vim", "let g:v = 1\nlet s:w = 2\n");
    assert!(names(&f, "Variable").is_empty());
}

// ------------------------------------------------------------- xml, markdown

/// `find_xml_element_name` (extract_defs.c:7392): the tag name, prefix included;
/// an element is a Class whose QN is the module plus the name, never nested
/// (`push_simple_class_def_doc`, extract_defs.c:7357).
#[test]
fn xml_elements_are_flat_classes() {
    let f = x(
        "a.xml",
        "<?xml version=\"1.0\"?>\n<a:root xmlns:a=\"u\"><a:child/><item key=\"v\">t</item></a:root>\n",
    );
    assert_eq!(names(&f, "Class"), ["a:root", "a:child", "item"]);
    let qns: Vec<&str> = f
        .defs
        .iter()
        .filter(|d| d.label == "Class")
        .map(|d| d.qn.as_str())
        .collect();
    assert_eq!(qns, ["t.a.a:root", "t.a.a:child", "t.a.item"]);
}

/// XML has no call, import, or variable rows.
#[test]
fn xml_yields_no_calls_or_imports() {
    let f = x("a.xml", "<a><b/></a>\n");
    assert!(f.calls.is_empty() && f.imports.is_empty());
}

/// `extract_markdown_heading_name` (extract_defs.c:7459): ATX and setext
/// headings are Sections; trailing blanks are trimmed; an empty heading has no
/// def; the QN slug turns each whitespace run into `-` (`qn_safe_segment`, extract_defs.c:7140).
/// Deviation (`add-rationale-and-section-nodes` D2): the QN is the heading
/// path, so the level-2 headings nest under `A`.
#[test]
fn markdown_heading_names_and_qns() {
    let f = x("README.md", "# A\n## Installation   Guide  \n###\nSetext\n------\n");
    assert_eq!(names(&f, "Section"), ["A", "Installation   Guide", "Setext"]);
    let qns: Vec<&str> = f
        .defs
        .iter()
        .filter(|d| d.label == "Section")
        .map(|d| d.qn.as_str())
        .collect();
    assert_eq!(
        qns,
        ["t.README.A", "t.README.A.Installation-Guide", "t.README.A.Setext"]
    );
}

/// Deviation (`add-rationale-and-section-nodes` D2): a heading nests in the
/// nearest heading above it with a lower level.
#[test]
fn markdown_sections_nest_by_level() {
    let f = x("README.md", "# Top\n## Sub\n### Leaf\n");
    let qns: Vec<&str> = f
        .defs
        .iter()
        .filter(|d| d.label == "Section")
        .map(|d| d.qn.as_str())
        .collect();
    assert_eq!(qns, ["t.README.Top", "t.README.Top.Sub", "t.README.Top.Sub.Leaf"]);
}

// ---------------------------------------------------- rows with no branch

/// Rows with no `CBM_LANG_<X>` branch in the extractor files: the generic
/// paths yield the Module def only (PORTING.md, Batch B8).
#[test]
fn branch_free_rows_yield_only_the_module() {
    for (path, src) in [
        ("a.bib", "@article{k, title = {T}}\n"),
        ("a.mmd", "graph TD\n  A --> B\n"),
        ("a.po", "msgid \"a\"\nmsgstr \"b\"\n"),
        ("a.re", "(a|b)+\n"),
        ("a.liquid", "{% if x %}{{ y }}{% endif %}\n"),
    ] {
        let f = x(path, src);
        assert_eq!(f.defs.len(), 1, "{path}");
        assert_eq!(f.defs[0].label, "Module", "{path}");
        assert!(f.calls.is_empty(), "{path}");
    }
}
