//! Port of upstream `internal/cbm/extract_defs.c` (codebase-memory-mcp @
//! d4980ad7570b, MIT): the definitions walk, function/class/method/variable
//! extraction, bases and decorators. Language-specific branches sit in
//! `LangHooks` (`python.rs`); the generic paths are here.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::facts::{Def, Impl};
use crate::helpers::node_text;
use crate::spec::{ClassNameSite, Flow, LangSpec, kind_in};

/// `wd_stack_t` (extract_defs.c:11499): explicit stack of (node, enclosing QN).
/// It grows on demand; there is no frame ceiling.
pub struct DefWalk<'t> {
    stack: Vec<(Node<'t>, Option<String>)>,
}

impl<'t> DefWalk<'t> {
    /// `wd_push`.
    pub fn push(&mut self, node: Node<'t>, enclosing: Option<String>) {
        self.stack.push((node, enclosing));
    }

    /// `wd_push_children_reverse` (extract_defs.c:11592).
    pub fn push_children_reverse(&mut self, node: Node<'t>, enclosing: &Option<String>) {
        let mut c = node.walk();
        let kids: Vec<Node<'t>> = node.children(&mut c).collect();
        for k in kids.into_iter().rev() {
            self.push(k, enclosing.clone());
        }
    }
}

pub(crate) fn body_hash(node: Node, src: &[u8]) -> [u8; 16] {
    range_hash(src, node.start_byte()..node.end_byte())
}

/// The body hash of the bytes `range` of `src` (the form of `body_hash`).
pub(crate) fn range_hash(src: &[u8], range: std::ops::Range<usize>) -> [u8; 16] {
    let mut out = [0u8; 16];
    out.copy_from_slice(&blake3::hash(&src[range]).as_bytes()[..16]);
    out
}

/// The bytes of the 1-based inclusive line span `span` of `src`, with their
/// line ends (`add-rationale-and-section-nodes` D2, D3, D6). Lines split at
/// `\n`; the text after the last `\n` is the last line, empty when `src`
/// ends in `\n`. `None` for a span that starts at 0, ends before it starts,
/// or ends past the last line. The one owner of the span-to-lines rule: the
/// Section and Note hashes here, and `get_text` and `embed_text` in giraph.
pub fn span_lines(src: &[u8], span: [u32; 2]) -> Option<&[u8]> {
    let [first, last] = span;
    if first == 0 || last < first {
        return None;
    }
    let ends: Vec<usize> = src
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .map(|(i, _)| i)
        .collect();
    if last as usize > ends.len() + 1 {
        return None;
    }
    let start = if first == 1 { 0 } else { ends[first as usize - 2] + 1 };
    let end = ends.get(last as usize - 1).map_or(src.len(), |i| i + 1);
    Some(&src[start..end])
}

/// The body hash of the lines `first..=last` of `src` (a Section or a Note).
/// The callers pass spans inside `src`.
pub(crate) fn lines_hash(src: &[u8], first: u32, last: u32) -> [u8; 16] {
    let b = span_lines(src, [first, last]).unwrap_or_default();
    range_hash(b, 0..b.len())
}

/// The last line of `src`, 1-based: a final line end opens no line.
pub(crate) fn last_line(src: &[u8]) -> u32 {
    let ends = src.iter().filter(|b| **b == b'\n').count();
    let open = src.last().is_some_and(|b| *b != b'\n');
    u32::try_from(ends + usize::from(open)).unwrap_or(u32::MAX).max(1)
}

pub(crate) fn line(row: usize) -> u32 {
    // TS_LINE_OFFSET (extract_defs.c:208): rows are 0-based, lines 1-based.
    u32::try_from(row + 1).expect("line number exceeds u32")
}

pub(crate) fn new_def(ctx: &ExtractCtx, node: Node, label: &str, name: &str, qn: String) -> Def {
    Def {
        label: label.to_owned(),
        name: name.to_owned(),
        qn,
        start_line: line(node.start_position().row),
        end_line: line(node.end_position().row),
        signature: String::new(),
        parent: None,
        bases: Vec::new(),
        decorators: Vec::new(),
        return_type: None,
        type_refs: ctx.spec.hooks.type_refs.map_or_else(Vec::new, |h| h(ctx, node)),
        references: Vec::new(),
        exported: ctx.is_exported(name),
        body_hash: body_hash(node, ctx.src),
    }
}

/// `qn_safe_segment` (extract_defs.c:7140): each run of whitespace becomes one
/// `-`; a leading run is dropped. The def name stays as is.
pub(crate) fn qn_safe_segment(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut in_ws = false;
    for ch in name.chars() {
        if matches!(ch, ' ' | '\t' | '\n' | '\r') {
            if !in_ws && !out.is_empty() {
                out.push('-');
            }
            in_ws = true;
        } else {
            out.push(ch);
            in_ws = false;
        }
    }
    out
}

/// `push_simple_class_def_doc` (extract_defs.c:7357), without the docstring
/// (dropped, design D4): the def of a config node or an SQL relation. The QN
/// is the module QN plus the safe name (`cbm_fqn_compute`), never nested in
/// an enclosing scope; the def is always exported. An empty name pushes
/// nothing. Returns the QN of the pushed def.
pub(crate) fn push_simple_class_def(ctx: &mut ExtractCtx, node: Node, name: &str, label: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let qn = ctx.fqn(Some(&qn_safe_segment(name)));
    let mut def = new_def(ctx, node, label, name, qn.clone());
    def.exported = true;
    ctx.facts.defs.push(def);
    Some(qn)
}

/// `cbm_extract_definitions` (extract_defs.c:12790): the Module def first,
/// then the walk and module-level variables.
pub(crate) fn extract_definitions<'t>(ctx: &mut ExtractCtx<'t>) {
    let root = ctx.root;
    let mut m = new_def(ctx, root, "Module", ctx.path, ctx.facts.module_qn.clone());
    m.start_line = 1; // FIRST_LINE
    m.exported = true;
    ctx.facts.defs.push(m);
    extract_definitions_without_module(ctx);
}

/// `cbm_extract_definitions_without_module` (extract_defs.c:12678): the walk and
/// the module-level variables, with no Module def (an embedded block adds to
/// the Module def of its host file).
pub(crate) fn extract_definitions_without_module<'t>(ctx: &mut ExtractCtx<'t>) {
    let first = ctx.facts.defs.len();
    walk_defs(ctx);
    if let Some(h) = ctx.spec.hooks.defs_done {
        h(ctx, first);
    }
    extract_variables(ctx);
}

/// `walk_defs` (extract_defs.c:12480), generic part.
fn walk_defs<'t>(ctx: &mut ExtractCtx<'t>) {
    let spec = ctx.spec;
    let mut s: DefWalk<'t> = DefWalk { stack: Vec::new() };
    s.push(ctx.root, ctx.enclosing_class_qn.clone());
    while let Some((node, enclosing)) = s.stack.pop() {
        ctx.enclosing_class_qn = enclosing.clone();
        if let Some(hook) = spec.hooks.def
            && hook(ctx, &mut s, node) == Flow::Handled
        {
            continue;
        }
        if kind_in(node, spec.function_node_types) {
            extract_func_def(ctx, node);
            if !spec.hooks.descend_func {
                continue;
            }
        }
        // A namespace extends the enclosing scope and is not a class
        // (extract_defs.c:12638).
        if spec.hooks.namespace_kinds.contains(&node.kind()) {
            let new_enclosing = compute_class_qn(ctx, node, &enclosing).or(enclosing.clone());
            if let Some(hook) = spec.hooks.namespace_def {
                hook(ctx, node, &enclosing);
            }
            s.push_children_reverse(node, &new_enclosing);
            continue;
        }
        if kind_in(node, spec.class_node_types) {
            extract_class_def(ctx, node);
            let named = compute_class_qn(ctx, node, &enclosing);
            let new_enclosing = named.clone().or(enclosing.clone());
            push_class_body_children(ctx, node, &mut s, &new_enclosing);
            if let (Some(hook), Some(qn)) = (spec.hooks.class_body, named) {
                hook(ctx, &mut s, node, &qn);
            }
            continue;
        }
        s.push_children_reverse(node, &enclosing);
    }
}

/// The class name node: the `name` field, then the language fallbacks of the
/// row for this `site` (extract_defs.c:7863, 11885; extract_unified.c:1137).
pub(crate) fn class_name_of<'t>(spec: &LangSpec, node: Node<'t>, site: ClassNameSite) -> Option<Node<'t>> {
    node.child_by_field_name("name")
        .or_else(|| spec.hooks.class_name.and_then(|h| h(node, site)))
}

/// `func_name_node` (extract_defs.c:238) / `cbm_resolve_func_name`
/// (extract_defs.c:737), generic path: the `name` field, then
/// `resolve_toplevel_arrow_name` (extract_defs.c:680) for an arrow function.
pub(crate) fn func_name_node(node: Node) -> Option<Node> {
    node.child_by_field_name("name").or_else(|| arrow_name(node))
}

/// `cbm_resolve_func_name` (extract_defs.c:737): the row's name resolution
/// (`LangHooks::func_name`) or the generic name.
pub(crate) fn resolve_func_name<'t>(spec: &LangSpec, node: Node<'t>) -> Option<Node<'t>> {
    match spec.hooks.func_name {
        Some(h) => h(node),
        None => func_name_node(node),
    }
}

/// `resolve_method_name` (extract_defs.c:8613): the generic name, then the
/// language tail of the row (`LangHooks::method_name`).
fn resolve_method_name<'t>(spec: &LangSpec, node: Node<'t>) -> Option<Node<'t>> {
    func_name_node(node).or_else(|| spec.hooks.method_name.and_then(|h| h(node)))
}

/// `resolve_toplevel_arrow_name` (extract_defs.c:680): an arrow function is
/// named by its variable declarator, class field, or object-literal key.
fn arrow_name(node: Node) -> Option<Node> {
    if node.kind() != "arrow_function" {
        return None;
    }
    let parent = node.parent()?;
    match parent.kind() {
        "variable_declarator" | "public_field_definition" => parent.child_by_field_name("name"),
        "field_definition" => parent.child_by_field_name("property"),
        "pair" => parent.child_by_field_name("key"),
        _ => None,
    }
}

/// `extract_func_def` (extract_defs.c:6832). Returns the QN of the pushed def.
pub(crate) fn extract_func_def(ctx: &mut ExtractCtx, node: Node) -> Option<String> {
    let name_node = resolve_func_name(ctx.spec, node)?;
    let name = node_text(name_node, ctx.src);
    if name.is_empty() || name == "function" {
        return None;
    }
    // A def inside a scope (Python: the def a nested def sits in) is qualified
    // by that scope (extract_defs.c:6955).
    let qn = match &ctx.enclosing_class_qn {
        Some(enc) => format!("{enc}.{name}"),
        None => ctx.fqn(Some(&name)),
    };
    let mut def = new_def(ctx, node, "Function", &name, qn);
    if let Some(p) = find_function_params(ctx.spec, node) {
        def.signature = node_text(p, ctx.src);
    }
    def.return_type = return_type(ctx, node);
    def.decorators = extract_decorators(ctx, node);
    if let Some(h) = ctx.spec.hooks.func_def {
        h(ctx, node, &mut def);
    }
    // The QN after the hook (Go puts the receiver type in it, `node-key-collisions` D1).
    let qn = def.qn.clone();
    ctx.def_nodes.insert(node.start_byte(), qn.clone());
    ctx.facts.defs.push(def);
    Some(qn)
}

/// `find_function_params` (extract_defs.c:5491), generic path.
pub(crate) fn find_function_params<'t>(spec: &LangSpec, node: Node<'t>) -> Option<Node<'t>> {
    node.child_by_field_name("parameters")
        .or_else(|| spec.hooks.func_params.and_then(|h| h(node)))
}

/// Return type fields (extract_defs.c:6984, `rt_fields`).
pub(crate) fn return_type(ctx: &ExtractCtx, node: Node) -> Option<String> {
    ["result", "return_type", "type"]
        .iter()
        .find_map(|f| node.child_by_field_name(f))
        .map(|rt| node_text(rt, ctx.src))
}

/// `extract_decorators` (extract_defs.c:4026), prev-sibling path: nearest
/// decorator first; a named non-comment sibling ends the run.
pub(crate) fn extract_decorators(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let mut out = Vec::new();
    if ctx.spec.decorator_node_types.is_empty() {
        return out;
    }
    let mut prev = node.prev_sibling();
    while let Some(p) = prev {
        if kind_in(p, ctx.spec.decorator_node_types) {
            out.push(node_text(p, ctx.src));
        } else if p.is_named() && !p.kind().contains("comment") {
            break;
        }
        prev = p.prev_sibling();
    }
    let wrapper = ctx.spec.hooks.decorator_wrapper;
    if out.is_empty() && !wrapper.is_empty() {
        // Annotations nested in a wrapper child: `find_jvm_modifiers` (3955),
        // `collect_modifier_decorators` (4011). At most `MAX_ATTR_WRAPPERS` (16).
        let mut c = node.walk();
        for w in node.children(&mut c).filter(|k| k.kind() == wrapper).take(16) {
            let mut c2 = w.walk();
            out.extend(
                w.children(&mut c2)
                    .filter(|m| kind_in(*m, ctx.spec.decorator_node_types))
                    .map(|m| node_text(m, ctx.src)),
            );
        }
    }
    if out.is_empty() {
        // Direct-child decorators (`count_child_decorators`, extract_defs.c:3974).
        let mut c = node.walk();
        out.extend(
            node.children(&mut c)
                .filter(|k| kind_in(*k, ctx.spec.decorator_node_types))
                .map(|k| node_text(k, ctx.src)),
        );
    }
    out
}

/// `class_label_for_kind` (extract_defs.c:4861). `interface_specifier` is the
/// Slang `interface` (`slang-first-class` D2); no other row lists it.
pub(crate) fn class_label_for_kind(kind: &str) -> &'static str {
    match kind {
        "interface_declaration"
        | "interface_type"
        | "trait_item"
        | "trait_definition"
        | "protocol_declaration"
        | "interface_specifier" => "Interface",
        "enum_specifier" | "enum_declaration" | "enum_item" => "Enum",
        "type_alias_declaration" | "type_item" | "type_alias" | "type_definition" => "Type",
        _ => "Class",
    }
}

/// `extract_class_def` + `emit_class_def` (extract_defs.c:7853, 8157),
/// generic path: the `name` field.
fn extract_class_def<'t>(ctx: &mut ExtractCtx<'t>, node: Node<'t>) {
    if let Some(h) = ctx.spec.hooks.class_def
        && h(ctx, node) == Flow::Handled
    {
        return;
    }
    let Some(name_node) = class_name_of(ctx.spec, node, ClassNameSite::Def) else {
        return;
    };
    let name = node_text(name_node, ctx.src);
    if name.is_empty() {
        return;
    }
    let class_qn = match &ctx.enclosing_class_qn {
        Some(enc) => format!("{enc}.{name}"),
        None => ctx.fqn(Some(&name)),
    };
    let label = class_label_for_kind(node.kind());
    let label = ctx.spec.hooks.class_label.map_or(label, |h| h(ctx, node, label));
    let mut def = new_def(ctx, node, label, &name, class_qn.clone());
    def.bases = extract_base_classes(ctx, node);
    // `declared-implements-edges` D1: one `Impl` per declared name.
    if let Some(h) = ctx.spec.hooks.implements {
        for trait_name in h(ctx, node) {
            ctx.facts.impls.push(Impl {
                type_qn: class_qn.clone(),
                trait_name,
            });
        }
    }
    def.decorators = extract_decorators(ctx, node);
    let is_enum = def.label == "Enum";
    ctx.def_nodes.insert(node.start_byte(), def.qn.clone());
    ctx.facts.defs.push(def);
    if is_enum {
        extract_enum_members(ctx, node, &class_qn);
    }
    if let Some(h) = ctx.spec.hooks.members
        && h(ctx, node, &class_qn) == Flow::Handled
    {
        return;
    }
    let methods_from = ctx.facts.defs.len();
    extract_class_methods(ctx, node, &class_qn);
    let fields_from = ctx.facts.defs.len();
    extract_class_fields(ctx, node, &class_qn);
    fence_fields_named_like_methods(ctx, methods_from, fields_from);
    extract_class_variables(ctx, node, fields_from);
}

/// `resolve_field_name_node` (extract_defs.c:10958): the `declarator` field,
/// else the `name` field; a declarator is unwrapped to its own name.
fn field_name_node(child: Node) -> Option<Node> {
    let name = child
        .child_by_field_name("declarator")
        .or_else(|| child.child_by_field_name("name"))?;
    match name.kind() {
        "variable_declarator" => Some(name.child_by_field_name("name").unwrap_or(name)),
        "pointer_declarator" | "array_declarator" => name.child_by_field_name("declarator"),
        _ => Some(name),
    }
}

/// `go_normalize_struct_body` (extract_defs.c:8571): a Go `struct_type` keeps
/// its members one level down, in the `field_declaration_list`.
fn go_normalize_struct_body(body: Node) -> Node {
    if body.kind() != "struct_type" {
        return body;
    }
    let mut c = body.walk();
    body.children(&mut c)
        .find(|k| k.kind() == "field_declaration_list")
        .unwrap_or(body)
}

/// `extract_class_fields` (extract_defs.c:11040), generic typed-member path:
/// one `Field` def per member of the class body whose kind is in the row's
/// `field_node_types` and that has a `type` and a name, named
/// `<class QN>.<name>`. Go reads its struct body (extract_defs.c:11047) and
/// skips the blank `_` (extract_defs.c:11347). Python has no
/// `field_node_types` (lang_specs.c:1721).
fn extract_class_fields<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) {
    let spec = ctx.spec;
    if spec.field_node_types.is_empty() {
        return;
    }
    let Some(mut body) = class_body(spec, class) else {
        return;
    };
    let go = spec.name == "go";
    if go {
        body = go_normalize_struct_body(body);
    }
    let mut c = body.walk();
    let members: Vec<Node<'t>> = body.named_children(&mut c).collect();
    for child in members {
        if !kind_in(child, spec.field_node_types) {
            continue;
        }
        let mut type_node = child.child_by_field_name("type");
        let mut name_node = type_node.and_then(|_| field_name_node(child));
        if type_node.is_none() {
            // Nested shape (C#): `variable_declaration(type, variable_declarator(name))`.
            let mut kc = child.walk();
            let inner = child
                .named_children(&mut kc)
                .find(|k| k.kind() == "variable_declaration");
            if let Some(inner) = inner {
                type_node = inner.child_by_field_name("type");
                let mut ic = inner.walk();
                let decl = inner
                    .named_children(&mut ic)
                    .find(|k| k.kind() == "variable_declarator");
                if let Some(nm) = decl.and_then(|d| d.child_by_field_name("name")) {
                    name_node = Some(nm);
                }
            }
        }
        let (Some(type_node), Some(name_node)) = (type_node, name_node) else {
            continue;
        };
        let type_text = node_text(type_node, ctx.src);
        let name = node_text(name_node, ctx.src);
        if type_text.is_empty() || name.is_empty() || (go && name == "_") {
            continue;
        }
        let mut def = new_def(ctx, child, "Field", &name, format!("{class_qn}.{name}"));
        def.parent = Some(class_qn.to_owned());
        def.return_type = Some(type_text);
        def.decorators = extract_decorators(ctx, child);
        ctx.facts.defs.push(def);
    }
}

/// `fence_fields_named_like_methods` (extract_defs.c:11387): a Field that
/// shares its QN with a Method of the same class (the defs in
/// `methods_from..fields_from`) is renamed `<QN>#field`.
pub(crate) fn fence_fields_named_like_methods(ctx: &mut ExtractCtx, methods_from: usize, fields_from: usize) {
    let defs = &mut ctx.facts.defs;
    let methods: std::collections::BTreeSet<String> = defs[methods_from..fields_from]
        .iter()
        .filter(|d| d.label == "Method")
        .map(|d| d.qn.clone())
        .collect();
    for d in &mut defs[fields_from..] {
        if d.label == "Field" && methods.contains(&d.qn) {
            d.qn = format!("{}#field", d.qn);
        }
    }
}

/// `MAX_BASES_MINUS_1` (extract_defs.c:26).
const MAX_BASES: usize = 15;

/// `collect_bases_from_field` (extract_defs.c:4448).
pub(crate) fn collect_bases_from_field(ctx: &ExtractCtx, field: Node, out: &mut Vec<String>) {
    let strip_angle = |t: String| match t.find('<') {
        Some(i) => t[..i].to_owned(),
        None => t,
    };
    let fk = field.kind();
    if matches!(
        fk,
        "type_identifier" | "generic_type" | "qualified_name" | "scoped_type_identifier" | "user_type"
    ) {
        let t = strip_angle(node_text(field, ctx.src));
        if !t.is_empty() && out.len() < MAX_BASES {
            out.push(t);
        }
        return;
    }
    let before = out.len();
    let mut c = field.walk();
    for child in field.named_children(&mut c) {
        if out.len() >= MAX_BASES {
            break;
        }
        match child.kind() {
            "type_identifier"
            | "generic_type"
            | "qualified_name"
            | "scoped_type_identifier"
            | "user_type"
            | "identifier"
            | "attribute"
            | "constant"
            | "scope_resolution" => {
                let t = strip_angle(node_text(child, ctx.src));
                if !t.is_empty() {
                    out.push(t);
                }
            }
            "subscript" => {
                let val = child.child_by_field_name("value").or_else(|| child.named_child(0));
                if let Some(v) = val {
                    let t = node_text(v, ctx.src);
                    if !t.is_empty() {
                        out.push(t);
                    }
                }
            }
            "type_list" | "interface_type_list" => {
                let mut c2 = child.walk();
                for tl in child.named_children(&mut c2) {
                    if out.len() >= MAX_BASES {
                        break;
                    }
                    // `scoped_type_identifier`: `implements a.b.I`, and an
                    // `annotated_type` unwrapped to its type: `implements @A I`
                    // (Java, Apex; `declared-implements-edges` D3). Upstream
                    // falls to the raw clause text.
                    let tl = match tl.kind() {
                        "annotated_type" => {
                            let mut ac = tl.walk();
                            tl.named_children(&mut ac)
                                .filter(|k| !k.kind().ends_with("annotation"))
                                .last()
                                .unwrap_or(tl)
                        }
                        _ => tl,
                    };
                    if matches!(
                        tl.kind(),
                        "type_identifier" | "generic_type" | "qualified_name" | "scoped_type_identifier"
                    ) {
                        let t = strip_angle(node_text(tl, ctx.src));
                        if !t.is_empty() {
                            out.push(t);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    // Raw-text fallback (extract_defs.c:4545).
    if out.len() == before {
        let t = node_text(field, ctx.src);
        if !t.is_empty() && out.len() < MAX_BASES {
            out.push(t);
        }
    }
}

/// `extract_base_classes` (extract_defs.c:4575), field path. The C/C++, C#,
/// Kotlin, Julia, and ObjectScript branches arrive with their rows.
pub(crate) fn extract_base_classes(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    if let Some(h) = ctx.spec.hooks.bases {
        let out = h(ctx, node);
        if !out.is_empty() {
            return out;
        }
    }
    let mut out = Vec::new();
    for f in [
        "superclass",
        "superclasses",
        "superinterfaces",
        "interfaces",
        "bases",
        "type_inheritance_clause",
        "delegation_specifiers",
    ] {
        if let Some(sup) = node.child_by_field_name(f) {
            collect_bases_from_field(ctx, sup, &mut out);
        }
    }
    if out.is_empty() {
        out.extend(find_base_from_children(ctx, node));
    }
    out
}

/// `find_base_from_children` (extract_defs.c:4191) over the fallback kinds of
/// `extract_base_classes` (extract_defs.c:4846): the text of the first child
/// of one of the kinds is the one base.
pub(crate) fn find_base_from_children(ctx: &ExtractCtx, node: Node) -> Option<String> {
    const BASE_TYPES: &[&str] = &[
        "superclass",
        "superinterfaces",
        "type_inheritance_clause",
        "class_heritage",
        "delegation_specifiers",
        "super_interfaces",
        "extends_clause",
        "implements_clause",
        "argument_list",
        "inheritance_specifier",
    ];
    let mut c = node.walk();
    let child = node.children(&mut c).find(|k| BASE_TYPES.contains(&k.kind()))?;
    let text = node_text(child, ctx.src);
    (!text.is_empty()).then_some(text)
}

/// `find_class_body` (extract_defs.c:8466): the body fields, then the first
/// child of a known body kind.
pub(crate) fn find_class_body(node: Node) -> Option<Node> {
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
    ["body", "members", "class_body", "declaration_list"]
        .iter()
        .find_map(|f| node.child_by_field_name(f))
        .or_else(|| {
            let mut c = node.walk();
            node.children(&mut c).find(|k| BODY_TYPES.contains(&k.kind()))
        })
}

/// `find_class_body` (extract_defs.c:8466) with the language branch of the row
/// (`b3_class_body`, extract_defs.c:8489).
pub(crate) fn class_body<'t>(spec: &LangSpec, node: Node<'t>) -> Option<Node<'t>> {
    find_class_body(node).or_else(|| spec.hooks.class_body_node.and_then(|h| h(node)))
}

/// `extract_class_methods` (extract_defs.c:8882). Upstream `member_iter`
/// flattens conditional-compilation blocks; Python has none
/// (`cbm_conditional_block_types` returns NULL).
fn extract_class_methods(ctx: &mut ExtractCtx, class: Node, class_qn: &str) {
    let Some(body) = class_body(ctx.spec, class) else {
        return;
    };
    let mut c = body.walk();
    let kids: Vec<Node> = body.children(&mut c).collect();
    for child in kids {
        let child = ctx.spec.hooks.member.map_or(child, |h| h(child));
        let mut method = child;
        if child.kind() == "decorated_definition" {
            match child.child_by_field_name("definition") {
                Some(d) if kind_in(d, ctx.spec.function_node_types) => method = d,
                _ => continue,
            }
        }
        // A class field holding an arrow function is a method named by the
        // field (extract_defs.c:8923).
        if child.kind() == "public_field_definition" {
            let value = child
                .child_by_field_name("value")
                .filter(|v| kind_in(*v, ctx.spec.function_node_types));
            if let (Some(value), Some(fname)) = (value, child.child_by_field_name("name")) {
                push_method_def(ctx, value, class_qn, fname);
            }
            continue;
        }
        if !kind_in(method, ctx.spec.function_node_types) {
            continue;
        }
        if let Some(name_node) = resolve_method_name(ctx.spec, method) {
            push_method_def(ctx, method, class_qn, name_node);
        }
    }
}

/// `push_method_def` (extract_defs.c:8687).
fn push_method_def(ctx: &mut ExtractCtx, node: Node, class_qn: &str, name_node: Node) {
    let name = node_text(name_node, ctx.src);
    if name.is_empty() {
        return;
    }
    let mut def = new_def(ctx, node, "Method", &name, format!("{class_qn}.{name}"));
    def.parent = Some(class_qn.to_owned());
    if let Some(p) = find_function_params(ctx.spec, node) {
        def.signature = node_text(p, ctx.src);
    }
    def.return_type = return_type(ctx, node);
    def.decorators = extract_decorators(ctx, node);
    ctx.facts.defs.push(def);
}

/// `extract_class_variables` (extract_defs.c:11426): direct named members of
/// the body whose kind is a variable kind. The QN stays module-level.
fn extract_class_variables(ctx: &mut ExtractCtx, class: Node, fields_from: usize) {
    if ctx.spec.variable_node_types.is_empty() {
        return;
    }
    let Some(body) = class_body(ctx.spec, class) else {
        return;
    };
    // The Fields of this class, in body order, walked alongside the children.
    let fields_to = ctx.facts.defs.len();
    let mut fi = fields_from;
    let mut c = body.walk();
    let kids: Vec<Node> = body.named_children(&mut c).collect();
    for child in kids {
        if !kind_in(child, ctx.spec.variable_node_types) {
            continue;
        }
        let line = line(child.start_position().row);
        while fi < fields_to && (ctx.facts.defs[fi].label != "Field" || ctx.facts.defs[fi].start_line < line) {
            fi += 1;
        }
        if fi < fields_to && ctx.facts.defs[fi].start_line == line && kind_in(child, ctx.spec.field_node_types) {
            continue; // already a Field of this class (extract_defs.c:11466)
        }
        extract_var_names(ctx, child);
    }
}

/// `compute_class_qn` (extract_defs.c:11885). `None`: the node has no name and
/// the enclosing QN stays (upstream returns `saved_enclosing`).
pub(crate) fn compute_class_qn(ctx: &ExtractCtx, node: Node, enclosing: &Option<String>) -> Option<String> {
    let name = node_text(class_name_of(ctx.spec, node, ClassNameSite::DefScope)?, ctx.src);
    if name.is_empty() {
        return None;
    }
    Some(match enclosing {
        Some(enc) => format!("{enc}.{name}"),
        None => ctx.fqn(Some(&name)),
    })
}

/// `push_class_body_children` + `push_nested_class_nodes`
/// (extract_defs.c:11973, 11802): push the nested classes of the body.
fn push_class_body_children<'t>(ctx: &ExtractCtx<'t>, node: Node<'t>, s: &mut DefWalk<'t>, enclosing: &Option<String>) {
    let body = match ctx.spec.hooks.member_body {
        Some(h) => h(node),
        None => class_body(ctx.spec, node),
    };
    let Some(body) = body else {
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
            ) || (ctx.spec.name == "python" && child.kind() == "decorated_definition")
                || ctx.spec.hooks.conditional_blocks.contains(&child.kind())
            {
                pending.push(child);
            }
        }
    }
}

/// `extract_enum_members` (extract_defs.c:9499), non-C path, with
/// `is_enum_member_kind` (9380) and `push_enum_member` (9411): each member of
/// the enum body is a Variable named `<enum QN>.<member>`. Upstream leaves
/// `is_exported` unset on these defs.
fn extract_enum_members(ctx: &mut ExtractCtx, node: Node, class_qn: &str) {
    let Some(body) = class_body(ctx.spec, node) else {
        return;
    };
    let mut c = body.walk();
    let members: Vec<Node> = body.named_children(&mut c).collect();
    for member in members {
        if !matches!(
            member.kind(),
            "enum_member_declaration" | "enum_constant" | "enum_member" | "enum_assignment" | "enumerator"
        ) {
            continue;
        }
        let Some(mname) = member
            .child_by_field_name("name")
            .or_else(|| member.children(&mut member.walk()).find(|k| k.kind() == "identifier"))
        else {
            continue;
        };
        let name = node_text(mname, ctx.src);
        if name.is_empty() {
            continue;
        }
        let mut def = new_def(ctx, member, "Variable", &name, format!("{class_qn}.{name}"));
        def.exported = false;
        ctx.facts.defs.push(def);
    }
}

/// `push_var_def_qn_doc` (extract_defs.c:9234): module-level QN.
pub(crate) fn push_var_def(ctx: &mut ExtractCtx, name: &str, node: Node) {
    if name.is_empty() || name == "_" {
        return;
    }
    let qn = ctx.fqn(Some(name));
    let def = new_def(ctx, node, "Variable", name, qn);
    ctx.facts.defs.push(def);
}

/// `extract_var_names` (extract_defs.c:10269): the language branch.
pub(crate) fn extract_var_names(ctx: &mut ExtractCtx, node: Node) {
    match ctx.spec.hooks.vars {
        Some(hook) => hook(ctx, node),
        None => default_vars(ctx, node),
    }
}

/// `extract_var_names` default fallback (extract_defs.c:10379): the `name`
/// field, then the C declarator, then the first `identifier` child.
pub(crate) fn default_vars(ctx: &mut ExtractCtx, node: Node) {
    if let Some(n) = node.child_by_field_name("name") {
        let name = node_text(n, ctx.src);
        push_var_def(ctx, &name, node);
        return;
    }
    if let Some(name) = c_declarator_name(ctx, node) {
        push_var_def(ctx, &name, node);
        return;
    }
    let mut c = node.walk();
    let first = node.named_children(&mut c).find(|k| k.kind() == "identifier");
    if let Some(id) = first {
        let name = node_text(id, ctx.src);
        push_var_def(ctx, &name, node);
    }
}

/// `extract_c_declarator_name` (extract_defs.c:9275): the identifier under the
/// `declarator` field, through an `init_declarator` and pointer declarators.
pub(crate) fn c_declarator_name(ctx: &ExtractCtx, decl: Node) -> Option<String> {
    let mut d = decl.child_by_field_name("declarator")?;
    if d.kind() == "init_declarator" {
        d = d.child_by_field_name("declarator")?;
    }
    while matches!(d.kind(), "pointer_declarator" | "reference_declarator") {
        d = d.child_by_field_name("declarator")?;
    }
    (d.kind() == "identifier").then(|| node_text(d, ctx.src))
}

/// `extract_variables` (extract_defs.c:10635), generic loop over the root's
/// direct children, unwrapping statement wrappers.
fn extract_variables(ctx: &mut ExtractCtx) {
    let spec = ctx.spec;
    if spec.variable_node_types.is_empty() {
        return;
    }
    if let Some(h) = spec.hooks.module_vars {
        h(ctx);
        return;
    }
    if spec.hooks.no_module_variables {
        return;
    }
    let root = ctx.root;
    let mut c = root.walk();
    let kids: Vec<Node> = root.children(&mut c).collect();
    for child in kids {
        if kind_in(child, spec.variable_node_types) {
            extract_var_names(ctx, child);
            continue;
        }
        if matches!(child.kind(), "expression_statement" | "export_statement" | "statement") {
            let mut c2 = child.walk();
            let inner: Vec<Node> = child.named_children(&mut c2).collect();
            for i in inner {
                if kind_in(i, spec.variable_node_types) {
                    extract_var_names(ctx, i);
                }
            }
        }
    }
}

#[cfg(test)]
mod span_tests {
    #[test]
    fn span_lines_rule() {
        use crate::defs::span_lines;
        let b = b"a\nbb\r\nc";
        assert_eq!(span_lines(b, [2, 2]), Some(&b"bb\r\n"[..]));
        assert_eq!(span_lines(b, [2, 3]), Some(&b"bb\r\nc"[..]));
        assert_eq!(span_lines(b, [1, 1]), Some(&b"a\n"[..]));
        assert_eq!(span_lines(b, [3, 4]), None);
        assert_eq!(span_lines(b, [0, 1]), None);
        assert_eq!(span_lines(b, [2, 1]), None);
        // A final line end opens an empty last line.
        assert_eq!(span_lines(b"a\n", [2, 2]), Some(&b""[..]));
    }
}
