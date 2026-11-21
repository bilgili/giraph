//! Port of upstream `internal/cbm/helpers.c` (codebase-memory-mcp @ d4980ad7570b, MIT).
//!
//! Only the helpers the Python path reaches: node text, qualified-name
//! computation (`cbm_fqn_*`), export detection, and the keyword/builtin
//! tables. G8: the project prefix comes from [`QnCtx`]; an empty prefix adds no
//! segment (upstream would emit a leading `.`).

use tree_sitter::Node;

use crate::QnCtx;

/// `cbm_node_text` (helpers.c:59). Lossy UTF-8 decoding is deterministic (D15).
pub(crate) fn node_text(node: Node, src: &[u8]) -> String {
    let (s, e) = (node.start_byte(), node.end_byte());
    if e <= s {
        return String::new();
    }
    String::from_utf8_lossy(&src[s..e]).into_owned()
}

/// The depth of a node in its tree, the root at 0: the `depth` that the
/// unified walk gives the node (`Walk::frame_qn`).
pub(crate) fn node_depth(mut node: Node) -> u32 {
    let mut d = 0;
    while let Some(p) = node.parent() {
        d += 1;
        node = p;
    }
    d
}

/// `build_file_variant` (helpers.c:1700): `Dockerfile.x` keeps its suffix.
fn build_file_variant(path: &str) -> bool {
    let base = path.rsplit('/').next().unwrap_or(path);
    ["Dockerfile.", "Containerfile."]
        .iter()
        .any(|b| base.len() > b.len() && base.starts_with(b))
}

/// `strip_ext_len` (helpers.c:1715): length of `path` without its extension.
/// A dot that starts a segment is a dotfile marker, not an extension.
fn strip_ext_len(path: &str) -> usize {
    if build_file_variant(path) {
        return path.len();
    }
    let b = path.as_bytes();
    for i in (1..=b.len()).rev() {
        match b[i - 1] {
            b'.' => {
                if i - 1 == 0 || b[i - 2] == b'/' {
                    return b.len();
                }
                return i - 1;
            }
            b'/' => break,
            _ => {}
        }
    }
    b.len()
}

/// Join the non-empty parts with `.`. The empty project adds no segment (G8).
fn join(project: &str, segs: impl IntoIterator<Item = String>) -> String {
    let mut out = String::from(project);
    for s in segs {
        if s.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('.');
        }
        out.push_str(&s);
    }
    out
}

/// `cbm_fqn_compute` (helpers.c:1788) with `append_path_segments`
/// (helpers.c:1753) and `should_skip_fqn_part` (helpers.c:1739).
pub fn fqn_compute(qn: &QnCtx, rel_path: &str, name: Option<&str>) -> String {
    let has_name = name.is_some_and(|n| !n.is_empty());
    let stem = &rel_path[..strip_ext_len(rel_path)];
    let parts: Vec<&str> = stem.split('/').collect();
    let last = parts.len().saturating_sub(1);
    let mut segs: Vec<String> = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if i == last && has_name && drops_from_defs(part) {
            continue;
        }
        segs.push(part.strip_prefix('.').unwrap_or(part).to_owned());
    }
    if let Some(n) = name.filter(|n| !n.is_empty()) {
        segs.push(n.to_owned());
    }
    join(qn.project, segs)
}

/// The last path segment that `fqn_compute` drops from definition QNs but not
/// from the module QN (`__init__.py`, `index.ts`). The one place of that set.
fn drops_from_defs(segment: &str) -> bool {
    matches!(segment, "__init__" | "index")
}

/// Definition scope (def-scope-one-owner D1): the QN prefix of the top-level
/// definitions of `rel_path`, given its module QN. A slice of `module_qn`.
/// `fqn_compute_lang(p, Some(n))` is this scope, a `.`, and `n` (or `n` alone
/// when the scope is empty).
pub(crate) fn def_scope_lang<'a>(rel_path: &str, module_qn: &'a str, module_is_dir: bool) -> &'a str {
    if module_is_dir {
        return module_qn;
    }
    // The raw segment, before `fqn_compute` removes a leading `.`.
    let stem = &rel_path[..strip_ext_len(rel_path)];
    let seg = stem.rsplit('/').next().unwrap_or(stem);
    if !drops_from_defs(seg) {
        return module_qn;
    }
    if module_qn == seg {
        return "";
    }
    module_qn
        .strip_suffix(seg)
        .and_then(|p| p.strip_suffix('.'))
        .unwrap_or(module_qn)
}

/// `cbm_fqn_module_source_lang` (helpers.c:1844) and
/// `cbm_fqn_compute_source_lang` (helpers.c:1857): a language that derives its
/// module from the containing directory (`module_is_dir`, helpers.c:1838) has
/// no filename stem in the QN. Any other language keeps `fqn_compute`.
pub(crate) fn fqn_compute_lang(qn: &QnCtx, rel_path: &str, name: Option<&str>, module_is_dir: bool) -> String {
    if !module_is_dir {
        return fqn_compute(qn, rel_path, name);
    }
    let dir = rel_path.rfind('/').map_or("", |i| &rel_path[..i]);
    join(&fqn_folder(qn, dir), name.filter(|n| !n.is_empty()).map(str::to_owned))
}

/// `cbm_fqn_module` (helpers.c:1830). Python keeps the filename-stem module
/// (`cbm_lang_module_is_dir` is Java/Go only, helpers.c:1840).
pub fn fqn_module(qn: &QnCtx, rel_path: &str) -> String {
    fqn_compute(qn, rel_path, None)
}

/// `cbm_fqn_folder` (helpers.c:2024): `project.dir1.dir2`.
pub fn fqn_folder(qn: &QnCtx, rel_dir: &str) -> String {
    if rel_dir == "." {
        return join(qn.project, []);
    }
    join(qn.project, rel_dir.split('/').map(str::to_owned))
}

/// File-node QN: upstream `cbm_pipeline_fqn_compute(project, path, "__file__")`
/// keeps the full file name (tests/test_fqn.c:79-95).
pub fn fqn_file(qn: &QnCtx, rel_path: &str) -> String {
    join(
        qn.project,
        rel_path.split('/').map(str::to_owned).chain(["__file__".to_owned()]),
    )
}

/// `cbm_is_exported` (helpers.c:342), Python branch.
pub(crate) fn is_exported_python(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('_')
}

/// `python_keywords` (helpers.c:78).
pub(crate) const PYTHON_KEYWORDS: &[&str] = &[
    "False",
    "None",
    "True",
    "and",
    "as",
    "assert",
    "async",
    "await",
    "break",
    "class",
    "continue",
    "def",
    "del",
    "elif",
    "else",
    "except",
    "finally",
    "for",
    "from",
    "global",
    "if",
    "import",
    "in",
    "is",
    "lambda",
    "nonlocal",
    "not",
    "or",
    "pass",
    "raise",
    "return",
    "try",
    "while",
    "with",
    "yield",
    "self",
    "cls",
    "__init__",
    "__name__",
    "__main__",
    "super",
    "print",
    "len",
    "range",
    "enumerate",
    "zip",
    "map",
    "filter",
    "type",
    "int",
    "str",
    "float",
    "bool",
    "list",
    "dict",
    "set",
    "tuple",
    "bytes",
];

/// `python_resolvable_builtins` (helpers.c:322).
pub(crate) const PYTHON_RESOLVABLE_BUILTINS: &[&str] = &["len", "print", "str", "int", "list", "dict", "range"];

/// `js_keywords` (helpers.c:88).
pub(crate) const JS_KEYWORDS: &[&str] = &[
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "null",
    "return",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "with",
    "yield",
    "async",
    "await",
    "of",
    "static",
    "get",
    "set",
    "from",
    "as",
    "constructor",
    "prototype",
    "console",
    "window",
    "document",
    "process",
    "module",
    "exports",
    "require",
    "Array",
    "Object",
    "String",
    "Number",
    "Boolean",
    "Symbol",
    "Map",
    "Set",
    "Promise",
    "Error",
    "RegExp",
    "Date",
    "Math",
    "JSON",
    "parseInt",
    "parseFloat",
    "setTimeout",
    "setInterval",
    "clearTimeout",
    "clearInterval",
];

/// `generic_keywords` (helpers.c:146): the `cbm_is_keyword` table of a
/// language without its own (helpers.c:272). The core default of
/// `LangHooks::keywords` (see `LangHooks::keyword_table`).
pub(crate) const GENERIC_KEYWORDS: &[&str] = &[
    "true",
    "false",
    "null",
    "nil",
    "None",
    "undefined",
    "void",
    "if",
    "else",
    "for",
    "while",
    "do",
    "switch",
    "case",
    "default",
    "break",
    "continue",
    "return",
    "throw",
    "try",
    "catch",
    "finally",
    "class",
    "struct",
    "enum",
    "interface",
    "trait",
    "impl",
    "import",
    "export",
    "package",
    "module",
    "use",
    "require",
    "include",
    "new",
    "delete",
    "this",
    "self",
    "super",
    "public",
    "private",
    "protected",
    "static",
    "const",
    "var",
    "let",
    "function",
    "def",
    "fn",
    "func",
    "fun",
    "proc",
    "sub",
    "method",
    "async",
    "await",
    "yield",
];

/// `cbm_find_child_by_kind` (helpers.c:460): the first child, named or not,
/// of this kind.
pub(crate) fn find_child_by_kind<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    let mut c = node.walk();
    node.children(&mut c).find(|k| k.kind() == kind)
}

/// `find_first_descendant_of` (extract_imports.c:1775): pre-order search over
/// the named children, the node itself first. The walk is iterative, so a
/// deeply nested tree cannot exhaust the native stack.
pub(crate) fn find_first_descendant_of<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if n.kind() == kind {
            return Some(n);
        }
        let mut c = n.walk();
        let kids: Vec<Node<'t>> = n.named_children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
    None
}

/// `CBM_DESCENDANT_MAX_DEPTH` (extract_defs.c:617).
pub(crate) const DESCENDANT_MAX_DEPTH: i32 = 6;

/// `find_first_descendant_by_kind` (extract_defs.c:625): the first named
/// descendant of this kind (not the node itself), pre-order, at most
/// `max_depth` levels below the node.
pub(crate) fn find_descendant_by_kind<'t>(node: Node<'t>, kind: &str, max_depth: i32) -> Option<Node<'t>> {
    if max_depth < 0 {
        return None;
    }
    let mut c = node.walk();
    let kids: Vec<Node<'t>> = node.named_children(&mut c).collect();
    for k in kids {
        if k.kind() == kind {
            return Some(k);
        }
        if let Some(f) = find_descendant_by_kind(k, kind, max_depth - 1) {
            return Some(f);
        }
    }
    None
}

/// Pre-order walk in source order over every child node, named or not
/// (`ts_nstack_push_children`, extract_node_stack.h:85), the walk of the
/// upstream import parsers. `f` returns `true` when it handled the node: the
/// walk then skips the children of the node (upstream `continue`).
pub(crate) fn walk_all<'t>(root: Node<'t>, mut f: impl FnMut(Node<'t>) -> bool) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if f(node) {
            continue;
        }
        let mut c = node.walk();
        let kids: Vec<Node<'t>> = node.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
}

/// Pre-order walk in source order over the named children only (the
/// recursive `ts_node_named_child` scans, e.g. `r_collect_imports`,
/// extract_imports.c:1611).
pub(crate) fn walk_named<'t>(root: Node<'t>, mut f: impl FnMut(Node<'t>)) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        f(node);
        let mut c = node.walk();
        let kids: Vec<Node<'t>> = node.named_children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
}

/// `first_leaf_identifier` (extract_calls.c:1276): the first identifier-like
/// leaf, reached through the first named child, at most 8 levels down.
pub(crate) fn first_leaf_identifier(node: Node, src: &[u8]) -> Option<String> {
    let mut cur = node;
    for _ in 0..8 {
        if matches!(cur.kind(), "simple_identifier" | "identifier" | "word" | "name" | "qid") {
            let t = node_text(cur, src);
            return (!t.is_empty()).then_some(t);
        }
        cur = cur.named_child(0)?;
    }
    None
}

/// `path_last` (extract_imports.c:85).
pub(crate) fn path_last(path: &str) -> String {
    match path.rfind(['/', '.', ':', '\\']) {
        Some(i) => path[i + 1..].to_owned(),
        None => path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: QnCtx = QnCtx { project: "t" };
    const E: QnCtx = QnCtx { project: "" };

    #[test]
    fn def_scope_cases() {
        assert_eq!(def_scope_lang("pkg/__init__.py", "pkg.__init__", false), "pkg");
        assert_eq!(def_scope_lang("src/index.ts", "t.src.index", false), "t.src");
        assert_eq!(def_scope_lang("index.ts", "index", false), "", "empty project, root");
        assert_eq!(
            def_scope_lang("src/index.d.ts", "t.src.index.d", false),
            "t.src.index.d"
        );
        assert_eq!(
            def_scope_lang("index.index.ts", "t.index.index", false),
            "t.index.index"
        );
        assert_eq!(def_scope_lang(".index.ts", "t.index", false), "t.index", "dotfile");
        assert_eq!(def_scope_lang("index.ts", "other", false), "other", "no `.index` end");
        assert_eq!(def_scope_lang("a.py", "pkg.a", false), "pkg.a");
        assert_eq!(def_scope_lang("pkg/index/index.go", "pkg.index", true), "pkg.index");
    }

    /// def-scope-one-owner D1: the QN builder and the definition scope agree.
    #[test]
    fn def_scope_matches_fqn_compute() {
        let paths = [
            "a.py",
            "pkg/__init__.py",
            "index.ts",
            "src/index.d.ts",
            ".index.ts",
            "a//index.ts",
            "index.index.ts",
            "Dockerfile.index",
            "index",
            "pkg/index/index.go",
            "main.go",
        ];
        for qn in [&E, &T] {
            for dir in [false, true] {
                for p in paths {
                    let module = fqn_compute_lang(qn, p, None, dir);
                    let scope = def_scope_lang(p, &module, dir);
                    let want = if scope.is_empty() {
                        "f".to_owned()
                    } else {
                        format!("{scope}.f")
                    };
                    assert_eq!(
                        fqn_compute_lang(qn, p, Some("f"), dir),
                        want,
                        "{p} project={:?} dir={dir}",
                        qn.project
                    );
                }
            }
        }
    }

    #[test]
    fn fqn_rules() {
        assert_eq!(fqn_compute(&T, "pkg/mod.py", Some("f")), "t.pkg.mod.f");
        assert_eq!(fqn_compute(&E, "pkg/mod.py", Some("f")), "pkg.mod.f");
        assert_eq!(fqn_module(&E, "pkg/mod.py"), "pkg.mod");
        assert_eq!(fqn_module(&E, "pkg/__init__.py"), "pkg.__init__");
        assert_eq!(fqn_compute(&E, "pkg/__init__.py", Some("f")), "pkg.f");
        assert_eq!(fqn_module(&E, ".env"), "env");
        assert_eq!(fqn_folder(&E, "a/b"), "a.b");
        assert_eq!(fqn_folder(&T, "a/b"), "t.a.b");
        assert_eq!(fqn_file(&E, "a/b.py"), "a.b.py.__file__");
    }
}
