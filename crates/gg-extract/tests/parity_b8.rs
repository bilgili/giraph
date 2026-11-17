//! Batch B8 parity suite (US-006): ports of the pinned upstream tests that
//! extract HTML, CSS, SCSS, Vue, Svelte, Astro, Blade, Liquid, Markdown,
//! reStructuredText, BibTeX, Typst, XML, Mermaid, VimScript, PO, Regex, and
//! JSDoc. The inventory is in `PORTING.md`, section "Batch B8".
//!
//! Upstream tests that run the index pipeline (`cbm_store_t`, `index_repository`)
//! assert node counts and edges. The port keeps the extraction facts behind
//! them: a node is a distinct QN of a definition, and an IMPORTS edge is an
//! import fact. The pipeline half is N/A with a reason letter of design D4.
//!
//! Blade and JSDoc have no extension: no path selects their rows, so their
//! cases call the plugin by name.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

use gg_extract::{FileFacts, QnCtx, extract, registry};

// ---------------------------------------------------------------- helpers

/// `extract(src, lang, proj, path)` of upstream; the port selects the grammar
/// from the extension of `path`.
fn x(proj: &str, path: &str, src: &str) -> FileFacts {
    extract(path, src.as_bytes(), &QnCtx { project: proj }).unwrap_or_else(|e| panic!("{path}: extract failed: {e}"))
}

/// The same with the plugin of the row `lang`, for a row that no path selects.
fn xn(lang: &str, path: &str, src: &str) -> FileFacts {
    let plugin = registry()
        .plugins()
        .iter()
        .find(|p| p.name() == lang)
        .unwrap_or_else(|| panic!("row {lang} is not linked"));
    plugin
        .extract(path, src.as_bytes(), &QnCtx { project: "t" })
        .unwrap_or_else(|e| panic!("{lang}: extract failed: {e}"))
}

fn has_def(f: &FileFacts, label: &str, name: &str) -> bool {
    f.defs.iter().any(|d| d.label == label && d.name == name)
}

fn has_def_any(f: &FileFacts, name: &str) -> bool {
    f.defs.iter().any(|d| d.name == name)
}

fn count_defs_with_label(f: &FileFacts, label: &str) -> usize {
    f.defs.iter().filter(|d| d.label == label).count()
}

fn count_defs_named(f: &FileFacts, label: &str, name: &str) -> usize {
    f.defs.iter().filter(|d| d.label == label && d.name == name).count()
}

fn count_calls_named(f: &FileFacts, callee: &str) -> usize {
    f.calls.iter().filter(|c| c.callee_name == callee).count()
}

/// Substring match on the module path, as upstream `has_import`.
fn has_import(f: &FileFacts, path_substr: &str) -> bool {
    f.imports.iter().any(|i| i.module_path.contains(path_substr))
}

/// Nodes with the label: the distinct QNs of its definitions (the store keeps
/// one node per QN).
fn nodes(f: &FileFacts, label: &str) -> usize {
    f.defs
        .iter()
        .filter(|d| d.label == label)
        .map(|d| d.qn.as_str())
        .collect::<BTreeSet<_>>()
        .len()
}

/// `label_histogram` (test_grammar_labels.c:25): `Label:count` sorted by label.
fn histogram(f: &FileFacts) -> String {
    let mut by: BTreeMap<&str, usize> = BTreeMap::new();
    for d in &f.defs {
        *by.entry(d.label.as_str()).or_default() += 1;
    }
    by.iter().map(|(l, n)| format!("{l}:{n}")).collect::<Vec<_>>().join(",")
}

fn start_line(f: &FileFacts, name: &str) -> u32 {
    f.defs
        .iter()
        .find(|d| d.name == name)
        .unwrap_or_else(|| panic!("no def {name}"))
        .start_line
}

/// The language row that claims `path` (`cbm_language_for_extension`).
fn lang_of(path: &str) -> Option<&'static str> {
    registry().for_path(path).map(|p| p.name())
}

enum Disp {
    /// Ported: the function holds the upstream snippet and assertions.
    Port(fn()),
    /// Not applicable: reason letter `a`, `b`, or `c` (design D4) and the
    /// upstream assertion that justifies it.
    Na(char, &'static str),
}

struct Case {
    /// Unique, stable: `<file prefix>:<line>` of the TEST block, plus `#<row>`
    /// for table rows.
    id: &'static str,
    /// Upstream test name, or the table row.
    name: &'static str,
    lang: &'static str,
    disp: Disp,
    /// What a partial port omits.
    note: &'static str,
}

const fn port(id: &'static str, name: &'static str, lang: &'static str, f: fn()) -> Case {
    Case {
        id,
        name,
        lang,
        disp: Disp::Port(f),
        note: "",
    }
}

const fn port_note(id: &'static str, name: &'static str, lang: &'static str, f: fn(), note: &'static str) -> Case {
    Case {
        id,
        name,
        lang,
        disp: Disp::Port(f),
        note,
    }
}

const fn na(id: &'static str, name: &'static str, lang: &'static str, letter: char, why: &'static str) -> Case {
    Case {
        id,
        name,
        lang,
        disp: Disp::Na(letter, why),
        note: "",
    }
}

/// Run one case body; `Err` carries the panic text.
fn run(f: fn()) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|e| {
        e.downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| "panic".to_owned())
    })
}

// ------------------------------------------------- test_extraction.c cases

fn ext_html_elements() {
    let r = x(
        "t",
        "index.html",
        "<!DOCTYPE html><html><head><title>Test</title></head><body><h1>Hello</h1><p>World</p></body></html>",
    );
    assert!(!r.defs.is_empty());
}

fn ext_css_rules() {
    let r = x(
        "t",
        "styles.css",
        ".container { display: flex; width: 100%; }\n.button { background: #007bff; color: white; border: none; }\n@media (max-width: 768px) { .container { flex-direction: column; } }\n",
    );
    assert!(!r.defs.is_empty());
}

fn ext_scss_rules() {
    let r = x(
        "t",
        "styles.scss",
        "$primary: #007bff;\n.container {\n  width: 100%;\n  .button {\n    background: $primary;\n    &:hover { opacity: 0.8; }\n  }\n}\n",
    );
    assert!(!r.defs.is_empty());
}

fn ext_svelte_component() {
    let r = x(
        "t",
        "App.svelte",
        "<script>\n  let name = 'World';\n  function greet() {\n    return `Hello ${name}`;\n  }\n</script>\n<h1>{greet()}</h1>\n",
    );
    assert!(!r.defs.is_empty());
}

fn ext_vue_component() {
    let r = x(
        "t",
        "App.vue",
        "<template><div>{{ message }}</div></template>\n<script>\nexport default {\n  name: 'App',\n  data() { return { message: 'Hello World' }; },\n  methods: { greet() { return this.message; } }\n};\n</script>\n",
    );
    assert!(!r.defs.is_empty());
}

/// `vimscript_function`, `vimscript_function_extraction`: the upstream test
/// accepts zero Function defs; the port yields one, so the name assertion runs.
fn ext_vimscript_function() {
    let r = x("t", "plugin.vim", "function! SayHello()\n  echo 'Hello'\nendfunction\n");
    assert!(count_defs_with_label(&r, "Function") > 0);
    assert!(has_def(&r, "Function", "SayHello"));
}

fn ext_vimscript_function_without_bang() {
    let r = x(
        "test",
        "plugin.vim",
        "function MyFunc(arg)\n  return arg\nendfunction\n",
    );
    assert!(count_defs_with_label(&r, "Function") > 0);
    assert!(has_def(&r, "Function", "MyFunc"));
}

fn ext_svelte_imports_basic() {
    let r = x(
        "t",
        "Comp.svelte",
        "<script>\nimport Foo from './Foo.svelte';\nimport { bar, baz } from '../lib/utils';\nimport * as helpers from './helpers';\nexport let value = 42;\n</script>\n<h1>Hello {value}</h1>\n",
    );
    assert!(r.imports.len() >= 3);
    assert!(has_import(&r, "Foo.svelte"));
    assert!(has_import(&r, "lib/utils"));
    assert!(has_import(&r, "helpers"));
}

fn ext_svelte_imports_no_script() {
    let r = x("t", "Static.svelte", "<h1>Static page</h1>\n<p>No script here.</p>\n");
    assert_eq!(r.imports.len(), 0);
}

fn ext_vue_imports_basic() {
    let r = x(
        "t",
        "App.vue",
        "<template><div>{{ msg }}</div></template>\n<script>\nimport MyComp from './MyComp.vue';\nimport { ref } from 'vue';\nexport default { name: 'App' };\n</script>\n",
    );
    assert!(r.imports.len() >= 2);
    assert!(has_import(&r, "MyComp.vue"));
    assert!(has_import(&r, "vue"));
}

fn ext_vue_embedded_structure_issue1410() {
    let src = "<template><div>caf\u{e9}</div></template>\r\n<script>\r\nimport { external } from './dep.js';\r\nfunction normalFn() { return callee(); }\r\n</script>\r\n<script setup lang=\"ts\">class Widget {}\r\nfunction setupFn(): void { callee(); }</script>\r\n";
    let r = x("t", "App.vue", src);
    assert_eq!(count_defs_with_label(&r, "Module"), 1);
    assert_eq!(count_defs_with_label(&r, "Function"), 2);
    assert_eq!(count_defs_with_label(&r, "Class"), 1);
    assert_eq!(count_defs_named(&r, "Function", "normalFn"), 1);
    assert_eq!(count_defs_named(&r, "Function", "setupFn"), 1);
    assert_eq!(count_defs_named(&r, "Class", "Widget"), 1);
    assert_eq!(count_calls_named(&r, "callee"), 2);
    assert_eq!(r.imports.len(), 1);
    assert!(has_import(&r, "dep.js"));
    assert_eq!(start_line(&r, "normalFn"), 4);
    assert_eq!(start_line(&r, "Widget"), 6);
    assert_eq!(start_line(&r, "setupFn"), 7);
}

fn ext_vue_embedded_structure_negative_controls_issue1410() {
    for src in [
        "<script lang=\"coffee\">function hidden() { forbidden(); }</script>\n",
        "<script src=\"./external.js\">function hidden() { forbidden(); }</script>\n",
        "<template><p>scriptless</p></template>\n",
    ] {
        let r = x("t", "Negative.vue", src);
        assert_eq!(count_defs_with_label(&r, "Module"), 1);
        assert_eq!(count_defs_with_label(&r, "Function"), 0);
        assert_eq!(count_defs_with_label(&r, "Class"), 0);
        assert_eq!(r.calls.len(), 0);
        assert_eq!(r.imports.len(), 0);
    }
}

fn ext_embedded_structure_sibling_hosts_issue1807() {
    for (path, src) in [
        (
            "Sibling.svelte",
            "<script>import value from './svelte.js'; function visible() { target(); }</script>\n",
        ),
        (
            "sibling.html",
            "<script>import value from './html.js'; function visible() { target(); }</script>\n",
        ),
        (
            "Sibling.astro",
            "---\nimport value from './astro.js'; function visible() { target(); }\n---\n",
        ),
    ] {
        let r = x("t", path, src);
        assert_eq!(count_defs_with_label(&r, "Module"), 1, "{path}");
        assert_eq!(count_defs_named(&r, "Function", "visible"), 1, "{path}");
        assert_eq!(count_calls_named(&r, "target"), 1, "{path}");
        assert_eq!(r.imports.len(), 1, "{path}");
    }
}

fn ext_embedded_structure_inert_blocks_issue1807() {
    // (path, source, imports)
    let blocks: [(&str, &str, usize); 10] = [
        (
            "Inert.vue",
            "<script type=\"application/json\">function hidden() { target(); }</script>\n",
            0,
        ),
        (
            "Inert.vue",
            "<script src=\"./x.js\">function hidden() { target(); }</script>\n",
            0,
        ),
        (
            "Inert.svelte",
            "<script type=\"application/json\">function hidden() { target(); }</script>\n",
            0,
        ),
        (
            "Inert.svelte",
            "<script src=\"./x.js\">function hidden() { target(); }</script>\n",
            0,
        ),
        (
            "inert.html",
            "<script type=\"application/json\">function hidden() { target(); }</script>\n",
            0,
        ),
        (
            "inert.html",
            "<script type=\"importmap\">function hidden() { target(); }</script>\n",
            0,
        ),
        (
            "inert.html",
            "<script type=\"text/x-template\">function hidden() { target(); }</script>\n",
            0,
        ),
        (
            "inert.html",
            "<script src=\"./x.js\">function hidden() { target(); }</script>\n",
            1,
        ),
        (
            "Inert.astro",
            "<script type=\"application/json\">function hidden() { target(); }</script>\n",
            0,
        ),
        (
            "Inert.astro",
            "<script src=\"./x.js\">function hidden() { target(); }</script>\n",
            0,
        ),
    ];
    for (path, src, imports) in blocks {
        let r = x("t", path, src);
        assert_eq!(count_defs_with_label(&r, "Module"), 1, "{path} {src}");
        assert_eq!(count_defs_with_label(&r, "Function"), 0, "{path} {src}");
        assert_eq!(r.calls.len(), 0, "{path} {src}");
        assert_eq!(r.imports.len(), imports, "{path} {src}");
    }
}

fn ext_svelte_embedded_structure_both_blocks_issue1807() {
    for src in [
        "<script context=\"module\" lang=\"ts\">\nexport function fromModule(): number { return shared(); }\n</script>\n<script lang=\"ts\">\nimport { shared } from './shared';\nfunction fromInstance(): number { return shared() + fromModule(); }\n</script>\n<button on:click={fromInstance}>{fromModule()}</button>\n",
        "<script module lang=\"ts\">\nexport function fromModule(): number { return shared(); }\n</script>\n<script lang=\"ts\">\nimport { shared } from './shared';\nfunction fromInstance(): number { return shared() + fromModule(); }\n</script>\n<button onclick={fromInstance}>{fromModule()}</button>\n",
    ] {
        let r = x("t", "Widget.svelte", src);
        assert_eq!(count_defs_with_label(&r, "Function"), 2);
        assert_eq!(count_defs_named(&r, "Function", "fromModule"), 1);
        assert_eq!(count_defs_named(&r, "Function", "fromInstance"), 1);
        assert_eq!(count_calls_named(&r, "shared"), 2);
        assert_eq!(count_calls_named(&r, "fromModule"), 1);
        assert_eq!(r.imports.len(), 1);
        assert!(has_import(&r, "shared"));
        assert_eq!(start_line(&r, "fromModule"), 2);
        assert_eq!(start_line(&r, "fromInstance"), 6);
    }
}

fn ext_html_embedded_structure_issue1807() {
    let r = x(
        "t",
        "index.html",
        "<!DOCTYPE html><html><head>\n<script type=\"module\">\nimport { renderApp } from './app.js';\nfunction boot() { renderApp(); }\n</script>\n<script type=\"text/javascript\">\nfunction legacy() { boot(); }\n</script>\n<script type=\"application/javascript\">\nfunction fallback() { legacy(); }\n</script>\n<script type=\"application/ld+json\">{\"@type\": \"Thing\"}</script>\n</head><body></body></html>\n",
    );
    assert_eq!(count_defs_with_label(&r, "Function"), 3);
    assert_eq!(count_calls_named(&r, "renderApp"), 1);
    assert_eq!(count_calls_named(&r, "boot"), 1);
    assert_eq!(count_calls_named(&r, "legacy"), 1);
    assert_eq!(r.imports.len(), 1);
    assert_eq!(start_line(&r, "boot"), 4);
    assert_eq!(start_line(&r, "legacy"), 7);
    assert_eq!(start_line(&r, "fallback"), 10);
}

fn ext_astro_embedded_structure_issue1807() {
    let r = x(
        "t",
        "Page.astro",
        "---\nimport Header from './Header.astro';\ninterface Props { title: string }\nconst { title }: Props = Astro.props;\nfunction heading(): string { return format(title); }\n---\n<Header />\n<script>\nfunction hydrate(): void { heading(); }\n</script>\n",
    );
    assert!(has_def_any(&r, "Props"));
    assert_eq!(count_defs_named(&r, "Function", "heading"), 1);
    assert_eq!(count_defs_named(&r, "Function", "hydrate"), 1);
    assert_eq!(count_calls_named(&r, "format"), 1);
    assert_eq!(count_calls_named(&r, "heading"), 1);
    assert_eq!(r.imports.len(), 1);
    assert!(has_import(&r, "Header.astro"));
    assert_eq!(start_line(&r, "heading"), 5);
    assert_eq!(start_line(&r, "hydrate"), 9);
}

fn ext_html_imports_basic() {
    let r = x(
        "t",
        "index.html",
        "<!DOCTYPE html><html><head>\n<script type=\"module\">\nimport { renderApp } from './app.js';\nimport * as utils from './utils.js';\nrenderApp();\n</script>\n</head><body></body></html>\n",
    );
    assert!(r.imports.len() >= 2);
    assert!(has_import(&r, "app.js"));
    assert!(has_import(&r, "utils.js"));
}

fn ext_xml_basic_element() {
    let r = x(
        "t",
        "config.xml",
        "<?xml version=\"1.0\"?><config><database><host>localhost</host></database></config>",
    );
    assert!(count_defs_with_label(&r, "Class") >= 3);
    assert!(has_def(&r, "Class", "config"));
    assert!(has_def(&r, "Class", "database"));
    assert!(has_def(&r, "Class", "host"));
}

fn ext_xml_self_closing_tag() {
    let r = x(
        "t",
        "config.xml",
        "<?xml version=\"1.0\"?><config><feature enabled=\"true\"/></config>",
    );
    assert!(count_defs_with_label(&r, "Class") >= 2);
}

fn ext_xml_empty_document() {
    let r = x("t", "config.xml", "<?xml version=\"1.0\"?><root/>");
    assert!(count_defs_with_label(&r, "Class") >= 1);
}

fn ext_xml_multiple_children() {
    let r = x(
        "t",
        "config.xml",
        "<?xml version=\"1.0\"?><servers><server/><server/><server/></servers>",
    );
    assert!(count_defs_with_label(&r, "Class") >= 4); // servers + 3x server
}

fn ext_markdown_atx_headings() {
    let r = x("t", "README.md", "# Title\n## Section\n### Subsection\n");
    assert!(count_defs_with_label(&r, "Section") >= 3);
    assert_eq!(count_defs_with_label(&r, "Class"), 0); // Markdown: Section, not Class
}

fn ext_markdown_setext_headings() {
    let r = x("t", "README.md", "Title\n=====\nSection\n------\n");
    assert!(count_defs_with_label(&r, "Section") >= 2);
}

fn ext_markdown_heading_content() {
    let r = x("t", "README.md", "# Installation Guide\n## Prerequisites\n## Setup\n");
    assert!(count_defs_with_label(&r, "Section") >= 3);
    assert!(has_def(&r, "Section", "Installation Guide"));
    assert!(has_def(&r, "Section", "Prerequisites"));
    assert!(has_def(&r, "Section", "Setup"));
}

fn ext_markdown_no_headings() {
    let r = x("t", "README.md", "Just a paragraph\n\nAnother paragraph\n");
    assert_eq!(count_defs_with_label(&r, "Section"), 0);
}

// ------------------------------------------------ test_parse_coverage.c cases

fn pc_markdown_unterminated_last_line_is_clean_issue2078() {
    for src in ["text\n```", "```", "# Top", "- "] {
        let r = x("t", "doc.md", src);
        assert!(!r.parse_incomplete, "{src:?} flagged");
    }
}

fn pc_markdown_terminated_last_line_controls_unchanged_issue2078() {
    for src in ["text\n```\n", "```\n", "# Top\n", "- \n"] {
        let r = x("t", "doc.md", src);
        assert!(!r.parse_incomplete, "{src:?} flagged");
    }
}

fn pc_virtual_newline_adds_no_phantom_line_or_text_issue2078() {
    let r = x("t", "top.md", "# Top");
    assert!(has_def_any(&r, "Top"), "the heading must be extracted as a Section");
    for d in &r.defs {
        assert!(
            d.end_line <= 1 && d.start_line <= 1,
            "def {} spans {}-{}",
            d.name,
            d.start_line,
            d.end_line
        );
        assert!(!d.name.contains('\n'));
        assert!(!d.signature.contains('\n'));
    }
}

fn pc_empty_and_newline_only_files_unchanged_issue2078() {
    for src in ["", "\n"] {
        let r = x("t", "e.md", src);
        assert!(!r.parse_incomplete);
    }
}

// ------------------------------------------------ test_grammar_imports.c rows

fn gi_css() {
    let r = x(
        "imp",
        "styles.css",
        "@import \"reset.css\";\n@import url(\"theme.css\");\n\nbody {\n  margin: 0;\n}\n",
    );
    assert!(r.imports.len() >= 2);
}

fn gi_astro() {
    let r = x(
        "imp",
        "fixture.astro",
        "<script>\nimport confetti from \"canvas-confetti\";\nimport dayjs from \"dayjs\";\n\nconfetti();\nconsole.log(dayjs().format());\n</script>\n<div>hi</div>\n",
    );
    assert!(r.imports.len() >= 2);
}

fn gi_html() {
    let r = x(
        "imp",
        "fixture_imports.html",
        "<!DOCTYPE html>\n<html lang=\"en\">\n  <head>\n    <meta charset=\"utf-8\" />\n    <title>Import Fixture</title>\n    <script type=\"module\">\n      import App from \"./app.js\";\n      import { render } from \"./render.js\";\n\n      render(App);\n    </script>\n  </head>\n  <body></body>\n</html>\n",
    );
    assert!(r.imports.len() >= 2);
}

fn gi_scss() {
    let r = x(
        "imp",
        "imports.scss",
        "@import \"variables\";\n@import \"mixins\";\n\n.button {\n  color: red;\n}\n",
    );
    assert!(r.imports.len() >= 2);
}

fn gi_svelte() {
    let r = x(
        "imp",
        "a.svelte",
        "<script>\n  import { onMount } from 'svelte';\n  import App from './App.svelte';\n\n  onMount(() => {});\n</script>\n\n<App />\n",
    );
    assert!(r.imports.len() >= 2);
}

fn gi_vue() {
    let r = x(
        "imp",
        "component.vue",
        "<script setup>\nimport { ref } from 'vue'\nimport HelloWorld from './HelloWorld.vue'\n\nconst msg = ref('hello')\n</script>\n\n<template>\n  <HelloWorld :msg=\"msg\" />\n</template>\n",
    );
    assert!(r.imports.len() >= 2);
}

// ------------------------------- test_grammar_regression.c, test_grammar_labels.c

/// (row, path, source, minimum defs, label histogram golden). The two tables
/// of upstream share these fixtures (`CBM_GRAMMAR_CASES`).
const GRAMMAR_ROWS: &[(&str, &str, &str, usize, &str)] = &[
    (
        "vimscript",
        "a.vim",
        "function! Foo()\nendfunction\n",
        1,
        "Function:1,Module:1",
    ),
    ("jsdoc", "a.jsdoc", "/** @param {number} x */\n", 0, "Module:1"),
    ("xml", "a.xml", "<root><child>x</child></root>\n", 0, "Class:2,Module:1"),
    ("html", "a.html", "<html><body><p>hi</p></body></html>\n", 0, "Module:1"),
    ("css", "a.css", "a { color: red; }\n.x { width: 1px; }\n", 0, "Module:1"),
    (
        "scss",
        "a.scss",
        "$c: red;\na { color: $c; }\n",
        0,
        "Module:1,Variable:1",
    ),
    ("markdown", "a.md", "# Title\n\nSome text.\n", 0, "Module:1,Section:1"),
    // `add-rationale-and-section-nodes` D2: an RST title is a Section.
    ("rst", "a.rst", "Title\n=====\n\ntext\n", 0, "Module:1,Section:1"),
    ("mermaid", "a.mmd", "graph TD\n  A --> B\n", 0, "Module:1"),
    ("bibtex", "a.bib", "@article{key,\n  title = {X}\n}\n", 0, "Module:1"),
    ("po", "a.po", "msgid \"x\"\nmsgstr \"y\"\n", 0, "Module:1"),
    ("regex", "a.re", "(foo|bar)+\n", 0, "Module:1"),
    ("liquid", "a.liquid", "{% if x %}{{ y }}{% endif %}\n", 0, "Module:1"),
    ("blade", "a.blade.php", "@if($x)\n{{ $y }}\n@endif\n", 0, "Module:1"),
    ("vue", "a.vue", "<template><div></div></template>\n", 0, "Module:1"),
    (
        "svelte",
        "a.svelte",
        "<script>let x = 1;</script>\n<p>{x}</p>\n",
        0,
        "Module:1,Variable:1",
    ),
    (
        "astro",
        "a.astro",
        "---\nconst x = 1;\n---\n<div>{x}</div>\n",
        0,
        "Module:1,Variable:1",
    ),
    ("typst", "a.typ", "= Title\n\nsome text\n", 0, "Module:1"),
];

fn grammar_row(name: &str) -> FileFacts {
    let (_, path, src, _, _) = GRAMMAR_ROWS.iter().find(|r| r.0 == name).expect("row");
    xn(name, path, src)
}

macro_rules! gr_gl {
    ($gr:ident, $gl:ident, $name:literal) => {
        fn $gr() {
            let (_, _, _, min, _) = GRAMMAR_ROWS.iter().find(|r| r.0 == $name).unwrap();
            assert!(grammar_row($name).defs.len() >= *min);
        }
        fn $gl() {
            let (_, _, _, _, hist) = GRAMMAR_ROWS.iter().find(|r| r.0 == $name).unwrap();
            assert_eq!(&histogram(&grammar_row($name)), hist);
        }
    };
}

gr_gl!(gr_vimscript, gl_vimscript, "vimscript");
gr_gl!(gr_jsdoc, gl_jsdoc, "jsdoc");
gr_gl!(gr_xml, gl_xml, "xml");
gr_gl!(gr_html, gl_html, "html");
gr_gl!(gr_css, gl_css, "css");
gr_gl!(gr_scss, gl_scss, "scss");
gr_gl!(gr_markdown, gl_markdown, "markdown");
// rst and mermaid: the labels golden is N/A (doc passes), only the regression row runs.
fn gr_rst() {
    assert!(grammar_row("rst").defs.len() >= GRAMMAR_ROWS.iter().find(|r| r.0 == "rst").unwrap().3);
}
fn gr_mermaid() {
    assert!(grammar_row("mermaid").defs.len() >= GRAMMAR_ROWS.iter().find(|r| r.0 == "mermaid").unwrap().3);
}
gr_gl!(gr_bibtex, gl_bibtex, "bibtex");
gr_gl!(gr_po, gl_po, "po");
gr_gl!(gr_regex, gl_regex, "regex");
gr_gl!(gr_liquid, gl_liquid, "liquid");
gr_gl!(gr_blade, gl_blade, "blade");
gr_gl!(gr_vue, gl_vue, "vue");
gr_gl!(gr_svelte, gl_svelte, "svelte");
gr_gl!(gr_astro, gl_astro, "astro");
gr_gl!(gr_typst, gl_typst, "typst");

// ------------------------------------------- test_grammar_probe_c.c (VimScript)

fn gpc_vimscript_function_bang_nodes() {
    let r = x(
        "t",
        "plugin.vim",
        "function! FormatBuffer() abort\n  %s/\\s\\+$//e\nendfunction\n\nfunction! RunTests() abort\n  call FormatBuffer()\n  echom 'tests done'\nendfunction\n\nfunction! SetupKeyMaps() abort\n  nnoremap <F5> :call RunTests()<CR>\nendfunction\n",
    );
    assert!(nodes(&r, "Function") >= 2);
}

fn gpc_vimscript_function_no_bang() {
    let r = x(
        "t",
        "myplugin.vim",
        "function MyPlugin#Init()\n  let g:myplugin_loaded = 1\nendfunction\n\nfunction MyPlugin#Enable()\n  call MyPlugin#Init()\nendfunction\n",
    );
    assert!(count_defs_with_label(&r, "Function") >= 2);
}

fn gpc_vimscript_autoload_function() {
    let r = x(
        "t",
        "statusline.vim",
        "function! airline#statusline#update()\n  let s:parts = []\nendfunction\n",
    );
    assert!(count_defs_with_label(&r, "Function") >= 1);
}

// ------------------------------------------- test_grammar_probe_g.c (markup)

fn gpg_html_minimal_page() {
    let r = x(
        "t",
        "index.html",
        "<!DOCTYPE html>\n<html><head><title>Test</title></head>\n<body><h1>Hello</h1></body></html>\n",
    );
    assert!(nodes(&r, "Module") >= 1);
}

fn gpg_html_script_imports() {
    let r = x(
        "t",
        "index.html",
        "<!DOCTYPE html><html><head>\n<link rel=\"stylesheet\" href=\"style.css\">\n<script src=\"app.js\"></script>\n</head><body></body></html>\n",
    );
    assert!(has_import(&r, "app.js"));
    assert!(has_import(&r, "style.css"));
}

fn gpg_html_no_structural_nodes() {
    let r = x("t", "page.html", "<html><body><p>text</p></body></html>\n");
    assert_eq!(nodes(&r, "Class"), 0);
    assert_eq!(nodes(&r, "Variable"), 0);
    assert_eq!(nodes(&r, "Section"), 0);
}

fn gpg_xml_element_nodes() {
    let r = x(
        "t",
        "config.xml",
        "<?xml version=\"1.0\"?>\n<config>\n  <server host=\"localhost\" port=\"8080\"/>\n  <database name=\"mydb\"/>\n</config>\n",
    );
    assert!(nodes(&r, "Class") >= 2);
    assert!(nodes(&r, "Module") >= 1);
}

fn gpg_xml_multiple_elements() {
    let r = x(
        "t",
        "pom.xml",
        "<project>\n  <groupId>com.example</groupId>\n  <artifactId>demo</artifactId>\n  <version>1.0</version>\n</project>\n",
    );
    assert!(nodes(&r, "Class") >= 2);
}

fn gpg_xml_no_crash() {
    let r = x("t", "empty.xml", "<?xml version=\"1.0\"?><root/>\n");
    assert!(!r.defs.is_empty());
}

fn gpg_css_module_only() {
    let r = x(
        "t",
        "styles.css",
        "body {\n  margin: 0;\n  font-family: sans-serif;\n}\n.container { max-width: 1200px; }\n#header { background: #fff; }\n",
    );
    assert_eq!(nodes(&r, "Module"), 1);
    assert_eq!(nodes(&r, "Class"), 0);
    assert_eq!(nodes(&r, "Variable"), 0);
}

fn gpg_css_at_import() {
    let r = x("t", "main.css", "@import \"base.css\";\nbody { margin: 0; }\n");
    assert!(has_import(&r, "base.css"));
}

fn gpg_scss_variable_node() {
    let r = x(
        "t",
        "theme.scss",
        "$primary: #3498db;\n$secondary: #2ecc71;\n\n.button {\n  background: $primary;\n  color: white;\n}\n",
    );
    assert!(nodes(&r, "Variable") >= 1);
    assert!(nodes(&r, "Module") >= 1);
}

fn gpg_scss_at_use_imports() {
    let r = x("t", "main.scss", "@use 'vars';\n.hero { color: vars.$brand; }\n");
    assert!(has_import(&r, "vars"));
}

fn gpg_markdown_section_node() {
    let r = x(
        "t",
        "README.md",
        "# Project Title\n\nDescription text.\n\n## Getting Started\n\nInstall with `npm install`.\n",
    );
    assert!(nodes(&r, "Section") >= 1);
    assert!(nodes(&r, "Module") >= 1);
}

fn gpg_markdown_multi_heading() {
    let r = x("t", "docs.md", "# Title\n## Setup\n### Install\n## Usage\n");
    assert!(nodes(&r, "Section") >= 1);
}

fn gpg_markdown_no_class_variable() {
    let r = x("t", "notes.md", "# Notes\n\nSome content.\n");
    assert_eq!(nodes(&r, "Class"), 0);
    assert_eq!(nodes(&r, "Variable"), 0);
}

fn gpg_rst_no_crash() {
    let r = x("t", "api.rst", ".. automodule:: mypackage.api\n   :members:\n");
    assert!(!r.defs.is_empty());
}

fn gpg_po_module_only() {
    let r = x(
        "t",
        "messages.po",
        "# Translation file\nmsgid \"\"\nmsgstr \"\"\n\"Content-Type: text/plain; charset=UTF-8\\n\"\n\nmsgid \"Hello\"\nmsgstr \"Bonjour\"\n\nmsgid \"Goodbye\"\nmsgstr \"Au revoir\"\n",
    );
    assert_eq!(nodes(&r, "Module"), 1);
    assert_eq!(nodes(&r, "Variable"), 0);
}

fn gpg_regex_module_only() {
    let r = x(
        "t",
        "patterns.re",
        "(foo|bar)+\n^[a-zA-Z_][a-zA-Z0-9_]*$\n\\d{4}-\\d{2}-\\d{2}\n",
    );
    assert_eq!(nodes(&r, "Module"), 1);
    assert_eq!(nodes(&r, "Variable"), 0);
}

fn gpg_bibtex_module_only() {
    let r = x(
        "t",
        "refs.bib",
        "@article{smith2023,\n  author = {Smith, John},\n  title  = {A Study of Something},\n  year   = {2023},\n  journal = {J. Examples}\n}\n\n@book{jones2020,\n  author = {Jones, Alice},\n  title  = {Reference Book},\n  year   = {2020}\n}\n",
    );
    assert_eq!(nodes(&r, "Module"), 1);
    assert_eq!(nodes(&r, "Variable"), 0);
}

// ---------------------------------- test_grammar_probe_e.c (templates, SFCs)

fn gpe_vue_no_crash() {
    let r = x(
        "t",
        "App.vue",
        "<template>\n  <div>{{ message }}</div>\n</template>\n\n<script setup>\nimport { ref } from 'vue'\nconst message = ref('Hello World')\n</script>\n",
    );
    assert!(!r.defs.is_empty());
    assert!(has_import(&r, "vue"));
}

fn gpe_vue_script_imports() {
    let r = x(
        "t",
        "Counter.vue",
        "<script setup>\nimport { ref, computed } from 'vue'\nimport BaseButton from './BaseButton.vue'\n\nconst count = ref(0)\nconst doubled = computed(() => count.value * 2)\n</script>\n\n<template>\n  <BaseButton @click=\"count++\">{{ doubled }}</BaseButton>\n</template>\n",
    );
    assert!(has_import(&r, "BaseButton.vue"));
    assert!(has_import(&r, "vue"));
}

fn gpe_vue_cross_component_import() {
    let r = x(
        "t",
        "App.vue",
        "<script setup>\nimport BaseButton from './BaseButton.vue'\n</script>\n<template><BaseButton label=\"Click\" /></template>\n",
    );
    assert!(has_import(&r, "BaseButton.vue"));
}

fn gpe_svelte_no_crash() {
    let r = x(
        "t",
        "App.svelte",
        "<script>\n  let name = 'World';\n  function greet() { return `Hello ${name}`; }\n</script>\n<h1>{greet()}</h1>\n",
    );
    assert!(!r.defs.is_empty());
}

fn gpe_svelte_script_imports() {
    let r = x(
        "t",
        "Counter.svelte",
        "<script>\n  import { onMount } from 'svelte';\n  import Button from './Button.svelte';\n\n  let count = 0;\n  onMount(() => { count = 1; });\n</script>\n<Button on:click={() => count++}>{count}</Button>\n",
    );
    assert!(has_import(&r, "svelte"));
    assert!(has_import(&r, "Button.svelte"));
}

fn gpe_svelte_cross_component_import() {
    let r = x(
        "t",
        "App.svelte",
        "<script>\n  import Button from './Button.svelte';\n</script>\n<Button label=\"Go\" />\n",
    );
    assert!(has_import(&r, "Button.svelte"));
}

fn gpe_astro_no_crash() {
    let r = x(
        "t",
        "index.astro",
        "---\nconst greeting = 'Hello World';\n---\n<html>\n  <body><h1>{greeting}</h1></body>\n</html>\n",
    );
    assert!(!r.defs.is_empty());
}

fn gpe_astro_frontmatter_imports() {
    let r = x(
        "t",
        "Page.astro",
        "---\nimport confetti from 'canvas-confetti';\nimport dayjs from 'dayjs';\n\nconfetti();\nconst now = dayjs().format();\n---\n<div>{now}</div>\n",
    );
    assert!(has_import(&r, "canvas-confetti"));
    assert!(has_import(&r, "dayjs"));
}

fn gpe_astro_cross_component_import() {
    let r = x(
        "t",
        "index.astro",
        "---\nimport Card from './Card.astro';\n---\n<Card title=\"Hello\" />\n",
    );
    assert!(has_import(&r, "Card.astro"));
}

fn gpe_blade_no_crash() {
    let r = xn(
        "blade",
        "welcome.blade.php",
        "@extends('layouts.app')\n\n@section('content')\n<h1>Welcome</h1>\n@endsection\n",
    );
    assert!(!r.defs.is_empty());
}

fn gpe_blade_include_no_imports_edge() {
    let r = xn(
        "blade",
        "home.blade.php",
        "@extends('layouts.app')\n@section('content')\n@include('partials.header')\n<main>Home</main>\n@endsection\n",
    );
    assert!(!r.defs.is_empty());
    assert_eq!(r.imports.len(), 0);
}

fn gpe_blade_directives_no_crash() {
    let r = xn(
        "blade",
        "list.blade.php",
        "@extends('layouts.app')\n@section('content')\n@if($items->count() > 0)\n  @foreach($items as $item)\n    <div>{{ $item->name }}</div>\n  @endforeach\n@else\n  <p>No items found.</p>\n@endif\n@endsection\n",
    );
    assert!(!r.defs.is_empty());
}

fn gpe_liquid_no_crash() {
    let r = x(
        "t",
        "index.liquid",
        "{% if customer %}\n  <p>Welcome, {{ customer.name }}!</p>\n{% else %}\n  <p>Hello, visitor!</p>\n{% endif %}\n",
    );
    assert!(!r.defs.is_empty());
}

fn gpe_liquid_loop_and_filters() {
    let r = x(
        "t",
        "products.liquid",
        "{% for product in collection.products %}\n  <div class=\"product\">\n    <h2>{{ product.title | upcase }}</h2>\n    <p>{{ product.price | money }}</p>\n  </div>\n{% endfor %}\n",
    );
    assert!(!r.defs.is_empty());
}

fn gpe_liquid_render_no_imports_edge() {
    let r = x(
        "t",
        "sections/featured.liquid",
        "<section>\n  {% render 'snippets/card', card: featured_product %}\n</section>\n",
    );
    assert!(!r.defs.is_empty());
    assert_eq!(r.imports.len(), 0);
}

fn gpe_mermaid_flowchart_no_crash() {
    let r = x(
        "t",
        "flow.mmd",
        "graph TD\n  A[Start] --> B{Is it?}\n  B -- Yes --> C[OK]\n  B -- No  --> D[End]\n",
    );
    assert!(!r.defs.is_empty());
}

fn gpe_mermaid_sequence_no_crash() {
    let r = x(
        "t",
        "auth.mermaid",
        "sequenceDiagram\n  participant Client\n  participant Server\n  Client->>Server: POST /login\n  Server-->>Client: 200 OK + token\n",
    );
    assert!(!r.defs.is_empty());
}

fn gpe_mermaid_er_diagram_no_crash() {
    let r = x(
        "t",
        "schema.mmd",
        "erDiagram\n  USER {\n    int id PK\n    string name\n    string email\n  }\n  POST {\n    int id PK\n    int authorId FK\n    string title\n  }\n  USER ||--o{ POST : \"writes\"\n",
    );
    assert!(!r.defs.is_empty());
}

fn gpe_jsdoc_params_no_crash() {
    let r = xn(
        "jsdoc",
        "api.jsdoc",
        "/**\n * @param {number} x - First operand\n * @param {number} y - Second operand\n * @returns {number} The sum\n */\n",
    );
    assert!(!r.defs.is_empty());
}

fn gpe_jsdoc_module_typedef_no_crash() {
    let r = xn(
        "jsdoc",
        "types.jsdoc",
        "/**\n * @module utils\n */\n\n/**\n * @typedef {Object} User\n * @property {number} id - User identifier\n * @property {string} name - User full name\n * @property {string} email - User email address\n */\n\n/**\n * @callback Predicate\n * @param {User} user\n * @returns {boolean}\n */\n",
    );
    assert!(!r.defs.is_empty());
}

fn gpe_jsdoc_no_function_or_type_nodes() {
    let r = xn(
        "jsdoc",
        "helpers.jsdoc",
        "/**\n * @function formatDate\n * @param {Date} date\n * @returns {string}\n */\n",
    );
    assert_eq!(nodes(&r, "Class"), 0);
    assert_eq!(nodes(&r, "Function"), 0);
    assert_eq!(nodes(&r, "Module"), 1);
}

// --------------------------------- test_lang_contract.c, test_edge_structural.c

fn lc_vimscript_calls() {
    let r = x(
        "t",
        "a.vim",
        "function! Helper() abort\n  return 1\nendfunction\n\nfunction! Run() abort\n  call Helper()\nendfunction\n",
    );
    assert!(
        r.calls
            .iter()
            .any(|c| c.callee_name == "Helper" && c.enclosing_func_qn.ends_with(".Run"))
    );
}

fn es_calls_vue_embedded_issue1410() {
    let r = x(
        "t",
        "App.vue",
        "<template><p>Vue</p></template>\n<script setup lang=\"ts\">\nfunction callee(): number { return 42; }\nfunction caller(): number { return callee(); }\n</script>\n",
    );
    assert_eq!(
        r.calls
            .iter()
            .filter(|c| c.callee_name == "callee" && c.enclosing_func_qn.ends_with(".caller"))
            .count(),
        1
    );
}

fn es_calls_svelte_embedded_issue1807() {
    let r = x(
        "t",
        "Toggle.svelte",
        "<script lang=\"ts\">\nfunction callee(): number { return 42; }\nfunction caller(): number { return callee(); }\n</script>\n<button on:click={caller}>Toggle</button>\n",
    );
    assert_eq!(
        r.calls
            .iter()
            .filter(|c| c.callee_name == "callee" && c.enclosing_func_qn.ends_with(".caller"))
            .count(),
        1
    );
}

// ------------------------------------------------------ test_language.c rows

fn lang_vim() {
    assert_eq!(lang_of("a.vim"), Some("vimscript"));
}
fn lang_blade_php() {
    assert_eq!(lang_of("login.blade.php"), Some("blade"));
    assert_eq!(lang_of("alert.blade.php"), Some("blade"));
    assert_eq!(lang_of("index.php"), Some("php"));
}
fn lang_vimrc() {
    assert_eq!(lang_of(".vimrc"), Some("vimscript"));
}
fn lang_html() {
    assert_eq!(lang_of("a.html"), Some("html"));
    assert_eq!(lang_of("a.htm"), Some("html"));
}
fn lang_css() {
    assert_eq!(lang_of("a.css"), Some("css"));
}
fn lang_scss() {
    assert_eq!(lang_of("a.scss"), Some("scss"));
}
fn lang_xml() {
    for p in [
        "a.xml",
        "a.xsl",
        "a.xsd",
        "a.svg",
        "a.csproj",
        "a.vbproj",
        "a.fsproj",
        "a.props",
        "a.targets",
        "a.nuspec",
        "a.slnx",
        "a.runsettings",
        "a.resx",
        "a.xaml",
        "a.axaml",
        "a.plist",
        "a.xcprivacy",
        "a.manifest",
        "a.appxmanifest",
    ] {
        assert_eq!(lang_of(p), Some("xml"), "{p}");
    }
}
fn lang_markdown() {
    assert_eq!(lang_of("a.md"), Some("markdown"));
    assert_eq!(lang_of("a.mdx"), Some("markdown"));
}
fn lang_vue() {
    assert_eq!(lang_of("a.vue"), Some("vue"));
}
fn lang_svelte() {
    assert_eq!(lang_of("a.svelte"), Some("svelte"));
}
fn lang_typst() {
    assert_eq!(lang_of("a.typ"), Some("typst"));
}
fn lang_astro() {
    assert_eq!(lang_of("a.astro"), Some("astro"));
}
fn lang_liquid() {
    assert_eq!(lang_of("a.liquid"), Some("liquid"));
}
fn lang_bibtex() {
    assert_eq!(lang_of("a.bib"), Some("bibtex"));
}
fn lang_rst() {
    assert_eq!(lang_of("a.rst"), Some("rst"));
}
fn lang_mermaid() {
    assert_eq!(lang_of("a.mmd"), Some("mermaid"));
    assert_eq!(lang_of("a.mermaid"), Some("mermaid"));
}
fn lang_po() {
    assert_eq!(lang_of("a.po"), Some("po"));
    assert_eq!(lang_of("a.pot"), Some("po"));
}

// ------------------------------------------------------------- the table

fn all_cases() -> Vec<Case> {
    vec![
        // test_extraction.c
        port("ext:2783", "html_elements", "HTML", ext_html_elements),
        port("ext:2967", "css_rules", "CSS", ext_css_rules),
        port("ext:2980", "scss_rules", "SCSS", ext_scss_rules),
        port("ext:3058", "svelte_component", "Svelte", ext_svelte_component),
        port("ext:3070", "vue_component", "Vue", ext_vue_component),
        port("ext:3097", "vimscript_function", "VimScript", ext_vimscript_function),
        port(
            "ext:3661",
            "vimscript_function_extraction",
            "VimScript",
            ext_vimscript_function,
        ),
        port(
            "ext:3679",
            "vimscript_function_without_bang",
            "VimScript",
            ext_vimscript_function_without_bang,
        ),
        port("ext:4170", "svelte_imports_basic", "Svelte", ext_svelte_imports_basic),
        port(
            "ext:4190",
            "svelte_imports_no_script",
            "Svelte",
            ext_svelte_imports_no_script,
        ),
        port("ext:4202", "vue_imports_basic", "Vue", ext_vue_imports_basic),
        port(
            "ext:4220",
            "vue_embedded_structure_issue1410",
            "Vue",
            ext_vue_embedded_structure_issue1410,
        ),
        port(
            "ext:4263",
            "vue_embedded_structure_negative_controls_issue1410",
            "Vue",
            ext_vue_embedded_structure_negative_controls_issue1410,
        ),
        port_note(
            "ext:4286#hosts",
            "embedded_structure_sibling_hosts_issue1807",
            "Svelte, HTML, Astro",
            ext_embedded_structure_sibling_hosts_issue1807,
            "TypeScript control omitted: ported in B3 (ext:4286)",
        ),
        port(
            "ext:4325",
            "embedded_structure_inert_blocks_issue1807",
            "Vue, Svelte, HTML, Astro",
            ext_embedded_structure_inert_blocks_issue1807,
        ),
        port(
            "ext:4369",
            "svelte_embedded_structure_both_blocks_issue1807",
            "Svelte",
            ext_svelte_embedded_structure_both_blocks_issue1807,
        ),
        port(
            "ext:4414",
            "html_embedded_structure_issue1807",
            "HTML",
            ext_html_embedded_structure_issue1807,
        ),
        port(
            "ext:4454",
            "astro_embedded_structure_issue1807",
            "Astro",
            ext_astro_embedded_structure_issue1807,
        ),
        port("ext:4487", "html_imports_basic", "HTML", ext_html_imports_basic),
        port("ext:4702", "xml_basic_element", "XML", ext_xml_basic_element),
        port("ext:4716", "xml_self_closing_tag", "XML", ext_xml_self_closing_tag),
        port("ext:4727", "xml_empty_document", "XML", ext_xml_empty_document),
        port("ext:4736", "xml_multiple_children", "XML", ext_xml_multiple_children),
        port(
            "ext:4749",
            "markdown_atx_headings",
            "Markdown",
            ext_markdown_atx_headings,
        ),
        port(
            "ext:4760",
            "markdown_setext_headings",
            "Markdown",
            ext_markdown_setext_headings,
        ),
        port(
            "ext:4770",
            "markdown_heading_content",
            "Markdown",
            ext_markdown_heading_content,
        ),
        port("ext:4783", "markdown_no_headings", "Markdown", ext_markdown_no_headings),
        na(
            "ext:11212",
            "markdown_section_body_becomes_docstring_issue518",
            "Markdown",
            'a',
            "asserts only `d->docstring` (`ASSERT_NOT_NULL(strstr(d->docstring, \"bootstrap script\"))`); docstrings are dropped (design D4 table)",
        ),
        na(
            "ext:11231",
            "markdown_section_body_stops_at_next_heading_issue518",
            "Markdown",
            'a',
            "asserts only `alpha->docstring` and `beta->docstring` bodies (`ASSERT_NULL(strstr(alpha->docstring, \"betatext\"))`); docstrings are dropped (design D4 table)",
        ),
        na(
            "ext:11255",
            "markdown_section_body_heading_only_has_no_docstring_issue518",
            "Markdown",
            'a',
            "asserts only `ASSERT_NULL(d->docstring)` of a heading-only section; docstrings are dropped (design D4 table)",
        ),
        na(
            "ext:11268",
            "markdown_section_body_capped_utf8_safe_issue518",
            "Markdown",
            'a',
            "asserts only the length and UTF-8 validity of `d->docstring` (`ASSERT_LTE((int)n, 500)`); docstrings are dropped (design D4 table)",
        ),
        // test_parse_coverage.c
        port(
            "pc:1653",
            "markdown_unterminated_last_line_is_clean_issue2078",
            "Markdown",
            pc_markdown_unterminated_last_line_is_clean_issue2078,
        ),
        port(
            "pc:1679",
            "markdown_terminated_last_line_controls_unchanged_issue2078",
            "Markdown",
            pc_markdown_terminated_last_line_controls_unchanged_issue2078,
        ),
        port_note(
            "pc:1837",
            "virtual_newline_adds_no_phantom_line_or_text_issue2078",
            "Markdown",
            pc_virtual_newline_adds_no_phantom_line_or_text_issue2078,
            "`parse_unusable` omitted",
        ),
        port_note(
            "pc:1865",
            "empty_and_newline_only_files_unchanged_issue2078",
            "Markdown",
            pc_empty_and_newline_only_files_unchanged_issue2078,
            "Python and C rows ported by B1 and the base suite; `parse_unusable` omitted",
        ),
        // test_grammar_imports.c
        port("gi:css", "grammar_imports_extracted#css", "CSS", gi_css),
        port("gi:astro", "grammar_imports_extracted#astro", "Astro", gi_astro),
        port("gi:html", "grammar_imports_extracted#html", "HTML", gi_html),
        port("gi:scss", "grammar_imports_extracted#scss", "SCSS", gi_scss),
        port("gi:svelte", "grammar_imports_extracted#svelte", "Svelte", gi_svelte),
        port("gi:vue", "grammar_imports_extracted#vue", "Vue", gi_vue),
        // test_grammar_regression.c
        port(
            "gr:vimscript",
            "grammar_regression_all#vimscript",
            "VimScript",
            gr_vimscript,
        ),
        port("gr:jsdoc", "grammar_regression_all#jsdoc", "JSDoc", gr_jsdoc),
        port("gr:xml", "grammar_regression_all#xml", "XML", gr_xml),
        port("gr:html", "grammar_regression_all#html", "HTML", gr_html),
        port("gr:css", "grammar_regression_all#css", "CSS", gr_css),
        port("gr:scss", "grammar_regression_all#scss", "SCSS", gr_scss),
        port(
            "gr:markdown",
            "grammar_regression_all#markdown",
            "Markdown",
            gr_markdown,
        ),
        port("gr:rst", "grammar_regression_all#rst", "reStructuredText", gr_rst),
        port("gr:bibtex", "grammar_regression_all#bibtex", "BibTeX", gr_bibtex),
        port("gr:po", "grammar_regression_all#po", "PO", gr_po),
        port("gr:regex", "grammar_regression_all#regex", "Regex", gr_regex),
        port("gr:liquid", "grammar_regression_all#liquid", "Liquid", gr_liquid),
        port_note(
            "gr:blade",
            "grammar_regression_all#blade",
            "Blade",
            gr_blade,
            "the plugin is called by name: no path selects Blade",
        ),
        port("gr:vue", "grammar_regression_all#vue", "Vue", gr_vue),
        port("gr:svelte", "grammar_regression_all#svelte", "Svelte", gr_svelte),
        port("gr:astro", "grammar_regression_all#astro", "Astro", gr_astro),
        port("gr:typst", "grammar_regression_all#typst", "Typst", gr_typst),
        port("gr:mermaid", "grammar_regression_all#mermaid", "Mermaid", gr_mermaid),
        // test_grammar_labels.c
        port(
            "gl:vimscript",
            "grammar_label_goldens#vimscript",
            "VimScript",
            gl_vimscript,
        ),
        port_note(
            "gl:jsdoc",
            "grammar_label_goldens#jsdoc",
            "JSDoc",
            gl_jsdoc,
            "the plugin is called by name: no path selects JSDoc",
        ),
        port("gl:xml", "grammar_label_goldens#xml", "XML", gl_xml),
        port("gl:html", "grammar_label_goldens#html", "HTML", gl_html),
        port("gl:css", "grammar_label_goldens#css", "CSS", gl_css),
        port("gl:scss", "grammar_label_goldens#scss", "SCSS", gl_scss),
        port("gl:markdown", "grammar_label_goldens#markdown", "Markdown", gl_markdown),
        na(
            "gl:rst",
            "grammar_label_goldens#rst",
            "reStructuredText",
            'a',
            "golden `Module:1,Section:1`: the Section is minted by the doc-link pass (`cbm_doclinks_extract`, doclink_rst.c), which is out of scope (design D4)",
        ),
        port("gl:bibtex", "grammar_label_goldens#bibtex", "BibTeX", gl_bibtex),
        port("gl:po", "grammar_label_goldens#po", "PO", gl_po),
        port("gl:regex", "grammar_label_goldens#regex", "Regex", gl_regex),
        port("gl:liquid", "grammar_label_goldens#liquid", "Liquid", gl_liquid),
        port_note(
            "gl:blade",
            "grammar_label_goldens#blade",
            "Blade",
            gl_blade,
            "the plugin is called by name: no path selects Blade",
        ),
        port("gl:vue", "grammar_label_goldens#vue", "Vue", gl_vue),
        port("gl:svelte", "grammar_label_goldens#svelte", "Svelte", gl_svelte),
        port("gl:astro", "grammar_label_goldens#astro", "Astro", gl_astro),
        port("gl:typst", "grammar_label_goldens#typst", "Typst", gl_typst),
        na(
            "gl:mermaid",
            "grammar_label_goldens#mermaid",
            "Mermaid",
            'a',
            "golden `Diagram:1,DiagramElement:2,Module:1`: the diagram defs come from `diagram.c`, a dropped pass whose labels `graph::build` drops (design D4)",
        ),
        // test_grammar_probe_c.c
        port(
            "gpc:763",
            "vimscript_function_bang_nodes",
            "VimScript",
            gpc_vimscript_function_bang_nodes,
        ),
        port(
            "gpc:787",
            "vimscript_function_no_bang",
            "VimScript",
            gpc_vimscript_function_no_bang,
        ),
        port(
            "gpc:803",
            "vimscript_autoload_function",
            "VimScript",
            gpc_vimscript_autoload_function,
        ),
        // test_grammar_probe_g.c
        port("gpg:199", "probe_html_minimal_page", "HTML", gpg_html_minimal_page),
        port_note(
            "gpg:212",
            "probe_html_script_imports",
            "HTML",
            gpg_html_script_imports,
            "IMPORTS edge omitted (c); the import facts are asserted",
        ),
        port(
            "gpg:226",
            "probe_html_no_structural_nodes",
            "HTML",
            gpg_html_no_structural_nodes,
        ),
        port("gpg:245", "probe_xml_element_nodes", "XML", gpg_xml_element_nodes),
        port(
            "gpg:259",
            "probe_xml_multiple_elements",
            "XML",
            gpg_xml_multiple_elements,
        ),
        port("gpg:272", "probe_xml_no_crash", "XML", gpg_xml_no_crash),
        port("gpg:288", "probe_css_module_only", "CSS", gpg_css_module_only),
        port_note(
            "gpg:305",
            "probe_css_at_import",
            "CSS",
            gpg_css_at_import,
            "IMPORTS edge omitted (c); the import fact is asserted",
        ),
        port("gpg:325", "probe_scss_variable_node", "SCSS", gpg_scss_variable_node),
        port_note(
            "gpg:342",
            "probe_scss_at_use_imports",
            "SCSS",
            gpg_scss_at_use_imports,
            "IMPORTS edge omitted (c); the import fact is asserted",
        ),
        port(
            "gpg:361",
            "probe_markdown_section_node",
            "Markdown",
            gpg_markdown_section_node,
        ),
        port(
            "gpg:378",
            "probe_markdown_multi_heading",
            "Markdown",
            gpg_markdown_multi_heading,
        ),
        port(
            "gpg:390",
            "probe_markdown_no_class_variable",
            "Markdown",
            gpg_markdown_no_class_variable,
        ),
        na(
            "gpg:408",
            "probe_rst_sections",
            "reStructuredText",
            'a',
            "asserts `m.sections == 2`: the RST Sections come from the doc-link pass (doclink_rst.c), which is out of scope (design D4)",
        ),
        port("gpg:426", "probe_rst_no_crash", "reStructuredText", gpg_rst_no_crash),
        port("gpg:866", "probe_po_module_only", "PO", gpg_po_module_only),
        port("gpg:892", "probe_regex_module_only", "Regex", gpg_regex_module_only),
        port("gpg:940", "probe_bibtex_module_only", "BibTeX", gpg_bibtex_module_only),
        // test_grammar_probe_e.c
        port_note(
            "gpe:871",
            "probe_vue_no_crash",
            "Vue",
            gpe_vue_no_crash,
            "pipeline node total omitted (c); the Module def and the script import are asserted",
        ),
        port_note(
            "gpe:888",
            "probe_vue_script_imports",
            "Vue",
            gpe_vue_script_imports,
            "pipeline node total omitted (c); the import facts are asserted",
        ),
        port_note(
            "gpe:912",
            "probe_vue_cross_component_import",
            "Vue",
            gpe_vue_cross_component_import,
            "IMPORTS edge between two files omitted (c); the import fact is asserted",
        ),
        port_note(
            "gpe:942",
            "probe_svelte_no_crash",
            "Svelte",
            gpe_svelte_no_crash,
            "pipeline node total omitted (c)",
        ),
        port_note(
            "gpe:956",
            "probe_svelte_script_imports",
            "Svelte",
            gpe_svelte_script_imports,
            "pipeline node total omitted (c); the import facts are asserted",
        ),
        port_note(
            "gpe:974",
            "probe_svelte_cross_component_import",
            "Svelte",
            gpe_svelte_cross_component_import,
            "IMPORTS edge between two files omitted (c); the import fact is asserted",
        ),
        port_note(
            "gpe:1004",
            "probe_astro_no_crash",
            "Astro",
            gpe_astro_no_crash,
            "pipeline node total omitted (c)",
        ),
        port_note(
            "gpe:1019",
            "probe_astro_frontmatter_imports",
            "Astro",
            gpe_astro_frontmatter_imports,
            "pipeline node total omitted (c); the import facts are asserted",
        ),
        port_note(
            "gpe:1037",
            "probe_astro_cross_component_import",
            "Astro",
            gpe_astro_cross_component_import,
            "IMPORTS edge between two files omitted (c); the import fact is asserted",
        ),
        port_note(
            "gpe:1068",
            "probe_blade_no_crash",
            "Blade",
            gpe_blade_no_crash,
            "pipeline node total omitted (c); the plugin is called by name",
        ),
        port_note(
            "gpe:1082",
            "probe_blade_include_no_imports_edge",
            "Blade",
            gpe_blade_include_no_imports_edge,
            "the IMPORTS edge count is the import fact count; the plugin is called by name",
        ),
        port_note(
            "gpe:1102",
            "probe_blade_directives_no_crash",
            "Blade",
            gpe_blade_directives_no_crash,
            "pipeline node total omitted (c); the plugin is called by name",
        ),
        port_note(
            "gpe:1129",
            "probe_liquid_no_crash",
            "Liquid",
            gpe_liquid_no_crash,
            "pipeline node total omitted (c)",
        ),
        port_note(
            "gpe:1143",
            "probe_liquid_loop_and_filters",
            "Liquid",
            gpe_liquid_loop_and_filters,
            "pipeline node total omitted (c)",
        ),
        port_note(
            "gpe:1158",
            "probe_liquid_render_no_imports_edge",
            "Liquid",
            gpe_liquid_render_no_imports_edge,
            "the IMPORTS edge count is the import fact count",
        ),
        port_note(
            "gpe:1319",
            "probe_mermaid_flowchart_no_crash",
            "Mermaid",
            gpe_mermaid_flowchart_no_crash,
            "pipeline node total omitted (c)",
        ),
        port_note(
            "gpe:1332",
            "probe_mermaid_sequence_no_crash",
            "Mermaid",
            gpe_mermaid_sequence_no_crash,
            "pipeline node total omitted (c)",
        ),
        port_note(
            "gpe:1346",
            "probe_mermaid_er_diagram_no_crash",
            "Mermaid",
            gpe_mermaid_er_diagram_no_crash,
            "pipeline node total omitted (c)",
        ),
        port_note(
            "gpe:1375",
            "probe_jsdoc_params_no_crash",
            "JSDoc",
            gpe_jsdoc_params_no_crash,
            "pipeline node total omitted (c); the plugin is called by name",
        ),
        port_note(
            "gpe:1389",
            "probe_jsdoc_module_typedef_no_crash",
            "JSDoc",
            gpe_jsdoc_module_typedef_no_crash,
            "pipeline node total omitted (c); the plugin is called by name",
        ),
        port_note(
            "gpe:1414",
            "probe_jsdoc_no_function_or_type_nodes",
            "JSDoc",
            gpe_jsdoc_no_function_or_type_nodes,
            "the plugin is called by name",
        ),
        // test_lang_contract.c, test_edge_structural.c
        port_note(
            "lc:985",
            "contract_calls_breadth#vimscript",
            "VimScript",
            lc_vimscript_calls,
            "the CALLS edge is the call fact of `Run` to `Helper` (c)",
        ),
        port_note(
            "es:412",
            "es_calls_vue_embedded_issue1410",
            "Vue",
            es_calls_vue_embedded_issue1410,
            "the CALLS edge is the call fact of `caller` to `callee` (c)",
        ),
        port_note(
            "es:425",
            "es_calls_svelte_embedded_issue1807",
            "Svelte",
            es_calls_svelte_embedded_issue1807,
            "the CALLS edge is the call fact of `caller` to `callee` (c)",
        ),
        // test_language.c
        port("lang:245", "lang_ext_vim", "VimScript", lang_vim),
        port("lang:353", "lang_ext_html", "HTML", lang_html),
        port("lang:361", "lang_ext_css", "CSS", lang_css),
        port("lang:365", "lang_ext_scss", "SCSS", lang_scss),
        port("lang:409", "lang_ext_xml", "XML", lang_xml),
        port("lang:455", "lang_ext_markdown", "Markdown", lang_markdown),
        port("lang:483", "lang_ext_vue", "Vue", lang_vue),
        port("lang:487", "lang_ext_svelte", "Svelte", lang_svelte),
        port("lang:597", "lang_fn_vimrc", "VimScript", lang_vimrc),
        port(
            "lang:605",
            "lang_fn_blade_php_compound_issue258",
            "Blade",
            lang_blade_php,
        ),
        port("lang:885", "lang_ext_typst", "Typst", lang_typst),
        port("lang:1065", "lang_ext_astro", "Astro", lang_astro),
        port("lang:1081", "lang_ext_liquid", "Liquid", lang_liquid),
        port("lang:1150", "lang_ext_bibtex", "BibTeX", lang_bibtex),
        port("lang:1273", "lang_ext_rst", "reStructuredText", lang_rst),
        port("lang:1283", "lang_ext_mermaid", "Mermaid", lang_mermaid),
        port("lang:1294", "lang_ext_po", "PO", lang_po),
        na(
            "lang:1402",
            "lang_classify_matches_every_content_rule#xml",
            "XML",
            'c',
            "tests `cbm_language_classify` on file content (`s.xml` with `Export generator=\"IRIS\"` gives `CBM_LANG_OBJECTSCRIPT_EXPORT`); content disambiguation is not ported (PORTING.md, LangSpec rows)",
        ),
        // doc passes and diagrams (design D4)
        na(
            "dg:99",
            "test_diagrams.c (Mermaid and fenced diagrams)",
            "Markdown, Mermaid, RST",
            'a',
            "asserts only `Diagram` and `DiagramElement` defs and arrows of `diagram.c`; the diagram pass and its labels are dropped (design D4)",
        ),
        na(
            "dl:98",
            "test_doc_links_md.c, test_doc_links_rst.c, test_doc_mentions.c",
            "Markdown, RST, XML",
            'a',
            "assert only doc-link and doc-mention facts of `doclink_*.c`; the doc-link pass is out of port scope (design D4, brief)",
        ),
        na(
            "uc:94",
            "test_userconfig.c (.twig maps to HTML)",
            "HTML",
            'c',
            "tests the user language config file (`cbm_userconfig_lookup(cfg, \".twig\")`); an environment seam, not ported",
        ),
    ]
}

#[test]
fn parity_ported_cases() {
    let mut failures = Vec::new();
    for c in all_cases() {
        if let Disp::Port(f) = c.disp
            && let Err(e) = run(f)
        {
            failures.push(format!("{} {}: {e}", c.id, c.name));
        }
    }
    assert!(
        failures.is_empty(),
        "{} parity failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn harness_detects_failures() {
    assert!(run(|| panic!("boom")).is_err());
    assert!(run(|| assert_eq!(1, 2)).is_err());
    assert!(run(|| {}).is_ok());
}

/// Every case has a unique id; every N/A names a reason letter of design D4 and a justification; `PORTING.md` lists exactly
/// the cases of the suite with the same disposition.
#[test]
fn inventory_matches_porting_md() {
    let cases = all_cases();
    let mut ids = BTreeSet::new();
    for c in &cases {
        assert!(ids.insert(c.id), "duplicate id {}", c.id);
        if let Disp::Na(letter, why) = &c.disp {
            assert!(matches!(letter, 'a' | 'b' | 'c'), "{}: reason letter {letter:?}", c.id);
            assert!(why.len() > 20, "{}: justification too short", c.id);
        }
    }
    let md = include_str!("../PORTING.md");
    let section = md
        .split("\n## Batch B8\n")
        .nth(1)
        .expect("`## Batch B8` section in PORTING.md");
    let section = section.split("\n## ").next().unwrap();
    let rows: Vec<Vec<&str>> = section
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| Id ") && !l.starts_with("|---"))
        .filter(|l| l.split(" | ").count() == 5)
        .map(|l| l.trim_matches('|').split(" | ").map(str::trim).collect())
        .collect();
    let by_id: BTreeMap<_, _> = cases.iter().map(|c| (c.id, c)).collect();
    for r in &rows {
        let (id, name, lang, disp, note) = (r[0], r[1], r[2], r[3], r[4]);
        let c = by_id
            .get(id)
            .unwrap_or_else(|| panic!("PORTING.md row {id} has no case"));
        assert_eq!(c.name, name, "{id}: name");
        assert_eq!(c.lang, lang, "{id}: language");
        let want = match &c.disp {
            Disp::Port(_) => "ported".to_owned(),
            Disp::Na(l, _) => format!("N/A({l})"),
        };
        assert_eq!(disp, want, "{id}: disposition");
        if matches!(c.disp, Disp::Port(_)) {
            assert_eq!(note, c.note, "{id}: note");
        }
    }
    for c in &cases {
        assert!(
            rows.iter().any(|r| r[0] == c.id),
            "{} is not listed in PORTING.md",
            c.id
        );
    }
}
