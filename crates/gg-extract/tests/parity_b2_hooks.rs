//! Batch B2 hook tests: one check per ported upstream branch that no pinned upstream test covers.
//! Each test names the upstream function and line (codebase-memory-mcp @ d4980ad7570b).

use gg_extract::{Def, FileFacts, QnCtx, extract};

fn x(path: &str, src: &str) -> FileFacts {
    extract(path, src.as_bytes(), &QnCtx { project: "t" }).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn def<'a>(f: &'a FileFacts, label: &str, name: &str) -> &'a Def {
    f.defs
        .iter()
        .find(|d| d.label == label && d.name == name)
        .unwrap_or_else(|| {
            panic!(
                "no {label} {name} in {:?}",
                f.defs.iter().map(|d| (&d.label, &d.name)).collect::<Vec<_>>()
            )
        })
}

fn calls(f: &FileFacts) -> Vec<&str> {
    f.calls.iter().map(|c| c.callee_name.as_str()).collect()
}

// ---- Java ----

/// `cbm_fqn_module_source_lang` (helpers.c:1844): the module of a Java file is its directory.
#[test]
fn java_module_is_the_directory() {
    let f = x("src/main/Foo.java", "class Foo { void m() {} }\n");
    assert_eq!(f.module_qn, "t.src.main");
    assert_eq!(def(&f, "Class", "Foo").qn, "t.src.main.Foo");
    assert_eq!(def(&f, "Method", "m").qn, "t.src.main.Foo.m");
    let root = x("Foo.java", "class Foo {}\n");
    assert_eq!(root.module_qn, "t");
}

/// `find_jvm_modifiers` (extract_defs.c:3938): annotations sit in the `modifiers` child.
#[test]
fn java_annotations_are_decorators() {
    let f = x(
        "A.java",
        "@Entity\nclass A {\n  @Id private long id;\n  @Override @Deprecated public String toString() { return \"\"; }\n}\n",
    );
    assert_eq!(def(&f, "Class", "A").decorators, ["@Entity"]);
    assert_eq!(def(&f, "Field", "id").decorators, ["@Id"]);
    assert_eq!(def(&f, "Method", "toString").decorators, ["@Override", "@Deprecated"]);
}

/// `find_class_member_body` (extract_defs.c:8545): an enum keeps methods and fields after `;`.
#[test]
fn java_enum_members_after_the_semicolon() {
    let f = x(
        "E.java",
        "enum E { A, B; private int n; void m() {} static class N { void k() {} } }\n",
    );
    assert!(f.defs.iter().any(|d| d.label == "Variable" && d.name == "A"));
    assert_eq!(def(&f, "Method", "m").qn, "t.E.m");
    assert_eq!(def(&f, "Field", "n").qn, "t.E.n");
    assert_eq!(def(&f, "Method", "k").qn, "t.E.N.k");
}

/// `extract_base_classes` (extract_defs.c:4757): `interface X extends A, B` holds its bases in
/// the `extends_interfaces` child.
#[test]
fn java_interface_extends_bases() {
    let f = x("I.java", "interface I extends A, B { }\n");
    assert_eq!(def(&f, "Interface", "I").bases, ["A", "B"]);
}

/// `cbm_is_exported` (helpers.c:351): an upper-case first letter exports.
#[test]
fn java_export_rule() {
    let f = x("A.java", "class A { void low() {} void High() {} }\n");
    assert!(!def(&f, "Method", "low").exported);
    assert!(def(&f, "Method", "High").exported);
}

/// `cbm_is_keyword` Java table (helpers.c:294): `System` and `String` are keywords, so a call
/// named like one is no Call.
#[test]
fn java_keyword_calls_are_dropped() {
    let f = x("A.java", "class A { void m() { String(1); helper(2); } }\n");
    assert_eq!(calls(&f), ["helper"]);
}

/// `describe_callable_reference` (extract_calls.c:4365): the callee of a method reference is a
/// call reference, and so is the type of `Type::new`. A reference in a conditional is none.
#[test]
fn java_method_references_are_usages() {
    let f = x(
        "A.java",
        "class A { void m() { list.forEach(Foo::bar); run(this::baz); Supplier<Foo> s = Foo::new; k(c ? A::x : A::y); } }\n",
    );
    let names: Vec<&str> = f.usages.iter().map(|u| u.ref_name.as_str()).collect();
    assert_eq!(names, ["bar", "baz", "Foo"]);
}

/// `parse_java_imports` (extract_imports.c:1298): a wildcard import keeps the package path.
#[test]
fn java_imports_use_the_scoped_identifier() {
    let f = x("A.java", "import static a.B.c;\nimport d.e.*;\nclass A {}\n");
    let paths: Vec<&str> = f.imports.iter().map(|i| i.module_path.as_str()).collect();
    assert_eq!(paths, ["a.B.c", "d.e"]);
    assert_eq!(f.imports[0].local_name, "c");
}

// ---- C# ----

/// `extract_class_fields` (extract_defs.c:11040): a C# field holds its type and declarator in a
/// nested `variable_declaration`; a property is a Field too.
#[test]
fn csharp_fields_and_properties() {
    let f = x(
        "A.cs",
        "class A { private int n, m; public string Name { get; set; } }\n",
    );
    assert_eq!(def(&f, "Field", "n").return_type.as_deref(), Some("int"));
    assert_eq!(def(&f, "Field", "Name").return_type.as_deref(), Some("string"));
    assert!(
        !f.defs.iter().any(|d| d.name == "m"),
        "only the first declarator is a Field"
    );
}

/// `extract_class_def` (extract_defs.c:8288): each typed parameter of a primary constructor is a
/// Field of the class.
#[test]
fn csharp_primary_constructor_parameters() {
    let f = x(
        "A.cs",
        "class P(IBar bar, int n) : Base { }\nrecord R(int X, string Y);\n",
    );
    assert_eq!(def(&f, "Field", "bar").qn, "t.A.P.bar");
    assert_eq!(def(&f, "Field", "n").return_type.as_deref(), Some("int"));
    assert_eq!(def(&f, "Field", "Y").qn, "t.A.R.Y");
    assert_eq!(def(&f, "Class", "P").bases, ["Base"]);
}

/// `find_jvm_modifiers` (extract_defs.c:3938): every `attribute_list` of a C# declaration counts.
#[test]
fn csharp_attributes_are_decorators() {
    let f = x(
        "A.cs",
        "[Serializable]\n[Obsolete(\"x\")]\nclass A { [HttpGet] void M() {} }\n",
    );
    assert_eq!(def(&f, "Class", "A").decorators, ["Serializable", "Obsolete(\"x\")"]);
    assert_eq!(def(&f, "Method", "M").decorators, ["HttpGet"]);
}

/// `cbm_conditional_block_types` (lang_specs.c:2764): a member inside `#if` is still a member.
#[test]
fn csharp_members_inside_preprocessor_blocks() {
    let f = x(
        "A.cs",
        "class A {\n#if DEBUG\n  void D() {}\n#else\n  void E() {}\n#endif\n}\n",
    );
    assert_eq!(def(&f, "Method", "D").qn, "t.A.A.D");
    assert_eq!(def(&f, "Method", "E").qn, "t.A.A.E");
}

/// `parse_csharp_imports` (extract_imports.c:2083): the right-most name is the target; the alias
/// field of the grammar is absent, so the local name is the last segment.
#[test]
fn csharp_using_forms() {
    let f = x(
        "A.cs",
        "using System;\nusing static System.Math;\nusing J = System.Text.Json;\nclass A {}\n",
    );
    let got: Vec<(&str, &str)> = f
        .imports
        .iter()
        .map(|i| (i.local_name.as_str(), i.module_path.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("System", "System"),
            ("Math", "System.Math"),
            ("Json", "System.Text.Json")
        ]
    );
}

/// `csharp_callable_value_site` (extract_usages.c:1523): a method name passed as an argument.
#[test]
fn csharp_callable_values_are_usages() {
    let f = x(
        "A.cs",
        "class A { void M() { list.ForEach(Handler); run(obj.Method); run(Gen<int>); run((H2)); run(Direct()); } }\n",
    );
    let names: Vec<&str> = f.usages.iter().map(|u| u.ref_name.as_str()).collect();
    assert_eq!(names, ["Handler", "Method", "Gen", "H2"]);
}

// ---- Kotlin ----

/// `extract_class_def` and `cbm_resolve_func_name` (extract_defs.c:7896, 788): the name is a
/// `type_identifier` or `simple_identifier` child.
#[test]
fn kotlin_names_are_child_identifiers() {
    let f = x(
        "K.kt",
        "class User(val name: String) : Base(), IFoo {\n  var n: Int = 0\n  constructor(x: Int) : this(\"a\")\n  fun display() = 1\n}\nfun top() {}\ntypealias M = Int\nval v = 1\n",
    );
    let user = def(&f, "Class", "User");
    assert_eq!(user.bases, ["Base", "IFoo"]);
    assert_eq!(def(&f, "Method", "display").qn, "t.K.User.display");
    assert_eq!(def(&f, "Method", "User").signature, "(x: Int)");
    assert_eq!(def(&f, "Function", "top").signature, "()");
    assert_eq!(def(&f, "Type", "M").qn, "t.K.M");
    let n = def(&f, "Variable", "n");
    assert_eq!((n.qn.as_str(), n.parent.as_deref()), ("t.K.n", Some("t.K.User")));
    assert_eq!(def(&f, "Variable", "v").parent, None);
}

/// `compute_class_qn` (extract_defs.c:11885): the definitions walk has no Kotlin name fallback,
/// so a nested Kotlin class is qualified by the module, not by its outer class.
#[test]
fn kotlin_nested_class_qn_keeps_the_upstream_quirk() {
    let f = x("K.kt", "class Outer {\n  class Inner { fun m() {} }\n}\n");
    assert_eq!(def(&f, "Class", "Inner").qn, "t.K.Inner");
    assert_eq!(def(&f, "Method", "m").qn, "t.K.Inner.m");
}

/// `recover_kotlin_error_classes` (extract_defs.c:12395): a class that the grammar loses inside
/// an `ERROR` node comes back with its bases.
#[test]
fn kotlin_error_node_class_recovery() {
    let f = x(
        "K.kt",
        "open class BaseNode\nclass Tree { inner class Node : BaseNode() { var value: Int = 0 } }\n",
    );
    assert!(f.parse_incomplete);
    assert_eq!(def(&f, "Class", "Node").bases, ["BaseNode"]);
}

/// `parse_kotlin_imports` (extract_imports.c:1748): the text of each `import_header`; an alias
/// stays in the module path.
#[test]
fn kotlin_imports_keep_the_alias_text() {
    let f = x("K.kt", "import a.b.C\nimport a.b.d as e\nimport x.*\nfun f() {}\n");
    let paths: Vec<&str> = f.imports.iter().map(|i| i.module_path.as_str()).collect();
    assert_eq!(paths, ["a.b.C", "a.b.d as e", "x.*"]);
}

/// `extract_scripting_callee` (extract_calls.c:533): the first child is the callee.
#[test]
fn kotlin_callee_is_the_first_child() {
    let f = x("K.kt", "fun f() { println(1); obj.go(2); make<Int>() }\n");
    assert_eq!(calls(&f), ["println", "obj.go", "make"]);
}

/// `describe_callable_reference` (extract_calls.c:4381) and `call_reference_candidate_site`
/// (extract_usages.c:1677): `::name`, a navigation member, and a direct argument are candidates;
/// `Type::class` is not.
#[test]
fn kotlin_usage_candidates() {
    let f = x(
        "K.kt",
        "fun f() { val a = ::greet; val b = obj::method; val c = Foo::class; run(h); other(x.y) }\n",
    );
    let names: Vec<&str> = f.usages.iter().map(|u| u.ref_name.as_str()).collect();
    assert_eq!(names, ["greet", "method", "h", "y"]);
}

// ---- Scala ----

/// `extract_vars_jvm` Scala case (extract_defs.c:10003) and the class variable pass.
#[test]
fn scala_class_variables_and_new() {
    let f = x(
        "S.scala",
        "class A {\n  val x = 1\n  var y: Int = 2\n  def run() = { val d = new Dog(\"d\"); a + b }\n}\n",
    );
    let x_ = def(&f, "Variable", "x");
    assert_eq!((x_.qn.as_str(), x_.parent.as_deref()), ("t.S.x", Some("t.S.A")));
    assert_eq!(calls(&f), ["Dog", "+"]);
}

/// `parse_generic_imports` (extract_imports.c:1716): the first `path` field gives the import.
#[test]
fn scala_import_keeps_the_first_path_segment() {
    let f = x(
        "S.scala",
        "import scala.collection.mutable\nimport a.b.{C, D}\nclass A\n",
    );
    let paths: Vec<&str> = f.imports.iter().map(|i| i.module_path.as_str()).collect();
    assert_eq!(paths, ["scala", "a"]);
}

/// `find_base_from_children` (extract_defs.c:4202) gives a Scala
/// `extends_clause` as one raw base upstream. Deliberate deviation
/// (`declared-implements-edges` D3, PORTING.md "Batch B2"): one base per
/// parent.
#[test]
fn scala_bases_are_the_parents() {
    let f = x("S.scala", "class A extends Base with Mixin\n");
    assert_eq!(def(&f, "Class", "A").bases, ["Base", "Mixin"]);
}

// ---- Groovy ----

/// `cbm_resolve_func_name` Groovy branch (extract_defs.c:952): the name is in the `function` field.
#[test]
fn groovy_function_and_import_forms() {
    let f = x(
        "G.groovy",
        "import groovy.json.JsonSlurper\nimport static java.lang.Math.max\nclass G { String greet() { helper(1) } }\ndef top(a) { a }\ndef v = 3\n",
    );
    assert_eq!(def(&f, "Method", "greet").qn, "t.G.G.greet");
    assert_eq!(def(&f, "Function", "top").qn, "t.G.top");
    assert_eq!(def(&f, "Variable", "v").qn, "t.G.v");
    let paths: Vec<&str> = f.imports.iter().map(|i| i.module_path.as_str()).collect();
    assert_eq!(paths, ["groovy.json.JsonSlurper", "static java.lang.Math.max"]);
    assert_eq!(calls(&f), ["helper"]);
}

// ---- Swift ----

/// `emit_class_def` Swift rule (extract_defs.c:8204): a struct is a Struct, a protocol an Interface.
#[test]
fn swift_struct_label_and_attributes() {
    let f = x(
        "S.swift",
        "@objc class C { var a: Int = 1 }\nstruct P { var x: Int }\nprotocol Q { func g() }\n",
    );
    assert_eq!(def(&f, "Class", "C").decorators, ["@objc"]);
    assert_eq!(def(&f, "Struct", "P").qn, "t.S.P");
    assert_eq!(def(&f, "Interface", "Q").qn, "t.S.Q");
    assert_eq!(def(&f, "Variable", "a").parent.as_deref(), Some("t.S.C"));
}

/// `extract_swift_callee` (extract_calls.c:430): a name or a navigation chain is the callee.
#[test]
fn swift_callee_forms() {
    let f = x("S.swift", "func f() { foo(1); a.b.c(2); let x = T() }\n");
    assert_eq!(calls(&f), ["foo", "a.b.c", "T"]);
}

// ---- Dart ----

/// `push_dart_unnamed_extension_members` (extract_defs.c:11958): members of `extension on T` are
/// file-level functions.
#[test]
fn dart_unnamed_extension_members_are_functions() {
    let f = x("d.dart", "extension on String {\n  bool shout() => this == up();\n}\n");
    assert_eq!(def(&f, "Function", "shout").qn, "t.d.shout");
    assert_eq!(calls(&f), ["up"]);
}

/// `push_boundary_scopes` Dart branch (extract_unified.c:2543): the body is a sibling of the
/// signature; the scope of the function covers it.
#[test]
fn dart_body_calls_belong_to_the_function() {
    let f = x(
        "d.dart",
        "class A {\n  void run() { helper(1); }\n}\nvoid top() { other(2); }\n",
    );
    let by: Vec<(&str, &str)> = f
        .calls
        .iter()
        .map(|c| (c.callee_name.as_str(), c.enclosing_func_qn.as_str()))
        .collect();
    assert_eq!(by, [("helper", "t.d.A.run"), ("other", "t.d.top")]);
}

/// `parse_dart_imports` (extract_imports.c:1796): the string literal of each import or export.
#[test]
fn dart_imports_and_exports() {
    let f = x(
        "d.dart",
        "import 'package:foo/bar.dart';\nimport \"dart:io\" as io;\nexport 'x.dart';\nvoid main() {}\n",
    );
    let paths: Vec<&str> = f.imports.iter().map(|i| i.module_path.as_str()).collect();
    assert_eq!(paths, ["package:foo/bar.dart", "dart:io", "x.dart"]);
}

// ---- F# ----

/// `cbm_resolve_func_name` F# branch (extract_defs.c:934): a function binding has a name; a
/// value binding has none. `emit_class_def` (extract_defs.c:8218): a primary constructor makes a Class.
#[test]
fn fsharp_names_labels_and_imports() {
    let f = x(
        "g.fs",
        "module G\nopen System.Collections\ntype A(n: int) =\n    inherit Base()\ntype C = Red | Green\nlet foo () = bar 1\nlet x = 5\n",
    );
    assert_eq!(def(&f, "Function", "foo").qn, "t.g.foo");
    assert!(!f.defs.iter().any(|d| d.name == "x"));
    assert_eq!(def(&f, "Class", "A").bases, ["Base"]);
    assert_eq!(def(&f, "Type", "C").qn, "t.g.C");
    assert_eq!(f.imports[0].module_path, "System.Collections");
    assert_eq!(calls(&f), ["bar"]);
}

// ---- Smali ----

/// `parse_smali_imports` (extract_imports.c:3589), `extract_schema_field` (extract_defs.c:11023),
/// and the Smali class and method rules: methods stay file-level functions.
#[test]
fn smali_class_fields_methods_and_imports() {
    let f = x(
        "Foo.smali",
        ".class public Lcom/example/Foo;\n.super Ljava/lang/Object;\n.implements Lcom/example/IBar;\n.field private count:I\n.method public run(I)V\n    return-void\n.end method\n",
    );
    let class = def(&f, "Class", "Lcom/example/Foo;");
    assert_eq!(class.qn, "t.Foo.Lcom/example/Foo;");
    assert_eq!(def(&f, "Field", "count").return_type.as_deref(), Some("I"));
    assert_eq!(def(&f, "Function", "run").qn, "t.Foo.run");
    let paths: Vec<&str> = f.imports.iter().map(|i| i.module_path.as_str()).collect();
    assert_eq!(paths, ["java.lang.Object", "com.example.IBar"]);
    assert_eq!(f.imports[0].local_name, "Object");
}

// ---- Apex, SOQL, SOSL ----

/// The generic member path (`extract_class_fields`, extract_defs.c:11040) reaches Apex.
#[test]
fn apex_class_fields_and_methods() {
    let f = x(
        "A.cls",
        "public class A extends B {\n  private Integer n;\n  public void run() { go(1); }\n}\n",
    );
    assert_eq!(def(&f, "Field", "n").return_type.as_deref(), Some("Integer"));
    assert_eq!(def(&f, "Method", "run").qn, "t.A.A.run");
    assert_eq!(def(&f, "Class", "A").bases, ["B"]);
}

/// A query language has no definitions and no imports.
#[test]
fn soql_and_sosl_extract_nothing() {
    for (path, src) in [
        ("a.soql", "SELECT Id FROM Account\n"),
        ("a.sosl", "FIND {test} IN ALL FIELDS\n"),
    ] {
        let f = x(path, src);
        assert!(!f.parse_incomplete);
        assert_eq!(f.defs.len(), 1, "only the Module definition");
        assert!(f.imports.is_empty() && f.calls.is_empty() && f.usages.is_empty());
    }
}
