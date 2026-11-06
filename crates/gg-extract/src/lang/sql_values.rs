//! Port of upstream `internal/cbm/sql_values.c` (codebase-memory-mcp @
//! d4980ad7570b, MIT): keep a SQL data dump's literal rows out of the parse
//! (issue 1735).
//!
//! A dump is almost entirely `INSERT ... VALUES (..),(..),...` rows of plain
//! literals. Those rows contribute nothing to the graph, yet the parser builds
//! a tree for each. [`kept_ranges`] finds, in one linear quote- and
//! comment-aware scan, every value tuple after the first of an
//! `INSERT`/`REPLACE ... VALUES` list that holds only literals, and returns the
//! complement as included ranges for the parser. Byte offsets and positions of
//! the kept text do not change. The scan knows one statement shape and keeps
//! everything it is unsure about.

use tree_sitter::{Point, Range};

struct Scan<'a> {
    s: &'a [u8],
    i: usize,
    row: usize,
    /// Byte offset where the current row starts.
    bol: usize,
}

/// C `isspace` in the C locale.
fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// `sqlv_word_char` (sql_values.c:68).
fn word_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 0x80
}

/// `sqlv_word_is` (sql_values.c:72): a case-insensitive match of the word.
fn word_is(w: &[u8], kw: &str) -> bool {
    w.eq_ignore_ascii_case(kw.as_bytes())
}

impl Scan<'_> {
    /// `sqlv_at` (sql_values.c:44): the byte `off` ahead, or NUL past the end.
    fn at(&self, off: usize) -> u8 {
        self.s.get(self.i + off).copied().unwrap_or(0)
    }

    /// `sqlv_step` (sql_values.c:48).
    fn step(&mut self) {
        if self.s[self.i] == b'\n' {
            self.row += 1;
            self.bol = self.i + 1;
        }
        self.i += 1;
    }

    fn steps(&mut self, n: usize) {
        for _ in 0..n {
            self.step();
        }
    }

    /// `sqlv_point` (sql_values.c:56).
    fn point(&self) -> Point {
        Point {
            row: self.row,
            column: self.i - self.bol,
        }
    }

    /// `sqlv_skip_quoted` (sql_values.c:81): consume a `'..'`, `".."`, or
    /// `` `..` `` run from the opening quote. Doubled quotes escape everywhere;
    /// a backslash escapes in strings and `".."`. Sets `raw_newline` when the
    /// run crosses a line break. False if it never closes.
    fn skip_quoted(&mut self, raw_newline: &mut bool) -> bool {
        let q = self.s[self.i];
        self.step();
        while self.i < self.s.len() {
            let c = self.s[self.i];
            if c == b'\n' {
                *raw_newline = true;
            }
            if c == b'\\' && q != b'`' && self.i + 1 < self.s.len() {
                self.steps(2);
                continue;
            }
            self.step();
            if c == q {
                if self.at(0) != q {
                    return true;
                }
                self.step(); // a doubled quote is an escaped quote character
            }
        }
        false
    }

    /// `sqlv_skip_dollar` (sql_values.c:104): `$tag$ ... $tag$`. False,
    /// consuming nothing, when the `$` opens no dollar quote.
    fn skip_dollar(&mut self) -> bool {
        let mut t = self.i + 1;
        if t < self.s.len() && self.s[t].is_ascii_digit() {
            return false;
        }
        while t < self.s.len() && self.s[t] != b'$' && word_char(self.s[t]) {
            t += 1;
        }
        if t >= self.s.len() || self.s[t] != b'$' {
            return false;
        }
        let tag_len = t - self.i + 1;
        let tag = self.s[self.i..self.i + tag_len].to_vec();
        self.steps(tag_len);
        while self.i < self.s.len() {
            if self.s[self.i] == b'$' && self.s.len() - self.i >= tag_len && self.s[self.i..self.i + tag_len] == tag[..]
            {
                self.steps(tag_len);
                return true;
            }
            self.step();
        }
        true
    }

    /// `sqlv_skip_comment` (sql_values.c:124): one comment at the cursor.
    fn skip_comment(&mut self) -> bool {
        let (c, n) = (self.at(0), self.at(1));
        if (c == b'-' && n == b'-') || c == b'#' {
            while self.i < self.s.len() && self.s[self.i] != b'\n' {
                self.step();
            }
            return true;
        }
        if c == b'/' && n == b'*' {
            self.steps(2);
            while self.i < self.s.len() && !(self.s[self.i] == b'*' && self.at(1) == b'/') {
                self.step();
            }
            if self.i < self.s.len() {
                self.steps(2);
            }
            return true;
        }
        false
    }

    /// `sqlv_skip_trivia` (sql_values.c:148): whitespace and comments.
    /// `ws_only` is cleared when a comment was among them.
    fn skip_trivia(&mut self, mut ws_only: Option<&mut bool>) {
        while self.i < self.s.len() {
            if is_space(self.s[self.i]) {
                self.step();
            } else if self.skip_comment() {
                if let Some(w) = ws_only.as_deref_mut() {
                    *w = false;
                }
            } else {
                return;
            }
        }
    }

    /// `sqlv_skip_any_quoted` (sql_values.c:165).
    fn skip_any_quoted(&mut self) -> bool {
        let c = self.s[self.i];
        if matches!(c, b'\'' | b'"' | b'`') {
            let mut nl = false;
            let _ = self.skip_quoted(&mut nl);
            return true;
        }
        c == b'$' && self.skip_dollar()
    }

    /// `sqlv_skip_balanced` (sql_values.c:176): from inside an open
    /// parenthesis, consume through its matching `)`.
    fn skip_balanced(&mut self) -> bool {
        let mut depth = 1;
        while self.i < self.s.len() {
            if self.skip_comment() || self.skip_any_quoted() {
                continue;
            }
            let c = self.s[self.i];
            self.step();
            if c == b'(' {
                depth += 1;
            } else if c == b')' {
                depth -= 1;
                if depth == 0 {
                    return true;
                }
            }
        }
        false
    }

    /// `sqlv_read_string` (sql_values.c:192): a string without a raw newline.
    fn read_string(&mut self) -> bool {
        let mut nl = false;
        self.skip_quoted(&mut nl) && !nl
    }

    /// `sqlv_read_number` (sql_values.c:198): `12`, `-3.5`, `1e-9`, `.5`,
    /// `0x1F`, `0b101`, followed by a non-word character.
    fn read_number(&mut self) -> bool {
        let n = self.at(1);
        if self.at(0) == b'0' && (n == b'x' || n == b'X') && self.at(2).is_ascii_hexdigit() {
            self.steps(2);
            while self.at(0).is_ascii_hexdigit() {
                self.step();
            }
        } else if self.at(0) == b'0' && (n == b'b' || n == b'B') && matches!(self.at(2), b'0' | b'1') {
            self.steps(2);
            while matches!(self.at(0), b'0' | b'1') {
                self.step();
            }
        } else {
            while self.at(0).is_ascii_digit() || self.at(0) == b'.' {
                self.step();
            }
            let (e, s1) = (self.at(0), self.at(1));
            if (e == b'e' || e == b'E')
                && (s1.is_ascii_digit() || ((s1 == b'+' || s1 == b'-') && self.at(2).is_ascii_digit()))
            {
                self.steps(2);
                while self.at(0).is_ascii_digit() {
                    self.step();
                }
            }
        }
        !word_char(self.at(0)) && self.at(0) != b'.'
    }

    /// `sqlv_read_word_literal` (sql_values.c:231): `NULL`, `TRUE`, `FALSE`,
    /// `DEFAULT`, an `X'..'`, `B'..'`, or `N'..'` string, or a `_charset`
    /// introducer before a string or number.
    fn read_word_literal(&mut self) -> bool {
        let start = self.i;
        while word_char(self.at(0)) {
            self.step();
        }
        let w = &self.s[start..self.i];
        let n = w.len();
        if ["NULL", "TRUE", "FALSE", "DEFAULT"].iter().any(|k| word_is(w, k)) {
            return true;
        }
        if n == 1 && b"xXbBnN".contains(&w[0]) && self.at(0) == b'\'' {
            return self.read_string();
        }
        if n > 1 && w[0] == b'_' {
            self.skip_trivia(None);
            if self.at(0) == b'\'' {
                return self.read_string();
            }
            return self.at(0).is_ascii_digit() && self.read_number();
        }
        false
    }

    /// `sqlv_read_literal` (sql_values.c:258): one value if it is a plain
    /// literal. Never consumes a parenthesis.
    fn read_literal(&mut self) -> bool {
        let (c, n) = (self.at(0), self.at(1));
        if c == b'\'' {
            return self.read_string();
        }
        if (c == b'-' || c == b'+') && (n.is_ascii_digit() || (n == b'.' && self.at(2).is_ascii_digit())) {
            self.step();
            return self.read_number();
        }
        if c.is_ascii_digit() || (c == b'.' && n.is_ascii_digit()) {
            return self.read_number();
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            return self.read_word_literal();
        }
        false
    }

    /// `sqlv_scan_tuple` (sql_values.c:283): consume one tuple from its `(`.
    /// `literal` says whether every value in it was a plain literal. False if
    /// the tuple never closes.
    fn scan_tuple(&mut self, literal: &mut bool) -> bool {
        self.step();
        self.skip_trivia(None);
        if self.at(0) == b')' {
            self.step();
            *literal = true;
            return true;
        }
        while self.read_literal() {
            self.skip_trivia(None);
            let c = self.at(0);
            if c == b')' {
                self.step();
                *literal = true;
                return true;
            }
            if c != b',' {
                break;
            }
            self.step();
            self.skip_trivia(None);
        }
        *literal = false;
        self.skip_balanced()
    }

    /// `sqlv_handle_values` (sql_values.c:337): the cursor sits just past
    /// `VALUES`. Keep the first tuple; exclude each later literal-only tuple
    /// with the comma before it. Runs of excluded tuples separated only by
    /// whitespace become one exclusion.
    fn handle_values(&mut self, ex: &mut Vec<Range>) {
        self.skip_trivia(None);
        let mut literal = false;
        if self.at(0) != b'(' || !self.scan_tuple(&mut literal) {
            return;
        }
        let mut pending = false;
        let mut cur = Range {
            start_byte: 0,
            end_byte: 0,
            start_point: Point { row: 0, column: 0 },
            end_point: Point { row: 0, column: 0 },
        };
        loop {
            let mut ws_only = true;
            self.skip_trivia(Some(&mut ws_only));
            if self.at(0) != b',' {
                break;
            }
            let comma = self.i;
            let comma_pt = self.point();
            self.step();
            self.skip_trivia(None);
            if self.at(0) != b'(' || !self.scan_tuple(&mut literal) {
                break;
            }
            if !literal {
                if pending {
                    ex.push(cur);
                }
                pending = false;
                continue;
            }
            if !pending || !ws_only {
                if pending {
                    ex.push(cur);
                }
                cur.start_byte = comma;
                cur.start_point = comma_pt;
                pending = true;
            }
            cur.end_byte = self.i;
            cur.end_point = self.point();
        }
        if pending {
            ex.push(cur);
        }
    }

    /// `sqlv_on_word` (sql_values.c:402).
    fn on_word(&mut self, st: &mut Stmt, ex: &mut Vec<Range>) {
        let start = self.i;
        while self.i < self.s.len() && word_char(self.s[self.i]) {
            self.step();
        }
        let w = &self.s[start..self.i];
        if !st.started {
            st.started = true;
            st.insert = word_is(w, "INSERT") || word_is(w, "REPLACE");
        } else if st.insert && st.depth == 0 && (word_is(w, "VALUES") || word_is(w, "VALUE")) {
            self.handle_values(ex);
        }
    }

    /// `sqlv_scan_file` (sql_values.c:419).
    fn scan_file(&mut self, ex: &mut Vec<Range>) {
        let mut st = Stmt::default();
        while self.i < self.s.len() {
            if self.skip_comment() {
                continue;
            }
            let c = self.s[self.i];
            if self.skip_any_quoted() {
                st.started = true;
                continue;
            }
            if word_char(c) {
                self.on_word(&mut st, ex);
                continue;
            }
            if c == b';' {
                st = Stmt::default();
            } else if c == b'(' {
                st.depth += 1;
            } else if c == b')' && st.depth > 0 {
                st.depth -= 1;
            }
            if !is_space(c) && c != b';' {
                st.started = true;
            }
            self.step();
        }
    }
}

/// `sqlv_stmt_t` (sql_values.c:395).
#[derive(Default)]
struct Stmt {
    /// A token of the current statement has been seen.
    started: bool,
    /// The statement began with `INSERT` or `REPLACE`.
    insert: bool,
    depth: i32,
}

/// `cbm_sql_values_kept_ranges` (sql_values.c:426): the ranges the parser
/// reads, the complement of the excluded literal tuples. `None` when no tuple
/// is excluded: the whole file is parsed.
pub(super) fn kept_ranges(src: &[u8]) -> Option<Vec<Range>> {
    if src.is_empty() {
        return None;
    }
    let mut sc = Scan {
        s: src,
        i: 0,
        row: 0,
        bol: 0,
    };
    let mut ex: Vec<Range> = Vec::new();
    sc.scan_file(&mut ex);
    if ex.is_empty() {
        return None;
    }
    // The scan ended at the end of the file: its cursor is the end point.
    let end = sc.point();
    let mut kept = Vec::with_capacity(ex.len() + 1);
    let mut from = 0;
    let mut from_pt = Point { row: 0, column: 0 };
    for k in 0..=ex.len() {
        let to = ex.get(k).map_or(src.len(), |e| e.start_byte);
        let to_pt = ex.get(k).map_or(end, |e| e.start_point);
        if to > from {
            kept.push(Range {
                start_byte: from,
                end_byte: to,
                start_point: from_pt,
                end_point: to_pt,
            });
        }
        if let Some(e) = ex.get(k) {
            from = e.end_byte;
            from_pt = e.end_point;
        }
    }
    Some(kept)
}

#[cfg(test)]
mod tests {
    use super::kept_ranges;

    /// The text the parser sees: every kept range, concatenated.
    fn kept_text(src: &str, k: &[tree_sitter::Range]) -> String {
        k.iter()
            .map(|r| String::from_utf8_lossy(&src.as_bytes()[r.start_byte..r.end_byte]).into_owned())
            .collect()
    }

    /// `sql_values_scanner_excludes_only_literal_rows_issue1735`
    /// (test_parse_coverage.c:1388): `(source, what the parser sees)`; `None`
    /// means nothing is excluded.
    #[test]
    fn excludes_only_literal_rows() {
        let cases: &[(&str, Option<&str>)] = &[
            (
                "INSERT INTO t VALUES (1,'a'),(2,'b\\'c'),(3,NULL);",
                Some("INSERT INTO t VALUES (1,'a');"),
            ),
            (
                "INSERT INTO t VALUES (1),(f(2)),(3);",
                Some("INSERT INTO t VALUES (1),(f(2));"),
            ),
            (
                "insert into t values (1),(-2.5e3),(0x1F),(_binary 'x'),(DEFAULT),(true),(X'0A'),('it''s'),(.5),();",
                Some("insert into t values (1);"),
            ),
            (
                "REPLACE INTO t VALUES (1), /* c */ (2), (3);",
                Some("REPLACE INTO t VALUES (1);"),
            ),
            (
                "INSERT INTO t VALUES (1),(2) -- c\n,(3);",
                Some("INSERT INTO t VALUES (1) -- c\n;"),
            ),
            (
                "INSERT INTO t VALUES (1),((SELECT id FROM u)),(x),(\"q\"),(`b`),(a.b);",
                None,
            ),
            (
                "INSERT INTO t VALUES (1),('a\nb'),(2);",
                Some("INSERT INTO t VALUES (1),('a\nb');"),
            ),
            (
                "INSERT INTO t VALUES (1),(2) ON DUPLICATE KEY UPDATE a=VALUES(a);",
                Some("INSERT INTO t VALUES (1) ON DUPLICATE KEY UPDATE a=VALUES(a);"),
            ),
            (
                "INSERT INTO t (a, b) VALUES (1, 2), (3, 4);",
                Some("INSERT INTO t (a, b) VALUES (1, 2);"),
            ),
            ("SELECT 'INSERT INTO t VALUES (1),(2)';", None),
            ("-- INSERT INTO t VALUES (1),(2)\nSELECT 1;", None),
            ("/* INSERT INTO t VALUES (1),(2) */ SELECT 1;", None),
            ("SELECT * FROM (VALUES (1),(2)) AS v(x);", None),
            (
                "CREATE FUNCTION f() AS $$ SELECT 1; INSERT INTO t VALUES (1),(2); $$;",
                None,
            ),
            ("INSERT INTO t VALUES (1),(2", None),
            (
                "INSERT INTO t VALUES (1),(1abc),(2);",
                Some("INSERT INTO t VALUES (1),(1abc);"),
            ),
        ];
        for (i, (src, want)) in cases.iter().enumerate() {
            let k = kept_ranges(src.as_bytes());
            match want {
                None => assert!(k.is_none(), "case {i} excluded rows unexpectedly: {src}"),
                Some(w) => assert_eq!(
                    kept_text(src, &k.unwrap_or_else(|| panic!("case {i} excluded nothing"))),
                    *w,
                    "case {i}"
                ),
            }
        }
    }

    /// `sql_values_scanner_keeps_positions_of_kept_text_issue1735`
    /// (test_parse_coverage.c:1432).
    #[test]
    fn keeps_positions_of_kept_text() {
        let src = "INSERT INTO t VALUES\n(1),\n(2);\nCREATE TABLE u (id int);\n";
        let k = kept_ranges(src.as_bytes()).expect("a row is excluded");
        assert_eq!(k.len(), 2);
        // excluded: ",\n(2)" from byte 24 (row 1, col 3) to byte 29 (row 2, col 3)
        assert_eq!((k[0].start_byte, k[0].end_byte), (0, 24));
        assert_eq!((k[0].end_point.row, k[0].end_point.column), (1, 3));
        assert_eq!(k[1].start_byte, 29);
        assert_eq!((k[1].start_point.row, k[1].start_point.column), (2, 3));
        assert_eq!(k[1].end_byte, src.len());
        assert_eq!((k[1].end_point.row, k[1].end_point.column), (4, 0));
    }
    /// No cut of a source makes the scanner read past the end: every prefix and suffix of sources
    /// with each quote, comment, and tuple shape scans without a panic, and the ranges it gives are
    /// ascending and inside the source.
    #[test]
    fn scanner_survives_every_cut() {
        let sources = [
            "INSERT INTO t VALUES (1,'a'),(2,'b\\'c'),(_binary 'x'),(0x1F),(X'0A'),(-.5e-3),(DEFAULT);",
            "-- c\n/* b */ REPLACE INTO `t` VALUES (1), /* c */ (\"q\"), ($tag$ x $tag$), (1abc);\n# end",
            "CREATE FUNCTION f() AS $$ SELECT 1; INSERT INTO t VALUES (1),(2); $$; INSERT INTO t VALUES ((SELECT 1),(f(2)),(3);",
        ];
        for src in sources {
            for cut in 0..=src.len() {
                for part in [&src.as_bytes()[..cut], &src.as_bytes()[cut..]] {
                    if let Some(r) = kept_ranges(part) {
                        let mut from = 0;
                        for k in &r {
                            assert!(k.start_byte >= from && k.end_byte > k.start_byte && k.end_byte <= part.len());
                            from = k.end_byte;
                        }
                    }
                }
            }
        }
    }
}
