//! `node-key-collisions` D1: the QN of a Go (and templ) method holds its
//! receiver type, `<scope>.<Type>.<name>`, so two methods of one name on two
//! types are two definitions, and a call inside a method has the QN of the
//! method as its enclosing QN.

use gg_extract::{FileFacts, QnCtx, extract};

const QN: QnCtx = QnCtx { project: "" };

fn facts(path: &str, src: &str) -> FileFacts {
    let f = extract(path, src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete, "{path} parses");
    f
}

/// `(label, qn, parent, start, end)` of each def that is not the Module.
fn defs(f: &FileFacts) -> Vec<(&str, &str, Option<&str>, u32, u32)> {
    f.defs
        .iter()
        .filter(|d| d.label != "Module")
        .map(|d| {
            (
                d.label.as_str(),
                d.qn.as_str(),
                d.parent.as_deref(),
                d.start_line,
                d.end_line,
            )
        })
        .collect()
}

/// `(callee, enclosing QN)` of each call.
fn calls(f: &FileFacts) -> Vec<(&str, &str)> {
    f.calls
        .iter()
        .map(|c| (c.callee_name.as_str(), c.enclosing_func_qn.as_str()))
        .collect()
}

const UTIL: &str = "\
package util

type Widget struct{ n int }
type Box struct{ n int }

func (w *Widget) Bump() int {
\tw.n++
\treturn w.n
}

func (b *Box) Bump() int {
\tb.n += 2
\treturn b.n
}

func (w *Widget) Grow() int { return w.Bump() }

func (b Box) Peek() int { return b.n }

func Free() int { return helper() }

func (w (*Widget)) Paren() {}
";

#[test]
fn one_method_name_on_two_types_is_two_defs() {
    let f = facts("util/util.go", UTIL);
    let methods: Vec<_> = defs(&f).into_iter().filter(|d| d.0 == "Method").collect();
    assert_eq!(
        methods,
        [
            ("Method", "util.Widget.Bump", Some("util.Widget"), 6, 9),
            ("Method", "util.Box.Bump", Some("util.Box"), 11, 14),
            ("Method", "util.Widget.Grow", Some("util.Widget"), 16, 16),
            // A value receiver.
            ("Method", "util.Box.Peek", Some("util.Box"), 18, 18),
            // A parenthesised receiver type (D1).
            ("Method", "util.Widget.Paren", Some("util.Widget"), 22, 22),
        ]
    );
    // A function without a receiver keeps `<scope>.<name>`.
    assert!(
        defs(&f).contains(&("Function", "util.Free", None, 20, 20)),
        "{:?}",
        defs(&f)
    );
}

#[test]
fn parenthesised_receiver_names_the_type() {
    // Spec scenario "Parenthesised receiver": `(*T)`, `(T)`, and `((*T))`.
    let f = facts(
        "util/util.go",
        "package util\n\nfunc (w (*Widget)) Same() {}\n\nfunc (b (*Box)) Same() {}\n\n\
func (b (Box)) ParenV() {}\n\nfunc (s ((*Stack[T]))) Deep() { s.Same() }\n",
    );
    let methods: Vec<_> = defs(&f).into_iter().filter(|d| d.0 == "Method").collect();
    assert_eq!(
        methods,
        [
            ("Method", "util.Widget.Same", Some("util.Widget"), 3, 3),
            ("Method", "util.Box.Same", Some("util.Box"), 5, 5),
            ("Method", "util.Box.ParenV", Some("util.Box"), 7, 7),
            ("Method", "util.Stack.Deep", Some("util.Stack"), 9, 9),
        ]
    );
    assert_eq!(calls(&f), [("s.Same", "util.Stack.Deep")]);
}

#[test]
fn call_inside_a_method_has_the_method_qn() {
    let f = facts("util/util.go", UTIL);
    assert_eq!(
        calls(&f),
        [("w.Bump", "util.Widget.Grow"), ("helper", "util.Free")],
        "{:?}",
        f.calls
    );
}

#[test]
fn generic_receiver_drops_the_type_parameters() {
    let f = facts(
        "col/stack.go",
        "package col\n\ntype Stack[T any] struct{ items []T }\n\n\
func (s *Stack[T]) Push(v T) { s.items = grow(s.items, v) }\n\n\
func (p Pair[K, V]) Key() K { return p.k }\n",
    );
    let qns: Vec<&str> = defs(&f).into_iter().filter(|d| d.0 == "Method").map(|d| d.1).collect();
    assert_eq!(qns, ["col.Stack.Push", "col.Pair.Key"]);
    assert!(qns[0].ends_with("Stack.Push"));
    assert_eq!(calls(&f), [("grow", "col.Stack.Push")]);
}

#[test]
fn receiver_type_in_another_file_gets_the_same_form() {
    // `Widget` is declared in `util/util.go`; the package is the directory.
    let f = facts(
        "util/ext.go",
        "package util\n\nfunc (w *Widget) Shrink() { w.Bump() }\n",
    );
    assert_eq!(defs(&f), [("Method", "util.Widget.Shrink", Some("util.Widget"), 3, 3)]);
    assert_eq!(calls(&f), [("w.Bump", "util.Widget.Shrink")]);
}

#[test]
fn templ_method_has_the_receiver_type() {
    let f = facts(
        "view/page.templ",
        "package view\n\ntype Page struct{}\n\nfunc (p *Page) Title() string { return trim(\"t\") }\n\n\
func (q Other) Title() string { return \"o\" }\n",
    );
    let methods: Vec<_> = defs(&f).into_iter().filter(|d| d.0 == "Method").collect();
    assert_eq!(
        methods,
        [
            ("Method", "view.page.Page.Title", Some("view.page.Page"), 5, 5),
            ("Method", "view.page.Other.Title", Some("view.page.Other"), 7, 7),
        ]
    );
    assert_eq!(calls(&f), [("trim", "view.page.Page.Title")]);
}
