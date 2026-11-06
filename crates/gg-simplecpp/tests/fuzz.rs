//! Property test: random small inputs never panic, and the line map is
//! well formed. The alphabet holds no `line`/`file` word, so no source
//! `#line` directive can renumber lines.

use std::collections::BTreeMap;

use gg_simplecpp::{Options, preprocess_with_map};
use proptest::prelude::*;

const PIECES: &[&str] = &[
    "#",
    "##",
    "define ",
    "undef ",
    "if ",
    "ifdef ",
    "ifndef ",
    "elif ",
    "else",
    "endif",
    "include ",
    "pragma once",
    "error ",
    "defined",
    "(",
    ")",
    ",",
    "...",
    "__VA_ARGS__",
    "__VA_OPT__",
    "__COUNTER__",
    "__LINE__",
    "__FILE__",
    "F",
    "G",
    "X",
    "MOD_API",
    "x",
    "1",
    "0",
    "0x1f",
    "'a'",
    "\"s\"",
    "<a.h>",
    "\"a.h\"",
    "R\"(r)\"",
    "+",
    "-",
    "*",
    "/",
    "?",
    ":",
    "&&",
    "||",
    "!",
    "==",
    "<",
    ">",
    "{",
    "}",
    ";",
    " ",
    " ",
    "\t",
    "\n",
    "\n",
    "\\\n",
    "/*",
    "*/",
    "//",
    "\\",
    "\r\n",
    "\u{e9}",
];

fn input() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(PIECES), 0..60).prop_map(|v| v.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]
    #[test]
    fn never_panics_and_map_is_monotone(src in input(), cpp in any::<bool>()) {
        let headers: BTreeMap<String, Vec<u8>> =
            [("a.h".to_string(), b"#define X 2\nint h;\n".to_vec())].into();
        let opts = Options { cpp_mode: cpp, headers: Some(&headers), ..Default::default() };
        let Some(p) = preprocess_with_map(src.as_bytes(), "m.c", &opts) else { return Ok(()) };
        let n = p.source.iter().filter(|&&c| c == b'\n').count() + 1;
        prop_assert_eq!(p.expanded_line_count, n);
        prop_assert_eq!(p.original_line_by_expanded_line.len(), n + 1);
        prop_assert_eq!(p.belongs_to_main_file.len(), n + 1);
        prop_assert_eq!(p.original_line_by_expanded_line[0], 0);
        let src_lines = src.matches('\n').count() as u32 + 1;
        // Monotone: inside a run between two `#line` lines, each line maps to
        // the one before plus one. Main-file lines stay within the source.
        let mut prev: Option<u32> = None;
        for l in 1..=n {
            let o = p.original_line_by_expanded_line[l];
            if o == 0 {
                prop_assert!(!p.belongs_to_main_file[l]);
                prev = None;
                continue;
            }
            if let Some(q) = prev {
                prop_assert_eq!(o, q + 1);
            }
            prev = Some(o);
            if p.belongs_to_main_file[l] {
                prop_assert!(o <= src_lines, "line {} maps to {} > {}", l, o, src_lines);
            }
        }
    }
}
