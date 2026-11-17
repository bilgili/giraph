//! `sql` (batch B6, heavy): upstream row `CBM_LANG_SQL` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/sql`.
//!
//! - Definitions: a `create_function` is named by the `name` field of its
//!   `object_reference`, else by the last `identifier` below that reference,
//!   else by an `identifier` child (`cbm_resolve_func_name`
//!   extract_defs.c:1051, `resolve_func_name_scripting` extract_defs.c:371,
//!   `resolve_sql_func_name` extract_defs.c:312). A schema-qualified name is
//!   the last identifier, not the schema.
//! - Classes: `create_table` is a `Table`, `create_view` and
//!   `create_materialized_view` are a `View`; each pushes its own def and
//!   one usage per `FROM` or `JOIN` relation under it. A `Table` def lists
//!   its `REFERENCES` targets (`add-schema-and-package-nodes` D3)
//!   (`extract_sql_ddl_class_def` extract_defs.c:7609, 7860;
//!   `collect_sql_relation_usages` extract_defs.c:7585).
//! - Calls: an `invocation` is named by the `name` field of its
//!   `object_reference` (`extract_sql_callee` extract_calls.c:1080, 1556).
//! - dbt: a file with a Jinja expression and a `ref()` or `source()` call is a
//!   dbt model. The Jinja grammar reads the calls; the pass pushes a `Model`
//!   def named by the file stem and one usage per call (`cbm_extract_dbt`
//!   extract_dbt.c:165, cbm.c:3913).
//! - Parse: the literal-only rows of an `INSERT ... VALUES` list stay out of
//!   the parse (`cbm_sql_values_kept_ranges` sql_values.c:426, cbm.c:3793),
//!   see `sql_values.rs`.
//! - Not ported: the variable branch (`extract_vars_config`
//!   extract_defs.c:10164; the row has no variable kind, so nothing reaches
//!   it), the value usages (`sql_binding_nodes` extract_usages.c:465; design
//!   D4), and the pipeline passes that resolve the usages
//!   (`pass_usages.c:262`, `pass_parallel.c:3709`, `registry.c:868`; the v1
//!   resolver owns them).

use tree_sitter::{Node, Parser};

use crate::ExtractCtx;
use crate::defs::{func_name_node, new_def, push_simple_class_def};
use crate::facts::Usage;
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{Flow, LangHooks, LangSpec};

/// The last `identifier` below `node` in pre-order (`sql_last_identifier`,
/// extract_defs.c:296).
fn last_identifier(node: Node) -> Option<Node> {
    let mut best = None;
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if n.kind() == "identifier" {
            best = Some(n);
        }
        let mut c = n.walk();
        let kids: Vec<Node> = n.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
    best
}

/// `resolve_sql_func_name` (extract_defs.c:312): the name below the
/// `object_reference` (the last identifier: a schema comes first), else an
/// `identifier` child.
fn resolve_name(node: Node) -> Option<Node> {
    if let Some(r) = find_child_by_kind(node, "object_reference")
        && let Some(id) = last_identifier(r)
    {
        return Some(id);
    }
    find_child_by_kind(node, "identifier")
}

/// `cbm_resolve_func_name` for SQL (extract_defs.c:1051, 371): the generic
/// name first.
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = func_name_node(node) {
        return Some(n);
    }
    if node.kind() != "create_function" {
        return None;
    }
    find_child_by_kind(node, "object_reference")
        .and_then(|r| r.child_by_field_name("name"))
        .or_else(|| resolve_name(node))
}

/// `extract_sql_callee` (extract_calls.c:1080).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "invocation" {
        return None;
    }
    let reference = find_child_by_kind(node, "object_reference")?;
    reference.child_by_field_name("name").map(|n| node_text(n, ctx.src))
}

/// `collect_sql_relation_usages` (extract_defs.c:7585): one usage for each
/// `relation` below `node`, scoped to the def.
fn collect_relation_usages(ctx: &mut ExtractCtx, node: Node, enclosing_qn: &str) {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if n.kind() == "relation"
            && let Some(nm) = resolve_name(n)
        {
            let name = node_text(nm, ctx.src);
            if !name.is_empty() {
                ctx.facts.usages.push(Usage {
                    ref_name: name,
                    enclosing_func_qn: enclosing_qn.to_owned(),
                });
            }
        }
        let mut c = n.walk();
        let kids: Vec<Node> = n.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
}

/// `extract_sql_ddl_class_def` (extract_defs.c:7609): the `Table` or `View`
/// def and the lineage usages. The def sits at module level, whatever the
/// enclosing scope.
fn ddl_class_def<'t>(ctx: &mut ExtractCtx<'t>, node: Node<'t>) -> Flow {
    let label = match node.kind() {
        "create_table" => "Table",
        "create_view" | "create_materialized_view" => "View",
        _ => return Flow::Generic,
    };
    let Some(name_node) = resolve_name(node) else {
        return Flow::Generic;
    };
    let name = node_text(name_node, ctx.src);
    if name.is_empty() {
        return Flow::Generic;
    }
    let Some(qn) = push_simple_class_def(ctx, node, &name, label) else {
        return Flow::Generic;
    };
    if label == "Table"
        && let Some(def) = ctx.facts.defs.last_mut()
    {
        def.references = references(node, ctx.src);
    }
    collect_relation_usages(ctx, node, &qn);
    Flow::Handled
}

/// The referenced tables of a `create_table` (`add-schema-and-package-nodes`
/// D3): for each anonymous `keyword_references` token, the last identifier of
/// the next named sibling of kind `object_reference`; column level and in a
/// `FOREIGN KEY` constraint alike. Source order, each name once.
fn references(node: Node, src: &[u8]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if n.kind() == "keyword_references" {
            if let Some(r) = n.next_named_sibling().filter(|s| s.kind() == "object_reference")
                && let Some(id) = last_identifier(r)
            {
                let name = node_text(id, src);
                if !name.is_empty() && !out.contains(&name) {
                    out.push(name);
                }
            }
        }
        let mut c = n.walk();
        let kids: Vec<Node> = n.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
    out
}

/// `cbm_extract_dbt` (extract_dbt.c:165), as the pass after the definitions.
/// Upstream runs it after the unified walk; SQL has no variables and the
/// unified walk adds no def, so the order of the output is the same.
fn dbt(ctx: &mut ExtractCtx, _first: usize) {
    // A file without a Jinja expression opener holds no `ref()` or `source()`.
    if !ctx.src.windows(2).any(|w| w == b"{{") {
        return;
    }
    // `cbm_ts_language(CBM_LANG_JINJA2)`: no grammar, no pass.
    let Some(grammar) = crate::plugin::linked_rows()
        .into_iter()
        .find(|r| r.name == "jinja2")
        .and_then(|r| r.grammar)
    else {
        return;
    };
    let Some(model) = dbt_name_from_path(ctx.path) else {
        return;
    };
    let model_qn = ctx.fqn(Some(&model));
    let mut parser = Parser::new();
    if parser.set_language(&grammar()).is_err() {
        return;
    }
    // Refs are staged, so a file with Jinja but no dbt builtin commits nothing.
    let mut staged: Vec<Usage> = Vec::new();
    if let Some(tree) = parser.parse(ctx.src, None) {
        collect_dbt_refs(ctx, tree.root_node(), &model_qn, &mut staged);
    }
    if staged.is_empty() {
        return;
    }
    let mut def = new_def(ctx, ctx.root, "Model", &model, model_qn);
    def.start_line = 1; // DBT_FIRST_LINE
    def.exported = true;
    ctx.facts.defs.push(def);
    ctx.facts.usages.extend(staged);
}

/// `dbt_name_from_path` (extract_dbt.c:128): the file stem; the model name
/// is the identity, whatever the directory.
fn dbt_name_from_path(path: &str) -> Option<String> {
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = base.rfind('.').map_or(base, |i| &base[..i]);
    (!stem.is_empty()).then(|| stem.to_owned())
}

/// `dbt_unquote` (extract_dbt.c:58): one pair of matching quotes off.
fn dbt_unquote(s: &str) -> &str {
    let b = s.as_bytes();
    if b.len() >= 2 && (b[0] == b'\'' || b[0] == b'"') && b[b.len() - 1] == b[0] {
        return &s[1..s.len() - 1];
    }
    s
}

/// `dbt_last_lit_string` (extract_dbt.c:80): the rightmost `lit_string` below
/// `node` in pre-order.
fn last_lit_string(node: Node) -> Option<Node> {
    let mut best = None;
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if n.kind() == "lit_string" {
            best = Some(n);
        }
        let mut c = n.walk();
        let kids: Vec<Node> = n.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
    best
}

/// `collect_dbt_refs` (extract_dbt.c:96): the `ref()` and `source()` targets
/// of the Jinja tree. Both name the relation in the last string argument.
fn collect_dbt_refs(ctx: &ExtractCtx, root: Node, enclosing_qn: &str, out: &mut Vec<Usage>) {
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if n.kind() == "fn_call" {
            let f = n
                .child_by_field_name("fn_name")
                .or_else(|| find_child_by_kind(n, "identifier"));
            if let Some(f) = f
                && matches!(node_text(f, ctx.src).as_str(), "ref" | "source")
                && let Some(s) = last_lit_string(n)
            {
                let text = node_text(s, ctx.src);
                let name = dbt_unquote(&text);
                if !name.is_empty() {
                    out.push(Usage {
                        ref_name: name.to_owned(),
                        enclosing_func_qn: enclosing_qn.to_owned(),
                    });
                }
            }
        }
        let mut c = n.walk();
        let kids: Vec<Node> = n.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
}

static HOOKS: LangHooks = LangHooks {
    callee: Some(callee),
    func_name: Some(func_name),
    class_def: Some(ddl_class_def),
    parse_ranges: Some(super::sql_values::kept_ranges),
    defs_done: Some(dbt),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_sql)),
    hooks: &HOOKS,
    version: 3, // `add-schema-and-package-nodes` D3: the table references
    ..crate::rows::SQL
};

crate::plugin::register_row!(PLUGIN, SPEC);

#[cfg(test)]
mod tests {
    //! The SQL cases of `test_parse_coverage.c` (issue 1735) that need the crate-private
    //! `extract_with`: the same source parses with and without the included ranges.

    use tree_sitter::Parser;

    use super::*;
    use crate::facts::FileFacts;
    use crate::{QnCtx, extract_with};

    /// The row without `parse_ranges`: the full parse (the C env seam of
    /// `cbm_sql_values_exclusion_on`, cbm.c:3334).
    static FULL_HOOKS: LangHooks = LangHooks {
        callee: Some(callee),
        func_name: Some(func_name),
        class_def: Some(ddl_class_def),
        defs_done: Some(dbt),
        ..LangHooks::NONE
    };
    static FULL: LangSpec = LangSpec {
        grammar: Some(|| vendored!(tree_sitter_sql)),
        hooks: &FULL_HOOKS,
        version: 2,
        ..crate::rows::SQL
    };

    const T: QnCtx = QnCtx { project: "t" };

    fn cut(path: &str, src: &str) -> FileFacts {
        extract_with(&SPEC, path, src.as_bytes(), &T).expect("the dump parses")
    }

    fn full(path: &str, src: &str) -> FileFacts {
        extract_with(&FULL, path, src.as_bytes(), &T).expect("the dump parses")
    }

    const WORDS: [&str; 8] = [
        "Kabul",
        "Herat",
        "Amsterdam",
        "O'Brien",
        "Haag",
        "Rotterdam",
        "Zuid-Holland",
        "Utrecht",
    ];
    const ODD: [&str; 10] = [
        "NULL",
        "-12.5",
        "0x1F",
        "_binary 'ab'",
        "DEFAULT",
        "TRUE",
        "1e-3",
        "X'0A'",
        "''",
        "'a''b'",
    ];

    /// `sql_dump` (test_parse_coverage.c:1066): deterministic mysqldump-shaped SQL, two tables and a
    /// view, then `stmts` extended INSERTs of `rows` tuples. `mysql_esc` writes a quote inside a
    /// string as `\'`. `mixed` puts a subquery tuple and a function-call tuple in the middle of
    /// every INSERT. The first two INSERTs separate their tuples with a newline and with a comment.
    fn sql_dump(stmts: usize, rows: usize, mysql_esc: bool, mixed: bool) -> String {
        let mut b = String::from(
            "-- MySQL dump 10.13\n/*!40101 SET NAMES utf8mb4 */;\nCREATE TABLE `city` (\n  `ID` int NOT NULL,\n  `Name` char(35) NOT NULL DEFAULT '',\n  `CountryCode` char(3),\n  `Note` text,\n  `Population` int\n);\nCREATE TABLE country (Code char(3), Name char(52));\nCREATE VIEW big_cities AS SELECT Name FROM city WHERE Population > 1000000;\nLOCK TABLES `city` WRITE;\n",
        );
        let mut seed: u32 = 1735;
        let mut id = 1;
        for s in 0..stmts {
            b.push_str("INSERT INTO `city` VALUES ");
            let sep = match s {
                0 => ",\n",
                1 => ", /* split */ ",
                _ => ",",
            };
            for r in 0..rows {
                if r > 0 {
                    b.push_str(sep);
                }
                if mixed && r == rows / 2 {
                    b.push_str("((SELECT MAX(Code) FROM country),'x','AAA',NULL,1)");
                    continue;
                }
                if mixed && r == rows / 2 + 1 {
                    b.push_str(&format!("({id},UPPER('y'),'BBB',NULL,2)"));
                    id += 1;
                    continue;
                }
                seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                let w = WORDS[((seed >> 8) % 8) as usize];
                b.push_str(&format!("({id},'"));
                id += 1;
                for ch in w.chars() {
                    match (ch, mysql_esc) {
                        ('\'', true) => b.push_str("\\'"),
                        ('\'', false) => b.push_str("''"),
                        _ => b.push(ch),
                    }
                }
                let letter = |n: u32| char::from(b'A' + u8::try_from(n % 26).expect("below 26"));
                b.push_str(&format!(
                    "','{}{}{}',{},{})",
                    letter(seed),
                    letter(seed >> 5),
                    letter(seed >> 10),
                    ODD[((seed >> 12) % 10) as usize],
                    (seed >> 3) % 9_000_000
                ));
            }
            b.push_str(";\n");
        }
        b.push_str("UNLOCK TABLES;\n");
        b
    }

    /// The nodes of the tree that the extractor parses: the parse of the kept ranges.
    fn tree_nodes(src: &str) -> usize {
        let mut parser = Parser::new();
        parser
            .set_language(&(SPEC.grammar.expect("SQL grammar"))())
            .expect("SQL grammar loads");
        if let Some(r) = super::super::sql_values::kept_ranges(src.as_bytes()) {
            parser.set_included_ranges(&r).expect("ranges are ascending");
        }
        let tree = crate::parse_source(&mut parser, src.as_bytes()).expect("parse");
        let mut cursor = tree.walk();
        let mut n = 0;
        loop {
            n += 1;
            if cursor.goto_first_child() {
                continue;
            }
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    return n;
                }
            }
        }
    }

    fn count_calls_named(f: &FileFacts, name: &str) -> usize {
        f.calls.iter().filter(|c| c.callee_name == name).count()
    }

    /// `sql_dump_literal_rows_leave_the_graph_unchanged_issue1735` (test_parse_coverage.c:1273).
    #[test]
    fn dump_literal_rows_leave_the_facts_unchanged() {
        for esc in [false, true] {
            let src = sql_dump(4, 60, esc, true);
            let (cut, full) = (cut("dump.sql", &src), full("dump.sql", &src));
            assert!(cut.defs.iter().any(|d| d.name == "big_cities"));
            // The result fingerprint: the definitions and imports, in order.
            assert_eq!(cut.defs, full.defs, "defs (escape {esc})");
            assert_eq!(cut.imports, full.imports, "imports (escape {esc})");
            // Calls and usages (the sites agree): everything the full parse found outside the
            // dropped rows is in the cut parse; for standard escapes the two are equal.
            assert!(
                full.calls.iter().all(|x| cut.calls.contains(x)),
                "calls lost (escape {esc})"
            );
            if !esc {
                assert_eq!(cut.calls, full.calls);
            }
            assert!(
                full.usages.iter().all(|x| cut.usages.contains(x)),
                "usages lost (escape {esc})"
            );
            if !esc {
                assert_eq!(cut.usages, full.usages);
            }
            // Every INSERT's subquery row is parsed.
            assert_eq!(count_calls_named(&cut, "MAX"), 4);
            // ...and the rows really were left out: under a quarter of the file is parsed.
            let kept: usize = super::super::sql_values::kept_ranges(src.as_bytes())
                .expect("rows are excluded")
                .iter()
                .map(|r| r.end_byte - r.start_byte)
                .sum();
            assert!(kept * 4 < src.len(), "kept {kept} of {}", src.len());
        }
    }

    /// `sql_dump_tuple_with_subquery_or_call_is_still_parsed_issue1735` (test_parse_coverage.c:1311).
    #[test]
    fn dump_tuple_with_subquery_or_call_is_still_parsed() {
        let r = cut("dump.sql", &sql_dump(1, 20, true, true));
        // The subquery row. Upstream asserts the value usage of `country`; value usages are not
        // retained (design D4), so the `MAX` call of the same subquery shows that it is parsed.
        assert!(r.calls.iter().any(|c| c.callee_name.contains("MAX")));
        assert!(r.calls.iter().any(|c| c.callee_name.contains("UPPER"))); // the function-call row
    }

    /// `sql_dump_parse_does_not_grow_with_the_row_count_issue1735` (test_parse_coverage.c:1323):
    /// a count, not a clock: doubling the literal rows adds no tree node.
    #[test]
    fn dump_parse_does_not_grow_with_the_row_count() {
        let (small, big) = (sql_dump(1, 500, true, false), sql_dump(1, 1000, true, false));
        assert_eq!(tree_nodes(&small), tree_nodes(&big));
        assert_eq!(cut("small.sql", &small).defs.len(), cut("big.sql", &big).defs.len());
    }

    /// `sql_dump_of_many_megabytes_is_indexed_not_timed_out_issue1735` (test_parse_coverage.c:1343):
    /// the parse work is set by the statements, not by the rows.
    #[test]
    fn dump_of_many_megabytes_is_indexed() {
        let (src, few) = (sql_dump(330, 2000, true, true), sql_dump(330, 4, true, true));
        assert!(src.len() > 24 * 1024 * 1024, "{}", src.len());
        let r = cut("world.sql", &src);
        // Upstream also asserts the value usage of `country` (design D4: not retained); a `MAX`
        // call of a subquery row shows that those rows are parsed.
        let indexed = r.defs.iter().any(|d| d.name == "big_cities") && count_calls_named(&r, "MAX") >= 1;
        assert!(indexed);
        let (nodes, few_nodes) = (tree_nodes(&src), tree_nodes(&few));
        assert!(few_nodes > 0);
        assert!(nodes <= 2 * few_nodes, "{nodes} nodes against {few_nodes}");
    }

    /// `add-schema-and-package-nodes` D3: the referenced tables of a `Table`
    /// def, column level and table level, schema-qualified, in source order,
    /// each once; a view keeps its usages and no references.
    #[test]
    fn table_references() {
        let r = cut(
            "schema.sql",
            "CREATE TABLE customers (id int PRIMARY KEY);\nCREATE TABLE orders (\n  id int,\n  customer_id int REFERENCES customers(id),\n  seller_id int,\n  region_id int REFERENCES app.regions (id),\n  FOREIGN KEY (seller_id) REFERENCES customers(id)\n);\nCREATE VIEW open_orders AS SELECT * FROM orders;\n",
        );
        let def = |n: &str| {
            r.defs
                .iter()
                .find(|d| d.name == n)
                .unwrap_or_else(|| panic!("{n}: {:?}", r.defs))
        };
        assert_eq!(def("orders").label, "Table");
        assert_eq!(def("orders").references, ["customers", "regions"]);
        assert!(def("customers").references.is_empty());
        assert_eq!(def("open_orders").label, "View");
        assert!(def("open_orders").references.is_empty());
        assert!(
            r.usages
                .iter()
                .any(|u| u.ref_name == "orders" && u.enclosing_func_qn.ends_with("open_orders"))
        );
    }

    /// The table after the cut keeps its real line (test_parse_coverage.c:1445).
    #[test]
    fn dump_cut_keeps_the_line_of_later_defs() {
        let r = cut(
            "pos.sql",
            "INSERT INTO t VALUES\n(1),\n(2);\nCREATE TABLE u (id int);\n",
        );
        let u = r.defs.iter().find(|d| d.name == "u").expect("table u");
        assert_eq!(u.start_line, 4);
    }
}
