//! C-family branches of the upstream extractor (batch B1): every
//! `CBM_LANG_C`, `CBM_LANG_CPP`, `CBM_LANG_CUDA`, `CBM_LANG_OBJC`,
//! `CBM_LANG_ISPC`, and `CBM_LANG_DLANG` case of `internal/cbm/` (codebase-memory-mcp
//! @ d4980ad7570b, MIT) that feeds a retained D4 field.
//!
//! # Design note
//!
//! Owner: this module. The C-family rows (`lang/{c,cpp,cuda,objc,ispc,dlang}.rs`
//! and, from batch B10, `lang/{glsl,hlsl,slang}.rs`) only pick hooks from
//! here; upstream gates each branch on `ctx->language`, so the port branches
//! on [`Lang::of`] (the row name) in the same places. Slang diverges from
//! upstream on purpose (`slang-first-class` D1, D3): it takes the C++
//! declarator rules (`c_params`, `cpp_scopes`), and its `extension` branch
//! gives Methods of the extended type.
//!
//! Seams into the generic core:
//! - `def` (walk_defs per node): the whole C-family definition walk branch —
//!   functions, classes, typedefs, enums, fields, methods, ERROR-head recovery,
//!   the Slang `extension`. A namespace returns `Flow::Generic`: the core
//!   namespace path (`namespace_kinds`) already matches upstream.
//! - `defs_done` (new, B1): `drop_c_typedefs_shadowed_by_tags` after the walk.
//! - `func_scope_qn` / `class_scope_qn` (new, B1): the C-family name rules of
//!   `compute_func_qn` / `compute_class_qn` (extract_unified.c:935/1137), so a
//!   call scope QN equals the def QN.
//! - `vars`, `import`, `callee`, `usage_site`, `keywords`: existing fields.
//!
//! Discarded alternative: one small hook per upstream branch inside the core
//! `extract_func_def` / `extract_class_def`. The C declarator rules touch
//! name, QN, label, signature, return type, and parent at once; a dozen hook
//! sites in shared code would put the C family in every other language's path.

use std::ops::ControlFlow;

use tree_sitter::Node;

#[cfg(any(feature = "lang-c", feature = "lang-cpp", feature = "lang-cuda"))]
#[path = "c_preprocessed.rs"]
mod preprocessed;
#[cfg(any(feature = "lang-c", feature = "lang-cpp", feature = "lang-cuda"))]
pub(crate) use preprocessed::post_extract;

use crate::ExtractCtx;
use crate::calls::ChainSpec;
use crate::defs::{DefWalk, class_label_for_kind, extract_base_classes, new_def};
use crate::helpers::{find_child_by_kind, find_first_descendant_of};
use crate::helpers::{fqn_compute, node_text};
use crate::imports::{push_import, strip_quotes};
use crate::spec::{Flow, kind_in};
use crate::unified::Walk;

/// Which upstream `CBM_LANG_*` the row is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lang {
    C,
    Cpp,
    Cuda,
    Objc,
    Ispc,
    D,
    // --- batch-b10 ---
    Glsl,
    Hlsl,
    Slang,
}

impl Lang {
    fn of(ctx: &ExtractCtx) -> Lang {
        match ctx.spec.name {
            "c" => Lang::C,
            "cpp" => Lang::Cpp,
            "cuda" => Lang::Cuda,
            "objc" => Lang::Objc,
            "ispc" => Lang::Ispc,
            "glsl" => Lang::Glsl,
            "hlsl" => Lang::Hlsl,
            "slang" => Lang::Slang,
            _ => Lang::D,
        }
    }
    /// `CBM_LANG_CPP || CBM_LANG_CUDA`.
    fn cpp(self) -> bool {
        matches!(self, Lang::Cpp | Lang::Cuda)
    }
    /// The C++ namespace scope of a free function: C++, CUDA, and Slang,
    /// whose grammar extends the C++ grammar (`slang-first-class` D1). Not
    /// upstream.
    fn cpp_scopes(self) -> bool {
        matches!(self, Lang::Cpp | Lang::Cuda | Lang::Slang)
    }
    /// `is_c_declarator_lang` (extract_defs.c:5576), `c_declarator_lang` (helpers.c:1153).
    fn declarator(self) -> bool {
        self != Lang::D
    }
    /// `cbm_is_c_preprocessor_lang` (helpers.c:1176): C, C++, CUDA, GLSL, ObjC,
    /// ISPC (not HLSL, not Slang).
    fn preprocessor(self) -> bool {
        !matches!(self, Lang::D | Lang::Hlsl | Lang::Slang)
    }
    /// `cbm_conditional_block_types` (lang_specs.c:2764): every C-family row,
    /// HLSL and Slang included.
    fn conditional(self) -> bool {
        self != Lang::D
    }
    /// `c_enum_lang` (extract_defs.c:5605).
    fn c_enum(self) -> bool {
        matches!(self, Lang::C | Lang::Cpp | Lang::Cuda | Lang::Objc)
    }
    /// `find_function_params` C branch (extract_defs.c:5510) and
    /// `resolve_method_name` C branch (extract_defs.c:8621). Slang is a
    /// first-party addition (`slang-first-class` D1): its methods and
    /// signatures take the C++ declarator rules.
    fn c_params(self) -> bool {
        matches!(self, Lang::C | Lang::Cpp | Lang::Cuda | Lang::Glsl | Lang::Slang)
    }
    /// `extract_vars_mainstream` C case (extract_defs.c:9801).
    fn c_vars(self) -> bool {
        matches!(self, Lang::C | Lang::Cpp | Lang::Objc)
    }
}

/// `CBM_DECLARATOR_DEPTH_LIMIT` (helpers.h:61).
const DECL_DEPTH: usize = 8;
/// `C_FIELD_DECL_WALK_DEPTH` (extract_defs.c:49).
const FIELD_DECL_DEPTH: usize = 16;
/// `MEMBER_CONDITIONAL_DEPTH_MAX` (extract_defs.c:8795).
const MEMBER_COND_DEPTH: usize = 16;
/// `MAX_BASES_MINUS_1` (extract_defs.c:26).
const MAX_BASES: usize = 15;
/// `C_INCLUDE_NEST_LIMIT` (extract_imports.c:19).
const INCLUDE_NEST: usize = 64;

// ---- shared helpers ----

fn text(ctx: &ExtractCtx, n: Node) -> String {
    node_text(n, ctx.src)
}

/// QN of `name` in the enclosing scope, or at module level.
fn scoped(ctx: &ExtractCtx, enclosing: &Option<String>, name: &str) -> String {
    match enclosing {
        Some(e) => format!("{e}.{name}"),
        None => fqn_compute(ctx.qn, ctx.path, Some(name)),
    }
}

/// `cbm_conditional_block_types` (lang_specs.c:2761).
fn is_conditional(n: Node) -> bool {
    matches!(
        n.kind(),
        "preproc_if" | "preproc_ifdef" | "preproc_else" | "preproc_elif" | "preproc_elifdef"
    )
}

/// `member_iter_*` (extract_defs.c:8797-8851): the members of a class body,
/// flattened through conditional-compilation blocks (at most 16 deep). An
/// empty or too deep block holds no member.
fn members<'t>(body: Node<'t>, lang: Lang, named: bool) -> Vec<Node<'t>> {
    fn flatten<'t>(node: Node<'t>, depth: usize, cond: bool, named: bool, out: &mut Vec<Node<'t>>) {
        let mut c = node.walk();
        for k in node.children(&mut c) {
            if cond && is_conditional(k) {
                if depth < MEMBER_COND_DEPTH && k.child_count() > 0 {
                    flatten(k, depth + 1, cond, named, out);
                }
                continue;
            }
            if named && !k.is_named() {
                continue;
            }
            out.push(k);
        }
    }
    let mut out = Vec::new();
    flatten(body, 0, lang.conditional(), named, &mut out);
    out
}

// ---- function names (extract_defs.c:640-1260, helpers.c:971-1230) ----

/// `is_c_terminal_name` (helpers.c:971).
fn is_c_terminal_name(k: &str) -> bool {
    matches!(
        k,
        "identifier" | "field_identifier" | "operator_name" | "operator_cast" | "destructor_name"
    )
}

/// `resolve_qualified_name` (helpers.c:978).
fn resolve_qualified_name(decl: Node) -> Option<Node> {
    [
        "operator_name",
        "operator_cast",
        "destructor_name",
        "identifier",
        "field_identifier",
    ]
    .iter()
    .find_map(|k| find_child_by_kind(decl, k))
}

/// `cbm_c_qualifier_is_recovered` (helpers.c:991): the `::` of the qualifier
/// is a MISSING token (`API RetT name(...)` read as `RetT::name`).
fn qualifier_is_recovered(qid: Node) -> bool {
    let mut c = qid.walk();
    qid.children(&mut c)
        .find(|k| !k.is_named() && k.kind() == "::")
        .is_some_and(|k| k.is_missing())
}

/// `c_params_name_every_parameter` (helpers.c:1010).
fn params_name_every_parameter(params: Node) -> bool {
    let nc = params.named_child_count();
    if nc > 64 {
        return false;
    }
    for i in 0..nc {
        let Some(p) = params.named_child(i) else {
            return false;
        };
        if matches!(p.kind(), "comment" | "variadic_parameter") || p.child_by_field_name("declarator").is_some() {
            continue;
        }
        let ty = p.child_by_field_name("type");
        if nc != 1 || ty.is_none_or(|t| t.kind() != "primitive_type") {
            return false;
        }
    }
    true
}

/// `cbm_c_recovered_func_name` (helpers.c:1034): `API name(...)` whose prefix
/// macro left the real name in an ERROR before the parameters.
fn recovered_func_name(fdecl: Node) -> Option<Node> {
    if fdecl.kind() != "function_declarator" {
        return None;
    }
    let params = fdecl.child_by_field_name("parameters")?;
    if !params_name_every_parameter(params) {
        return None;
    }
    let err = params.prev_sibling().filter(|e| e.kind() == "ERROR")?;
    let nc = err.child_count();
    if nc == 0 || nc > 4 {
        return None;
    }
    let mut last = None;
    for i in 0..nc {
        let c = err.child(i)?;
        if !matches!(c.kind(), "identifier" | "type_identifier") {
            return None;
        }
        last = Some(c);
    }
    last
}

/// `cbm_c_macro_wrapped_name_node` (helpers.c:1069): `FNAME(first)(void)`
/// names the def `first`.
fn macro_wrapped_name(decl: Node) -> Option<Node> {
    if decl.kind() != "function_declarator" {
        return None;
    }
    let mac = decl
        .child_by_field_name("declarator")
        .filter(|m| m.kind() == "function_declarator")?;
    let mk = mac.child_by_field_name("declarator").map(|n| n.kind());
    if !matches!(mk, Some("identifier" | "qualified_identifier")) {
        return None;
    }
    let args = mac.child_by_field_name("parameters")?;
    if args.named_child_count() != 1 {
        return None;
    }
    let arg = args.named_child(0)?;
    if arg.kind() != "parameter_declaration" || arg.named_child_count() != 1 {
        return None;
    }
    arg.child_by_field_name("type")
        .filter(|n| matches!(n.kind(), "type_identifier" | "identifier"))
}

/// `cbm_resolve_c_declarator_name_node` (helpers.c:1106).
fn c_declarator_name(func: Node) -> Option<Node> {
    let mut decl = func.child_by_field_name("declarator");
    let mut recovered = false;
    for _ in 0..DECL_DEPTH {
        let d = decl?;
        let dk = d.kind();
        if is_c_terminal_name(dk) || (recovered && dk == "type_identifier") {
            return Some(d);
        }
        if dk == "function_declarator"
            && let Some(real) = recovered_func_name(d)
        {
            return Some(real);
        }
        if matches!(dk, "qualified_identifier" | "scoped_identifier") {
            if qualifier_is_recovered(d) {
                decl = d.child_by_field_name("name");
                recovered = true;
                continue;
            }
            return resolve_qualified_name(d);
        }
        if let Some(w) = macro_wrapped_name(d) {
            return Some(w);
        }
        decl = d.child_by_field_name("declarator").or_else(|| d.named_child(0));
    }
    None
}

/// `find_cpp_template_inner_node` (extract_defs.c:656): the function or
/// declaration a C++ `template_declaration` wraps. `Some(node)` unchanged for
/// any other node.
fn template_inner(lang: Lang, node: Node) -> Option<Node> {
    if !lang.cpp() || node.kind() != "template_declaration" {
        return Some(node);
    }
    let mut c = node.walk();
    let kids: Vec<Node> = node.named_children(&mut c).collect();
    for ch in kids {
        if matches!(ch.kind(), "function_definition" | "declaration" | "field_declaration") {
            return Some(ch);
        }
        if ch.kind() == "template_declaration"
            && let Some(nested) = template_inner(lang, ch)
            && nested != ch
        {
            return Some(nested);
        }
    }
    None
}

/// `unwrap_template_inner` (extract_defs.c:5450).
fn unwrap_template(lang: Lang, node: Node) -> Node {
    template_inner(lang, node).unwrap_or(node)
}

/// `cbm_resolve_func_name` (extract_defs.c:737), the branches a B1 grammar
/// reaches: the `name` field (`func_name_node`, 238), the D `identifier`
/// child (808), and `resolve_func_name_c_family` (712) with its template
/// retry (at most two rounds).
fn resolve_func_name(lang: Lang, mut node: Node) -> Option<Node> {
    for _ in 0..2 {
        let kind = node.kind();
        if let Some(n) = node.child_by_field_name("name") {
            return Some(n);
        }
        if lang == Lang::D
            && matches!(
                kind,
                "function_definition" | "function_signature" | "function_declaration" | "procedure_declaration"
            )
            && let Some(id) = find_child_by_kind(node, "identifier")
        {
            return Some(id);
        }
        if lang.cpp() && kind == "template_declaration" {
            match template_inner(lang, node) {
                Some(inner) if inner != node => {
                    node = inner;
                    continue;
                }
                _ => return None,
            }
        }
        if lang.declarator() && kind == "function_definition" {
            return c_declarator_name(node);
        }
        return None;
    }
    None
}

/// `cbm_c_reserved_func_name` (helpers.c:1159).
fn reserved_func_name(name: &str) -> bool {
    matches!(
        name,
        "if" | "else"
            | "for"
            | "while"
            | "do"
            | "switch"
            | "case"
            | "default"
            | "return"
            | "break"
            | "continue"
            | "goto"
            | "sizeof"
            | "typedef"
    )
}

/// `cbm_func_name_node_text` (helpers.c:1189): a C keyword is never a
/// function name; a conversion operator is `operator <type>` without its
/// parameters and qualifiers.
fn func_name_text(ctx: &ExtractCtx, lang: Lang, name_node: Node) -> Option<String> {
    let mut t = text(ctx, name_node);
    if lang.declarator() && reserved_func_name(&t) {
        return None;
    }
    if name_node.kind() == "operator_cast"
        && let Some(p) = t.find('(')
    {
        t.truncate(t[..p].trim_end_matches([' ', '\t']).len());
    }
    Some(t)
}

/// `cbm_cpp_out_of_line_parent_class` (extract_defs.c:544): the class of
/// `void Foo::bar() {}`, the scope segment left of the name.
fn out_of_line_parent_class(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let mut qid = None;
    let mut decl = node.child_by_field_name("declarator");
    for _ in 0..DECL_DEPTH {
        let Some(d) = decl else { break };
        if matches!(d.kind(), "qualified_identifier" | "scoped_identifier") {
            if qualifier_is_recovered(d) {
                decl = d.child_by_field_name("name");
                continue;
            }
            qid = Some(d);
            break;
        }
        decl = d.child_by_field_name("declarator").or_else(|| d.named_child(0));
    }
    let mut scope = qid?.child_by_field_name("scope")?;
    for _ in 0..DECL_DEPTH {
        if !matches!(scope.kind(), "qualified_identifier" | "scoped_identifier") {
            break;
        }
        let Some(name) = scope.child_by_field_name("name") else {
            break;
        };
        scope = name;
    }
    let t = text(ctx, scope);
    (!t.is_empty()).then_some(t)
}

// ---- parameters and return types (extract_defs.c:5459-5760) ----

/// `find_c_params` (extract_defs.c:5459).
fn find_c_params(func: Node) -> Option<Node> {
    let mut decl = func.child_by_field_name("declarator");
    for _ in 0..DECL_DEPTH {
        let d = decl?;
        if let Some(p) = d.child_by_field_name("parameters") {
            return Some(p);
        }
        let mut nested = d.child_by_field_name("declarator");
        if nested.is_none() && qualifier_is_recovered(d) {
            nested = d.child_by_field_name("name");
        }
        if nested.is_none() && d.kind() == "reference_declarator" {
            nested = d.named_child(0);
        }
        decl = nested;
    }
    None
}

/// `find_function_params` (extract_defs.c:5491), B1 branches.
fn find_function_params(lang: Lang, func: Node) -> Option<Node> {
    func.child_by_field_name("parameters")
        .or_else(|| lang.c_params().then(|| find_c_params(func)).flatten())
}

/// `is_c_return_cv_qualifier` (extract_defs.c:5559).
fn is_cv_qualifier(ctx: &ExtractCtx, n: Node) -> bool {
    n.kind() == "type_qualifier"
        && matches!(
            text(ctx, n).as_str(),
            "const" | "volatile" | "restrict" | "__restrict" | "__restrict__" | "_Atomic"
        )
}

/// `c_rt_render` (extract_defs.c:5640): qualifiers, base type, then the
/// pointer and reference markers of the declarator chain. Returns the text,
/// the count of added parts, and the declarator the markers wrap.
fn c_rt_render<'t>(
    ctx: &ExtractCtx,
    func: Node<'t>,
    ty: Node<'t>,
    declarator: Node<'t>,
) -> (String, usize, Option<Node<'t>>) {
    let mut out = String::new();
    let mut added = 0;
    let decl_start = declarator.start_byte();
    for i in 0..func.named_child_count() {
        let Some(ch) = func.named_child(i) else { break };
        if ch.start_byte() >= decl_start {
            break;
        }
        if is_cv_qualifier(ctx, ch) {
            out.push_str(&text(ctx, ch));
            out.push(' ');
            added += 1;
        }
    }
    out.push_str(&text(ctx, ty));
    let mut need_space = true;
    let mut decl = Some(declarator);
    while let Some(d) = decl {
        let is_ref = d.kind() == "reference_declarator";
        if !is_ref && d.kind() != "pointer_declarator" {
            break;
        }
        if need_space {
            out.push(' ');
            need_space = false;
        }
        match d.child(0) {
            Some(m) if is_ref && !m.is_named() => out.push_str(&text(ctx, m)),
            _ => out.push_str(if is_ref { "&" } else { "*" }),
        }
        added += 1;
        let dn = d.named_child_count();
        for i in 0..dn {
            if let Some(q) = d.named_child(i)
                && is_cv_qualifier(ctx, q)
            {
                out.push_str(&text(ctx, q));
                need_space = true;
                added += 1;
            }
        }
        let mut inner = d.child_by_field_name("declarator");
        if inner.is_none() && is_ref && dn > 0 {
            inner = d.named_child(0);
        }
        decl = inner;
    }
    (out, added, decl)
}

/// `c_declared_return_type` (extract_defs.c:5711).
fn c_declared_return_type(ctx: &ExtractCtx, lang: Lang, func: Node, ty: Node) -> String {
    let Some(declarator) = func.child_by_field_name("declarator").filter(|_| lang.declarator()) else {
        return text(ctx, ty);
    };
    let (out, added, _) = c_rt_render(ctx, func, ty, declarator);
    if added == 0 { text(ctx, ty) } else { out }
}

/// Return type of a function or method node (`rt_fields`, extract_defs.c:6984)
/// with `resolve_cpp_trailing_return` (5733) for `auto`.
fn return_type(ctx: &ExtractCtx, lang: Lang, func: Node) -> Option<String> {
    let rt = ["result", "return_type", "type"]
        .iter()
        .find_map(|f| func.child_by_field_name(f))?;
    let mut t = c_declared_return_type(ctx, lang, func, rt);
    if t == "auto"
        && lang.cpp()
        && let Some(decl) = func.child_by_field_name("declarator")
    {
        let mut c = decl.walk();
        let trailing = decl.named_children(&mut c).find(|k| k.kind() == "trailing_return_type");
        if let Some(tr) = trailing {
            t = text(ctx, tr.named_child(0).unwrap_or(tr));
        }
    }
    Some(t)
}

// ---- definitions walk (extract_defs.c:12480) ----

/// `walk_defs` C-family branches: ERROR-head recovery (12501), preprocessor
/// macros (12511), the function branch with `is_template_class_node` (12586),
/// and the class branch (12657). A namespace and every other node take the
/// generic path.
pub(crate) fn def_hook<'t>(ctx: &mut ExtractCtx<'t>, s: &mut DefWalk<'t>, node: Node<'t>) -> Flow {
    let lang = Lang::of(ctx);
    let kind = node.kind();
    if lang.declarator() && kind == "ERROR" {
        recover_c_error_tag_heads(ctx, node);
        return Flow::Generic;
    }
    if lang.preprocessor() && matches!(kind, "preproc_def" | "preproc_function_def") {
        // `extract_c_macro_def` (12206) emits label `Macro`, which v1 drops
        // from the facts (no kind); the coverage signal and the C rescue read
        // it. Upstream does not descend either.
        push_macro_def(ctx, node);
        return Flow::Handled;
    }
    let spec = ctx.spec;
    if kind_in(node, spec.function_node_types) {
        if is_template_class_node(lang, node) {
            // Falls through to the default descent upstream.
            let enclosing = ctx.enclosing_class_qn.clone();
            s.push_children_reverse(node, &enclosing);
        } else {
            extract_func_def(ctx, node);
        }
        return Flow::Handled;
    }
    // A Slang `extension S { .. }` gives no def; its functions are Methods of
    // the extended type, as in a Rust `impl S` block (`slang-first-class`
    // D3). It is also a namespace kind, so the unified walk opens the call
    // scope `S` and a call scope QN equals the def QN. Its bases, its
    // members without a def and its qualified bases are resolver facts
    // (`slang-member-lookup` D3, D8).
    if lang == Lang::Slang
        && kind == "extension_specifier"
        && let Some(class_qn) = compute_class_qn(ctx, node, &ctx.enclosing_class_qn)
    {
        let bases = base_classes(ctx, lang, node);
        ctx.facts.slang_extensions.push((class_qn.clone(), bases));
        slang_type_facts(ctx, node, &class_qn);
        extract_class_methods(ctx, node, &class_qn);
        push_class_body_children(ctx, s, node, &Some(class_qn));
        return Flow::Handled;
    }
    if spec.hooks.namespace_kinds.contains(&kind) {
        return Flow::Generic;
    }
    if kind_in(node, spec.class_node_types) {
        let enclosing = ctx.enclosing_class_qn.clone();
        extract_class_def(ctx, node);
        let new_enclosing = compute_class_qn(ctx, node, &enclosing);
        push_class_body_children(ctx, s, node, &new_enclosing);
        return Flow::Handled;
    }
    Flow::Generic
}

/// `extract_c_macro_def` (extract_defs.c:12206): QN `<file QN>.<name>#macro`
/// (`cbm_fqn_compute`), the parameter list as the signature.
fn push_macro_def(ctx: &mut ExtractCtx, node: Node) {
    let Some(name) = node
        .child_by_field_name("name")
        .map(|n| text(ctx, n))
        .filter(|n| !n.is_empty())
    else {
        return;
    };
    let qn = format!("{}#macro", fqn_compute(ctx.qn, ctx.path, Some(&name)));
    let mut d = new_def(ctx, node, "Macro", &name, qn);
    d.exported = true;
    d.signature = node
        .child_by_field_name("parameters")
        .map(|p| text(ctx, p))
        .unwrap_or_default();
    ctx.macros.push(d);
}

/// `is_template_class_node` (extract_defs.c:11835).
fn is_template_class_node(lang: Lang, node: Node) -> bool {
    if !lang.cpp() || node.kind() != "template_declaration" {
        return false;
    }
    let mut c = node.walk();
    node.named_children(&mut c)
        .any(|k| matches!(k.kind(), "class_specifier" | "struct_specifier" | "union_specifier"))
}

/// `compute_class_qn` (extract_defs.c:11885), B1 branches: the `name` field,
/// the Objective-C `identifier` child; no name keeps the enclosing scope.
fn compute_class_qn(ctx: &ExtractCtx, node: Node, enclosing: &Option<String>) -> Option<String> {
    let name_node = node.child_by_field_name("name").or_else(|| {
        (Lang::of(ctx) == Lang::Objc)
            .then(|| find_child_by_kind(node, "identifier"))
            .flatten()
    });
    match name_node.map(|n| text(ctx, n)) {
        Some(name) if !name.is_empty() => Some(scoped(ctx, enclosing, &name)),
        _ => enclosing.clone(),
    }
}

/// `push_class_body_children` + `push_nested_class_nodes` (extract_defs.c:11973,
/// 11802): the nested classes of the body, through member wrappers and
/// conditional blocks; no body pushes every child.
fn push_class_body_children<'t>(ctx: &ExtractCtx<'t>, s: &mut DefWalk<'t>, node: Node<'t>, enclosing: &Option<String>) {
    let lang = Lang::of(ctx);
    let Some(body) = find_class_body(lang, node) else {
        s.push_children_reverse(node, enclosing);
        return;
    };
    let mut pending = vec![body];
    while let Some(cur) = pending.pop() {
        let mut c = cur.walk();
        let kids: Vec<Node<'t>> = cur.children(&mut c).collect();
        for child in kids.into_iter().rev() {
            if kind_in(child, ctx.spec.class_node_types) {
                s.push(child, enclosing.clone());
            } else if matches!(
                child.kind(),
                "field_declaration" | "template_declaration" | "declaration"
            ) || (lang.conditional() && is_conditional(child))
            {
                pending.push(child);
            }
        }
    }
}

/// `extract_func_def` (extract_defs.c:6832), B1 branches.
fn extract_func_def(ctx: &mut ExtractCtx, node: Node) {
    let lang = Lang::of(ctx);
    let Some(name_node) = resolve_func_name(lang, node) else {
        return;
    };
    let Some(mut name) = func_name_text(ctx, lang, name_node) else {
        return;
    };
    if name.is_empty() || name == "function" {
        return;
    }
    // GoogleTest macros get unique names (6886, #1266). The preset is on when
    // no test-declaration config is set (`tdx_preset`, 5978).
    if lang.cpp()
        && matches!(
            name.as_str(),
            "TEST" | "TEST_F" | "TEST_P" | "TYPED_TEST" | "TYPED_TEST_P"
        )
        && let Some(g) = gtest_name(ctx, &name, node)
    {
        name = g;
    }
    let func = unwrap_template(lang, node);
    // A free function in a C++ (or Slang) namespace is qualified by it (6952).
    let qn = match &ctx.enclosing_class_qn {
        Some(enc) if lang.cpp_scopes() => format!("{enc}.{name}"),
        _ => fqn_compute(ctx.qn, ctx.path, Some(&name)),
    };
    let mut def = new_def(ctx, node, "Function", &name, qn);
    if let Some(p) = find_function_params(lang, func) {
        def.signature = text(ctx, p);
    }
    def.return_type = return_type(ctx, lang, func);
    // Out-of-line method `void Foo::bar() {}` (7023).
    if lang.cpp()
        && node.kind() == "function_definition"
        && let Some(scope) = out_of_line_parent_class(ctx, node)
    {
        let class_qn = fqn_compute(ctx.qn, ctx.path, Some(&scope));
        def.qn = format!("{class_qn}.{name}");
        def.label = "Method".to_owned();
        def.parent = Some(class_qn);
    }
    if lang == Lang::Slang {
        slang_generics(ctx, func, &def.qn);
    }
    ctx.facts.defs.push(def);
}

/// `resolve_cpp_test_macro_name` (extract_defs.c:5823): `TEST(Suite, Case)`
/// is `TEST_Suite_Case`.
fn gtest_name(ctx: &ExtractCtx, mac: &str, node: Node) -> Option<String> {
    let params = node.child_by_field_name("parameters").or_else(|| find_c_params(node))?;
    let mut args = Vec::new();
    for i in 0..params.named_child_count() {
        if args.len() == 2 {
            break;
        }
        let Some(child) = params.named_child(i) else { continue };
        let t = text(ctx, child.child_by_field_name("type").unwrap_or(child));
        if !t.is_empty() {
            args.push(t);
        }
    }
    match args.as_slice() {
        [a, b] => Some(format!("{mac}_{a}_{b}")),
        [a] => Some(format!("{mac}_{a}")),
        _ => None,
    }
}

// ---- classes (extract_defs.c:7853-8466) ----

/// `is_c_tag_reference` (extract_defs.c:5590): `struct X` without a body is
/// a reference, never a definition.
fn is_c_tag_reference(lang: Lang, node: Node) -> bool {
    lang.declarator()
        && matches!(
            node.kind(),
            "struct_specifier" | "union_specifier" | "enum_specifier" | "class_specifier"
        )
        && node.child_by_field_name("body").is_none()
}

/// `extract_class_def` (extract_defs.c:7853), B1 branches.
fn extract_class_def(ctx: &mut ExtractCtx, node: Node) {
    let lang = Lang::of(ctx);
    let kind = node.kind();
    if is_c_tag_reference(lang, node) {
        return;
    }
    if lang.declarator() && kind == "type_definition" {
        extract_c_typedef(ctx, node);
        return;
    }
    // An anonymous C-family enum: its enumerators are names of the enclosing
    // scope; a typedef names it instead (7869).
    if lang.c_enum() && kind == "enum_specifier" && node.child_by_field_name("name").is_none() {
        if node.parent().is_none_or(|p| p.kind() != "type_definition") {
            extract_enum_members(ctx, node, None);
        }
        return;
    }
    let name_node = node.child_by_field_name("name").or_else(|| match lang {
        // ObjC (7886) and D (7932, 8054): a plain `identifier` child.
        Lang::Objc | Lang::D => find_child_by_kind(node, "identifier"),
        _ => None,
    });
    let Some(name_node) = name_node else { return };
    let name = text(ctx, name_node);
    if name.is_empty() {
        return;
    }
    emit_class_def(ctx, node, kind, &name);
}

/// `emit_class_def` (extract_defs.c:8157), B1 branches.
fn emit_class_def(ctx: &mut ExtractCtx, node: Node, kind: &str, name: &str) {
    let lang = Lang::of(ctx);
    let class_qn = scoped(ctx, &ctx.enclosing_class_qn, name);
    // D: a struct is a `Struct` (8194).
    let label = if lang == Lang::D && kind == "struct_declaration" {
        "Struct"
    } else {
        class_label_for_kind(kind)
    };
    let mut def = new_def(ctx, node, label, name, class_qn.clone());
    def.bases = base_classes(ctx, lang, node);
    ctx.facts.defs.push(def);
    if label == "Enum" {
        extract_enum_members(ctx, node, Some(&class_qn));
    }
    if lang == Lang::Slang {
        slang_type_facts(ctx, node, &class_qn);
    }
    let methods_from = ctx.facts.defs.len();
    extract_class_methods(ctx, node, &class_qn);
    let fields_from = ctx.facts.defs.len();
    extract_class_fields(ctx, node, &class_qn);
    fence_fields_named_like_methods(ctx, methods_from, fields_from);
    extract_class_variables(ctx, node, &class_qn, fields_from);
}

/// `extract_base_classes` (extract_defs.c:4575), B1 branches: the D
/// `base_class` children (4681), the generic fields (ObjC `superclass`), then
/// the C++ `base_class_clause` (4826) with `extract_cpp_base_text` (4124).
fn base_classes(ctx: &ExtractCtx, lang: Lang, node: Node) -> Vec<String> {
    let mut out = Vec::new();
    let mut c = node.walk();
    let kids: Vec<Node> = node.children(&mut c).collect();
    if lang == Lang::D {
        for k in kids.iter().filter(|k| k.kind() == "base_class") {
            if out.len() >= MAX_BASES {
                break;
            }
            let t = text(ctx, *k);
            if !t.is_empty() {
                out.push(t);
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    let out = extract_base_classes(ctx, node);
    if !out.is_empty() {
        return out;
    }
    let mut out = Vec::new();
    if let Some(clause) = kids.iter().find(|k| k.kind() == "base_class_clause") {
        let mut c = clause.walk();
        for bc in clause.named_children(&mut c) {
            if out.len() >= MAX_BASES {
                break;
            }
            // `cpp-qualified-calls-and-bases` D3: a qualified base is its
            // innermost name, a `template_type` reduced to its `name`.
            let bc = match bc.kind() {
                "qualified_identifier" => innermost_name(bc)
                    .filter(|n| matches!(n.kind(), "type_identifier" | "template_type"))
                    .unwrap_or(bc),
                _ => bc,
            };
            let t = match bc.kind() {
                "type_identifier" | "qualified_identifier" | "scoped_identifier" => {
                    let t = text(ctx, bc);
                    match t.find('<') {
                        Some(i) => t[..i].to_owned(),
                        None => t,
                    }
                }
                "template_type" => bc.child_by_field_name("name").map(|n| text(ctx, n)).unwrap_or_default(),
                _ => String::new(),
            };
            if !t.is_empty() {
                out.push(t);
            }
        }
    }
    out
}

/// Slang (`slang-member-lookup` D3): the members of a type or `extension`
/// body that give no def go to `FileFacts::slang_members`: a bodiless
/// function declaration, a `property`, an `associatedtype`, a `typealias`
/// (it parses as a field of the type `typealias`).
fn slang_members(ctx: &mut ExtractCtx, node: Node, qn: &str) {
    let Some(body) = find_class_body(Lang::Slang, node) else {
        return;
    };
    let func = |m: Node| {
        let mut d = m.child_by_field_name("declarator");
        while let Some(n) = d {
            if n.kind() == "function_declarator" {
                return true;
            }
            d = n.child_by_field_name("declarator");
        }
        false
    };
    for m in members(body, Lang::Slang, true) {
        let names: Vec<Node> = match m.kind() {
            "field_declaration"
                if m.child_by_field_name("type")
                    .is_some_and(|t| text(ctx, t) == "typealias") =>
            {
                m.child_by_field_name("declarator").into_iter().collect()
            }
            "field_declaration" if func(m) => c_declarator_name(m).into_iter().collect(),
            // D8: a field is a name of the type (a callable field hides a
            // free function); each data declarator, `static` included.
            "field_declaration" => {
                let mut c = m.walk();
                m.children_by_field_name("declarator", &mut c)
                    .filter_map(member_declarator_name)
                    .collect()
            }
            "property_declaration" => find_child_by_kind(m, "identifier").into_iter().collect(),
            "associatedtype_declaration" => find_child_by_kind(m, "type_identifier").into_iter().collect(),
            _ => Vec::new(),
        };
        for n in names {
            ctx.facts.slang_members.push((qn.to_owned(), text(ctx, n)));
        }
    }
}

/// Slang (`slang-member-lookup` D3, D8): the resolver facts of a type or
/// `extension` body: its members without a def, its generic parameters, and
/// whether a base text is qualified (`N::S`).
fn slang_type_facts(ctx: &mut ExtractCtx, node: Node, qn: &str) {
    slang_members(ctx, node, qn);
    slang_generics(ctx, node, qn);
    let mut c = node.walk();
    let qualified = node
        .children(&mut c)
        .find(|k| k.kind() == "base_class_clause")
        .is_some_and(|clause| {
            let mut c = clause.walk();
            clause
                .named_children(&mut c)
                .any(|k| matches!(k.kind(), "qualified_identifier" | "scoped_identifier"))
        });
    if qualified {
        ctx.facts.slang_qualified_bases.push(qn.to_owned());
    }
}

/// Slang (`slang-member-lookup` D8): the parameter names of a generic type
/// (`struct G<T, let N : int>`, a `template_type` name) or of a generic
/// function or method (a `template_function` or `template_method`
/// declarator) go to `FileFacts::slang_generics`.
fn slang_generics(ctx: &mut ExtractCtx, node: Node, qn: &str) {
    let mut g = node.child_by_field_name("name").filter(|n| n.kind() == "template_type");
    let mut d = node.child_by_field_name("declarator");
    while g.is_none()
        && let Some(n) = d
    {
        if matches!(n.kind(), "template_function" | "template_method") {
            g = Some(n);
        }
        d = n.child_by_field_name("declarator");
    }
    let Some(args) = g.and_then(|g| g.child_by_field_name("arguments")) else {
        return;
    };
    let mut c = args.walk();
    let names: Vec<String> = args
        .named_children(&mut c)
        .filter_map(|k| match k.kind() {
            "type_descriptor" => k.child_by_field_name("type"),
            // `let N : int`
            "identifier" => Some(k),
            _ => None,
        })
        .map(|n| text(ctx, n))
        .collect();
    if !names.is_empty() {
        ctx.facts.slang_generics.push((qn.to_owned(), names));
    }
}

/// `find_class_body` (extract_defs.c:8466), B1 branches.
fn find_class_body(lang: Lang, node: Node) -> Option<Node> {
    const BODY_TYPES: &[&str] = &[
        "class_body",
        "interface_body",
        "enum_body",
        "protocol_body",
        "template_body",
        "interface_type",
        "struct_type",
        "field_declaration_list",
        "compound_statement",
        "block",
        "closure",
        "implementation_definition",
    ];
    if let Some(b) = ["body", "members", "class_body", "declaration_list"]
        .iter()
        .find_map(|f| node.child_by_field_name(f))
    {
        return Some(b);
    }
    // ObjC: the members are children of the class node itself (8484).
    if lang == Lang::Objc {
        return Some(node);
    }
    let mut c = node.walk();
    node.children(&mut c).find(|k| BODY_TYPES.contains(&k.kind()))
}

/// `c_typedef_alias_node` (extract_defs.c:8337).
fn typedef_alias_node(decl: Node) -> Option<Node> {
    let mut d = Some(decl);
    for _ in 0..DECL_DEPTH {
        let n = d?;
        if matches!(n.kind(), "type_identifier" | "primitive_type") {
            return Some(n);
        }
        d = n.child_by_field_name("declarator").or_else(|| n.named_child(0));
    }
    None
}

/// `extract_c_typedef` (extract_defs.c:8367): one def per alias name.
fn extract_c_typedef(ctx: &mut ExtractCtx, node: Node) {
    let lang = Lang::of(ctx);
    let ty = node.child_by_field_name("type");
    let tk = ty.map_or("", |t| t.kind());
    let tag_kind = matches!(
        tk,
        "struct_specifier" | "union_specifier" | "enum_specifier" | "class_specifier"
    );
    let has_body = tag_kind && ty.and_then(|t| t.child_by_field_name("body")).is_some();
    let tag_node = if tag_kind {
        ty.and_then(|t| t.child_by_field_name("name"))
    } else {
        None
    };
    let tag = tag_node.filter(|_| has_body).map(|t| text(ctx, t));
    let mut anonymous_body = has_body && tag_node.is_none();
    let mut c = node.walk();
    let decls: Vec<Node> = node.children_by_field_name("declarator", &mut c).collect();
    for decl in decls {
        let Some(alias) = typedef_alias_node(decl) else {
            continue;
        };
        let name = text(ctx, alias);
        if name.is_empty() || tag.as_deref() == Some(name.as_str()) {
            continue;
        }
        if anonymous_body && decl == alias {
            if let Some(t) = ty {
                emit_class_def(ctx, t, tk, &name);
            }
            anonymous_body = false;
            continue;
        }
        let qn = scoped(ctx, &ctx.enclosing_class_qn, &name);
        let def = new_def(ctx, node, "Type", &name, qn);
        ctx.facts.defs.push(def);
    }
    if anonymous_body
        && lang.c_enum()
        && tk == "enum_specifier"
        && let Some(t) = ty
    {
        extract_enum_members(ctx, t, None);
    }
}

/// `drop_c_typedefs_shadowed_by_tags` (extract_defs.c:8432): a `Type` alias
/// whose QN a Class or Enum def of this file holds is dropped.
fn drop_shadowed_typedefs(ctx: &mut ExtractCtx, first: usize) {
    if !Lang::of(ctx).declarator() {
        return;
    }
    let defs = &mut ctx.facts.defs;
    if !defs[first..].iter().any(|d| d.label == "Type") {
        return;
    }
    let tags: std::collections::BTreeSet<String> = defs[first..]
        .iter()
        .filter(|d| d.label == "Class" || d.label == "Enum")
        .map(|d| d.qn.clone())
        .collect();
    let mut i = first;
    defs.retain(|d| {
        let keep = i < first || !(d.label == "Type" && tags.contains(&d.qn));
        i += 1;
        keep
    });
}

// ---- enum members (extract_defs.c:9373-9520) ----

/// How an enum's members are named (`enum_member_scope_t`, 9388).
struct EnumScope {
    class_qn: Option<String>,
    c_enum: bool,
    flat: bool,
}

/// `c_enum_is_scoped` (extract_defs.c:5622): `enum class` / `enum struct`.
fn c_enum_is_scoped(node: Node) -> bool {
    let stop = node.child_by_field_name("body").map_or(usize::MAX, |b| b.start_byte());
    let mut c = node.walk();
    node.children(&mut c)
        .take_while(|k| k.start_byte() < stop)
        .any(|k| !k.is_named() && matches!(k.kind(), "class" | "struct"))
}

/// `push_enum_member` (extract_defs.c:9411).
fn push_enum_member(ctx: &mut ExtractCtx, member: Node, scope: &EnumScope) {
    let Some(mname) = member
        .child_by_field_name("name")
        .or_else(|| find_child_by_kind(member, "identifier"))
    else {
        return;
    };
    let name = text(ctx, mname);
    if name.is_empty() {
        return;
    }
    let lang = Lang::of(ctx);
    let qn = match (&scope.class_qn, scope.flat) {
        (Some(cq), false) => format!("{cq}.{name}"),
        _ => match &ctx.enclosing_class_qn {
            // `c_enum_scope_is_class` (5616): C++ and CUDA only.
            Some(enc) if lang.cpp() => format!("{enc}.{name}"),
            _ => fqn_compute(ctx.qn, ctx.path, Some(&name)),
        },
    };
    let mut def = new_def(ctx, member, "Variable", &name, qn);
    def.exported = false;
    if scope.c_enum {
        def.parent = scope.class_qn.clone();
    }
    ctx.facts.defs.push(def);
}

/// `extract_c_enum_members` (extract_defs.c:9467): under error recovery only
/// the enumerator that opens a slot is a constant.
fn extract_c_enum_members(ctx: &mut ExtractCtx, body: Node, scope: &EnumScope) {
    let mut depth = 0usize;
    let mut open = true;
    let mut c = body.walk();
    let kids: Vec<Node> = body.children(&mut c).collect();
    for child in kids {
        match child.kind() {
            "," => {
                if depth == 0 {
                    open = true;
                }
            }
            // `c_enum_slot_scan_error` (9442).
            "ERROR" => {
                let mut c2 = child.walk();
                for k in child.children(&mut c2) {
                    match k.kind() {
                        "(" => depth += 1,
                        ")" => depth = depth.saturating_sub(1),
                        "," if depth == 0 => open = true,
                        _ => {}
                    }
                }
            }
            "enumerator" if open => {
                push_enum_member(ctx, child, scope);
                open = false;
            }
            _ => {}
        }
    }
}

/// `extract_enum_members` (extract_defs.c:9499).
fn extract_enum_members(ctx: &mut ExtractCtx, node: Node, class_qn: Option<&str>) {
    let lang = Lang::of(ctx);
    let Some(body) = find_class_body(lang, node) else {
        return;
    };
    let c_enum = lang.c_enum() && node.kind() == "enum_specifier";
    let scope = EnumScope {
        class_qn: class_qn.map(str::to_owned),
        c_enum,
        flat: c_enum && (class_qn.is_none() || !c_enum_is_scoped(node)),
    };
    if c_enum {
        extract_c_enum_members(ctx, body, &scope);
        return;
    }
    let mut c = body.walk();
    let kids: Vec<Node> = body.named_children(&mut c).collect();
    for member in kids {
        if matches!(
            member.kind(),
            "enum_member_declaration" | "enum_constant" | "enum_member" | "enum_assignment" | "enumerator"
        ) {
            push_enum_member(ctx, member, &scope);
        }
    }
}

// ---- methods (extract_defs.c:8613-8986) ----

/// `resolve_method_name` (extract_defs.c:8613), B1 branches.
fn resolve_method_name(lang: Lang, child: Node) -> Option<Node> {
    if let Some(n) = child.child_by_field_name("name") {
        return Some(n);
    }
    match child.kind() {
        "function_definition" if lang.c_params() => resolve_func_name(lang, child),
        "method_definition" if lang == Lang::Objc => find_child_by_kind(child, "identifier"),
        _ => None,
    }
}

/// `push_method_def` (extract_defs.c:8687).
fn push_method_def(ctx: &mut ExtractCtx, child: Node, class_qn: &str, name_node: Node) {
    let lang = Lang::of(ctx);
    let Some(name) = func_name_text(ctx, lang, name_node) else {
        return;
    };
    if name.is_empty() {
        return;
    }
    let mut def = new_def(ctx, child, "Method", &name, format!("{class_qn}.{name}"));
    def.parent = Some(class_qn.to_owned());
    if let Some(p) = find_function_params(lang, child) {
        def.signature = text(ctx, p);
    }
    def.return_type = return_type(ctx, lang, child);
    if lang == Lang::Slang {
        slang_generics(ctx, child, &def.qn);
    }
    ctx.facts.defs.push(def);
}

/// `extract_class_methods` (extract_defs.c:8882) with
/// `extract_objc_impl_methods` (8858).
fn extract_class_methods(ctx: &mut ExtractCtx, class: Node, class_qn: &str) {
    let lang = Lang::of(ctx);
    let Some(body) = find_class_body(lang, class) else {
        return;
    };
    for child in members(body, lang, false) {
        if lang == Lang::Objc && child.kind() == "implementation_definition" {
            let mut pending = vec![child];
            while let Some(cur) = pending.pop() {
                for inner in members(cur, lang, false) {
                    if kind_in(inner, ctx.spec.function_node_types) {
                        if let Some(nm) = resolve_method_name(lang, inner) {
                            push_method_def(ctx, inner, class_qn, nm);
                        }
                    } else if pending.len() < MEMBER_COND_DEPTH && inner.kind() == "implementation_definition" {
                        pending.push(inner);
                    }
                }
            }
            continue;
        }
        if !kind_in(child, ctx.spec.function_node_types) {
            continue;
        }
        if let Some(nm) = resolve_method_name(lang, child) {
            push_method_def(ctx, child, class_qn, nm);
        }
    }
}

// ---- fields (extract_defs.c:10746-11425) ----

/// `c_member_declarator_name` (extract_defs.c:10777): the name of one data
/// member declarator; `None` for a member function declaration.
fn member_declarator_name(decl: Node) -> Option<Node> {
    let mut d = Some(decl);
    let mut need_pointer = false;
    for _ in 0..FIELD_DECL_DEPTH {
        let n = d?;
        let kind = n.kind();
        if matches!(kind, "field_identifier" | "identifier") {
            return (!need_pointer).then_some(n);
        }
        let mut inner = n.child_by_field_name("declarator");
        let mut first_child = false;
        if kind == "function_declarator" {
            if inner.is_none_or(|i| i.kind() != "parenthesized_declarator") {
                return None;
            }
            need_pointer = true;
        } else if kind.contains("pointer_declarator") || kind == "reference_declarator" {
            need_pointer = false;
        } else if kind == "attributed_declarator" {
            first_child = true;
        } else if kind != "array_declarator" && kind != "parenthesized_declarator" {
            return None;
        }
        if inner.is_none() {
            let named = n.named_child_count();
            inner = (0..named)
                .filter_map(|k| n.named_child(if first_child { k } else { named - 1 - k }))
                .find(|cand| cand.kind() != "comment");
        }
        d = inner;
    }
    None
}

/// `c_member_type_text` (extract_defs.c:10829): the rendered prefix, then the
/// declarator with the member name cut out, whitespace runs collapsed.
fn member_type_text(ctx: &ExtractCtx, field: Node, ty: Node, decl: Node, name: Node) -> String {
    let (prefix, _, rest) = c_rt_render(ctx, field, ty, decl);
    let (rs, re) = rest.map_or((0, 0), |r| (r.start_byte(), r.end_byte()));
    let (cs, ce) = (name.start_byte(), name.end_byte());
    let mut out = prefix.clone().into_bytes();
    let mut pending_space = out.last().is_some_and(|b| *b != b'*' && *b != b'&');
    let mut wrote_rest = false;
    for i in rs..re {
        if i >= cs && i < ce {
            continue;
        }
        let b = ctx.src[i];
        if b == b'|' {
            out.truncate(prefix.len());
            break;
        }
        if matches!(b, b' ' | b'\n' | b'\r' | b'\t') {
            pending_space = pending_space || wrote_rest;
            continue;
        }
        if pending_space {
            out.push(b' ');
            pending_space = false;
        }
        out.push(b);
        wrote_rest = true;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `c_macro_typed_member_name` (extract_defs.c:10890): `ql_head(T) name;`.
fn macro_typed_member_name(decl: Node) -> Option<Node> {
    if decl.kind() != "parenthesized_declarator" {
        return None;
    }
    let err = decl
        .next_sibling()
        .filter(|e| e.kind() == "ERROR" && e.named_child_count() == 1)?;
    err.named_child(0)
        .filter(|n| matches!(n.kind(), "identifier" | "field_identifier"))
}

/// `extract_class_fields` (extract_defs.c:11040), B1 path: each data-member
/// declarator of a C-family `field_declaration` is a `Field`
/// (`extract_c_member_fields`, 10914). No other B1 field node reaches a def
/// upstream (ObjC `property_declaration` has no `type` field; a D body is
/// never found).
fn extract_class_fields(ctx: &mut ExtractCtx, class: Node, class_qn: &str) {
    let lang = Lang::of(ctx);
    if ctx.spec.field_node_types.is_empty() || !lang.declarator() {
        return;
    }
    let Some(body) = find_class_body(lang, class) else {
        return;
    };
    for child in members(body, lang, true) {
        if !kind_in(child, ctx.spec.field_node_types) || child.kind() != "field_declaration" {
            continue;
        }
        let Some(ty) = child.child_by_field_name("type") else {
            continue;
        };
        if child.child_by_field_name("declarator").is_none() {
            continue;
        }
        let mut c = child.walk();
        let decls: Vec<Node> = child.children_by_field_name("declarator", &mut c).collect();
        for decl in decls {
            let (name, type_text) = if let Some(m) = macro_typed_member_name(decl) {
                let t = String::from_utf8_lossy(&ctx.src[ty.start_byte()..decl.end_byte().max(ty.start_byte())])
                    .into_owned();
                (text(ctx, m), t)
            } else {
                let Some(nn) = member_declarator_name(decl) else {
                    continue;
                };
                (text(ctx, nn), member_type_text(ctx, child, ty, decl, nn))
            };
            if name.is_empty() || type_text.is_empty() {
                continue;
            }
            let mut def = new_def(ctx, child, "Field", &name, format!("{class_qn}.{name}"));
            def.parent = Some(class_qn.to_owned());
            def.return_type = Some(type_text);
            ctx.facts.defs.push(def);
        }
    }
}

/// `fence_fields_named_like_methods` (extract_defs.c:11387): a field that
/// shares the QN of a method of the same body is `<qn>#field`.
fn fence_fields_named_like_methods(ctx: &mut ExtractCtx, methods_from: usize, fields_from: usize) {
    let defs = &mut ctx.facts.defs;
    let methods: std::collections::BTreeSet<String> = defs[methods_from..fields_from]
        .iter()
        .filter(|d| d.label == "Method")
        .map(|d| d.qn.clone())
        .collect();
    if methods.is_empty() {
        return;
    }
    for d in &mut defs[fields_from..] {
        if d.label == "Field" && methods.contains(&d.qn) {
            d.qn.push_str("#field");
        }
    }
}

/// `extract_class_variables` (extract_defs.c:11426): a variable member that
/// is not already a Field of the class. The QN stays module-level; the parent
/// is the class (`var_parent_class`).
fn extract_class_variables(ctx: &mut ExtractCtx, class: Node, class_qn: &str, fields_from: usize) {
    let lang = Lang::of(ctx);
    if ctx.spec.variable_node_types.is_empty() {
        return;
    }
    let Some(body) = find_class_body(lang, class) else {
        return;
    };
    let fields_to = ctx.facts.defs.len();
    let mut fi = fields_from;
    for child in members(body, lang, true) {
        if !kind_in(child, ctx.spec.variable_node_types) {
            continue;
        }
        let line = u32::try_from(child.start_position().row + 1).unwrap_or(u32::MAX);
        while fi < fields_to && (ctx.facts.defs[fi].label != "Field" || ctx.facts.defs[fi].start_line < line) {
            fi += 1;
        }
        if fi < fields_to && ctx.facts.defs[fi].start_line == line && kind_in(child, ctx.spec.field_node_types) {
            continue;
        }
        let from = ctx.facts.defs.len();
        extract_var_names(ctx, lang, child);
        for d in &mut ctx.facts.defs[from..] {
            d.parent = Some(class_qn.to_owned());
        }
    }
}

// ---- variables (extract_defs.c:9275, 10269) ----

/// `extract_c_declarator_name` (extract_defs.c:9275).
fn c_declarator_var_name(ctx: &ExtractCtx, decl: Node) -> Option<String> {
    let mut d = decl.child_by_field_name("declarator")?;
    if d.kind() == "init_declarator" {
        d = d.child_by_field_name("declarator")?;
    }
    while matches!(d.kind(), "pointer_declarator" | "reference_declarator") {
        d = d.child_by_field_name("declarator")?;
    }
    (d.kind() == "identifier").then(|| text(ctx, d))
}

/// `push_var_def_qn_doc` (extract_defs.c:9234).
fn push_var(ctx: &mut ExtractCtx, name: &str, node: Node) {
    crate::defs::push_var_def(ctx, name, node);
}

/// `extract_var_names` (extract_defs.c:10269): the C declarator for C, C++,
/// and ObjC; the default fallback (name field, C declarator, first
/// identifier) for CUDA, ISPC, and D.
fn extract_var_names(ctx: &mut ExtractCtx, lang: Lang, node: Node) {
    if lang.c_vars() {
        if let Some(n) = c_declarator_var_name(ctx, node) {
            push_var(ctx, &n, node);
        }
        return;
    }
    if let Some(n) = node.child_by_field_name("name") {
        let t = text(ctx, n);
        push_var(ctx, &t, node);
        return;
    }
    if let Some(n) = c_declarator_var_name(ctx, node) {
        push_var(ctx, &n, node);
        return;
    }
    let mut c = node.walk();
    let first = node.named_children(&mut c).find(|k| k.kind() == "identifier");
    if let Some(id) = first {
        let t = text(ctx, id);
        push_var(ctx, &t, node);
    }
}

/// `vars` hook: module-level variables of C, C++, and ObjC
/// (`extract_variables`, 10635). CUDA, ISPC, and D have no module parent kind
/// (`get_module_parents`, helpers.c:1562), so upstream mints none for them.
pub(crate) fn module_vars(ctx: &mut ExtractCtx, node: Node) {
    let lang = Lang::of(ctx);
    if lang.c_vars() {
        extract_var_names(ctx, lang, node);
    }
}

// ---- ERROR-head recovery (extract_defs.c:11611-11800) ----

fn directive_is(rest: &[u8], w: &str) -> bool {
    let w = w.as_bytes();
    rest.len() >= w.len() && &rest[..w.len()] == w && (rest.len() == w.len() || !rest[w.len()].is_ascii_alphabetic())
}

/// `c_matching_brace_line` (extract_defs.c:11618): the 1-based line of the
/// `}` that closes the `{` at `open`, counting only the first branch of every
/// `#if` group; 0 when it does not close before `limit`.
fn matching_brace_line(src: &[u8], open: usize, limit: usize, open_row: usize) -> u32 {
    const PP_DEPTH: usize = 64;
    let mut branch = [0u8; PP_DEPTH];
    let mut keep = [0u8; PP_DEPTH];
    let mut pp = 0usize;
    let mut depth = 0i64;
    let mut row = open_row;
    let mut line_start = false;
    let mut i = open;
    while i < limit {
        let c = src[i];
        if c == b'\n' {
            row += 1;
            line_start = true;
            i += 1;
            continue;
        }
        if line_start && (c == b' ' || c == b'\t') {
            i += 1;
            continue;
        }
        if line_start && c == b'#' {
            let mut p = i + 1;
            while p < limit && (src[p] == b' ' || src[p] == b'\t') {
                p += 1;
            }
            let rest = &src[p..limit];
            if directive_is(rest, "if") || directive_is(rest, "ifdef") || directive_is(rest, "ifndef") {
                if pp >= PP_DEPTH {
                    return 0;
                }
                let mut q = p + 2;
                while q < limit && src[q].is_ascii_alphabetic() {
                    q += 1;
                }
                while q < limit && (src[q] == b' ' || src[q] == b'\t') {
                    q += 1;
                }
                let zero = directive_is(rest, "if")
                    && q < limit
                    && src[q] == b'0'
                    && (q + 1 >= limit || !src[q + 1].is_ascii_alphanumeric());
                branch[pp] = 0;
                keep[pp] = u8::from(zero);
                pp += 1;
            } else if directive_is(rest, "elif")
                || directive_is(rest, "else")
                || directive_is(rest, "elifdef")
                || directive_is(rest, "elifndef")
            {
                if pp > 0 {
                    branch[pp - 1] = branch[pp - 1].saturating_add(1);
                } else {
                    branch[0] = 1;
                    keep[0] = 0;
                    pp = 1;
                }
            } else if directive_is(rest, "endif") && pp > 0 {
                pp -= 1;
            }
            // Skip the directive's logical line, continuations included.
            loop {
                while i + 1 < limit && src[i + 1] != b'\n' {
                    i += 1;
                }
                if i + 1 < limit && src[i] == b'\\' {
                    i += 1;
                    row += 1;
                    continue;
                }
                break;
            }
            i += 1;
            continue;
        }
        line_start = false;
        if (0..pp).any(|k| branch[k] != keep[k]) {
            i += 1;
            continue;
        }
        if c == b'/' && i + 1 < limit && src[i + 1] == b'*' {
            i += 2;
            while i + 1 < limit && !(src[i] == b'*' && src[i + 1] == b'/') {
                row += usize::from(src[i] == b'\n');
                i += 1;
            }
            i += 2;
            continue;
        }
        if c == b'/' && i + 1 < limit && src[i + 1] == b'/' {
            while i + 1 < limit && src[i + 1] != b'\n' {
                i += 1;
            }
            i += 1;
            continue;
        }
        if c == b'"' || c == b'\'' {
            i += 1;
            while i < limit && src[i] != c && src[i] != b'\n' {
                if src[i] == b'\\' && i + 1 < limit {
                    i += 1;
                    row += usize::from(src[i] == b'\n');
                }
                i += 1;
            }
            if i < limit && src[i] == b'\n' {
                // Unterminated literal: let the loop count the newline.
                continue;
            }
            i += 1;
            continue;
        }
        if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            depth -= 1;
            if depth == 0 {
                return u32::try_from(row + 1).unwrap_or(0);
            }
        }
        i += 1;
    }
    0
}

/// `recover_c_error_tag_heads` (extract_defs.c:11735): `struct|union|class|enum
/// NAME {` left as loose ERROR tokens is a definition of NAME, spanning to its
/// matching brace.
fn recover_c_error_tag_heads(ctx: &mut ExtractCtx, err: Node) {
    let mut c = err.walk();
    let kids: Vec<Node> = err.children(&mut c).collect();
    let mut unclosed = false;
    for w in kids.windows(3) {
        let (kw, name_node, brace) = (w[0], w[1], w[2]);
        if kw.is_named() {
            continue;
        }
        let is_enum = kw.kind() == "enum";
        if !is_enum && !matches!(kw.kind(), "struct" | "union" | "class") {
            continue;
        }
        if name_node.kind() != "type_identifier" || brace.is_named() || brace.kind() != "{" {
            continue;
        }
        let name = text(ctx, name_node);
        if name.is_empty() {
            continue;
        }
        let end_line = if unclosed {
            0
        } else {
            matching_brace_line(ctx.src, brace.start_byte(), err.end_byte(), brace.start_position().row)
        };
        unclosed = end_line == 0;
        let qn = scoped(ctx, &ctx.enclosing_class_qn, &name);
        let mut def = new_def(ctx, kw, if is_enum { "Enum" } else { "Class" }, &name, qn);
        def.end_line = if end_line != 0 {
            end_line
        } else {
            u32::try_from(err.end_position().row + 1).unwrap_or(u32::MAX)
        };
        ctx.facts.defs.push(def);
    }
}

// ---- unified walk (extract_unified.c:935, 1137) ----

/// `compute_func_qn` (extract_unified.c:935), B1 branches: the ObjC method
/// selector (1009), the shared name resolver, and the C++ out-of-line class
/// (1103).
/// `LangHooks::func_qn`: the B1 rows always decide the call scope.
pub(crate) fn func_scope_qn(ctx: &ExtractCtx, walk: &Walk, node: Node) -> ControlFlow<Option<String>> {
    ControlFlow::Break(func_scope(ctx, walk, node))
}

/// `LangHooks::class_qn`: the B1 rows always decide the class scope.
pub(crate) fn class_scope_qn(ctx: &ExtractCtx, walk: &Walk, node: Node) -> ControlFlow<Option<String>> {
    ControlFlow::Break(class_scope(ctx, walk, node))
}

fn func_scope(ctx: &ExtractCtx, walk: &Walk, node: Node) -> Option<String> {
    let lang = Lang::of(ctx);
    if lang == Lang::Objc
        && node.kind() == "method_definition"
        && let Some(id) = find_child_by_kind(node, "identifier")
    {
        let m = text(ctx, id);
        if !m.is_empty() {
            return Some(scoped(ctx, &walk.enclosing_class_qn, &m));
        }
    }
    let name_node = resolve_func_name(lang, node)?;
    let name = func_name_text(ctx, lang, name_node)?;
    if name.is_empty() {
        return None;
    }
    if lang.cpp()
        && node.kind() == "function_definition"
        && let Some(scope) = out_of_line_parent_class(ctx, node)
    {
        return Some(format!("{}.{name}", fqn_compute(ctx.qn, ctx.path, Some(&scope))));
    }
    Some(scoped(ctx, &walk.enclosing_class_qn, &name))
}

/// `compute_class_qn` (extract_unified.c:1137), B1 branches: the `name`
/// field and the ObjC `identifier` child (1157).
fn class_scope(ctx: &ExtractCtx, walk: &Walk, node: Node) -> Option<String> {
    let name_node = node.child_by_field_name("name").or_else(|| {
        (Lang::of(ctx) == Lang::Objc)
            .then(|| find_child_by_kind(node, "identifier"))
            .flatten()
    })?;
    let name = text(ctx, name_node);
    (!name.is_empty()).then(|| scoped(ctx, &walk.enclosing_class_qn, &name))
}

// ---- imports (extract_imports.c) ----

/// `parse_c_imports` (extract_imports.c:1443) with `parse_c_imports_in`
/// (1408): includes at file level and inside preprocessor branches and
/// `extern "C"` blocks.
pub(crate) fn c_imports(ctx: &mut ExtractCtx) {
    fn walk(ctx: &mut ExtractCtx, parent: Node, depth: usize) {
        let mut c = parent.walk();
        let kids: Vec<Node> = parent.children(&mut c).collect();
        for node in kids {
            let kind = node.kind();
            if kind != "preproc_include" && kind != "preproc_import" {
                // `is_c_include_container` (1397).
                if depth < INCLUDE_NEST
                    && matches!(
                        kind,
                        "preproc_if"
                            | "preproc_ifdef"
                            | "preproc_else"
                            | "preproc_elif"
                            | "preproc_elifdef"
                            | "linkage_specification"
                            | "declaration_list"
                    )
                {
                    walk(ctx, node, depth + 1);
                }
                continue;
            }
            // `find_include_path_node` (1370).
            let path_node = node.child_by_field_name("path").or_else(|| {
                let mut c2 = node.walk();
                node.children(&mut c2)
                    .find(|k| matches!(k.kind(), "string_literal" | "system_lib_string"))
            });
            let Some(path_node) = path_node else { continue };
            let raw = text(ctx, path_node);
            let mut path = strip_quotes(&raw);
            // `strip_angle_brackets` (1385).
            if path.len() > 1 && path.starts_with('<') && path.ends_with('>') {
                path = &path[1..path.len() - 1];
            }
            if !path.is_empty() {
                let p = path.to_owned();
                push_import(ctx, p);
            }
        }
    }
    let root = ctx.root;
    walk(ctx, root, 0);
}

/// `parse_dlang_imports` (extract_imports.c:3392): the first `module_fqn` of
/// each `import_declaration`.
pub(crate) fn dlang_imports(ctx: &mut ExtractCtx) {
    let mut stack = vec![ctx.root];
    while let Some(node) = stack.pop() {
        if node.kind() == "import_declaration" {
            if let Some(fqn) = find_first_descendant_of(node, "module_fqn") {
                let m = text(ctx, fqn);
                if !m.is_empty() {
                    push_import(ctx, m);
                }
            }
            continue;
        }
        let mut c = node.walk();
        let kids: Vec<Node> = node.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
}

// ---- calls and usages ----

/// `extract_objc_callee` (extract_calls.c:543): the selector of a message.
pub(crate) fn objc_callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "message_expression" {
        return None;
    }
    node.child_by_field_name("selector").map(|s| text(ctx, s))
}

/// The `name` of a `qualified_identifier`: the last named child of the
/// field, so `T::template cb` gives `cb`, not the anonymous keyword.
fn qualified_name(q: Node) -> Option<Node> {
    let mut c = q.walk();
    q.children_by_field_name("name", &mut c).filter(|n| n.is_named()).last()
}

/// The innermost `name` of a `qualified_identifier` chain. A path nests to
/// the right: `ns::Base::m` gives `m`, `::f` gives `f`. A `dependent_name`
/// (`T::template get<0>`) is unwrapped to the name it holds.
fn innermost_name(mut n: Node) -> Option<Node> {
    loop {
        n = match n.kind() {
            "qualified_identifier" => qualified_name(n)?,
            "dependent_name" => n.named_child(0)?,
            _ => return Some(n),
        };
    }
}

/// Callee of a path call (`cpp-qualified-calls-and-bases`, design D1): the
/// innermost `name` of a `qualified_identifier` function, without template
/// arguments (`ns::f`, `ns::Base::m`, `Box<int>::make`,
/// `std::make_unique<Mem>` give `f`, `m`, `make`, `make_unique`). Every
/// other function node takes the generic path.
pub(crate) fn callee_first(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "call_expression" {
        return None;
    }
    let f = node.child_by_field_name("function")?;
    if f.kind() != "qualified_identifier" {
        return None;
    }
    let n = innermost_name(f)?;
    match n.kind() {
        "identifier" | "operator_name" | "destructor_name" => Some(text(ctx, n)),
        "template_function" | "template_type" => n.child_by_field_name("name").map(|m| text(ctx, m)),
        _ => None,
    }
}

/// The text of a `qualified_identifier` that is a path of names (`ns::obj`,
/// `::g`), built from its names (no white space, no comments); `None` when a
/// scope is no `namespace_identifier` (a template type). A loop: a path has
/// no depth bound.
fn path_text(ctx: &ExtractCtx, mut q: Node) -> Option<String> {
    let mut out = String::new();
    loop {
        match q.child_by_field_name("scope") {
            None => {}
            Some(s) if s.kind() == "namespace_identifier" => out.push_str(&text(ctx, s)),
            Some(_) => return None,
        }
        out.push_str("::");
        let n = qualified_name(q)?;
        match n.kind() {
            "identifier" => {
                out.push_str(&text(ctx, n));
                return Some(out);
            }
            "qualified_identifier" => q = n,
            _ => return None,
        }
    }
}

/// The C, C++, and CUDA member call (`callee-name-chains` D2, D3): a
/// `field_expression` with `.` or `->` joins with `.` (`p->bump` is
/// `p.bump`, `s->ops->read` is `s.ops.read`). A chain ends in an
/// `identifier`, `this`, or a path of names (`ns::obj.m`). The member drops
/// its template arguments and its path (`a.b<int>` is `a.b`,
/// `obj.template get<int>` is `obj.get`, `a.B::c` is `a.c`). A destructor,
/// an operator, or any other member gives the empty name, so the call
/// records no callee (`p->~W()`, `obj.operator()()`). Any other receiver
/// gives the member name (`f().g()` is `g`).
pub(crate) static CHAIN: ChainSpec = ChainSpec {
    access: |call| {
        let f = call
            .child_by_field_name("function")
            .filter(|f| call.kind() == "call_expression" && f.kind() == "field_expression")?;
        Some((f, f.child_by_field_name("argument")))
    },
    link: |n| {
        (n.kind() == "field_expression")
            .then(|| n.child_by_field_name("argument"))
            .flatten()
    },
    member: |ctx, n| {
        let name = n
            .child_by_field_name("field")
            .and_then(innermost_name)
            .and_then(|m| match m.kind() {
                "field_identifier" | "identifier" => Some(m),
                "template_method" | "template_function" => m.child_by_field_name("name"),
                _ => None,
            });
        Some(name.map_or_else(String::new, |m| text(ctx, m)))
    },
    terminal: |ctx, n| match n.kind() {
        "identifier" | "this" => Some(text(ctx, n)),
        "qualified_identifier" => path_text(ctx, n),
        _ => None,
    },
};

/// `call_reference_candidate_site` (extract_usages.c:1610), the C, C++, and
/// CUDA case: a bare identifier passed directly as an argument. With the
/// deviation of `cpp-qualified-calls-and-bases` (design D2): the innermost
/// `name` of a direct-argument `qualified_identifier` is a site too
/// (`apply(ns::f)` records `f`); the `scope` parts are no sites.
pub(crate) fn usage_site<'t>(node: Node<'t>, ancestors: &[Node<'t>]) -> bool {
    if node.kind() != "identifier" {
        return false;
    }
    let (mut inner, mut rest) = (node, ancestors);
    while let Some((q, up)) = rest.split_last()
        && q.kind() == "qualified_identifier"
        && qualified_name(*q) == Some(inner)
    {
        (inner, rest) = (*q, up);
    }
    crate::usages::is_direct_argument_value(inner, rest) || crate::usages::paren_wrapped_direct_argument(inner, rest)
}

// ---- first-branch projection rescue (cbm.c:3022-3300) ----

/// `defs_done` hook: `drop_c_typedefs_shadowed_by_tags` (extract_defs.c:8432).
/// The projection rescue runs after the whole extraction (`post_extract`).
pub(crate) fn defs_done(ctx: &mut ExtractCtx, first: usize) {
    drop_shadowed_typedefs(ctx, first);
}

/// `CBM_PROJ_MAX_DEPTH` (cbm.c:3036).
const PROJ_DEPTH: usize = 64;
/// `CBM_PROJ_MIN_ERROR_LINES` (cbm.c:3213).
const PROJ_MIN_ERROR_LINES: usize = 20;

fn is_blank(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

/// `cbm_proj_directive` (cbm.c:3044): the directive name after `#`, as a
/// range of `line`.
fn proj_directive(line: &[u8]) -> Option<(usize, usize)> {
    let mut p = line.iter().position(|b| !is_blank(*b))?;
    if line[p] != b'#' {
        return None;
    }
    p += 1;
    while p < line.len() && is_blank(line[p]) {
        p += 1;
    }
    let n = line[p..].iter().take_while(|b| b.is_ascii_alphabetic()).count();
    (n > 0).then_some((p, n))
}

/// `cbm_proj_if_zero` (cbm.c:3067): `#if 0`.
fn proj_if_zero(after: &[u8]) -> bool {
    let mut p = after.iter().take_while(|b| is_blank(**b)).count();
    if p >= after.len() || after[p] != b'0' {
        return false;
    }
    p += 1;
    while p < after.len() && matches!(after[p], b' ' | b'\t' | b'\r') {
        p += 1;
    }
    p >= after.len() || (p + 1 < after.len() && after[p] == b'/' && matches!(after[p + 1], b'/' | b'*'))
}

/// `cbm_proj_scan_comments` (cbm.c:3085): block-comment state after a line.
fn proj_scan_comments(line: &[u8], mut in_comment: bool) -> bool {
    let mut p = 0;
    while p < line.len() {
        if in_comment {
            if p + 1 < line.len() && line[p] == b'*' && line[p + 1] == b'/' {
                in_comment = false;
                p += 2;
            } else {
                p += 1;
            }
            continue;
        }
        let c = line[p];
        if c == b'"' || c == b'\'' {
            p += 1;
            while p < line.len() && line[p] != c {
                p += if line[p] == b'\\' && p + 1 < line.len() { 2 } else { 1 };
            }
            p += 1;
            continue;
        }
        if p + 1 < line.len() && c == b'/' && line[p + 1] == b'/' {
            return false;
        }
        if p + 1 < line.len() && c == b'/' && line[p + 1] == b'*' {
            in_comment = true;
            p += 2;
            continue;
        }
        p += 1;
    }
    in_comment
}

fn ends_with_continuation(line: &[u8]) -> bool {
    let end = line.len()
        - line
            .iter()
            .rev()
            .take_while(|b| matches!(b, b'\r' | b' ' | b'\t'))
            .count();
    end > 0 && line[end - 1] == b'\\'
}

/// `cbm_first_branch_projection` (cbm.c:3127): every conditional group keeps
/// its first branch (the `#else` of `#if 0`); directive lines and dropped
/// branches become spaces, newlines kept. `None` when the source has no group
/// or nests deeper than 64.
fn first_branch_projection(src: &[u8]) -> Option<Vec<u8>> {
    let mut out = src.to_vec();
    let mut frames: Vec<(u8, u8)> = Vec::new();
    let (mut any_group, mut in_comment, mut continuation) = (false, false, false);
    let len = out.len();
    let mut line = 0;
    while line < len {
        let eol = out[line..].iter().position(|b| *b == b'\n').map_or(len, |p| line + p);
        let active = frames.iter().all(|(branch, keep)| branch == keep);
        let mut blank = !active || continuation;
        let was_continuation = continuation;
        continuation = false;
        let mut conditional = false;
        if !in_comment
            && !was_continuation
            && let Some((ns, nl)) = proj_directive(&out[line..eol])
        {
            let name = &out[line + ns..line + ns + nl];
            match name {
                b"if" | b"ifdef" | b"ifndef" => {
                    if frames.len() >= PROJ_DEPTH {
                        return None;
                    }
                    let zero = name == b"if" && proj_if_zero(&out[line + ns + nl..eol]);
                    frames.push((0, u8::from(zero)));
                    conditional = true;
                    any_group = true;
                }
                b"elif" | b"elifdef" | b"elifndef" | b"else" => {
                    if let Some(f) = frames.last_mut() {
                        f.0 = f.0.saturating_add(1);
                    }
                    conditional = true;
                }
                b"endif" => {
                    frames.pop();
                    conditional = true;
                }
                _ => {}
            }
        }
        if conditional || was_continuation {
            continuation = ends_with_continuation(&out[line..eol]);
        }
        blank |= conditional;
        in_comment = proj_scan_comments(&out[line..eol], in_comment);
        if blank {
            for b in &mut out[line..eol] {
                *b = b' ';
            }
        }
        line = eol + 1;
    }
    any_group.then_some(out)
}

/// `cbm_collect_error_regions` (cbm.c:1634): the top-most error ranges.
fn error_regions(root: Node, src: &[u8]) -> Vec<(usize, usize)> {
    crate::coverage::collect_error_regions(root, src)
        .ranges
        .into_iter()
        .map(|(s, e)| (s as usize, e as usize))
        .collect()
}

/// The 1-based line `line` of `src`, without its newline.
fn line_bytes(src: &[u8], line: usize) -> Option<&[u8]> {
    src.split(|b| *b == b'\n').nth(line.checked_sub(1)?)
}

/// `cbm_line_contains` (cbm.c:1924).
fn line_contains(src: &[u8], line: usize, name: &str) -> bool {
    let n = name.as_bytes();
    !n.is_empty() && line_bytes(src, line).is_some_and(|l| l.windows(n.len()).any(|w| w == n))
}

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// `cbm_span_contains_callable_def` (cbm.c:1958): `name ( ... ) ... {` in the
/// span, the name not preceded by an operator or a separator.
fn span_contains_callable_def(src: &[u8], start_line: usize, end_line: usize, name: &str) -> bool {
    let n = name.as_bytes();
    if n.is_empty() || start_line == 0 || end_line < start_line {
        return false;
    }
    let mut starts = std::iter::once(0).chain(src.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i + 1));
    let Some(span_start) = starts.nth(start_line - 1).filter(|s| *s <= src.len()) else {
        return false;
    };
    let span_end = starts.nth(end_line - start_line).unwrap_or(src.len()).min(src.len());
    let mut pos = span_start;
    while pos + n.len() <= span_end {
        let hit = &src[pos..pos + n.len()] == n
            && !(pos > 0 && is_ident(src[pos - 1]))
            && !(pos + n.len() < src.len() && is_ident(src[pos + n.len()]));
        if hit && callable_after(src, span_start, span_end, pos, n.len()) {
            return true;
        }
        pos += 1;
    }
    false
}

fn callable_after(src: &[u8], span_start: usize, span_end: usize, pos: usize, nlen: usize) -> bool {
    let mut before = pos;
    while before > span_start && src[before - 1].is_ascii_whitespace() {
        before -= 1;
    }
    if before > span_start && b"(,=!?[.".contains(&src[before - 1]) {
        return false;
    }
    let mut open = pos + nlen;
    while open < span_end && src[open].is_ascii_whitespace() {
        open += 1;
    }
    if open >= span_end || src[open] != b'(' {
        return false;
    }
    let mut depth = 0i32;
    let mut close = None;
    for (i, b) in src.iter().enumerate().take(span_end).skip(open) {
        if *b == b'(' {
            depth += 1;
        } else if *b == b')' {
            depth -= 1;
            if depth == 0 {
                close = Some(i);
                break;
            }
        }
    }
    let Some(close) = close else { return false };
    for b in &src[close + 1..span_end] {
        match b {
            b'{' => return true,
            b';' => return false,
            _ => {}
        }
    }
    false
}

/// `cbm_rescue_defs_from_projection` (cbm.c:3219): when the raw parse lost
/// structure wholesale (the root is an ERROR, or one top-most error region
/// spans 20 lines or more), parse the first-branch projection and adopt each
/// Function or Method def that the raw pass lacks, that overlaps a raw error
/// region, whose name is on its first raw line, and whose span has definition
/// syntax. It runs after the whole extraction and the second pass, as
/// upstream does.
fn rescue_from_projection(ctx: &mut ExtractCtx) {
    let root = ctx.root;
    if !root.has_error() {
        return;
    }
    let regions = if root.kind() == "ERROR" {
        vec![(1, root.end_position().row + 1)]
    } else {
        let r = error_regions(root, ctx.src);
        if !r.iter().any(|(s, e)| *e >= s + PROJ_MIN_ERROR_LINES) {
            return;
        }
        r
    };
    let Some(projected) = first_branch_projection(ctx.src) else {
        return;
    };
    let Some(grammar) = ctx.spec.grammar else {
        return;
    };
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&grammar()).is_err() {
        return;
    }
    let Some(tree) = crate::parse_source(&mut parser, &projected) else {
        return;
    };
    let facts = crate::facts::FileFacts {
        path: ctx.path.to_owned(),
        module_qn: ctx.facts.module_qn.clone(),
        ..Default::default()
    };
    let mut inner = ExtractCtx::new(&projected, ctx.path, ctx.qn, ctx.spec, tree.root_node(), facts);
    crate::defs::extract_definitions(&mut inner);
    let mut held: std::collections::BTreeSet<String> = ctx.facts.defs.iter().map(|d| d.qn.clone()).collect();
    // The first def is the projected walk's Module.
    for d in inner.facts.defs.into_iter().skip(1) {
        let (s, e) = (d.start_line as usize, d.end_line as usize);
        let adopt = (d.label == "Function" || d.label == "Method")
            && !d.name.is_empty()
            && !held.contains(&d.qn)
            && regions.iter().any(|(rs, re)| s <= *re && e >= *rs)
            && line_contains(ctx.src, s, &d.name)
            && span_contains_callable_def(ctx.src, s, e, &d.name);
        if adopt {
            held.insert(d.qn.clone());
            ctx.facts.defs.push(d);
        }
    }
}
