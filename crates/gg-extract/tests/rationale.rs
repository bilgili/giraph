//! `add-rationale-and-section-nodes`: the outline rule (D2), the marker rule
//! (D3, D4), and the target rule of `ANNOTATES` (D5), one fixture per
//! comment family.

use gg_extract::{FileFacts, QnCtx, extract};

fn x(path: &str, src: &str) -> FileFacts {
    extract(path, src.as_bytes(), &QnCtx { project: "t" }).expect("extract")
}

/// `(name, qn, sig, span, parent)` of one Section def.
type Sec<'f> = (&'f str, &'f str, &'f str, [u32; 2], Option<&'f str>);

/// Each Section def.
fn sections(f: &FileFacts) -> Vec<Sec<'_>> {
    f.defs
        .iter()
        .filter(|d| d.label == "Section")
        .map(|d| {
            (
                d.name.as_str(),
                d.qn.as_str(),
                d.signature.as_str(),
                [d.start_line, d.end_line],
                d.parent.as_deref(),
            )
        })
        .collect()
}

/// `(name, span, target qn)` of each note.
fn notes(f: &FileFacts) -> Vec<(&str, [u32; 2], Option<&str>)> {
    f.notes
        .iter()
        .map(|n| {
            (
                n.name.as_str(),
                [n.start_line, n.end_line],
                n.target.map(|i| f.defs[i].qn.as_str()),
            )
        })
        .collect()
}

#[test]
fn nested_atx_headings_give_a_heading_path() {
    let f = x(
        "README.md",
        "# Tool\n\nintro\n\n## Install\n\ntext\n\n### With uv\n\nrun\n\n## Usage\n\nend\n",
    );
    assert_eq!(
        sections(&f),
        [
            ("Tool", "t.README.Tool", "", [1, 15], None),
            ("Install", "t.README.Tool.Install", "", [5, 12], Some("t.README.Tool")),
            (
                "With uv",
                "t.README.Tool.Install.With-uv",
                "",
                [9, 12],
                Some("t.README.Tool.Install")
            ),
            ("Usage", "t.README.Tool.Usage", "", [13, 15], Some("t.README.Tool")),
        ]
    );
}

#[test]
fn setext_headings_have_levels_one_and_two() {
    let f = x("a.md", "Title\n=====\n\nSub\n---\n\ntext\n");
    assert_eq!(
        sections(&f),
        [
            ("Title", "t.a.Title", "", [1, 7], None),
            ("Sub", "t.a.Title.Sub", "", [4, 7], Some("t.a.Title")),
        ]
    );
}

#[test]
fn empty_heading_gives_no_section_and_its_children_take_the_named_parent() {
    let f = x("a.md", "# A\n##\n### B\n");
    assert_eq!(
        sections(&f),
        [
            ("A", "t.a.A", "", [1, 3], None),
            ("B", "t.a.A.B", "", [3, 3], Some("t.a.A")),
        ]
    );
    // Spec "Empty heading": an empty `#` ends no span.
    let f = x("a.md", "# A\n\n## B\n\n#\n\n### C\n");
    assert_eq!(
        sections(&f),
        [
            ("A", "t.a.A", "", [1, 7], None),
            ("B", "t.a.A.B", "", [3, 7], Some("t.a.A")),
            ("C", "t.a.A.B.C", "", [7, 7], Some("t.a.A.B")),
        ]
    );
}

#[test]
fn repeated_headings_under_one_parent_get_ordinals() {
    let f = x("a.md", "# Tool\n## Usage\none\n## Usage\ntwo\n");
    let s = sections(&f);
    assert_eq!(s[1], ("Usage", "t.a.Tool.Usage", "", [2, 3], Some("t.a.Tool")));
    assert_eq!(s[2], ("Usage", "t.a.Tool.Usage", "#2", [4, 5], Some("t.a.Tool")));
    assert_ne!(f.defs[2].body_hash, f.defs[3].body_hash);
}

#[test]
fn rst_levels_follow_the_first_appearance_of_each_style() {
    let src = "=====\nTitle\n=====\n\nPart\n----\n\nSub\n~~~\n\nNext\n----\n\nx\n";
    let f = x("a.rst", src);
    assert_eq!(
        sections(&f),
        [
            ("Title", "t.a.Title", "", [1, 14], None),
            ("Part", "t.a.Title.Part", "", [5, 10], Some("t.a.Title")),
            ("Sub", "t.a.Title.Part.Sub", "", [8, 10], Some("t.a.Title.Part")),
            ("Next", "t.a.Title.Next", "", [11, 14], Some("t.a.Title")),
        ]
    );
}

#[test]
fn rust_safety_in_a_body_annotates_the_function() {
    let src = "fn read_raw(p: *const u8) -> u8 {\n    // SAFETY: the buffer outlives the call\n    unsafe { *p }\n}\n";
    let f = x("a.rs", src);
    assert_eq!(notes(&f), [("SAFETY", [2, 2], Some("t.a.read_raw"))]);
    assert_eq!(f.notes[0].qn, "t.a.read_raw.SAFETY");
    assert_eq!(f.notes[0].sig, "");
}

#[test]
fn multi_line_comment_group_spans_every_line() {
    let src = "fn f() {\n    // SAFETY: one\n    // two\n    // three\n    let x = 1;\n}\n";
    let f = x("a.rs", src);
    assert_eq!(notes(&f), [("SAFETY", [2, 4], Some("t.a.f"))]);
    let edited = x("a.rs", &src.replace("three", "four"));
    assert_ne!(f.notes[0].body_hash, edited.notes[0].body_hash);
}

#[test]
fn rust_doc_comment_above_an_attribute_annotates_the_struct() {
    let f = x(
        "a.rs",
        "/// NOTE: keep in sync\n#[derive(Debug)]\nstruct S {\n    a: u8,\n}\n",
    );
    assert_eq!(notes(&f), [("NOTE", [1, 1], Some("t.a.S"))]);
}

#[test]
fn rust_block_comment_is_one_group() {
    let f = x("a.rs", "fn f() {\n    /* HACK: the\n       old api */\n    g();\n}\n");
    assert_eq!(notes(&f), [("HACK", [2, 3], Some("t.a.f"))]);
}

#[test]
fn comment_above_an_impl_does_not_annotate_its_method() {
    let f = x(
        "a.rs",
        "struct Foo;\n// NOTE: generated\nimpl Foo {\n    fn a() {}\n}\n",
    );
    let n = notes(&f);
    assert_eq!(n.len(), 1);
    assert_ne!(n[0].2, Some("t.a.Foo.a"));
}

#[test]
fn python_why_above_def_and_trailing_note() {
    let src = "# WHY: retries hide flaky disks\ndef fetch():\n    x = 1  # NOTE: one try\n    return x\n";
    let f = x("a.py", src);
    assert_eq!(
        notes(&f),
        [("WHY", [1, 1], Some("t.a.fetch")), ("NOTE", [3, 3], Some("t.a.fetch"))]
    );
    // Two notes of one owner with distinct names keep the empty ordinal.
    assert!(f.notes.iter().all(|n| n.sig.is_empty()));
}

#[test]
fn python_comment_above_a_method_annotates_the_method() {
    let src = "class Store:\n    x = 1\n\n    # NOTE: callers hold the lock\n    def put(self):\n        pass\n";
    let f = x("a.py", src);
    assert_eq!(notes(&f), [("NOTE", [4, 4], Some("t.a.Store.put"))]);
}

#[test]
fn python_decorated_def() {
    let f = x("a.py", "# NOTE: cached\n@cache\ndef f():\n    pass\n");
    assert_eq!(notes(&f), [("NOTE", [1, 1], Some("t.a.f"))]);
}

#[test]
fn typescript_hack_above_an_exported_function() {
    let f = x("a.ts", "// HACK: until v2\nexport function f(): void {}\n");
    assert_eq!(notes(&f), [("HACK", [1, 1], Some("t.a.f"))]);
}

#[test]
fn adr_reference_inside_a_sentence() {
    let f = x(
        "a.py",
        "def f():\n    # This follows ADR-0007 and not XADR-1.\n    pass\n",
    );
    assert_eq!(notes(&f), [("ADR-0007", [2, 2], Some("t.a.f"))]);
}

#[test]
fn module_level_note_has_no_target() {
    // A blank line between the group and the next statement breaks the
    // lead rule: a file header note annotates no definition.
    let f = x("a.py", "import os\n# NOTE: top\n\nx = os.sep\n");
    assert_eq!(notes(&f), [("NOTE", [2, 2], None)]);
    let f = x("a.py", "import os\n\n# NOTE: top\n");
    assert_eq!(notes(&f), [("NOTE", [3, 3], None)]);
    assert_eq!(f.notes[0].qn, "t.a.NOTE");
}

#[test]
fn blank_line_breaks_the_lead_rule() {
    let f = x("a.rs", "// NOTE: a\n\n// WHY: b\nfn f() {}\n");
    assert_eq!(notes(&f), [("NOTE", [1, 1], None), ("WHY", [3, 3], Some("t.a.f"))]);
}

/// A Rust inner doc comment documents its enclosing item, not the next one.
#[test]
fn rust_inner_doc_comment_is_holder_only() {
    let f = x("a.rs", "//! NOTE: module rationale\nfn f() {}\n");
    assert_eq!(notes(&f), [("NOTE", [1, 1], None)]);
    let f = x("a.rs", "fn f() {\n    /*! WHY: x */\n    g();\n}\n");
    assert_eq!(notes(&f), [("WHY", [2, 2], Some("t.a.f"))]);
}

/// D3 step 2 in the default build: the Kconfig `comment "..."` entry is a
/// statement with `comment` in its kind, not an extra, so it gives no note;
/// a `#` comment, an extra, does.
#[test]
fn kconfig_comment_entry_is_no_comment_node() {
    let f = x("Kconfig", "comment \"see ADR-12\"\n");
    assert!(f.notes.is_empty(), "{:?}", notes(&f));
    let f = x("Kconfig", "# see ADR-12\nconfig FOO\n\tbool \"foo\"\n");
    assert_eq!(f.notes.len(), 1);
    assert_eq!(f.notes[0].name, "ADR-12");
}

#[test]
fn todo_and_no_marker_give_no_note() {
    assert!(x("a.rs", "fn f() {\n    // TODO: remove this\n}\n").notes.is_empty());
    assert!(x("a.rs", "fn f() {\n    // plain\n}\n").notes.is_empty());
    // A marker outside a comment (a string) is no note.
    assert!(x("a.py", "s = \"NOTE: x\"\n").notes.is_empty());
}

#[test]
fn two_notes_of_one_qn_get_ordinals() {
    let src = "fn f() {\n    // SAFETY: a\n    g();\n    // SAFETY: b\n    h();\n}\n";
    let f = x("a.rs", src);
    let sigs: Vec<&str> = f.notes.iter().map(|n| n.sig.as_str()).collect();
    assert_eq!(sigs, ["", "#2"]);
}

/// The Markdown block grammar parses `<!-- -->` as an `html_block`, which is
/// no extra node: the comment rule gives no note (design Risks).
#[test]
fn markdown_html_comment_is_no_comment_node() {
    let f = x("a.md", "<!-- NOTE: generated -->\n# Title\n\ntext\n");
    assert!(f.notes.is_empty());
}

#[cfg(feature = "lang-sql")]
#[test]
fn sql_note_above_create_table_and_comment_on_statement() {
    let f = x("a.sql", "-- NOTE: append only\nCREATE TABLE t (id INT);\n");
    assert_eq!(notes(&f), [("NOTE", [1, 1], Some("t.a.t"))]);
    let f = x("a.sql", "CREATE TABLE t (id INT);\nCOMMENT ON TABLE t IS 'ADR-12';\n");
    assert!(f.notes.is_empty());
}
