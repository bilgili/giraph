//! Batch B9 special-case tests (US-006): one test for each upstream branch of
//! the B9 languages that no upstream test pins (`tests/parity_b9.rs` ports the
//! upstream tests). Each test cites the upstream file and line of its branch.
//! The expected values are what the pinned upstream code yields for the input.

use gg_extract::{FileFacts, LanguagePlugin, QnCtx, TablePlugin, linked_rows};

fn xl(lang: &str, path: &str, src: &str) -> FileFacts {
    let row = linked_rows()
        .into_iter()
        .find(|r| r.name == lang)
        .unwrap_or_else(|| panic!("{lang}: not linked"));
    TablePlugin(row)
        .extract(path, src.as_bytes(), &QnCtx { project: "t" })
        .unwrap_or_else(|e| panic!("{path}: extract failed: {e}"))
}

/// `(label, name)` of every definition but the Module, in order.
fn defs(f: &FileFacts) -> Vec<(&str, &str)> {
    f.defs
        .iter()
        .filter(|d| d.label != "Module")
        .map(|d| (d.label.as_str(), d.name.as_str()))
        .collect()
}

fn imports(f: &FileFacts) -> Vec<&str> {
    f.imports.iter().map(|i| i.module_path.as_str()).collect()
}

fn calls(f: &FileFacts) -> Vec<&str> {
    f.calls.iter().map(|c| c.callee_name.as_str()).collect()
}

fn qn_of<'a>(f: &'a FileFacts, name: &str) -> &'a str {
    &f.defs.iter().find(|d| d.name == name).unwrap().qn
}

// ------------------------------------------------------------------- YAML

/// `walk_variables_iter` (extract_defs.c:10700): a `block_mapping_pair` is no
/// container, so only the keys of the top-level mapping are variables, and the
/// walk reads a node's children last to first.
#[test]
fn yaml_variables_are_the_top_level_keys_in_reverse_order() {
    let f = xl("yaml", "a.yaml", "a: 1\nb:\n  c: 2\nd: 3\n");
    assert_eq!(defs(&f), [("Variable", "d"), ("Variable", "b"), ("Variable", "a")]);
    assert_eq!(qn_of(&f, "a"), "t.a.a");
}

/// `is_helm_values_file` (extract_defs.c:10439): `values.yml` too, in any
/// directory, and only the top-level keys.
#[test]
fn yaml_helm_values_yml_keeps_the_top_level_keys_in_source_order() {
    let f = xl("yaml", "deploy/chart/values.yml", "z: 1\nimage:\n  tag: x\n");
    assert_eq!(defs(&f), [("Variable", "z"), ("Variable", "image")]);
    // A file that only ends in the name is no values file.
    let g = xl("yaml", "my-values.yaml", "z: 1\nimage:\n  tag: x\n");
    assert_eq!(defs(&g), [("Variable", "image"), ("Variable", "z")]);
}

/// `yaml_is_k8s_object` (extract_defs.c:10612, 10649): a mapping with a
/// top-level `apiVersion` and `kind` has no variables; one key is not enough.
#[test]
fn yaml_kubernetes_object_has_no_variables() {
    let k8s = xl("yaml", "pod.yaml", "apiVersion: v1\nkind: Pod\nmetadata:\n  name: x\n");
    assert!(defs(&k8s).is_empty());
    let half = xl("yaml", "pod.yaml", "apiVersion: v1\nmetadata:\n  name: x\n");
    assert_eq!(defs(&half), [("Variable", "metadata"), ("Variable", "apiVersion")]);
}

/// `extract_vars_config`, YAML case (extract_defs.c:10137): the key text as
/// written, quotes included.
#[test]
fn yaml_quoted_key_keeps_its_quotes() {
    let f = xl("yaml", "a.yaml", "\"q k\": 1\n");
    assert_eq!(defs(&f), [("Variable", "\"q k\"")]);
}

// ------------------------------------------------------------------- JSON

/// `extract_json_var` (extract_defs.c:10101) and `walk_variables_iter`: the
/// pairs of one object come out last to first, then the nested objects and
/// arrays in source order; the quotes of a key are stripped.
#[test]
fn json_variables_walk_order_and_unquoted_keys() {
    let f = xl("json", "a.json", "{\"a\": 1, \"b\": {\"c\": [1, {\"d\": 2}]}}");
    assert_eq!(
        defs(&f),
        [
            ("Variable", "b"),
            ("Variable", "a"),
            ("Variable", "c"),
            ("Variable", "d")
        ]
    );
}

/// `extract_json_var`: a pair with a non-string key keeps the raw text; `_` is
/// no variable (`push_var_def_qn_doc`, extract_defs.c:9234).
#[test]
fn json_underscore_key_is_no_variable() {
    let f = xl("json", "a.json", "{\"_\": 1, \"k\": 2}");
    assert_eq!(defs(&f), [("Variable", "k")]);
}

// ------------------------------------------------------------------- TOML

/// `extract_config_class_def` (extract_defs.c:7551): a table is a Class named
/// by its key text; a dotted name stays whole. `walk_variables_iter` reads the
/// pairs of a table last to first; the module-level pairs come first.
#[test]
fn toml_tables_are_classes_and_pairs_are_variables() {
    let f = xl(
        "toml",
        "c.toml",
        "top = 1\n[server.http]\nport = 80\nhost = \"h\"\n[[hosts]]\nname = \"a\"\n",
    );
    assert_eq!(
        defs(&f),
        [
            ("Class", "server.http"),
            ("Class", "hosts"),
            ("Variable", "top"),
            ("Variable", "host"),
            ("Variable", "port"),
            ("Variable", "name"),
        ]
    );
    // The QN is the module-level QN of the name (`cbm_fqn_compute`).
    assert_eq!(qn_of(&f, "server.http"), "t.c.server.http");
}

/// `find_toml_key_name` (extract_defs.c:7378): a quoted key keeps its quotes.
#[test]
fn toml_quoted_key_keeps_its_quotes() {
    let f = xl("toml", "c.toml", "\"unusual-key\" = 1\n");
    assert_eq!(defs(&f), [("Variable", "\"unusual-key\"")]);
}

// -------------------------------------------------------------------- INI

/// `find_ini_section_name` (extract_defs.c:7477) and `qn_safe_segment`
/// (extract_defs.c:7140): the bare name from the `text` child of
/// `section_name`; a run of blanks in the QN becomes one `-`.
#[test]
fn ini_section_name_is_bare_and_the_qn_segment_is_safe() {
    let f = xl("ini", "a.ini", "[sec  ond]\nk = v\n");
    assert_eq!(defs(&f), [("Class", "sec  ond"), ("Variable", "k")]);
    assert_eq!(qn_of(&f, "sec  ond"), "t.a.sec-ond");
}

/// `extract_ini_vars` (extract_defs.c:10059): the setting name; keys outside a
/// section are variables too, last to first within the node.
#[test]
fn ini_settings_are_variables_in_reverse_order() {
    let f = xl("ini", "a.ini", "; c\nk1 = v1\nk2 = v2\n[s]\nk3 = v3\nk4 = v4\n");
    assert_eq!(
        defs(&f),
        [
            ("Class", "s"),
            ("Variable", "k2"),
            ("Variable", "k1"),
            ("Variable", "k4"),
            ("Variable", "k3"),
        ]
    );
}

// ------------------------------------------------------------- Properties

/// `extract_var_names`, Properties case (extract_defs.c:10350): the `key` of a
/// `property`; the root `file` is the module parent (helpers.c:1634).
#[test]
fn properties_keys_are_variables_in_source_order() {
    let f = xl("properties", "a.properties", "a.b=1\n# c\nc = two\n");
    assert_eq!(defs(&f), [("Variable", "a.b"), ("Variable", "c")]);
}

// --------------------------------------------------------------- Protobuf

/// `extract_class_def` (extract_defs.c:7900): message, enum, and service are
/// classes named by their `*_name` child. `compute_class_qn` has no Protobuf
/// branch, so the QN of a nested message does not extend its parent's.
#[test]
fn protobuf_class_names_and_flat_nested_qns() {
    let f = xl(
        "protobuf",
        "a.proto",
        "syntax = \"proto3\";\nmessage Outer {\n  message Inner { int32 x = 1; }\n}\nenum E { A = 0; }\nservice S { rpc Get(Outer) returns (Outer); }\n",
    );
    assert_eq!(
        defs(&f),
        [
            ("Class", "Outer"),
            ("Class", "Inner"),
            ("Class", "E"),
            ("Class", "S"),
            ("Function", "Get")
        ]
    );
    assert_eq!(qn_of(&f, "Inner"), "t.a.Inner");
}

/// `func_name_node` (extract_defs.c:241): an `rpc` is named by its `rpc_name`.
#[test]
fn protobuf_rpc_is_a_function() {
    let f = xl(
        "protobuf",
        "a.proto",
        "syntax = \"proto3\";\nservice S { rpc Get(A) returns (B); }\n",
    );
    assert!(defs(&f).contains(&("Function", "Get")));
}

/// The `import` node of Protobuf runs through `parse_spec_imports`
/// (extract_imports.c:3995): the `path` field, unquoted.
#[test]
fn protobuf_import_is_the_unquoted_path() {
    let f = xl("protobuf", "a.proto", "syntax = \"proto3\";\nimport \"other.proto\";\n");
    assert_eq!(imports(&f), ["other.proto"]);
}

// ----------------------------------------------------------------- Thrift

/// `cbm_resolve_func_name` (extract_defs.c:1147): a function or service is
/// named by its first `identifier` child. `service_definition` is a function
/// kind first, so a service is a Function and its methods are not visited.
#[test]
fn thrift_service_is_a_function_named_by_its_identifier() {
    let f = xl("thrift", "a.thrift", "service V {\n  void f()\n  i32 g()\n}\n");
    assert_eq!(defs(&f), [("Function", "V")]);
}

/// `extract_class_def` (extract_defs.c:7912): struct, union, enum, exception,
/// and interaction are classes named by their `identifier` child. A `const`
/// has no module-parent table (helpers.c:1556), so it is no variable.
#[test]
fn thrift_classes_and_constants() {
    let f = xl(
        "thrift",
        "a.thrift",
        "struct S {\n  1: i32 x\n}\nenum Color { RED = 1 }\nexception E { 1: string m }\nconst i32 K = 1\n",
    );
    assert_eq!(defs(&f), [("Class", "S"), ("Class", "Color"), ("Class", "E")]);
}

/// `parse_thrift_imports` (extract_imports.c:3358): `include` and `cpp_include`
/// statements among the children of the root; a `namespace` is no import.
#[test]
fn thrift_includes_are_imports() {
    let f = xl(
        "thrift",
        "a.thrift",
        "namespace go calc\ninclude \"common.thrift\"\ncpp_include \"x.h\"\nstruct S {\n  1: i32 x\n}\n",
    );
    assert_eq!(imports(&f), ["common.thrift", "x.h"]);
}

// ----------------------------------------------------------------- Cap'n Proto

/// `cbm_resolve_func_name` (extract_defs.c:1155) and `extract_class_def`
/// (extract_defs.c:7968): the aliased `*_identifier` children name the
/// definitions. The interface has no body node, so its method is found by the
/// walk as a Function, and the scope QN does not extend the interface's.
#[test]
fn capnp_names_by_kind() {
    let f = xl(
        "capnp",
        "a.capnp",
        "@0xbf5147cbbecf40c1;\nconst k :Int32 = 1;\nstruct S {\n  x @0 :Int32;\n}\nenum Color {\n  red @0;\n}\ninterface I {\n  f @0 (a :Int32) -> (r :Text);\n}\n",
    );
    assert_eq!(
        defs(&f),
        [("Class", "S"), ("Class", "Color"), ("Class", "I"), ("Function", "f")]
    );
    assert_eq!(qn_of(&f, "f"), "t.a.f");
}

/// `parse_capnp_imports` (extract_imports.c:3375): the `import_using` node
/// yields the path once; a bare `import_path` too.
#[test]
fn capnp_import_using_is_one_import() {
    let f = xl(
        "capnp",
        "a.capnp",
        "@0xbf5147cbbecf40c1;\nusing Common = import \"common.capnp\";\nstruct S {\n  x @0 :Int32;\n}\n",
    );
    assert_eq!(imports(&f), ["common.capnp"]);
}

// ----------------------------------------------------------------- Smithy

/// `cbm_resolve_func_name` (extract_defs.c:1147) and `extract_class_def`
/// (extract_defs.c:7912): operation, service, and resource are functions;
/// structure, union, and enum are classes; all are named by their `identifier`.
#[test]
fn smithy_shapes() {
    let f = xl(
        "smithy",
        "a.smithy",
        "namespace a.b\n\nstructure S {\n  x: String\n}\n\noperation F {}\nservice Svc {\n  version: \"1\"\n}\nenum Status {\n  ACTIVE = \"a\"\n}\n",
    );
    assert_eq!(
        defs(&f),
        [
            ("Class", "S"),
            ("Function", "F"),
            ("Function", "Svc"),
            ("Class", "Status")
        ]
    );
}

/// `parse_smithy_imports` (extract_imports.c:3706): `ns#Shape` becomes
/// `ns.Shape`, and the local name is the last segment.
#[test]
fn smithy_use_statement_is_a_dotted_import() {
    let f = xl("smithy", "a.smithy", "namespace a\nuse com.example.common#Timestamp\n");
    assert_eq!(imports(&f), ["com.example.common.Timestamp"]);
    assert_eq!(f.imports[0].local_name, "Timestamp");
}

// -------------------------------------------------------------------- WIT

/// `walk_defs` (extract_defs.c:12572): an `export` or `import` that holds no
/// `func_type` is no function; the walk descends into it. An `import` with an
/// inline interface that holds a function is a function named by the import.
#[test]
fn wit_world_items_are_functions_only_with_a_func_type() {
    let f = xl(
        "wit",
        "a.wit",
        "world w {\n  import g: func();\n  import foo: interface { x: func(); }\n  export add: func(a: u32) -> u32;\n  export i;\n}\n",
    );
    assert_eq!(defs(&f), [("Function", "g"), ("Function", "foo"), ("Function", "add")]);
}

/// `parse_wit_imports` (extract_imports.c:3676): the first `id` of the
/// `use_path` of a `use` inside an interface.
#[test]
fn wit_use_item_imports_the_leading_path_segment() {
    let f = xl("wit", "a.wit", "interface i {\n  use types.{point};\n  f: func();\n}\n");
    assert_eq!(imports(&f), ["types"]);
}

// -------------------------------------------------------------------- Pkl

/// `cbm_resolve_func_name` (extract_defs.c:1228) and `extract_class_def`
/// (extract_defs.c:7913): a method is named by the `identifier` of its
/// `methodHeader`; a class and a type alias by their `identifier`. The scope
/// QN of a method does not extend its class's. A property has no module-parent
/// table (helpers.c:1556), so it is no variable.
#[test]
fn pkl_names_and_no_module_variables() {
    let f = xl(
        "pkl",
        "a.pkl",
        "class C {\n  x: Int\n  function m(a): Int = a\n}\ntypealias T = String\nfunction f(x) = x\nfoo = 1\n",
    );
    assert_eq!(
        defs(&f),
        [("Class", "C"), ("Function", "m"), ("Class", "T"), ("Function", "f")]
    );
    assert_eq!(qn_of(&f, "m"), "t.a.m");
}

/// `extract_pkl_callee` (extract_calls.c:1203): a call has an `argumentList`; a
/// property read is no call; a qualified call keeps a plain-name receiver; a
/// receiver that is itself a call is dropped (`s.trim().lower(b)` is `lower`;
/// the inner call is `s.trim`); `new T {}` is a call of `T`; an inferred
/// `new {}` is none.
#[test]
fn pkl_callees() {
    let f = xl(
        "pkl",
        "a.pkl",
        "function f(x) = helper(x)\nread = host\nbar = new Server { port = 8080 }\nres = utils.fallback(a)\nchain = s.trim().lower(b)\nanon = new { a = 1 }\n",
    );
    assert_eq!(calls(&f), ["helper", "Server", "utils.fallback", "lower", "s.trim"]);
}

/// `parse_pkl_imports` (extract_imports.c:3312): `amends`/`extends`, `import`,
/// and import expressions; the string content, unquoted.
#[test]
fn pkl_imports() {
    let f = xl(
        "pkl",
        "a.pkl",
        "amends \"base.pkl\"\nimport \"lib.pkl\"\nx = import(\"dyn.pkl\")\n",
    );
    assert_eq!(imports(&f), ["base.pkl", "lib.pkl", "dyn.pkl"]);
}

// ---------------------------------------------------------------- Jsonnet

/// `cbm_resolve_func_name` (extract_defs.c:1025): a `bind` with `params` is
/// named by its `function` field; a value bind has no name. `local_bind` has
/// no module-parent table (helpers.c:1556), so no variable.
#[test]
fn jsonnet_function_binds_only() {
    let f = xl(
        "jsonnet",
        "a.jsonnet",
        "local f(x) = x + 1;\nlocal v = 2;\n{ c: function(y) y }\n",
    );
    assert_eq!(defs(&f), [("Function", "f")]);
}

/// `extract_jsonnet_callee` (extract_calls.c:1142): the first `id` child of a
/// `functioncall`; a callee that is a field access has none.
#[test]
fn jsonnet_functioncall_callee_is_the_first_id() {
    let f = xl("jsonnet", "a.jsonnet", "local f(x) = x;\n{ a: f(1), b: lib.g(2) }\n");
    assert_eq!(calls(&f), ["f"]);
}

/// `parse_jsonnet_imports` (extract_imports.c:3296): `import` and `importstr`
/// (`importbin` is no keyword of the vendored grammar, so the walk never sees
/// the node); the local name is the last segment after the dot.
#[test]
fn jsonnet_imports() {
    let f = xl(
        "jsonnet",
        "a.jsonnet",
        "local a = import \"lib.libsonnet\";\nlocal b = importstr \"data.txt\";\n{}\n",
    );
    assert_eq!(imports(&f), ["lib.libsonnet", "data.txt"]);
    assert_eq!(f.imports[0].local_name, "libsonnet");
}

// --------------------------------------------------------------- Hyprlang

/// `parse_hyprlang_imports` (extract_imports.c:3739): the `string` of a
/// `source` line, quotes stripped. The grammar puts the blank after `=` into an
/// unquoted string, and upstream does not trim it.
#[test]
fn hyprlang_source_is_an_import() {
    let f = xl(
        "hyprlang",
        "hyprland.conf",
        "source = ~/path/to/file.conf\nsource=\"other.conf\"\ngeneral {\n  gaps_in = 5\n}\n",
    );
    assert_eq!(imports(&f), [" ~/path/to/file.conf", "other.conf"]);
    // `path_last` (extract_imports.c:85) also splits at a dot.
    assert_eq!(f.imports[0].local_name, "conf");
}

// ---------------------------------------------------------------- GraphQL

/// `extract_class_def` (extract_defs.c:7985), `find_class_body`
/// (extract_defs.c:8498), and `extract_schema_field` (extract_defs.c:10999): the
/// `name` child names a type; its `fields_definition` holds the fields, which
/// have no `type` field in this grammar, so no return type. The wrapper
/// `type_definition` has no `name` child and names nothing. An input object
/// keeps its fields in `input_fields_definition`, so it has none.
#[test]
fn graphql_types_and_fields() {
    let f = xl(
        "graphql",
        "a.graphql",
        "type User implements Node {\n  id: ID!\n  posts(first: Int): [Post!]!\n}\ninput I { name: String! }\nenum E { A B }\nscalar Date\n",
    );
    assert_eq!(
        defs(&f),
        [
            ("Class", "User"),
            ("Field", "id"),
            ("Field", "posts"),
            ("Class", "I"),
            ("Class", "E"),
            ("Class", "Date"),
        ]
    );
    let id = f.defs.iter().find(|d| d.name == "id").unwrap();
    assert_eq!(id.qn, "t.a.User.id");
    assert_eq!(id.parent.as_deref(), Some("t.a.User"));
    assert_eq!(id.return_type, None);
}

// ----------------------------------------------------------------- Prisma

/// `extract_class_def` (extract_defs.c:7988), `find_class_body`
/// (extract_defs.c:8507), and `extract_schema_field` (extract_defs.c:11005): the
/// `identifier` child names a block; the `statement_block` holds the columns;
/// a column's `column_type` is its return type. An `enum` is an Enum whose
/// `enum_block` is no body, so its values are no definitions.
#[test]
fn prisma_blocks_and_columns() {
    let f = xl(
        "prisma",
        "a.prisma",
        "generator client {\n  provider = \"x\"\n}\nenum Role {\n  USER\n}\nmodel M {\n  id Int @id\n  name String?\n  posts Post[]\n}\n",
    );
    assert_eq!(
        f.defs
            .iter()
            .filter(|d| d.label != "Module")
            .map(|d| (d.label.as_str(), d.name.as_str(), d.return_type.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("Class", "client", None),
            ("Enum", "Role", None),
            ("Class", "M", None),
            ("Field", "id", Some("Int")),
            ("Field", "name", Some("String?")),
            ("Field", "posts", Some("Post[]")),
        ]
    );
}
