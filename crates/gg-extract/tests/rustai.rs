//! RustAI (`add-rustai-language`): the `rustai` row selection, the equality of
//! its definitions with the Rust row, the scope of a clause call, and the
//! `rust` row for a body file `rai.gen/<sha>.rs`.
#![cfg(feature = "lang-rustai")]

use gg_extract::{FileFacts, QnCtx, extract, registry};

const QN: QnCtx = QnCtx { project: "" };

const WITH_BLOCKS: &str = "\
spec { requires x > 0; ensures |r| *r > 0; }
#[inline]
pub fn f(x: i32) -> i32 { x }

invariant { self.lo <= self.hi }
pub struct S { lo: i64, hi: i64 }

impl S {
    spec { examples { m(1) == 2; } }
    pub fn m(&self, x: u8) -> u8 { x }
}
";

const WITHOUT_BLOCKS: &str = "\
#[inline]
pub fn f(x: i32) -> i32 { x }

pub struct S { lo: i64, hi: i64 }

impl S {
    pub fn m(&self, x: u8) -> u8 { x }
}
";

/// A definition on (label, qualified name, parent, signature, decorators).
type DefKey = (String, String, Option<String>, String, Vec<String>);

fn defs(f: &FileFacts) -> Vec<DefKey> {
    f.defs
        .iter()
        .map(|d| {
            (
                d.label.clone(),
                d.qn.clone(),
                d.parent.clone(),
                d.signature.clone(),
                d.decorators.clone(),
            )
        })
        .collect()
}

#[test]
fn rai_path_selects_the_rustai_row_and_rs_selects_rust() {
    assert_eq!(registry().for_path("a.rai").map(|p| p.name()), Some("rustai"));
    assert_eq!(registry().for_path("a.rs").map(|p| p.name()), Some("rust"));
    assert!(extract("a.rai", WITH_BLOCKS.as_bytes(), &QN).is_ok());
}

#[test]
fn spec_and_invariant_blocks_do_not_change_the_definitions() {
    let ai = extract("a.rai", WITH_BLOCKS.as_bytes(), &QN).unwrap();
    let rs = extract("a.rs", WITHOUT_BLOCKS.as_bytes(), &QN).unwrap();
    assert!(!ai.parse_incomplete, "the blocks parse");
    assert!(ai.defs.iter().any(|d| d.label == "Function"));
    assert!(ai.defs.iter().any(|d| d.label == "Struct"));
    assert_eq!(defs(&ai), defs(&rs));
    assert_eq!(ai.module_qn, rs.module_qn);
}

#[test]
fn a_clause_call_belongs_to_the_module_scope() {
    let src = "spec { examples { f(1) == 2; } }\npub fn f(x: i32) -> i32 { x }\n";
    let facts = extract("a.rai", src.as_bytes(), &QN).unwrap();
    let call = facts
        .calls
        .iter()
        .find(|c| c.callee_name == "f")
        .expect("the example call");
    assert_eq!(call.enclosing_func_qn, facts.module_qn);
}

#[test]
fn a_body_file_selects_the_rust_row_and_its_calls_belong_to_its_module() {
    let path = "rai.gen/0123abcd.rs";
    assert_eq!(registry().for_path(path).map(|p| p.name()), Some("rust"));
    let facts = extract(path, b"{ helper(1) }\n", &QN).unwrap();
    assert!(facts.module_qn.ends_with("rai.gen.0123abcd"), "{}", facts.module_qn);
    let call = facts
        .calls
        .iter()
        .find(|c| c.callee_name == "helper")
        .expect("the block call");
    assert_eq!(call.enclosing_func_qn, facts.module_qn);
}
