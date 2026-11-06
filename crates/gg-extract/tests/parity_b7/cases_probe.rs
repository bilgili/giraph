//! `test_grammar_probe_a.c` .. `test_grammar_probe_f.c` cases of the B7
//! languages. An upstream node count is the count of distinct QNs of the
//! definitions; an IMPORTS or SPAWNS edge is a later pass, so the import facts
//! stand for the former and the latter is N/A (a).

use super::*;

// ------------------------------------------------------------- probe_a

fn gpa_awk_functions() {
    let r = x(
        "gp",
        "stats.awk",
        "function max(a, b) {\n    return (a > b) ? a : b\n}\n\nfunction min(a, b) {\n    return (a < b) ? a : b\n}\n",
    );
    assert!(nodes(&r, "Function") >= 2);
}

fn gpa_awk_three_functions() {
    let r = x(
        "gp",
        "util.awk",
        "function trim(s) { sub(/^[ \\t]+/, \"\", s); sub(/[ \\t]+$/, \"\", s); return s }\nfunction upper(s,    i, c, r) { for(i=1;i<=length(s);i++) r=r toupper(substr(s,i,1)); return r }\nfunction repeat(s, n,    i, r) { for(i=0;i<n;i++) r=r s; return r }\n",
    );
    assert!(nodes(&r, "Function") >= 3);
}

fn gpa_awk_no_type_nodes() {
    let r = x("gp", "proc.awk", "function process(line) {\n    print line\n}\n");
    assert_eq!(type_nodes(&r), 0);
}

fn gpa_fish_function_node() {
    let r = x(
        "gp",
        "greet.fish",
        "function greet\n    set name $argv[1]\n    echo \"Hello, $name!\"\nend\n",
    );
    assert!(nodes(&r, "Function") >= 1);
}

fn gpa_fish_two_functions() {
    let r = x(
        "gp",
        "funcs.fish",
        "function say_hello\n    echo \"Hello!\"\nend\n\nfunction say_bye\n    echo \"Bye!\"\nend\n",
    );
    assert!(nodes(&r, "Function") >= 2);
}

fn gpa_fish_no_type_nodes() {
    let r = x("gp", "noop.fish", "function noop\n    true\nend\n");
    assert_eq!(type_nodes(&r), 0);
}

// ------------------------------------------------------------- probe_b

fn gpb_powershell_function_nodes() {
    let r = x(
        "lc",
        "utils.ps1",
        "function Get-Square {\n    param([double]$x)\n    return $x * $x\n}\n\nfunction Get-Cube {\n    param([double]$x)\n    return $x * (Get-Square $x)\n}\n\nfunction Test-Positive {\n    param([double]$x)\n    return $x -gt 0\n}\n",
    );
    assert_eq!(callable_nodes(&r), 3);
}

fn gpb_powershell_class_node() {
    let r = x(
        "lc",
        "shapes.ps1",
        "class Shape {\n    [string]$Name\n    Shape([string]$name) { $this.Name = $name }\n    [double] Area() { return 0.0 }\n}\n\nclass Circle : Shape {\n    [double]$Radius\n    Circle([double]$r) : base('Circle') { $this.Radius = $r }\n    [double] Area() { return [Math]::PI * $this.Radius * $this.Radius }\n}\n",
    );
    assert!(has_def(&r, "Class", "Shape"));
    assert!(has_def(&r, "Class", "Circle"));
}

fn gpb_powershell_using_import_extracted() {
    let r = x(
        "lc",
        "task.ps1",
        "using module ./MyModule\nusing namespace System.IO\nusing assembly System.Drawing\n\nfunction Invoke-Task {\n    param([string]$Path)\n    [System.IO.File]::Exists($Path)\n}\n",
    );
    assert!(has_import(&r, "./MyModule"));
    assert!(has_import(&r, "System.IO"));
    assert!(has_import(&r, "System.Drawing"));
}

const PS_ANIMALS: &str = "class Animal {\n    [string]$Name\n    Animal([string]$name) { $this.Name = $name }\n    [string] Speak() { return 'some sound' }\n}\n\nclass Dog : Animal {\n    Dog([string]$name) : base($name) {}\n    [string] Speak() { return 'Woof' }\n}\n\nclass Cat : Animal {\n    Cat([string]$name) : base($name) {}\n    [string] Speak() { return 'Meow' }\n}\n";

fn gpb_powershell_class_inheritance_extracted() {
    let r = x("lc", "animals.ps1", PS_ANIMALS);
    assert!(r.defs.iter().any(|d| !d.bases.is_empty()));
    let dog = r.defs.iter().find(|d| d.name == "Dog").expect("Dog");
    assert_eq!(dog.bases, ["Animal"]);
}

fn gpb_powershell_inherits_edge() {
    let r = x(
        "lc",
        "exceptions.ps1",
        "class AppException {\n    [string]$Message\n    AppException([string]$msg) { $this.Message = $msg }\n}\n\nclass DatabaseException : AppException {\n    DatabaseException([string]$msg) : base($msg) {}\n}\n\nclass NetworkException : AppException {\n    NetworkException([string]$msg) : base($msg) {}\n}\n",
    );
    for n in ["DatabaseException", "NetworkException"] {
        let d = r.defs.iter().find(|d| d.name == n).expect("class");
        assert_eq!(d.bases, ["AppException"]);
    }
}

// ------------------------------------------------------------- probe_c

fn gpc_starlark_function_nodes() {
    let r = x(
        "gp",
        "rules.bzl",
        "def cc_library_rule(name, srcs, deps = []):\n    native.cc_library(\n        name = name,\n        srcs = srcs,\n        deps = deps,\n    )\n\ndef cc_binary_rule(name, srcs):\n    native.cc_binary(name = name, srcs = srcs)\n",
    );
    assert!(nodes(&r, "Function") >= 2);
}

fn gpc_starlark_load_not_extracted() {
    let r = x(
        "gp",
        "BUILD.bzl",
        "load(\"@rules_cc//cc:defs.bzl\", \"cc_library\")\nload(\"//tools:build_rules.bzl\", \"my_rule\")\n\ndef my_target(name):\n    cc_library(name = name)\n",
    );
    assert!(r.imports.len() >= 2);
    assert!(has_import(&r, "@rules_cc//cc:defs.bzl"));
    assert!(has_import(&r, "//tools:build_rules.bzl"));
}

fn gpc_starlark_star_extension_function_nodes() {
    let r = x(
        "gp",
        "macros.star",
        "def format_label(name, pkg = None):\n    if pkg:\n        return \"//{}/:{}\".format(pkg, name)\n    return \":{}\".format(name)\n",
    );
    assert!(nodes(&r, "Function") >= 1);
}

fn gpc_tcl_proc_nodes() {
    let r = x(
        "gp",
        "utils.tcl",
        "proc greet {name} {\n    return \"Hello, $name\"\n}\n\nproc farewell {name} {\n    return \"Goodbye, $name\"\n}\n\nproc run {} {\n    puts [greet \"world\"]\n}\n",
    );
    assert!(nodes(&r, "Function") >= 3);
}

fn gpc_tcl_namespace_node() {
    let r = x(
        "gp",
        "math.tcl",
        "namespace eval MathUtils {\n    proc add {a b} { expr {$a + $b} }\n    proc mul {a b} { expr {$a * $b} }\n}\n",
    );
    assert!(has_def(&r, "Class", "MathUtils"));
    assert!(has_def(&r, "Function", "add"));
}

fn gpc_tcl_source_not_extracted() {
    let r = x(
        "gp",
        "main.tcl",
        "source lib/utils.tcl\nsource lib/config.tcl\npackage require http\n\nproc run {} { puts \"running\" }\n",
    );
    assert!(r.imports.len() >= 2);
    assert!(has_import(&r, "lib/utils.tcl"));
    assert!(has_import(&r, "lib/config.tcl"));
}

fn gpc_zsh_function_nodes() {
    let r = x(
        "gp",
        "deploy.zsh",
        "function check_deps {\n  command -v docker || return 1\n  command -v kubectl || return 1\n}\n\nfunction build_image {\n  docker build -t myapp:latest .\n}\n\nfunction deploy {\n  check_deps && build_image\n  kubectl apply -f k8s/\n}\n",
    );
    assert!(nodes(&r, "Function") >= 3);
}

fn gpc_zsh_function_shorthand() {
    let r = x(
        "gp",
        "test_hooks.zsh",
        "setup() {\n  echo \"setting up\"\n}\n\nteardown() {\n  echo \"tearing down\"\n}\n",
    );
    assert!(nodes(&r, "Function") >= 2);
}

fn gpc_zsh_source_not_extracted() {
    let r = x(
        "gp",
        "main.zsh",
        "source ~/.zshrc\nsource lib/utils.zsh\n. lib/helpers.zsh\n\nfunction run {\n  echo \"running\"\n}\n",
    );
    assert!(r.imports.len() >= 2);
    assert!(has_import(&r, "lib/utils.zsh"));
    assert!(has_import(&r, "lib/helpers.zsh"));
}

// ------------------------------------------------------------- probe_d

fn gpd_assembly_label_function() {
    let r = x("gpd", "add.s", ".global add\nadd:\n    add x0, x0, x1\n    ret\n");
    assert!(nodes(&r, "Function") >= 1);
}

fn gpd_assembly_multiple_labels() {
    let r = x(
        "gpd",
        "math.s",
        ".global square\nsquare:\n    mul x0, x0, x0\n    ret\n\n.global negate\nnegate:\n    neg x0, x0\n    ret\n",
    );
    assert!(nodes(&r, "Function") >= 2);
}

fn gpd_assembly_no_type_nodes() {
    let r = x("gpd", "noop.s", ".global noop\nnoop:\n    ret\n");
    assert_eq!(type_nodes(&r), 0);
}

fn gpd_bicep_function() {
    let r = x(
        "gpd",
        "funcs.bicep",
        "func greet(name string) string => 'Hello, ${name}!'\n\nfunc square(n int) int => n * n\n",
    );
    assert!(nodes(&r, "Function") >= 1);
}

fn gpd_bicep_resource_node() {
    let r = x(
        "gpd",
        "storage.bicep",
        "resource storageAccount 'Microsoft.Storage/storageAccounts@2021-02-01' = {\n  name: 'mystorage'\n  location: 'eastus'\n  kind: 'StorageV2'\n  sku: {\n    name: 'Standard_LRS'\n  }\n}\n",
    );
    assert!(has_def(&r, "Class", "storageAccount"));
}

fn gpd_bicep_module_import() {
    let r = x(
        "gpd",
        "main.bicep",
        "module storage './storage.bicep' = {\n  name: 'storageDeploy'\n}\n",
    );
    assert!(has_def(&r, "Class", "storage"));
    assert!(has_import(&r, "./storage.bicep"));
}

fn gpd_nasm_label_function() {
    let r = x(
        "gpd",
        "add.nasm",
        "global add\nadd:\n    mov eax, edi\n    add eax, esi\n    ret\n",
    );
    assert!(nodes(&r, "Function") >= 1);
}

fn gpd_nasm_struc_node() {
    let r = x(
        "gpd",
        "point.nasm",
        "struc Point\n    .x: resd 1\n    .y: resd 1\nendstruc\n\nglobal get_x\nget_x:\n    mov eax, [edi + Point.x]\n    ret\n",
    );
    assert!(has_def(&r, "Class", "Point"));
}

fn gpd_nasm_include_edge() {
    let r = x(
        "gpd",
        "main.nasm",
        "%include \"utils.nasm\"\n\nglobal run\nrun:\n    call double\n    ret\n",
    );
    assert!(has_import(&r, "utils.nasm"));
    // The call in the label body belongs to the label.
    let c = r.calls.iter().find(|c| c.callee_name == "double").expect("call double");
    assert_eq!(c.enclosing_func_qn, "gpd.main.run");
}

// ------------------------------------------------------------- probe_e

fn gpe_jinja2_no_crash_j2() {
    let r = x(
        "gp",
        "config.j2",
        "{% if env == 'production' %}\ndatabase_url: {{ db_url }}\n{% else %}\ndatabase_url: sqlite:///dev.db\n{% endif %}\n",
    );
    assert!(has_def(&r, "Module", "config.j2"));
}

fn gpe_jinja2_extends_no_imports_edge() {
    let base = x(
        "gp",
        "base.html.jinja2",
        "<!DOCTYPE html>\n<html>\n<head>{% block head %}{% endblock %}</head>\n<body>{% block body %}{% endblock %}</body>\n</html>\n",
    );
    let page = x(
        "gp",
        "page.html.jinja2",
        "{% extends \"base.html.jinja2\" %}\n{% block head %}<title>Page</title>{% endblock %}\n{% block body %}<h1>Hello</h1>{% endblock %}\n",
    );
    assert!(base.imports.is_empty());
    assert!(page.imports.is_empty());
}

fn gpe_jinja2_macro_no_crash() {
    let r = x(
        "gp",
        "macros.jinja",
        "{% macro render_field(field, label='') %}\n  <div class=\"field\">\n    {% if label %}<label>{{ label }}</label>{% endif %}\n    {{ field }}\n  </div>\n{% endmacro %}\n\n{% macro render_errors(field) %}\n  {% for error in field.errors %}\n    <span class=\"error\">{{ error }}</span>\n  {% endfor %}\n{% endmacro %}\n",
    );
    assert!(has_def(&r, "Module", "macros.jinja"));
}

// ------------------------------------------------------------- probe_f

fn gpf_hcl_resource_nodes() {
    let r = x(
        "gp",
        "main.tf",
        "resource \"aws_s3_bucket\" \"my_bucket\" {\n  bucket = \"my-tf-test-bucket\"\n  acl    = \"private\"\n}\n",
    );
    assert!(has_def(&r, "Module", "main.tf"));
    assert!(has_def(&r, "Class", "resource.aws_s3_bucket.my_bucket"));
}

fn gpf_hcl_class_node() {
    let r = x(
        "gp",
        "infra.hcl",
        "resource \"aws_instance\" \"web\" {\n  ami           = \"ami-0c55b159cbfafe1f0\"\n  instance_type = \"t2.micro\"\n}\n\nresource \"aws_instance\" \"db\" {\n  ami           = \"ami-0c55b159cbfafe1f0\"\n  instance_type = \"t2.small\"\n}\n",
    );
    assert_eq!(type_nodes(&r), 2);
}

fn gpf_hcl_module_block_node() {
    let r = x(
        "gp",
        "modules.tf",
        "module \"vpc\" {\n  source  = \"terraform-aws-modules/vpc/aws\"\n  version = \"3.14.0\"\n  cidr    = \"10.0.0.0/16\"\n}\n\nmodule \"eks\" {\n  source          = \"terraform-aws-modules/eks/aws\"\n  version         = \"18.26.6\"\n  cluster_name    = \"my-eks-cluster\"\n}\n",
    );
    // Module, plus one Class per top-level block.
    assert!(r.defs.len() >= 3);
    assert!(has_def(&r, "Class", "module.vpc"));
    assert!(has_def(&r, "Class", "module.eks"));
}

fn gpf_hcl_no_spurious_imports() {
    let vars = x(
        "gp",
        "vars.hcl",
        "variable \"region\" {\n  default = \"us-east-1\"\n}\n",
    );
    let main = x(
        "gp",
        "main.tf",
        "resource \"aws_s3_bucket\" \"b\" {\n  bucket = \"test\"\n}\n",
    );
    assert!(vars.imports.is_empty());
    assert!(main.imports.is_empty());
}

fn gpf_hcl_nested_blocks_are_not_classes() {
    let r = x(
        "gp",
        "main.tf",
        "resource \"google_container_cluster\" \"main\" {\n  name = \"main\"\n  addons_config {\n    http_load_balancing { disabled = false }\n  }\n  dynamic \"node_pool\" {\n    for_each = var.pools\n    content {\n      name = node_pool.value.name\n    }\n  }\n  lifecycle {\n    ignore_changes = [node_pool]\n  }\n}\n",
    );
    assert_eq!(type_nodes(&r), 1);
}

fn gpf_tofu_file_indexed() {
    let r = x(
        "gp",
        "main.tofu",
        "resource \"aws_s3_bucket\" \"logs\" {\n  bucket = \"logs\"\n}\n",
    );
    assert_eq!(type_nodes(&r), 1);
}

fn gpf_tfvars_file_indexed() {
    let r = x(
        "gp",
        "prod.tfvars",
        "region       = \"europe-west1\"\nnode_count   = 3\n",
    );
    assert!(nodes(&r, "Variable") >= 2);
}

fn gpf_terraform_module_files_extract_no_generic_refs() {
    let src = "locals {\n  watched = [1]\n  result = length(watched)\n}\n";
    let tf = x("probe", "main.tf", src);
    let tofu = x("probe", "main.tofu", src);
    let hcl = x("probe", "main.hcl", src);
    for r in [&tf, &tofu] {
        assert!(r.calls.is_empty());
        assert!(r.usages.is_empty());
        assert!(!r.defs.is_empty());
    }
    assert!(!hcl.calls.is_empty());
}

fn gpf_nix_attrset_node() {
    let r = x(
        "gp",
        "default.nix",
        "{ pkgs ? import <nixpkgs> {} }:\n\npkgs.stdenv.mkDerivation {\n  pname = \"mypackage\";\n  version = \"1.0.0\";\n  src = ./src;\n  buildInputs = [ pkgs.gcc pkgs.make ];\n  buildPhase = \"make\";\n  installPhase = \"make install\";\n}\n",
    );
    assert!(has_def(&r, "Module", "default.nix"));
}

fn gpf_nix_let_binding() {
    let r = x(
        "gp",
        "lib.nix",
        "let\n  double = x: x * 2;\n  square = x: x * x;\n  cube   = x: x * x * x;\nin {\n  inherit double square cube;\n}\n",
    );
    assert_eq!(nodes(&r, "Function"), 3);
}

fn gpf_nix_import_edge() {
    let r = x(
        "gp",
        "default.nix",
        "let utils = import ./utils.nix;\nin { result = utils.double 21; }\n",
    );
    assert!(has_import(&r, "./utils.nix"));
}

fn gpf_nickel_record_node() {
    let r = x(
        "gp",
        "config.ncl",
        "{\n  server = {\n    host = \"localhost\",\n    port = 8080,\n  },\n  database = {\n    name = \"mydb\",\n    max_connections = 10,\n  },\n}\n",
    );
    assert!(has_def(&r, "Module", "config.ncl"));
}

fn gpf_nickel_let_fn() {
    let r = x(
        "gp",
        "lib.ncl",
        "let double = fun x => x * 2 in\nlet square = fun x => x * x in\n{ double, square }\n",
    );
    assert!(has_def(&r, "Function", "double"));
    assert!(has_def(&r, "Function", "square"));
}

fn gpf_nickel_import_edge() {
    let r = x(
        "gp",
        "main.ncl",
        "let utils = import \"utils.ncl\" in\n{ result = utils.double 21 }\n",
    );
    assert!(has_import(&r, "utils.ncl"));
}

fn gpf_cmake_function_node() {
    let r = x(
        "gp",
        "CMakeLists.txt",
        "cmake_minimum_required(VERSION 3.16)\nproject(MyProject)\n\nfunction(add_test_target name)\n  add_executable(${name} ${name}.cpp)\n  target_link_libraries(${name} PRIVATE gtest)\nendfunction()\n",
    );
    assert!(has_def(&r, "Function", "add_test_target"));
}

fn gpf_cmake_macro_node() {
    let r = x(
        "gp",
        "helpers.cmake",
        "macro(print_var varname)\n  message(STATUS \"${varname} = ${${varname}}\")\nendmacro()\n\nfunction(setup_target name)\n  add_library(${name} STATIC)\nendfunction()\n",
    );
    assert!(has_def(&r, "Function", "print_var"));
    assert!(has_def(&r, "Function", "setup_target"));
}

fn gpf_cmake_include_edge() {
    let r = x(
        "gp",
        "CMakeLists.txt",
        "cmake_minimum_required(VERSION 3.16)\nproject(Foo)\ninclude(helpers.cmake)\ncheck_compiler()\n",
    );
    assert!(has_import(&r, "helpers.cmake"));
}

fn gpf_cmake_subdirectory_edge() {
    let r = x(
        "gp",
        "CMakeLists.txt",
        "cmake_minimum_required(VERSION 3.16)\nproject(Root)\nadd_subdirectory(lib)\n",
    );
    assert!(has_import(&r, "lib"));
}

fn gpf_makefile_target_nodes() {
    let r = x(
        "gp",
        "Makefile",
        ".PHONY: all build test clean\n\nall: build\n\nbuild:\n\tgcc -o myapp main.c utils.c\n\ntest:\n\t./run_tests.sh\n\nclean:\n\trm -f myapp *.o\n",
    );
    assert_eq!(nodes(&r, "Function"), 4);
    // `.PHONY` is a directive, not a rule def.
    assert!(!has_def_any(&r, ".PHONY"));
}

fn gpf_makefile_pattern_rule() {
    let r = x(
        "gp",
        "rules.mk",
        "CC = gcc\nCFLAGS = -Wall -Wextra -O2\n\n%.o: %.c\n\t$(CC) $(CFLAGS) -c $< -o $@\n\ninstall:\n\tcp myapp /usr/local/bin/\n",
    );
    assert!(has_def(&r, "Function", "%.o"));
    assert!(has_def(&r, "Function", "install"));
}

fn gpf_makefile_include_edge() {
    let r = x(
        "gp",
        "Makefile",
        "include common.mk\n\nall:\n\t$(CC) $(CFLAGS) -o myapp main.c\n",
    );
    assert!(has_import(&r, "common.mk"));
}

/// The extraction half of `probe_make_rules_have_a_node_per_target`
/// (`gpf_make_model`): the `fn` lines and the `import` lines.
fn gpf_make_rules_have_a_node_per_target() {
    let r = x(
        "t",
        "Makefile",
        "include mk/tools.mk\n-include mk/opt.mk $(VAR)/x.mk\n\n.PHONY: up down\nup down: deps\n\t./hack/deploy.sh\n\nkind-% seed-%:\n\techo pattern\n\nsingle:\n\techo one\n\nup kind-%: export MODE := fast\nonly-var: private Y = 1\n",
    );
    let mut fns: Vec<String> = r
        .defs
        .iter()
        .filter(|d| d.label == "Function")
        .map(|d| format!("fn Makefile:{} {}-{}", d.name, d.start_line, d.end_line))
        .collect();
    fns.sort();
    assert_eq!(
        fns,
        [
            "fn Makefile:down 5-8",
            "fn Makefile:kind-% 8-11",
            "fn Makefile:seed-% 8-11",
            "fn Makefile:single 11-14",
            "fn Makefile:up 5-8",
        ]
    );
    let imports: Vec<(&str, &str)> = r
        .imports
        .iter()
        .map(|i| (i.local_name.as_str(), i.module_path.as_str()))
        .collect();
    assert_eq!(imports, [("tools.mk", "mk/tools.mk"), ("opt.mk", "mk/opt.mk")]);
    let opt = x("t", "mk/opt.mk", "opt:\n\techo opt\n");
    assert!(has_def(&opt, "Function", "opt"));
    let tools = x("t", "mk/tools.mk", "tool:\n\techo tool\n");
    assert!(has_def(&tools, "Function", "tool"));
}

fn gpf_meson_project_node() {
    let r = x(
        "gp",
        "meson.build",
        "project('myapp', 'c',\n  version: '1.0.0',\n  default_options: ['warning_level=2'])\n\nexecutable('myapp',\n  sources: ['main.c', 'utils.c'],\n  install: true)\n",
    );
    assert!(has_def(&r, "Module", "meson.build"));
    assert!(has_call(&r, "project"));
    assert!(has_call(&r, "executable"));
}

fn gpf_meson_subdir_edge() {
    let r = x("gp", "meson.build", "project('root', 'c')\nsubdir('lib')\n");
    assert!(has_import(&r, "lib"));
}

fn gpf_gn_executable_node() {
    let r = x(
        "gp",
        "BUILD.gn",
        "executable(\"myapp\") {\n  sources = [\n    \"main.cc\",\n    \"utils.cc\",\n  ]\n  deps = [ \"//third_party/base\" ]\n}\n",
    );
    assert!(has_def(&r, "Module", "BUILD.gn"));
    assert!(has_call(&r, "executable"));
}

fn gpf_gn_library_targets() {
    let r = x(
        "gp",
        "lib.gn",
        "static_library(\"crypto\") {\n  sources = [ \"crypto.cc\", \"sha256.cc\" ]\n}\n\nshared_library(\"net\") {\n  sources = [ \"net.cc\", \"socket.cc\" ]\n}\n",
    );
    assert!(has_call(&r, "static_library"));
    assert!(has_call(&r, "shared_library"));
}

fn gpf_gn_import_edge() {
    let r = x(
        "gp",
        "BUILD.gn",
        "import(\"//build/common.gni\")\n\ncc_binary(\"myapp\") {\n  sources = [ \"main.cc\" ]\n}\n",
    );
    assert!(has_import(&r, "//build/common.gni"));
}

fn gpf_just_recipe_nodes() {
    let r = x(
        "gp",
        "justfile",
        "build:\n  cargo build --release\n\ntest:\n  cargo test\n\nclean:\n  cargo clean\n\nfmt:\n  cargo fmt\n",
    );
    assert_eq!(nodes(&r, "Function"), 4);
}

fn gpf_just_import_edge() {
    let r = x("gp", "justfile", "import 'common.just'\n\nbuild:\n  cargo build\n");
    assert!(has_import(&r, "common.just"));
}

fn gpf_bitbake_recipe_node() {
    let r = x(
        "gp",
        "mypackage_1.0.bb",
        "DESCRIPTION = \"A simple test package\"\nHOMEPAGE = \"https://example.com\"\nLICENSE = \"MIT\"\nLIC_FILES_CHKSUM = \"file://COPYING;md5=abc123\"\n\nSRC_URI = \"https://example.com/mypackage-1.0.tar.gz\"\n\ndo_compile() {\n  make\n}\n\ndo_install() {\n  install -d ${D}${bindir}\n  install -m 0755 myapp ${D}${bindir}/\n}\n",
    );
    assert!(has_def(&r, "Function", "do_compile"));
    assert!(has_def(&r, "Function", "do_install"));
}

fn gpf_bitbake_bbclass_node() {
    let r = x(
        "gp",
        "cmake.bbclass",
        "# CMake class for BitBake\nEXTRA_OECMAKE ?= \"\"\n\ncmake_do_configure() {\n  cmake -DCMAKE_INSTALL_PREFIX=${prefix} ${EXTRA_OECMAKE} ${S}\n}\n\ncmake_do_compile() {\n  make ${EXTRA_OEMAKE}\n}\n\nEXPORT_FUNCTIONS do_configure do_compile\n",
    );
    assert!(has_def(&r, "Module", "cmake.bbclass"));
    assert!(has_def(&r, "Function", "cmake_do_configure"));
}

fn gpf_bitbake_require_edge() {
    let r = x(
        "gp",
        "mypackage_1.0.bb",
        "require mypackage.inc\n\nPV = \"1.0\"\n\ndo_compile() {\n  make\n}\n",
    );
    assert!(has_import(&r, "mypackage.inc"));
}

fn gpf_kconfig_config_entries() {
    let r = x(
        "gp",
        "Kconfig",
        "config MYDRV\n  tristate \"My Driver\"\n  depends on PCI\n  help\n    Enable this driver for My Device.\n\nconfig MYDRV_DEBUG\n  bool \"Enable debug output\"\n  depends on MYDRV\n  default n\n",
    );
    assert!(has_def(&r, "Class", "MYDRV"));
    assert!(has_def(&r, "Class", "MYDRV_DEBUG"));
}

fn gpf_kconfig_menu_block() {
    let r = x(
        "gp",
        "Kconfig",
        "menu \"Network Support\"\n\nconfig NET\n  bool \"Networking support\"\n\nconfig INET\n  bool \"TCP/IP networking\"\n  depends on NET\n\nendmenu\n",
    );
    assert!(has_def(&r, "Class", "NET"));
    assert!(has_def(&r, "Class", "INET"));
}

fn gpf_kconfig_source_edge() {
    let r = x(
        "gp",
        "Kconfig",
        "mainmenu \"Linux Kernel Configuration\"\n\nsource \"drivers/Kconfig\"\n",
    );
    assert!(has_import(&r, "drivers/Kconfig"));
}

pub fn cases() -> Vec<Case> {
    const NODE_NOTE: &str = "the store node count is the distinct QNs of the defs (a)";
    vec![
        port_note("gpa:274", "probe_awk_functions", "AWK", gpa_awk_functions, NODE_NOTE),
        port_note(
            "gpa:290",
            "probe_awk_three_functions",
            "AWK",
            gpa_awk_three_functions,
            NODE_NOTE,
        ),
        port_note(
            "gpa:302",
            "probe_awk_no_type_nodes",
            "AWK",
            gpa_awk_no_type_nodes,
            NODE_NOTE,
        ),
        port_note(
            "gpa:848",
            "probe_fish_function_node",
            "Fish",
            gpa_fish_function_node,
            NODE_NOTE,
        ),
        port_note(
            "gpa:863",
            "probe_fish_two_functions",
            "Fish",
            gpa_fish_two_functions,
            NODE_NOTE,
        ),
        port_note(
            "gpa:879",
            "probe_fish_no_type_nodes",
            "Fish",
            gpa_fish_no_type_nodes,
            NODE_NOTE,
        ),
        port_note(
            "gpb:865",
            "powershell_function_nodes",
            "PowerShell",
            gpb_powershell_function_nodes,
            NODE_NOTE,
        ),
        port_note(
            "gpb:887",
            "powershell_class_node",
            "PowerShell",
            gpb_powershell_class_node,
            NODE_NOTE,
        ),
        port(
            "gpb:907",
            "powershell_using_import_extracted",
            "PowerShell",
            gpb_powershell_using_import_extracted,
        ),
        port(
            "gpb:926",
            "powershell_class_inheritance_extracted",
            "PowerShell",
            gpb_powershell_class_inheritance_extracted,
        ),
        port_note(
            "gpb:957",
            "powershell_inherits_edge",
            "PowerShell",
            gpb_powershell_inherits_edge,
            "the INHERITS edge is graph::build's; the base names are asserted (a)",
        ),
        port_note(
            "gpc:493",
            "starlark_function_nodes",
            "Starlark",
            gpc_starlark_function_nodes,
            NODE_NOTE,
        ),
        port(
            "gpc:514",
            "starlark_load_not_extracted",
            "Starlark",
            gpc_starlark_load_not_extracted,
        ),
        port_note(
            "gpc:529",
            "starlark_star_extension_function_nodes",
            "Starlark",
            gpc_starlark_star_extension_function_nodes,
            NODE_NOTE,
        ),
        port_note("gpc:634", "tcl_proc_nodes", "Tcl", gpc_tcl_proc_nodes, NODE_NOTE),
        port_note(
            "gpc:655",
            "tcl_namespace_node",
            "Tcl",
            gpc_tcl_namespace_node,
            NODE_NOTE,
        ),
        port(
            "gpc:671",
            "tcl_source_not_extracted",
            "Tcl",
            gpc_tcl_source_not_extracted,
        ),
        port_note(
            "gpc:903",
            "zsh_function_nodes",
            "Zsh",
            gpc_zsh_function_nodes,
            NODE_NOTE,
        ),
        port_note(
            "gpc:926",
            "zsh_function_shorthand",
            "Zsh",
            gpc_zsh_function_shorthand,
            NODE_NOTE,
        ),
        port(
            "gpc:943",
            "zsh_source_not_extracted",
            "Zsh",
            gpc_zsh_source_not_extracted,
        ),
        port_note(
            "gpd:260",
            "probe_assembly_label_function",
            "Assembly",
            gpd_assembly_label_function,
            NODE_NOTE,
        ),
        port_note(
            "gpd:273",
            "probe_assembly_multiple_labels",
            "Assembly",
            gpd_assembly_multiple_labels,
            NODE_NOTE,
        ),
        port_note(
            "gpd:291",
            "probe_assembly_no_type_nodes",
            "Assembly",
            gpd_assembly_no_type_nodes,
            NODE_NOTE,
        ),
        port_note(
            "gpd:313",
            "probe_bicep_function",
            "Bicep",
            gpd_bicep_function,
            NODE_NOTE,
        ),
        port_note(
            "gpd:327",
            "probe_bicep_resource_node",
            "Bicep",
            gpd_bicep_resource_node,
            NODE_NOTE,
        ),
        port_note(
            "gpd:345",
            "probe_bicep_module_import",
            "Bicep",
            gpd_bicep_module_import,
            "the IMPORTS edge is the resolver's; the import fact is asserted (a)",
        ),
        port_note(
            "gpd:926",
            "probe_nasm_label_function",
            "NASM",
            gpd_nasm_label_function,
            NODE_NOTE,
        ),
        port_note(
            "gpd:942",
            "probe_nasm_struc_node",
            "NASM",
            gpd_nasm_struc_node,
            NODE_NOTE,
        ),
        port_note(
            "gpd:961",
            "probe_nasm_include_edge",
            "NASM",
            gpd_nasm_include_edge,
            "the IMPORTS edge is the resolver's; the import fact and the call scope are asserted (a)",
        ),
        port_note(
            "gpe:1184",
            "probe_jinja2_no_crash_j2",
            "Jinja2",
            gpe_jinja2_no_crash_j2,
            NODE_NOTE,
        ),
        port(
            "gpe:1198",
            "probe_jinja2_extends_no_imports_edge",
            "Jinja2",
            gpe_jinja2_extends_no_imports_edge,
        ),
        port_note(
            "gpe:1220",
            "probe_jinja2_macro_no_crash",
            "Jinja2",
            gpe_jinja2_macro_no_crash,
            NODE_NOTE,
        ),
        port_note(
            "gpf:189",
            "probe_hcl_resource_nodes",
            "HCL",
            gpf_hcl_resource_nodes,
            NODE_NOTE,
        ),
        port_note("gpf:203", "probe_hcl_class_node", "HCL", gpf_hcl_class_node, NODE_NOTE),
        port_note(
            "gpf:224",
            "probe_hcl_module_block_node",
            "HCL",
            gpf_hcl_module_block_node,
            NODE_NOTE,
        ),
        na(
            "gpf:247",
            "probe_hcl_infra_maps_edge",
            "HCL",
            'a',
            "asserts an INFRA_MAPS edge to a Route node (`infra_maps`); routes and infrastructure bindings are dropped fields (design D4)",
        ),
        port(
            "gpf:264",
            "probe_hcl_no_spurious_imports",
            "HCL",
            gpf_hcl_no_spurious_imports,
        ),
        port_note(
            "gpf:286",
            "probe_hcl_nested_blocks_are_not_classes",
            "HCL",
            gpf_hcl_nested_blocks_are_not_classes,
            NODE_NOTE,
        ),
        port_note(
            "gpf:309",
            "probe_tofu_file_indexed",
            "HCL",
            gpf_tofu_file_indexed,
            NODE_NOTE,
        ),
        port_note(
            "gpf:320",
            "probe_tfvars_file_indexed",
            "HCL",
            gpf_tfvars_file_indexed,
            NODE_NOTE,
        ),
        na(
            "gpf:911",
            "probe_tfvars_values_mint_no_route",
            "HCL",
            'a',
            "asserts the graph holds no Route for a `.tfvars` string value (`gpf_graph_mentions`); routes are a dropped field (design D4)",
        ),
        na(
            "gpf:1726",
            "probe_mcp_trace_deploy",
            "Bash",
            'a',
            "asserts `trace_path mode=deploy` over DEPLOYS and SPAWNS edges; the MCP trace tool and the infrastructure passes are not in v1 (design D4)",
        ),
        na(
            "gpf:2016",
            "probe_image_without_registry_host_stays_unknown",
            "Dockerfile",
            'a',
            "asserts Image nodes and their registry property built from FROM lines, K8s containers, and compose services; image nodes are a dropped infrastructure pass (design D4)",
        ),
        na(
            "gpf:2052",
            "probe_dockerfile_variants_are_dockerfiles",
            "Dockerfile",
            'a',
            "asserts Image nodes (`GPF_ASSERT_IMAGES`) of variant-named build files; the variant name rule is in lang:553 and the QN rule is in the FQN tests",
        ),
        na(
            "gpf:2074",
            "probe_dockerfile_entrypoint_runs",
            "Dockerfile",
            'a',
            "asserts SPAWNS edges from a Dockerfile entrypoint to scripts, Go mains, and Process nodes (`GPF_ASSERT_RUNS`); the process-spawn pass is dropped (design D4)",
        ),
        na(
            "gpf:2288",
            "probe_shell_docker_builds_build_images",
            "Bash",
            'a',
            "asserts BUILDS edges from container build commands to Image nodes; process-spawn and image facts are dropped (design D4)",
        ),
        na(
            "gpf:2467",
            "probe_container_env_sets_scoped_envvars",
            "Dockerfile",
            'a',
            "asserts EnvVar nodes and env_set edges of Dockerfile, K8s, and compose environments (`gpf_env_setters`); environment accesses are a dropped field (design D4)",
        ),
        na(
            "gpf:2885",
            "probe_terraform_refs_resolve_in_their_module",
            "HCL",
            'a',
            "asserts USAGE and DEPENDS_ON edges between Terraform blocks (`gpf_tf_refs`); the Terraform pass (pass_terraform.c) is not in v1 (design D4)",
        ),
        port_note(
            "gpf:2936",
            "probe_terraform_module_files_extract_no_generic_refs",
            "HCL",
            gpf_terraform_module_files_extract_no_generic_refs,
            "the usage counts are dropped value usages; the call counts and defs are asserted (a)",
        ),
        na(
            "gpf:2997",
            "probe_terraform_module_calls_import_their_source",
            "HCL",
            'a',
            "asserts IMPORTS edges to a Folder and USAGE edges to outputs (`gpf_tf_modules`); the Terraform pass is not in v1 (design D4)",
        ),
        na(
            "gpf:3072",
            "probe_terraform_tfvars_override_their_variables",
            "HCL",
            'a',
            "asserts OVERRIDES edges from `.tfvars` Variables to `variable` blocks; the Terraform pass is not in v1 (design D4)",
        ),
        na(
            "gpf:3132",
            "probe_terragrunt_units_compose_their_files",
            "HCL",
            'a',
            "asserts Terragrunt IMPORTS and DEPENDS_ON edges between units; the Terraform pass is not in v1 (design D4)",
        ),
        na(
            "gpf:3288",
            "probe_terraform_kubernetes_objects_are_resources",
            "HCL",
            'a',
            "asserts K8s Resource nodes and DEPLOYS edges minted from kubernetes_* blocks; the infrastructure pass is not in v1 (design D4)",
        ),
        na(
            "gpf:3583",
            "probe_ansible_kube_tasks_deploy_their_templates",
            "Bash",
            'a',
            "asserts DEPLOYS edges from Ansible tasks to templates; an Ansible YAML pass, no B7 language branch (design D4)",
        ),
        na(
            "gpf:3696",
            "probe_script_http_request_calls_its_route",
            "Bash",
            'a',
            "asserts HTTP_CALLS edges from curl and wget commands to Route nodes; routes and call arguments are dropped fields (design D4)",
        ),
        na(
            "gpf:3855",
            "probe_shell_kubectl_deploys_what_it_applies",
            "Bash",
            'a',
            "asserts DEPLOYS edges from kubectl commands to manifests; the process-spawn and infrastructure passes are dropped (design D4)",
        ),
        na(
            "gpf:3892",
            "probe_shell_helm_deploys_its_chart",
            "Bash",
            'a',
            "asserts DEPLOYS edges from helm commands to Chart nodes; the process-spawn and infrastructure passes are dropped (design D4)",
        ),
        na(
            "gpf:3933",
            "probe_shell_paths_follow_the_script",
            "Bash",
            'a',
            "asserts constant propagation of shell paths into DEPLOYS edges; the process-spawn pass is dropped (design D4)",
        ),
        na(
            "gpf:3976",
            "probe_shell_programs_by_path_spawn",
            "Bash",
            'a',
            "asserts SPAWNS edges to Process nodes (`GPF_ASSERT_SPAWNS`); the process-spawn pass is dropped (design D4)",
        ),
        na(
            "gpf:4005",
            "probe_make_programs_by_path_spawn",
            "Makefile",
            'a',
            "asserts SPAWNS edges from Make recipes to Process nodes (`GPF_ASSERT_SPAWNS`); the process-spawn pass is dropped (design D4)",
        ),
        na(
            "gpf:4055",
            "probe_ci_and_scripts_run_scripts",
            "Bash",
            'a',
            "asserts SPAWNS edges from scripts and CI steps to scripts; the process-spawn pass is dropped (design D4)",
        ),
        port_note(
            "gpf:4183",
            "probe_make_rules_have_a_node_per_target",
            "Makefile",
            gpf_make_rules_have_a_node_per_target,
            "the `fn` and `import` model is asserted; the SPAWNS edges (`GPF_ASSERT_RUNS`) are a dropped pass (a)",
        ),
        na(
            "gpf:4229",
            "probe_make_targets_spawn_their_rules",
            "Makefile",
            'a',
            "asserts only SPAWNS edges from `make TARGET` commands to rules (`GPF_ASSERT_RUNS`); the process-spawn pass is dropped (design D4)",
        ),
        na(
            "gpf:4286",
            "probe_terraform_helm_release_deploys_its_chart",
            "HCL",
            'a',
            "asserts DEPLOYS edges from helm_release blocks to Chart nodes; the infrastructure pass is not in v1 (design D4)",
        ),
        na(
            "gpf:4938",
            "probe_external_chart_identity_is_its_publisher",
            "HCL",
            'a',
            "asserts the QN of external Chart nodes across Chart.yaml, kustomize, Flux, and Terraform; the infrastructure pass is not in v1 (design D4)",
        ),
        na(
            "gpf:5023",
            "probe_kustomize_remote_base_names_no_symbol",
            "Bash",
            'a',
            "asserts the import resolver links no symbol from a kustomize remote base; kustomize files and the resolver guess are not in v1 (design D4)",
        ),
        port_note(
            "gpf:5132",
            "probe_nix_attrset_node",
            "Nix",
            gpf_nix_attrset_node,
            NODE_NOTE,
        ),
        port_note(
            "gpf:5152",
            "probe_nix_let_binding",
            "Nix",
            gpf_nix_let_binding,
            NODE_NOTE,
        ),
        port_note(
            "gpf:5169",
            "probe_nix_import_edge",
            "Nix",
            gpf_nix_import_edge,
            "the IMPORTS edge is the resolver's; the import fact is asserted (a)",
        ),
        port_note(
            "gpf:5194",
            "probe_nickel_record_node",
            "Nickel",
            gpf_nickel_record_node,
            NODE_NOTE,
        ),
        port_note(
            "gpf:5214",
            "probe_nickel_let_fn",
            "Nickel",
            gpf_nickel_let_fn,
            NODE_NOTE,
        ),
        port_note(
            "gpf:5227",
            "probe_nickel_import_edge",
            "Nickel",
            gpf_nickel_import_edge,
            "the IMPORTS edge is the resolver's; the import fact is asserted (a)",
        ),
        port_note(
            "gpf:5620",
            "probe_cmake_function_node",
            "CMake",
            gpf_cmake_function_node,
            NODE_NOTE,
        ),
        port_note(
            "gpf:5637",
            "probe_cmake_macro_node",
            "CMake",
            gpf_cmake_macro_node,
            NODE_NOTE,
        ),
        port_note(
            "gpf:5654",
            "probe_cmake_include_edge",
            "CMake",
            gpf_cmake_include_edge,
            "the IMPORTS edge is the resolver's; the import fact is asserted (a)",
        ),
        port_note(
            "gpf:5675",
            "probe_cmake_subdirectory_edge",
            "CMake",
            gpf_cmake_subdirectory_edge,
            "the IMPORTS edge is the resolver's; the import fact is asserted (a)",
        ),
        port_note(
            "gpf:5704",
            "probe_makefile_target_nodes",
            "Makefile",
            gpf_makefile_target_nodes,
            NODE_NOTE,
        ),
        port_note(
            "gpf:5726",
            "probe_makefile_pattern_rule",
            "Makefile",
            gpf_makefile_pattern_rule,
            NODE_NOTE,
        ),
        port_note(
            "gpf:5744",
            "probe_makefile_include_edge",
            "Makefile",
            gpf_makefile_include_edge,
            "the IMPORTS edge is the resolver's; the import fact is asserted (a)",
        ),
        port_note(
            "gpf:5775",
            "probe_meson_project_node",
            "Meson",
            gpf_meson_project_node,
            NODE_NOTE,
        ),
        port_note(
            "gpf:5806",
            "probe_meson_subdir_edge",
            "Meson",
            gpf_meson_subdir_edge,
            "the IMPORTS edge is the resolver's; the import fact is asserted (a)",
        ),
        port_note(
            "gpf:5831",
            "probe_gn_executable_node",
            "GN",
            gpf_gn_executable_node,
            NODE_NOTE,
        ),
        port_note(
            "gpf:5848",
            "probe_gn_library_targets",
            "GN",
            gpf_gn_library_targets,
            NODE_NOTE,
        ),
        port_note(
            "gpf:5865",
            "probe_gn_import_edge",
            "GN",
            gpf_gn_import_edge,
            "the IMPORTS edge is the resolver's; the import fact is asserted (a)",
        ),
        port_note(
            "gpf:5897",
            "probe_just_recipe_nodes",
            "Just",
            gpf_just_recipe_nodes,
            NODE_NOTE,
        ),
        port_note(
            "gpf:5938",
            "probe_just_import_edge",
            "Just",
            gpf_just_import_edge,
            "the IMPORTS edge is the resolver's; the import fact is asserted (a)",
        ),
        port_note(
            "gpf:5970",
            "probe_bitbake_recipe_node",
            "BitBake",
            gpf_bitbake_recipe_node,
            NODE_NOTE,
        ),
        port_note(
            "gpf:5995",
            "probe_bitbake_bbclass_node",
            "BitBake",
            gpf_bitbake_bbclass_node,
            NODE_NOTE,
        ),
        port_note(
            "gpf:6017",
            "probe_bitbake_require_edge",
            "BitBake",
            gpf_bitbake_require_edge,
            "the IMPORTS edge is the resolver's; the import fact is asserted (a)",
        ),
        port_note(
            "gpf:6049",
            "probe_kconfig_config_entries",
            "Kconfig",
            gpf_kconfig_config_entries,
            NODE_NOTE,
        ),
        port_note(
            "gpf:6069",
            "probe_kconfig_menu_block",
            "Kconfig",
            gpf_kconfig_menu_block,
            NODE_NOTE,
        ),
        port_note(
            "gpf:6090",
            "probe_kconfig_source_edge",
            "Kconfig",
            gpf_kconfig_source_edge,
            "the IMPORTS edge is the resolver's; the import fact is asserted (a)",
        ),
    ]
}
