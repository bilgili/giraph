//! Batch B10 parity suite (US-006): ports of the pinned upstream tests that
//! extract GLSL, HLSL, Slang, WGSL, Verilog, SystemVerilog, VHDL, DeviceTree,
//! Linker script, LLVM IR, TableGen, TLA+, QML, Pine, CFML, CFScript,
//! ObjectScript (UDL and routine), and Beancount. Inventory: `PORTING.md`,
//! section "Batch B10".
//!
//! Tests that run the index pipeline (`cbm_store_t`) assert node counts and
//! edges. The port keeps the extraction facts behind them: a node is a distinct
//! QN of a definition. The pipeline half is N/A with a reason letter of design D4.

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use gg_extract::{FileFacts, QnCtx, kind_for_label, registry};

/// `extract(src, lang, proj, path)` of upstream: the language is named, as the
/// upstream tests pass it (an extension may be unclaimed, as for SystemVerilog).
fn xl(lang: &str, proj: &str, path: &str, src: &str) -> FileFacts {
    let p = registry()
        .plugins()
        .iter()
        .find(|p| p.name() == lang)
        .unwrap_or_else(|| panic!("language {lang} is not linked"));
    p.extract(path, src.as_bytes(), &QnCtx { project: proj })
        .unwrap_or_else(|e| panic!("{path}: extract failed: {e}"))
}

fn has_def(f: &FileFacts, label: &str, name: &str) -> bool {
    f.defs.iter().any(|d| d.label == label && d.name == name)
}
fn has_call(f: &FileFacts, callee: &str) -> bool {
    f.calls.iter().any(|c| c.callee_name.contains(callee))
}
fn count_label(f: &FileFacts, label: &str) -> usize {
    f.defs
        .iter()
        .filter(|d| d.label == label)
        .map(|d| d.qn.as_str())
        .collect::<BTreeSet<_>>()
        .len()
}
/// Callable nodes (`pb_callable_nodes`).
fn callables(f: &FileFacts) -> usize {
    count_label(f, "Function") + count_label(f, "Method")
}
/// Type-like nodes (`pb_type_nodes`, `gpd_type_nodes`).
fn types(f: &FileFacts) -> usize {
    f.defs
        .iter()
        .filter(|d| d.label != "Module" && kind_for_label(&d.label) == Some(gg_extract::Kind::Class))
        .map(|d| d.qn.as_str())
        .collect::<BTreeSet<_>>()
        .len()
}
/// `histogram` of `test_grammar_labels.c`: sorted `Label:count` of the def labels.
fn histogram(f: &FileFacts) -> String {
    let mut m = std::collections::BTreeMap::<&str, usize>::new();
    for d in &f.defs {
        *m.entry(d.label.as_str()).or_default() += 1;
    }
    m.iter().map(|(k, v)| format!("{k}:{v}")).collect::<Vec<_>>().join(",")
}

enum Disp {
    Port(fn()),
    Na(char, &'static str),
}

struct Case {
    id: &'static str,
    name: &'static str,
    lang: &'static str,
    disp: Disp,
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

fn run(f: fn()) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|e| {
        e.downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| "panic".to_owned())
    })
}

// ------------------------------------------------------------ test_extraction.c

fn ext_qml() {
    let f = xl(
        "qml",
        "app",
        "Main.qml",
        "import QtQuick 2.15\n\nRectangle {\n    id: root\n    width: 100\n    property int counter: 0\n    signal clicked(int value)\n\n    function increment() {\n        counter += 1\n        compute(counter)\n    }\n\n    function compute(n) {\n        return n * 2\n    }\n}\n",
    );
    assert!(!f.parse_incomplete);
    assert!(has_def(&f, "Function", "increment") && has_def(&f, "Function", "compute"));
    assert!(has_call(&f, "compute"));
}
fn ext_cfscript() {
    let f = xl(
        "cfscript",
        "app",
        "User.cfc",
        "component {\n    public function getUser(numeric id) {\n        return loadUser(id);\n    }\n    function loadUser(id) {\n        return id * 2;\n    }\n}\n",
    );
    assert!(!f.parse_incomplete);
    assert!(count_label(&f, "Function") >= 2);
    assert!(has_def(&f, "Function", "getUser") && has_def(&f, "Function", "loadUser"));
    assert!(has_call(&f, "loadUser"));
}
fn ext_cfml_tag() {
    let f = xl(
        "cfml",
        "app",
        "index.cfm",
        "<cffunction name=\"greet\" returntype=\"string\">\n    <cfargument name=\"who\" type=\"string\">\n    <cfreturn \"Hello \" & arguments.who>\n</cffunction>\n",
    );
    assert!(has_def(&f, "Function", "greet"));
}
fn ext_cfml_embedded_cfscript_defs() {
    let f = xl(
        "cfml",
        "app",
        "Service.cfc",
        "<cfcomponent>\n<cfsetting requesttimeout=\"10\">\n<cfscript>\n    public string function greet(string who) {\n        return \"hi \" & who;\n    }\n    private numeric function addTwo(numeric a) {\n        return a + 2;\n    }\n</cfscript>\n<cffunction name=\"tagPing\" returntype=\"string\">\n    <cfreturn \"pong\">\n</cffunction>\n</cfcomponent>\n",
    );
    assert!(has_def(&f, "Function", "greet"));
    assert!(has_def(&f, "Function", "addTwo"));
    assert!(has_def(&f, "Function", "tagPing"));
    for d in &f.defs {
        if d.label == "Function" && d.name == "greet" {
            assert_eq!(d.start_line, 4);
        }
        if d.label == "Function" && d.name == "addTwo" {
            assert_eq!(d.start_line, 7);
        }
    }
}
#[cfg(feature = "lang-verilog")]
fn ext_verilog_module() {
    let f = xl(
        "verilog",
        "t",
        "adder.v",
        "module adder(input a, input b, output sum);\n  assign sum = a + b;\nendmodule\n",
    );
    assert!(!f.parse_incomplete);
    assert!(!f.defs.is_empty());
}
fn ext_glsl_shader() {
    let f = xl(
        "glsl",
        "t",
        "vertex.glsl",
        "#version 330 core\nvoid main() {\n    gl_Position = vec4(0.0, 0.0, 0.0, 1.0);\n}\nvec3 transform(vec3 pos, mat4 mvp) {\n    return (mvp * vec4(pos, 1.0)).xyz;\n}\n",
    );
    assert!(!f.parse_incomplete);
    assert!(!f.defs.is_empty());
}

// ObjectScript (heavy).
#[cfg(feature = "lang-objectscript_udl")]
mod os {
    use super::*;
    fn u(path: &str, src: &str) -> FileFacts {
        let f = xl("objectscript_udl", "t", path, src);
        assert!(!f.parse_incomplete);
        f
    }
    fn def<'a>(f: &'a FileFacts, name: &str) -> &'a gg_extract::Def {
        f.defs
            .iter()
            .find(|d| d.name == name)
            .unwrap_or_else(|| panic!("no def {name}"))
    }
    pub fn method_return_type() {
        let f = u(
            "Factory.cls",
            "Class MyApp.Factory Extends %RegisteredObject\n{\nMethod GetAdapter() As EnsLib.SQL.OutboundAdapter\n{\n    Quit ##class(EnsLib.SQL.OutboundAdapter).%New()\n}\n}\n",
        );
        assert!(
            def(&f, "GetAdapter")
                .return_type
                .as_deref()
                .unwrap()
                .contains("EnsLib.SQL.OutboundAdapter")
        );
    }
    pub fn scalar_return_type() {
        let f = u(
            "Counter.cls",
            "Class MyApp.Counter Extends %RegisteredObject\n{\nMethod GetName() As %String\n{\n    Quit \"hello\"\n}\n}\n",
        );
        assert!(def(&f, "GetName").return_type.as_deref().unwrap().contains("%String"));
    }
    pub fn class() {
        let f = u("Patient.cls", "Class MyApp.Patient Extends %Persistent\n{\n}\n");
        assert!(has_def(&f, "Class", "MyApp.Patient"));
    }
    pub fn methods_after_goto_label() {
        let f = u(
            "Test.cls",
            "Class Graph.KG.Test Extends %RegisteredObject\n{\nClassMethod First() As %String\n{\n    If 1 { Goto Done }\nDone\n    Quit \"x\"\n}\nClassMethod Second() As %String\n{\n    Quit \"y\"\n}\nClassMethod Third() As %String\n{\n    Quit \"z\"\n}\n}\n",
        );
        assert!(has_def(&f, "Class", "Graph.KG.Test"));
        for m in ["First", "Second", "Third"] {
            assert!(has_def(&f, "Method", m), "{m}");
        }
    }
    pub fn methods() {
        let f = u(
            "Utils.cls",
            "Class MyApp.Utils Extends %RegisteredObject\n{\nClassMethod Format(pVal As %String) As %String\n{\n    Quit pVal\n}\nMethod Save() As %Status\n{\n    Quit ..%Save()\n}\n}\n",
        );
        assert!(
            has_def(&f, "Class", "MyApp.Utils") && has_def(&f, "Method", "Format") && has_def(&f, "Method", "Save")
        );
    }
    pub fn base_classes() {
        let f = u("Patient.cls", "Class MyApp.Patient Extends %Persistent\n{\n}\n");
        assert_eq!(def(&f, "MyApp.Patient").bases, ["%Persistent"]);
    }
    pub fn multiple_bases() {
        let f = u(
            "Dual.cls",
            "Class MyApp.Dual Extends (MyApp.Base, %RegisteredObject)\n{\n}\n",
        );
        assert_eq!(def(&f, "MyApp.Dual").bases, ["MyApp.Base", "%RegisteredObject"]);
    }
    pub fn properties() {
        let f = u(
            "Patient.cls",
            "Class MyApp.Patient Extends %Persistent\n{\nProperty Name As %String;\nProperty DOB As %Date;\n}\n",
        );
        assert!(
            has_def(&f, "Class", "MyApp.Patient") && has_def(&f, "Variable", "Name") && has_def(&f, "Variable", "DOB")
        );
    }
    pub fn query_member() {
        let f = u(
            "Repo.cls",
            "Class MyApp.Repo Extends %Persistent\n{\nQuery FindAll(name As %String) As %SQLQuery { SELECT * FROM MyApp_Repo }\n}\n",
        );
        assert!(has_def(&f, "Class", "MyApp.Repo") && has_def(&f, "Method", "FindAll"));
    }
    pub fn index_member() {
        let f = u(
            "Repo.cls",
            "Class MyApp.Repo Extends %Persistent\n{\nProperty Name As %String;\nIndex NameIdx On Name;\n}\n",
        );
        assert!(has_def(&f, "Index", "NameIdx"));
    }
    pub fn xdata_member() {
        let f = u(
            "Service.cls",
            "Class MyApp.Service Extends %CSP.REST\n{\nXData UrlMap { <Routes/> }\n}\n",
        );
        assert!(has_def(&f, "XData", "UrlMap"));
    }
    pub fn trigger_member() {
        let f = u(
            "Log.cls",
            "Class MyApp.Log Extends %Persistent\n{\nTrigger AfterInsert [ Event = INSERT ] { }\n}\n",
        );
        assert!(has_def(&f, "Trigger", "AfterInsert"));
    }
    pub fn trigger_body_quit() {
        let f = u(
            "Patient.cls",
            "Class MyApp.Patient Extends %Persistent\n{\nTrigger OnDeleteSQL [ Event = DELETE, Time = AFTER ] {\n    Quit\n}\n}\n",
        );
        assert!(has_def(&f, "Trigger", "OnDeleteSQL"));
    }
    pub fn trigger_body_tokens() {
        let f = u(
            "Order.cls",
            "Class MyApp.Order Extends %Persistent\n{\nTrigger AfterInsert [ Event = INSERT, Time = AFTER ] {\n    Set id = ..%Id()\n    Do ##class(MyApp.Audit).Log(id)\n    Quit\n}\n}\n",
        );
        assert!(has_def(&f, "Trigger", "AfterInsert"));
    }
    pub fn self_call() {
        let f = u(
            "UpdateManager.cls",
            "Class HS.Flash.UpdateManager Extends Ens.BusinessProcess\n{\nMethod MakeMRNUpToDate(pRequest As HS.Message.FlashQueueUpdate) As %Status\n{\n    Set tSC = ..processStreamlet(pSession, pTS, tMPIID, tSourceMRN, ii)\n    Quit tSC\n}\nMethod processStreamlet(pSession As %Integer) As %Status\n{\n    Quit $$$OK\n}\n}\n",
        );
        assert!(has_def(&f, "Method", "MakeMRNUpToDate"));
        assert!(has_call(&f, "HS.Flash.UpdateManager.processStreamlet"));
    }
    pub fn calls_typed_new() {
        let f = u(
            "Caller.cls",
            "Class MyApp.Caller Extends %RegisteredObject\n{\nMethod Run() As %Status\n{\n    Set adapter = ##class(EnsLib.SQL.OutboundAdapter).%New()\n    Do adapter.ExecuteQuery(\"SELECT 1\")\n    Quit $$$OK\n}\n}\n",
        );
        assert!(has_call(&f, "EnsLib.SQL.OutboundAdapter.ExecuteQuery"));
    }
    pub fn production_def_parses_items() {
        let f = u(
            "Production.cls",
            "Class Sample.Production Extends Ens.Production\n{\nXData ProductionDefinition\n{\n<Production Name=\"Sample.Production\">\n  <Item Name=\"MyService\" ClassName=\"Sample.Service\" Enabled=\"true\">\n  </Item>\n  <Item Name=\"MyOperation\" ClassName=\"Sample.Operation\" Enabled=\"false\">\n  </Item>\n</Production>\n}\n}\n",
        );
        assert!(has_def(&f, "XData", "ProductionDefinition"));
    }
    pub fn production_def_hs_settings() {
        let f = u(
            "HSProduction.cls",
            "Class HS.Flash.Production Extends Ens.Production\n{\nXData ProductionDefinition\n{\n<Production Name=\"HS.Flash.Production\">\n  <Item Name=\"FHIRService\" ClassName=\"HS.Flash.FHIRService\" Enabled=\"true\">\n    <Setting Target=\"Host\" Name=\"TargetConfigName\">FHIROps</Setting>\n    <Setting Target=\"Host\" Name=\"PatientHost\">PatientOps</Setting>\n    <Setting Target=\"Host\" Name=\"ConformanceOperation\">ConformOps</Setting>\n  </Item>\n</Production>\n}\n}\n",
        );
        assert!(has_def(&f, "XData", "ProductionDefinition"));
    }
    pub fn production_def_absent() {
        let f = u(
            "NonProduction.cls",
            "Class Sample.NonProduction Extends %Persistent\n{\nMethod DoSomething() As %Status\n{\n    Quit $$$OK\n}\n}\n",
        );
        assert!(!has_def(&f, "XData", "ProductionDefinition"));
    }
    pub fn calls_typed_param() {
        let f = u(
            "Handler.cls",
            "Class MyApp.Handler Extends %RegisteredObject\n{\nMethod Process(req As Ens.Request) As %Status\n{\n    Do req.Send()\n    Quit $$$OK\n}\n}\n",
        );
        assert!(has_call(&f, "Ens.Request.Send"));
    }
    pub fn calls_typed_property() {
        let f = u(
            "Service.cls",
            "Class MyApp.Service Extends Ens.BusinessService\n{\nProperty Adapter As EnsLib.SQL.InboundAdapter;\nMethod OnProcessInput() As %Status\n{\n    Do ..Adapter.ExecuteQuery(\"SELECT 1\")\n    Quit $$$OK\n}\n}\n",
        );
        assert!(has_call(&f, "EnsLib.SQL.InboundAdapter.ExecuteQuery"));
    }
    pub fn data_flows_class_method() {
        let f = u(
            "Caller.cls",
            "Class MyApp.Caller Extends %RegisteredObject\n{\nMethod Run() As %Status\n{\n    Set sql = \"SELECT 1\"\n    Do ##class(MyApp.Utils).Transform(sql, \"JSON\")\n    Quit $$$OK\n}\n}\n",
        );
        assert!(has_call(&f, "MyApp.Utils.Transform"));
    }
    pub fn data_flows_instance() {
        let f = u(
            "Service.cls",
            "Class MyApp.Service Extends %RegisteredObject\n{\nMethod Run() As %Status\n{\n    Set adapter = ##class(EnsLib.SQL.OutboundAdapter).%New()\n    Do adapter.ExecuteQuery(\"SELECT 1\")\n    Quit $$$OK\n}\n}\n",
        );
        assert!(has_call(&f, "EnsLib.SQL.OutboundAdapter.ExecuteQuery"));
    }
}
#[cfg(feature = "lang-objectscript_routine")]
fn ext_os_routine_tags() {
    let f = xl(
        "objectscript_routine",
        "t",
        "Utils.mac",
        "UTILS\n    Quit\n\nFormat(value,fmt)\n    Set result = $ZDate(value, fmt)\n    Quit result\n\nLog(msg)\n    Write msg,!\n    Quit\n",
    );
    assert!(!f.parse_incomplete);
    assert!(has_def(&f, "Function", "Format") && has_def(&f, "Function", "Log"));
}

// ------------------------------------------------------- grammar regression table

/// `CBM_GRAMMAR_CASES` rows of this batch: language, path, source, min defs, names.
const GR: &[(&str, &str, &str, usize, &[&str])] = &[
    ("glsl", "a.glsl", "void foo() {}\nvoid main() {}\n", 1, &[]),
    ("hlsl", "a.hlsl", "void foo() {}\nvoid bar() {}\n", 1, &[]),
    ("slang", "a.slang", "void foo() {}\nvoid bar() {}\n", 1, &[]),
    (
        "systemverilog",
        "a.sv",
        "module m;\n  function int foo(); return 0; endfunction\nendmodule\n",
        0,
        &[],
    ),
    ("verilog", "a.v", "module m;\nendmodule\n", 0, &[]),
    ("vhdl", "a.vhd", "entity foo is\nend foo;\n", 0, &[]),
    ("wgsl", "a.wgsl", "fn foo() {}\nfn bar() {}\n", 1, &[]),
    ("tlaplus", "a.tla", "---- MODULE M ----\nFoo == 1\n====\n", 0, &[]),
    ("llvm_ir", "a.ll", "define void @foo() {\n  ret void\n}\n", 0, &[]),
    ("tablegen", "a.td", "def Foo {}\n", 0, &[]),
    ("cfml", "a.cfm", "<cffunction name=\"foo\"></cffunction>\n", 0, &[]),
    ("cfscript", "a.cfc", "component {\n  function foo() {}\n}\n", 0, &[]),
    (
        "qml",
        "a.qml",
        "import QtQuick\nItem {\n  function foo() {}\n}\n",
        0,
        &[],
    ),
    ("pine", "a.pine", "foo() =>\n    1\n", 0, &[]),
    ("beancount", "a.beancount", "2020-01-01 open Assets:Cash\n", 0, &[]),
    ("linkerscript", "a.ld", "SECTIONS {\n  .text : {}\n}\n", 0, &[]),
    ("devicetree", "a.dts", "/dts-v1/;\n/ {\n};\n", 0, &[]),
];

/// `LABEL_GOLDENS` of `test_grammar_labels.c` for this batch.
const LABELS: &[(&str, &str)] = &[
    ("glsl", "Function:2,Module:1"),
    ("hlsl", "Function:2,Module:1"),
    ("slang", "Function:2,Module:1"),
    ("systemverilog", "Class:1,Function:1,Module:1"),
    ("verilog", "Class:1,Module:1"),
    ("vhdl", "Class:1,Module:1"),
    ("wgsl", "Function:2,Module:1"),
    ("tlaplus", "Function:1,Module:1"),
    ("llvm_ir", "Function:1,Module:1"),
    ("tablegen", "Function:1,Module:1"),
    ("cfml", "Function:1,Module:1"),
    ("cfscript", "Function:1,Module:1"),
    ("qml", "Function:1,Module:1"),
    ("pine", "Function:1,Module:1"),
    ("beancount", "Module:1"),
    ("linkerscript", "Module:1"),
    ("devicetree", "Module:1"),
];

fn linked(lang: &str) -> bool {
    registry().plugins().iter().any(|p| p.name() == lang)
}

fn gr_one(lang: &str) {
    if !linked(lang) {
        return;
    }
    let (_, path, src, min, names) = GR.iter().find(|r| r.0 == lang).unwrap();
    let f = xl(lang, "reg", path, src);
    assert!(f.defs.len() >= *min, "defs {} < {min}", f.defs.len());
    for n in *names {
        assert!(f.defs.iter().any(|d| d.name == *n), "missing {n}");
    }
}
fn lbl_one(lang: &str) {
    if !linked(lang) {
        return;
    }
    let (_, path, src, _, _) = GR.iter().find(|r| r.0 == lang).unwrap();
    let want = LABELS.iter().find(|r| r.0 == lang).unwrap().1;
    assert_eq!(histogram(&xl(lang, "lbl", path, src)), want);
}

macro_rules! per_lang {
    ($($f:ident => $l:literal),* $(,)?) => { $( fn $f() { gr_one($l) } )* };
}
macro_rules! per_lang_lbl {
    ($($f:ident => $l:literal),* $(,)?) => { $( fn $f() { lbl_one($l) } )* };
}
per_lang!(gr_glsl => "glsl", gr_hlsl => "hlsl", gr_slang => "slang", gr_systemverilog => "systemverilog",
    gr_verilog => "verilog", gr_vhdl => "vhdl", gr_wgsl => "wgsl", gr_tlaplus => "tlaplus", gr_llvm_ir => "llvm_ir",
    gr_tablegen => "tablegen", gr_cfml => "cfml", gr_cfscript => "cfscript", gr_qml => "qml", gr_pine => "pine",
    gr_beancount => "beancount", gr_linkerscript => "linkerscript", gr_devicetree => "devicetree");
per_lang_lbl!(lbl_glsl => "glsl", lbl_hlsl => "hlsl", lbl_slang => "slang", lbl_systemverilog => "systemverilog",
    lbl_verilog => "verilog", lbl_vhdl => "vhdl", lbl_wgsl => "wgsl", lbl_tlaplus => "tlaplus", lbl_llvm_ir => "llvm_ir",
    lbl_tablegen => "tablegen", lbl_cfml => "cfml", lbl_cfscript => "cfscript", lbl_qml => "qml", lbl_pine => "pine",
    lbl_beancount => "beancount", lbl_linkerscript => "linkerscript", lbl_devicetree => "devicetree");

/// `grammar_code_extracts_defs` rows of this batch: at least one non-Module def.
fn code_defs() {
    for l in ["pine", "verilog", "vhdl", "systemverilog", "tablegen"] {
        if !linked(l) {
            continue;
        }
        let (_, path, src, _, _) = GR.iter().find(|r| r.0 == l).unwrap();
        let f = xl(l, "cd", path, src);
        assert!(f.defs.iter().any(|d| d.label != "Module"), "{l}");
    }
}

// ---------------------------------------------------------------- probes

fn pb_glsl_function_nodes() {
    let f = xl(
        "glsl",
        "t",
        "shader.glsl",
        "float luminance(vec3 color) {\n    return dot(color, vec3(0.299, 0.587, 0.114));\n}\n\nvoid main() {\n    float lum = luminance(vec3(1.0, 0.5, 0.2));\n    gl_FragColor = vec4(lum, lum, lum, 1.0);\n}\n",
    );
    assert!(callables(&f) >= 1);
}
fn pb_glsl_struct_node() {
    let f = xl(
        "glsl",
        "t",
        "light.glsl",
        "struct Light {\n    vec3 position;\n    vec3 color;\n    float intensity;\n};\n\nfloat attenuation(Light l, vec3 pos) {\n    float d = length(l.position - pos);\n    return l.intensity / (d * d);\n}\n\nvoid main() {\n    Light sun;\n    sun.intensity = 1.0;\n    gl_FragColor = vec4(attenuation(sun, vec3(0.0)), 1.0);\n}\n",
    );
    assert!(types(&f) >= 1);
}
fn pb_glsl_vertex() {
    let f = xl(
        "glsl",
        "t",
        "vert.glsl",
        "vec4 transform(vec4 pos, mat4 mvp) {\n    return mvp * pos;\n}\n\nvec3 compute_normal(vec3 n, mat3 normal_mat) {\n    return normalize(normal_mat * n);\n}\n\nvoid main() {\n    gl_Position = transform(vec4(0.0), mat4(1.0));\n}\n",
    );
    assert!(callables(&f) >= 1);
}
fn pb_hlsl_function_nodes() {
    let f = xl(
        "hlsl",
        "t",
        "pixel.hlsl",
        "float4 tint(float4 color, float factor) {\n    return color * factor;\n}\n\nfloat luminance(float4 c) {\n    return dot(c.rgb, float3(0.299, 0.587, 0.114));\n}\n\nfloat4 PSMain(float4 pos : SV_Position) : SV_Target {\n    float4 c = float4(1.0, 0.5, 0.2, 1.0);\n    return tint(c, luminance(c));\n}\n",
    );
    assert!(callables(&f) >= 1);
}
fn pb_hlsl_struct_node() {
    let f = xl(
        "hlsl",
        "t",
        "types.hlsl",
        "struct VSInput {\n    float4 position : POSITION;\n    float2 texcoord : TEXCOORD0;\n};\n\nstruct VSOutput {\n    float4 position : SV_Position;\n    float2 texcoord : TEXCOORD0;\n};\n\nVSOutput VSMain(VSInput input) {\n    VSOutput output;\n    output.position = input.position;\n    output.texcoord = input.texcoord;\n    return output;\n}\n",
    );
    assert!(types(&f) >= 1);
}
fn pb_hlsl_compute() {
    let f = xl(
        "hlsl",
        "t",
        "compute.hlsl",
        "RWBuffer<float> gOutput : register(u0);\n\nfloat transform(float x) {\n    return x * x;\n}\n\n[numthreads(64, 1, 1)]\nvoid CSMain(uint3 id : SV_DispatchThreadID) {\n    gOutput[id.x] = transform((float)id.x);\n}\n",
    );
    assert!(callables(&f) >= 1);
}
fn gpc_slang_function_nodes() {
    let f = xl(
        "slang",
        "t",
        "a.slang",
        "float helper(float x)\n{\n    return x * 2.0;\n}\n\nfloat compute(float v)\n{\n    return helper(v) + 1.0;\n}\n",
    );
    assert!(count_label(&f, "Function") >= 2);
}
fn gpc_slang_struct_node() {
    let f = xl(
        "slang",
        "gpc",
        "types.slang",
        "struct Vertex {\n    float3 position;\n    float2 uv;\n};\n\nstruct Material {\n    float4 color;\n};\n",
    );
    assert!(count_label(&f, "Class") >= 1);
}
fn gpc_slang_entry_point() {
    let f = xl(
        "slang",
        "gpc",
        "shader.slang",
        "[shader(\"vertex\")]\nVertexOutput vertMain(VertexInput input)\n{\n    VertexOutput o;\n    o.position = float4(input.position, 1.0);\n    return o;\n}\n\n[shader(\"fragment\")]\nfloat4 fragMain(VertexOutput input) : SV_Target\n{\n    return float4(1.0, 0.0, 0.0, 1.0);\n}\n",
    );
    assert!(count_label(&f, "Function") >= 2);
}
fn gpc_slang_include_import() {
    let f = xl(
        "slang",
        "gpc",
        "main.slang",
        "#include \"math_utils.slang\"\n#include \"common.slang\"\n\nfloat run(float x) { return x; }\n",
    );
    assert!(f.imports.len() >= 2);
}
fn gpc_wgsl_function_nodes() {
    let f = xl(
        "wgsl",
        "t",
        "compute.wgsl",
        "fn dot2(v: vec2<f32>) -> f32 {\n  return v.x * v.x + v.y * v.y;\n}\n\nfn normalize2(v: vec2<f32>) -> vec2<f32> {\n  let len = sqrt(dot2(v));\n  return vec2<f32>(v.x / len, v.y / len);\n}\n",
    );
    assert!(count_label(&f, "Function") >= 2);
}
fn gpc_wgsl_entry_points() {
    let f = xl(
        "wgsl",
        "gpc",
        "pipeline.wgsl",
        "struct VertexOutput {\n  @builtin(position) position: vec4<f32>,\n  @location(0) color: vec4<f32>,\n}\n\n@vertex\nfn vs_main(@location(0) pos: vec2<f32>) -> VertexOutput {\n  var out: VertexOutput;\n  out.position = vec4<f32>(pos, 0.0, 1.0);\n  out.color = vec4<f32>(1.0, 0.0, 0.0, 1.0);\n  return out;\n}\n\n@fragment\nfn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {\n  return in.color;\n}\n\n@compute @workgroup_size(64)\nfn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {}\n",
    );
    assert!(count_label(&f, "Function") >= 3);
}
fn gpc_wgsl_struct_node() {
    let f = xl(
        "wgsl",
        "gpc",
        "uniforms.wgsl",
        "struct Uniforms {\n  mvp: mat4x4<f32>,\n  time: f32,\n}\n\nstruct LightData {\n  position: vec3<f32>,\n  intensity: f32,\n}\n",
    );
    assert!(count_label(&f, "Struct") >= 1);
}
fn gpc_wgsl_enable() {
    let f = xl(
        "wgsl",
        "gpc",
        "ext.wgsl",
        "enable f16;\nenable dual_source_blending;\n\nfn run() -> f16 { return f16(1.0); }\n",
    );
    assert!(f.imports.len() >= 2);
}
fn gpd_cfml_function_tag() {
    let f = xl(
        "cfml",
        "t",
        "greet.cfm",
        "<cffunction name=\"greet\" returntype=\"string\">\n  <cfargument name=\"name\" type=\"string\">\n  <cfreturn \"Hello, \" & name>\n</cffunction>\n",
    );
    assert!(count_label(&f, "Function") >= 1);
}
fn gpd_cfml_two_functions() {
    let f = xl(
        "cfml",
        "t",
        "utils.cfm",
        "<cffunction name=\"double\" returntype=\"numeric\">\n  <cfargument name=\"n\" type=\"numeric\">\n  <cfreturn n * 2>\n</cffunction>\n\n<cffunction name=\"triple\" returntype=\"numeric\">\n  <cfargument name=\"n\" type=\"numeric\">\n  <cfreturn n * 3>\n</cffunction>\n",
    );
    assert!(count_label(&f, "Function") >= 2);
}
fn gpd_cfml_no_types() {
    let f = xl(
        "cfml",
        "t",
        "simple.cfm",
        "<cffunction name=\"noop\" returntype=\"void\">\n</cffunction>\n",
    );
    assert_eq!(types(&f), 0);
}
fn gpd_cfscript_functions() {
    let f = xl(
        "cfscript",
        "t",
        "MathService.cfc",
        "component {\n  function double(numeric n) {\n    return n * 2;\n  }\n\n  function triple(numeric n) {\n    return n * 3;\n  }\n}\n",
    );
    assert!(count_label(&f, "Function") >= 2);
}
fn gpd_cfscript_no_imports() {
    let f = xl(
        "cfscript",
        "t",
        "Single.cfc",
        "component {\n  function greet(string name) {\n    return \"Hello, \" & name;\n  }\n}\n",
    );
    assert!(f.imports.is_empty());
}
fn gpd_llvm_function() {
    let f = xl(
        "llvm_ir",
        "t",
        "add.ll",
        "define i32 @add(i32 %a, i32 %b) {\nentry:\n  %r = add i32 %a, %b\n  ret i32 %r\n}\n",
    );
    assert!(count_label(&f, "Function") >= 1);
}
fn gpd_llvm_two_functions() {
    let f = xl(
        "llvm_ir",
        "t",
        "math.ll",
        "define i32 @square(i32 %n) {\nentry:\n  %r = mul i32 %n, %n\n  ret i32 %r\n}\n\ndefine i32 @negate(i32 %n) {\nentry:\n  %r = sub i32 0, %n\n  ret i32 %r\n}\n",
    );
    assert!(count_label(&f, "Function") >= 2);
}
fn gpd_llvm_no_types() {
    let f = xl(
        "llvm_ir",
        "t",
        "noop.ll",
        "define void @noop() {\nentry:\n  ret void\n}\n",
    );
    assert_eq!(types(&f), 0);
}
fn gpd_pine_function() {
    let f = xl(
        "pine",
        "t",
        "indicator.pine",
        "//@version=5\nindicator('My Indicator')\n\ndouble(n) =>\n    n * 2\n\nsquare(n) =>\n    n * n\n",
    );
    assert!(count_label(&f, "Function") >= 1);
}
fn gpd_pine_type() {
    let f = xl(
        "pine",
        "t",
        "types.pine",
        "//@version=5\nindicator('Types')\n\ntype Point\n    float x = 0\n    float y = 0\n\nmakePoint(x, y) =>\n    Point.new(x, y)\n",
    );
    assert!(types(&f) >= 1);
}
fn gpd_qml_function() {
    let f = xl(
        "qml",
        "t",
        "Button.qml",
        "import QtQuick 2.15\n\nRectangle {\n    id: root\n    width: 100; height: 40\n\n    function greet(name) {\n        return \"Hello, \" + name\n    }\n\n    function dismiss() {\n        visible = false\n    }\n}\n",
    );
    assert!(count_label(&f, "Function") >= 1);
}
fn gpd_tablegen_def() {
    let f = xl(
        "tablegen",
        "t",
        "regs.td",
        "def R0 { int num = 0; }\ndef R1 { int num = 1; }\ndef R2 { int num = 2; }\n",
    );
    assert!(count_label(&f, "Function") >= 1);
}
fn gpd_tablegen_class() {
    let f = xl(
        "tablegen",
        "t",
        "instrs.td",
        "class Instruction {\n    string mnemonic = \"\";\n    int opcode = 0;\n}\n\ndef ADD : Instruction {\n    let mnemonic = \"add\";\n    let opcode = 1;\n}\n",
    );
    assert!(types(&f) >= 1);
}
fn gpd_tlaplus_operator() {
    let f = xl(
        "tlaplus",
        "t",
        "counter.tla",
        "---- MODULE counter ----\nVARIABLE count\n\nInit == count = 0\n\nIncrement == count' = count + 1\n====\n",
    );
    assert!(count_label(&f, "Function") >= 1);
}
fn gpd_tlaplus_no_types() {
    let f = xl(
        "tlaplus",
        "t",
        "simple.tla",
        "---- MODULE simple ----\nVARIABLE x\nInit == x = 0\n====\n",
    );
    assert_eq!(types(&f), 0);
}
#[cfg(feature = "lang-verilog")]
fn gpd_verilog_module() {
    let f = xl(
        "verilog",
        "t",
        "counter.v",
        "module counter(\n    input clk,\n    input rst,\n    output reg [7:0] count\n);\n\nalways @(posedge clk or posedge rst) begin\n    if (rst)\n        count <= 0;\n    else\n        count <= count + 1;\nend\n\nendmodule\n",
    );
    assert!(types(&f) >= 1);
}
#[cfg(feature = "lang-verilog")]
fn gpd_verilog_function() {
    let f = xl(
        "verilog",
        "t",
        "math.v",
        "module math_funcs;\n\nfunction [7:0] double;\n    input [7:0] n;\n    begin\n        double = n << 1;\n    end\nendfunction\n\nendmodule\n",
    );
    assert!(count_label(&f, "Function") >= 1);
}
#[cfg(feature = "lang-verilog")]
fn gpd_verilog_sv() {
    let f = xl(
        "verilog",
        "t",
        "adder.sv",
        "module adder(\n    input logic [7:0] a,\n    input logic [7:0] b,\n    output logic [7:0] sum\n);\n    assign sum = a + b;\nendmodule\n",
    );
    assert!(types(&f) >= 1);
}
fn gpd_vhdl_entity() {
    let f = xl(
        "vhdl",
        "t",
        "counter.vhd",
        "entity counter is\n    port (\n        clk : in bit;\n        rst : in bit;\n        count : out integer\n    );\nend counter;\n\narchitecture rtl of counter is\nbegin\nend architecture;\n",
    );
    assert!(types(&f) >= 1);
}
fn gpd_vhdl_subprogram() {
    let f = xl(
        "vhdl",
        "t",
        "funcs.vhd",
        "package math_pkg is\n    function double(n : integer) return integer;\nend package;\n\npackage body math_pkg is\n    function double(n : integer) return integer is\n    begin\n        return n * 2;\n    end function;\nend package body;\n",
    );
    assert!(count_label(&f, "Function") >= 1);
}
fn gpf_devicetree_root() {
    let f = xl(
        "devicetree",
        "t",
        "board.dts",
        "/dts-v1/;\n\n/ {\n  compatible = \"vendor,board\";\n  model = \"Vendor Board v1\";\n  #address-cells = <1>;\n  #size-cells = <1>;\n};\n",
    );
    assert!(count_label(&f, "Module") >= 1);
}
fn gpf_devicetree_children() {
    let f = xl(
        "devicetree",
        "t",
        "soc.dts",
        "/dts-v1/;\n\n/ {\n  cpus {\n    #address-cells = <1>;\n    #size-cells = <0>;\n    cpu@0 {\n      compatible = \"arm,cortex-a53\";\n      reg = <0>;\n    };\n    cpu@1 {\n      compatible = \"arm,cortex-a53\";\n      reg = <1>;\n    };\n  };\n  memory@80000000 {\n    reg = <0x80000000 0x40000000>;\n  };\n};\n",
    );
    assert!(count_label(&f, "Module") >= 1);
}
fn gpg_linkerscript_module_only() {
    let f = xl(
        "linkerscript",
        "t",
        "link.ld",
        "SECTIONS\n{\n  . = 0x10000;\n  .text : { *(.text) }\n  .data : { *(.data) }\n  .bss  : { *(.bss) }\n}\n",
    );
    assert_eq!(count_label(&f, "Module"), 1);
    assert_eq!(count_label(&f, "Variable"), 0);
}
fn gpg_linkerscript_memory() {
    let f = xl(
        "linkerscript",
        "t",
        "stm32.ld",
        "MEMORY\n{\n  FLASH (rx)  : ORIGIN = 0x08000000, LENGTH = 512K\n  RAM   (rwx) : ORIGIN = 0x20000000, LENGTH = 128K\n}\nSECTIONS\n{\n  .isr_vector : { *(.isr_vector) } > FLASH\n  .text       : { *(.text*)     } > FLASH\n  .bss        : { *(.bss*)      } > RAM\n}\n",
    );
    assert!(count_label(&f, "Module") >= 1);
    assert_eq!(count_label(&f, "Class"), 0);
}
#[cfg(feature = "lang-verilog")]
fn cv_verilog_ifdef() {
    // Identity only: `pick` is one def name (the variants are a store feature).
    let f = xl(
        "verilog",
        "t",
        "pick.sv",
        "`ifdef FAST\nmodule pick(input a); alpha u(); endmodule\n`else\nmodule pick(input a); beta u(); endmodule\n`endif\nmodule alpha(); endmodule\nmodule beta(); endmodule\nmodule caller(); pick p(.a(1'b0)); endmodule\n",
    );
    assert!(f.defs.iter().any(|d| d.name == "pick"));
}
fn contract_calls_breadth() {
    let rows: &[(&str, &str, &str)] = &[
        (
            "glsl",
            "a.glsl",
            "float helper(float x) {\n    return x * 2.0;\n}\n\nvoid run() {\n    float y = helper(3.0);\n}\n",
        ),
        (
            "hlsl",
            "a.hlsl",
            "float helper(float x)\n{\n    return x * 2.0;\n}\n\nfloat run(float v)\n{\n    return helper(v) + 1.0;\n}\n",
        ),
        (
            "slang",
            "a.slang",
            "void helper()\n{\n    int x = 1;\n}\n\nvoid run()\n{\n    helper();\n}\n",
        ),
        (
            "wgsl",
            "a.wgsl",
            "fn helper() -> f32 {\n  return 1.0;\n}\n\nfn run() -> f32 {\n  return helper();\n}\n",
        ),
    ];
    for (lang, path, src) in rows {
        let f = xl(lang, "c", path, src);
        assert!(
            f.calls
                .iter()
                .any(|c| c.callee_name == "helper" && c.enclosing_func_qn.ends_with(".run")),
            "{lang}: {:?}",
            f.calls
        );
    }
}

fn all_cases() -> Vec<Case> {
    #[allow(unused_mut)] // the heavy languages push more cases
    let mut v = vec![
        port("ext:432", "extract_qml_issue42", "QML", ext_qml),
        port("ext:461", "extract_cfscript_issue38", "CFScript", ext_cfscript),
        port("ext:482", "extract_cfml_tag_issue38", "CFML", ext_cfml_tag),
        port(
            "ext:502",
            "extract_cfml_embedded_cfscript_defs",
            "CFML",
            ext_cfml_embedded_cfscript_defs,
        ),
        port("ext:3084", "glsl_shader", "GLSL", ext_glsl_shader),
        na(
            "ext:8699",
            "extract_c_macro_qn_is_fenced_c1",
            "GLSL",
            'a',
            "asserts `Macro` defs, `#macro` QNs, and `variants`; macro defs and variants are dropped (D4); the C rows of the case are in `parity_b1.rs`",
        ),
        port_note("gr:glsl", "grammar_regression_all glsl", "GLSL", gr_glsl, ""),
        port("gr:hlsl", "grammar_regression_all hlsl", "HLSL", gr_hlsl),
        port("gr:slang", "grammar_regression_all slang", "Slang", gr_slang),
        port(
            "gr:systemverilog",
            "grammar_regression_all systemverilog",
            "SystemVerilog",
            gr_systemverilog,
        ),
        port("gr:verilog", "grammar_regression_all verilog", "Verilog", gr_verilog),
        port("gr:vhdl", "grammar_regression_all vhdl", "VHDL", gr_vhdl),
        port("gr:wgsl", "grammar_regression_all wgsl", "WGSL", gr_wgsl),
        port("gr:tlaplus", "grammar_regression_all tlaplus", "TLA+", gr_tlaplus),
        port("gr:llvm_ir", "grammar_regression_all llvm", "LLVM IR", gr_llvm_ir),
        port(
            "gr:tablegen",
            "grammar_regression_all tablegen",
            "TableGen",
            gr_tablegen,
        ),
        port("gr:cfml", "grammar_regression_all cfml", "CFML", gr_cfml),
        port(
            "gr:cfscript",
            "grammar_regression_all cfscript",
            "CFScript",
            gr_cfscript,
        ),
        port("gr:qml", "grammar_regression_all qml", "QML", gr_qml),
        port("gr:pine", "grammar_regression_all pine", "Pine", gr_pine),
        port(
            "gr:beancount",
            "grammar_regression_all beancount",
            "Beancount",
            gr_beancount,
        ),
        port(
            "gr:linkerscript",
            "grammar_regression_all linkerscript",
            "Linker script",
            gr_linkerscript,
        ),
        port(
            "gr:devicetree",
            "grammar_regression_all devicetree",
            "DeviceTree",
            gr_devicetree,
        ),
        port("lbl:glsl", "grammar_label_goldens glsl", "GLSL", lbl_glsl),
        port("lbl:hlsl", "grammar_label_goldens hlsl", "HLSL", lbl_hlsl),
        port("lbl:slang", "grammar_label_goldens slang", "Slang", lbl_slang),
        port(
            "lbl:systemverilog",
            "grammar_label_goldens systemverilog",
            "SystemVerilog",
            lbl_systemverilog,
        ),
        port("lbl:verilog", "grammar_label_goldens verilog", "Verilog", lbl_verilog),
        port("lbl:vhdl", "grammar_label_goldens vhdl", "VHDL", lbl_vhdl),
        port("lbl:wgsl", "grammar_label_goldens wgsl", "WGSL", lbl_wgsl),
        port("lbl:tlaplus", "grammar_label_goldens tlaplus", "TLA+", lbl_tlaplus),
        port("lbl:llvm_ir", "grammar_label_goldens llvm", "LLVM IR", lbl_llvm_ir),
        port(
            "lbl:tablegen",
            "grammar_label_goldens tablegen",
            "TableGen",
            lbl_tablegen,
        ),
        port("lbl:cfml", "grammar_label_goldens cfml", "CFML", lbl_cfml),
        port(
            "lbl:cfscript",
            "grammar_label_goldens cfscript",
            "CFScript",
            lbl_cfscript,
        ),
        port("lbl:qml", "grammar_label_goldens qml", "QML", lbl_qml),
        port("lbl:pine", "grammar_label_goldens pine", "Pine", lbl_pine),
        port(
            "lbl:beancount",
            "grammar_label_goldens beancount",
            "Beancount",
            lbl_beancount,
        ),
        port(
            "lbl:linkerscript",
            "grammar_label_goldens linkerscript",
            "Linker script",
            lbl_linkerscript,
        ),
        port(
            "lbl:devicetree",
            "grammar_label_goldens devicetree",
            "DeviceTree",
            lbl_devicetree,
        ),
        port(
            "lbl:code_defs",
            "grammar_code_extracts_defs (this batch's rows)",
            "Pine",
            code_defs,
        ),
        port("gpb:163", "glsl_function_nodes", "GLSL", pb_glsl_function_nodes),
        port("gpb:180", "glsl_struct_node", "GLSL", pb_glsl_struct_node),
        port("gpb:204", "glsl_vertex_shader_functions", "GLSL", pb_glsl_vertex),
        port("gpb:288", "hlsl_function_nodes", "HLSL", pb_hlsl_function_nodes),
        port("gpb:308", "hlsl_struct_node", "HLSL", pb_hlsl_struct_node),
        port("gpb:332", "hlsl_compute_shader_function", "HLSL", pb_hlsl_compute),
        port("gpc:237", "slang_function_nodes", "Slang", gpc_slang_function_nodes),
        port("gpc:256", "slang_struct_node", "Slang", gpc_slang_struct_node),
        port("gpc:274", "slang_shader_entry_point", "Slang", gpc_slang_entry_point),
        port("gpc:295", "slang_include_import", "Slang", gpc_slang_include_import),
        port("gpc:818", "wgsl_function_nodes", "WGSL", gpc_wgsl_function_nodes),
        port("gpc:837", "wgsl_entry_point_functions", "WGSL", gpc_wgsl_entry_points),
        port("gpc:865", "wgsl_struct_node", "WGSL", gpc_wgsl_struct_node),
        port("gpc:885", "wgsl_enable_directive_extracted", "WGSL", gpc_wgsl_enable),
        port("gpd:378", "probe_cfml_function_tag", "CFML", gpd_cfml_function_tag),
        port("gpd:391", "probe_cfml_two_functions", "CFML", gpd_cfml_two_functions),
        port("gpd:409", "probe_cfml_no_type_nodes", "CFML", gpd_cfml_no_types),
        port(
            "gpd:429",
            "probe_cfscript_functions",
            "CFScript",
            gpd_cfscript_functions,
        ),
        port_note(
            "gpd:447",
            "probe_cfscript_no_import_edges",
            "CFScript",
            gpd_cfscript_no_imports,
            "the import facts, not the IMPORTS edges (c)",
        ),
        port("gpd:745", "probe_llvmir_function", "LLVM IR", gpd_llvm_function),
        port(
            "gpd:759",
            "probe_llvmir_two_functions",
            "LLVM IR",
            gpd_llvm_two_functions,
        ),
        port("gpd:779", "probe_llvmir_no_type_nodes", "LLVM IR", gpd_llvm_no_types),
        port("gpd:1266", "probe_pine_function", "Pine", gpd_pine_function),
        port("gpd:1285", "probe_pine_type_node", "Pine", gpd_pine_type),
        port("gpd:1314", "probe_qml_function", "QML", gpd_qml_function),
        na(
            "gpd:1338",
            "probe_qml_imports_edge",
            "QML",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`)",
        ),
        port("gpd:1448", "probe_tablegen_def_node", "TableGen", gpd_tablegen_def),
        port("gpd:1462", "probe_tablegen_class_node", "TableGen", gpd_tablegen_class),
        na(
            "gpd:1481",
            "probe_tablegen_include_edge",
            "TableGen",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`); the import facts are in `parity_b10_branches.rs`",
        ),
        port("gpd:1511", "probe_tlaplus_operator", "TLA+", gpd_tlaplus_operator),
        na(
            "gpd:1528",
            "probe_tlaplus_extends_edge",
            "TLA+",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`); the import facts are in `parity_b10_branches.rs`",
        ),
        port("gpd:1552", "probe_tlaplus_no_type_nodes", "TLA+", gpd_tlaplus_no_types),
        port("gpd:1648", "probe_vhdl_entity_node", "VHDL", gpd_vhdl_entity),
        port("gpd:1668", "probe_vhdl_subprogram", "VHDL", gpd_vhdl_subprogram),
        na(
            "gpd:1688",
            "probe_vhdl_use_imports_edge",
            "VHDL",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`); the import facts are in `parity_b10_branches.rs`",
        ),
        port(
            "gpf:5538",
            "probe_devicetree_root_node",
            "DeviceTree",
            gpf_devicetree_root,
        ),
        port(
            "gpf:5556",
            "probe_devicetree_child_nodes",
            "DeviceTree",
            gpf_devicetree_children,
        ),
        na(
            "gpf:5586",
            "probe_devicetree_include_edge",
            "DeviceTree",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`)",
        ),
        port(
            "gpg:1004",
            "probe_linkerscript_module_only",
            "Linker script",
            gpg_linkerscript_module_only,
        ),
        port(
            "gpg:1020",
            "probe_linkerscript_memory_sections",
            "Linker script",
            gpg_linkerscript_memory,
        ),
        port(
            "lc:997",
            "contract_calls_breadth (this batch's rows)",
            "GLSL",
            contract_calls_breadth,
        ),
        na(
            "lc:746",
            "contract_all_grammars_in_graph",
            "GLSL",
            'c',
            "indexes the fixture of every grammar through the production pipeline; the extraction half is `grammar_regression_all`",
        ),
        na(
            "lang:302",
            "lang_* extension rows (.v, .sv, .glsl, .vert, .frag, .qml, .cfc, .cfm, .wgsl, .hlsl, .vhd, .dts, .ld)",
            "GLSL",
            'c',
            "tests `cbm_language_for_extension` of `language.c` and the `.cfc` and `.cls` content rules; the registry test of `plugin.rs` covers the extensions, the content rules are not ported",
        ),
        na(
            "pipe:2063",
            "pipeline_objectscript_export_preserves_calls_sequential_parallel",
            "ObjectScript UDL",
            'c',
            "drives the sequential and parallel index pipeline over Studio Export XML (`cbm_iris_export_to_udl`, `src/pipeline/pass_definitions.c:864`)",
        ),
        na(
            "ext:11068",
            "iris_export_xml_simple_class",
            "ObjectScript UDL",
            'c',
            "tests `cbm_iris_export_to_udl` (`iris_export_xml.c`), the Studio Export XML to UDL text transcoder that the index pipeline runs before extraction; it is no extractor branch and not ported (PORTING.md, Batch B10)",
        ),
        na(
            "ext:11099",
            "iris_export_xml_classmethod",
            "ObjectScript UDL",
            'c',
            "tests `cbm_iris_export_to_udl` (`iris_export_xml.c`); the pipeline transcoder is not ported",
        ),
        na(
            "ext:11133",
            "iris_export_xml_property_parameter_index",
            "ObjectScript UDL",
            'c',
            "tests `cbm_iris_export_to_udl` (`iris_export_xml.c`); the pipeline transcoder is not ported",
        ),
        na(
            "ext:11165",
            "iris_export_xml_calls_extracted",
            "ObjectScript UDL",
            'c',
            "tests `cbm_iris_export_to_udl` and then extracts its output; the pipeline transcoder is not ported (the UDL extraction half is `objectscript_udl_calls_typed_new`)",
        ),
        na(
            "ext:11193",
            "iris_export_xml_multi_class",
            "ObjectScript UDL",
            'c',
            "tests `cbm_iris_export_to_udl` (`iris_export_xml.c`); the pipeline transcoder is not ported",
        ),
        na(
            "ext:10881",
            "objectscript_macro_expand_system",
            "ObjectScript UDL",
            'c',
            "needs the system macro table (`cbm_macro_table_init_system`, `macro_table.c`), a cross-file input of the index pipeline like `return_type_table` (D4)",
        ),
        na(
            "ext:10978",
            "objectscript_macro_expand_local",
            "ObjectScript UDL",
            'c',
            "needs a macro table parsed from an `.inc` file (`cbm_parse_inc_file`); the macro table is a cross-file pipeline input (D4)",
        ),
        na(
            "ext:11003",
            "objectscript_macro_constant_no_extra_call",
            "ObjectScript UDL",
            'c',
            "needs a macro table parsed from an `.inc` file (`cbm_parse_inc_file`); the macro table is a cross-file pipeline input (D4)",
        ),
    ];
    #[cfg(feature = "lang-verilog")]
    {
        v.push(port("ext:2648", "verilog_module", "Verilog", ext_verilog_module));
        v.push(port(
            "gpd:1576",
            "probe_verilog_module_node",
            "Verilog",
            gpd_verilog_module,
        ));
        v.push(port(
            "gpd:1599",
            "probe_verilog_function",
            "Verilog",
            gpd_verilog_function,
        ));
        v.push(port(
            "gpd:1619",
            "probe_verilog_sv_extension",
            "Verilog",
            gpd_verilog_sv,
        ));
        v.push(port_note(
            "cv:408",
            "cv_verilog_ifdef",
            "Verilog",
            cv_verilog_ifdef,
            "the identity only; the `variants` spans are a store feature (a)",
        ));
    }
    #[cfg(feature = "lang-objectscript_udl")]
    {
        use os::*;
        v.extend([
            port(
                "ext:10443",
                "objectscript_udl_method_return_type",
                "ObjectScript UDL",
                method_return_type,
            ),
            port(
                "ext:10467",
                "objectscript_udl_scalar_return_type_not_resolved",
                "ObjectScript UDL",
                scalar_return_type,
            ),
            port("ext:10492", "objectscript_udl_class", "ObjectScript UDL", class),
            port(
                "ext:10502",
                "objectscript_udl_methods_after_goto_label",
                "ObjectScript UDL",
                methods_after_goto_label,
            ),
            port("ext:10531", "objectscript_udl_methods", "ObjectScript UDL", methods),
            port(
                "ext:10553",
                "objectscript_udl_base_classes",
                "ObjectScript UDL",
                base_classes,
            ),
            port(
                "ext:10575",
                "objectscript_udl_multiple_bases",
                "ObjectScript UDL",
                multiple_bases,
            ),
            port(
                "ext:10596",
                "objectscript_udl_properties",
                "ObjectScript UDL",
                properties,
            ),
            port(
                "ext:10632",
                "objectscript_udl_query_member",
                "ObjectScript UDL",
                query_member,
            ),
            port(
                "ext:10647",
                "objectscript_udl_index_member",
                "ObjectScript UDL",
                index_member,
            ),
            port(
                "ext:10661",
                "objectscript_udl_xdata_member",
                "ObjectScript UDL",
                xdata_member,
            ),
            port(
                "ext:10674",
                "objectscript_udl_trigger_member",
                "ObjectScript UDL",
                trigger_member,
            ),
            port_note(
                "ext:10687",
                "objectscript_udl_trigger_body_quit",
                "ObjectScript UDL",
                trigger_body_quit,
                "`docstring` JSON assertions omitted (a)",
            ),
            port_note(
                "ext:10711",
                "objectscript_udl_trigger_body_tokens",
                "ObjectScript UDL",
                trigger_body_tokens,
                "`docstring` and `body_tokens` assertions omitted (a)",
            ),
            port(
                "ext:10740",
                "objectscript_udl_self_call_relative_dot_method",
                "ObjectScript UDL",
                self_call,
            ),
            port(
                "ext:10763",
                "objectscript_udl_calls_typed_new",
                "ObjectScript UDL",
                calls_typed_new,
            ),
            port(
                "ext:10781",
                "objectscript_udl_ensemble_production_def_parses_items",
                "ObjectScript UDL",
                production_def_parses_items,
            ),
            port(
                "ext:10803",
                "objectscript_udl_ensemble_production_def_hs_settings",
                "ObjectScript UDL",
                production_def_hs_settings,
            ),
            port(
                "ext:10826",
                "objectscript_udl_ensemble_production_def_absent_no_error",
                "ObjectScript UDL",
                production_def_absent,
            ),
            port(
                "ext:10842",
                "objectscript_udl_calls_typed_param",
                "ObjectScript UDL",
                calls_typed_param,
            ),
            port(
                "ext:10859",
                "objectscript_udl_calls_typed_property",
                "ObjectScript UDL",
                calls_typed_property,
            ),
            port_note(
                "ext:10954",
                "objectscript_data_flows_class_method_args",
                "ObjectScript UDL",
                data_flows_class_method,
                "call argument assertions omitted (a)",
            ),
            port_note(
                "ext:11028",
                "objectscript_data_flows_instance_method_args",
                "ObjectScript UDL",
                data_flows_instance,
                "call argument assertions omitted (a)",
            ),
        ]);
    }
    #[cfg(feature = "lang-objectscript_routine")]
    v.push(port(
        "ext:10612",
        "objectscript_routine_tags",
        "ObjectScript routine",
        ext_os_routine_tags,
    ));
    v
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

/// Every case has a unique id; every N/A names a reason letter; `PORTING.md`
/// lists every case of this build with the same disposition.
#[test]
fn inventory_matches_porting_md() {
    let cases = all_cases();
    let mut ids = BTreeSet::new();
    for c in &cases {
        assert!(ids.insert(c.id), "duplicate id {}", c.id);
        if let Disp::Na(letter, why) = &c.disp {
            assert!(matches!(letter, 'a' | 'b' | 'c'), "{}: reason letter", c.id);
            assert!(why.len() > 20, "{}: justification too short", c.id);
        }
    }
    let md = include_str!("../PORTING.md");
    let section = md
        .split("\n## Batch B10\n")
        .nth(1)
        .expect("`## Batch B10` section in PORTING.md");
    let section = section.split("\n## ").next().unwrap();
    let rows: Vec<Vec<&str>> = section
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| Id ") && !l.starts_with("|---"))
        .filter(|l| l.split(" | ").count() == 5)
        .map(|l| l.trim_matches('|').split(" | ").map(str::trim).collect())
        .collect();
    let by_id: std::collections::BTreeMap<_, _> = cases.iter().map(|c| (c.id, c)).collect();
    for r in &rows {
        let Some(c) = by_id.get(r[0]) else { continue }; // a heavy row of another build
        assert_eq!(c.name, r[1], "{}: name", r[0]);
        assert_eq!(c.lang, r[2], "{}: language", r[0]);
        let want = match &c.disp {
            Disp::Port(_) => "ported".to_owned(),
            Disp::Na(l, _) => format!("N/A({l})"),
        };
        assert_eq!(r[3], want, "{}: disposition", r[0]);
        if matches!(c.disp, Disp::Port(_)) {
            assert_eq!(r[4], c.note, "{}: note", r[0]);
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
