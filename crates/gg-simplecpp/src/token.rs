//! Tokens, token lists, the input stream and the tokenizer of simplecpp.
//!
//! simplecpp keeps tokens in intrusive doubly-linked lists of heap nodes
//! (`Token *previous/next`, simplecpp.h). The port keeps every token of one
//! preprocessing run in one arena (`Ctx::t`) and a list is only its
//! front/back ids (`TL`). A deleted token is unlinked and left in the arena
//! (the run is short-lived), so a stale id never dangles.

use std::collections::BTreeSet;

pub(crate) type Id = usize;

/// `simplecpp::Location` (simplecpp.h). Arithmetic wraps like `unsigned int`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Loc {
    pub file: u32,
    pub line: u32,
    pub col: u32,
}

impl Loc {
    /// `Location::adjust` (simplecpp.cpp:182).
    pub fn adjust(&mut self, s: &[u8]) {
        if !s.iter().any(|&c| c == b'\r' || c == b'\n') {
            self.col = self.col.wrapping_add(s.len() as u32);
            return;
        }
        let mut i = 0;
        while i < s.len() {
            self.col = self.col.wrapping_add(1);
            if s[i] == b'\n' || s[i] == b'\r' {
                self.col = 1;
                self.line = self.line.wrapping_add(1);
                if s[i] == b'\r' && i + 1 < s.len() && s[i + 1] == b'\n' {
                    i += 1;
                }
            }
            i += 1;
        }
    }

    pub fn sameline(&self, o: &Loc) -> bool {
        self.file == o.file && self.line == o.line
    }
}

/// `simplecpp::Token` (simplecpp.h). `from` holds the ids of the macros the
/// token was expanded from (`mExpandedFrom`, a set of `const Macro*`).
#[derive(Clone, Debug)]
pub(crate) struct Tok {
    pub s: Vec<u8>,
    pub loc: Loc,
    pub mac: Vec<u8>,
    pub op: u8,
    pub comment: bool,
    pub name: bool,
    pub number: bool,
    pub ws: bool,
    pub prev: Option<Id>,
    pub next: Option<Id>,
    pub from: BTreeSet<u32>,
}

/// `Token::isNumberLike` (simplecpp.h).
pub(crate) fn is_number_like(s: &[u8]) -> bool {
    let c0 = s.first().copied().unwrap_or(0);
    c0.is_ascii_digit() || (s.len() > 1 && (c0 == b'-' || c0 == b'+') && s[1].is_ascii_digit())
}

impl Tok {
    fn new(s: Vec<u8>, loc: Loc, ws: bool) -> Tok {
        let mut t = Tok {
            s,
            loc,
            mac: Vec::new(),
            op: 0,
            comment: false,
            name: false,
            number: false,
            ws,
            prev: None,
            next: None,
            from: BTreeSet::new(),
        };
        t.flags();
        t
    }

    /// `Token::flags` (simplecpp.h). An empty string reads `'\0'` at index 0.
    fn flags(&mut self) {
        let c0 = self.s.first().copied().unwrap_or(0);
        self.name = (c0.is_ascii_alphabetic() || c0 == b'_' || c0 == b'$') && !self.s.contains(&b'\'');
        self.comment = self.s.len() > 1 && c0 == b'/' && (self.s[1] == b'/' || self.s[1] == b'*');
        self.number = is_number_like(&self.s);
        self.op = if self.s.len() == 1 && !self.name && !self.comment && !self.number {
            c0
        } else {
            0
        };
    }
}

/// A `TokenList`: front and back ids into the arena.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TL {
    pub f: Option<Id>,
    pub b: Option<Id>,
}

impl TL {
    pub fn is_empty(&self) -> bool {
        self.f.is_none()
    }
}

/// The token arena plus the `files` vector shared by every list of a run.
#[derive(Default)]
pub(crate) struct Ctx {
    pub t: Vec<Tok>,
    pub files: Vec<Vec<u8>>,
    pub budget: Budget,
}

/// The resource limit that stopped a run. Upstream simplecpp has no limits;
/// see `PORTING.md`, "Resource budgets".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exhausted {
    /// Nested `Macro::expand` calls.
    Depth,
    /// Tokens in the arena.
    Tokens,
    /// Token text bytes allocated.
    Bytes,
    /// `Macro::expand` calls.
    Expansions,
}

/// Deterministic limits on one run. Only the counters move; the first limit
/// hit is kept in `exhausted`, and every later `charge` fails at once.
#[derive(Default)]
pub(crate) struct Budget {
    pub depth: usize,
    pub bytes: usize,
    pub expansions: usize,
    pub exhausted: Option<Exhausted>,
}

pub(crate) const MAX_EXPAND_DEPTH: usize = 128;
pub(crate) const MAX_ARENA_TOKENS: usize = 2_000_000;
pub(crate) const MAX_ARENA_BYTES: usize = 64 << 20;
pub(crate) const MAX_EXPANSIONS: usize = 300_000;

impl Ctx {
    /// `Err(())` once any limit is hit. `expanding` counts one macro expansion.
    pub fn charge(&mut self, expanding: bool) -> Result<(), ()> {
        let b = &mut self.budget;
        if expanding {
            b.expansions += 1;
        }
        let hit = if b.exhausted.is_some() {
            b.exhausted
        } else if b.depth > MAX_EXPAND_DEPTH {
            Some(Exhausted::Depth)
        } else if self.t.len() > MAX_ARENA_TOKENS {
            Some(Exhausted::Tokens)
        } else if b.bytes > MAX_ARENA_BYTES {
            Some(Exhausted::Bytes)
        } else if b.expansions > MAX_EXPANSIONS {
            Some(Exhausted::Expansions)
        } else {
            None
        };
        b.exhausted = hit;
        if hit.is_some() { Err(()) } else { Ok(()) }
    }
}

pub(crate) fn is_name_char(ch: u8) -> bool {
    ch.is_ascii_alphanumeric() || ch == b'_' || ch == b'$'
}

/// C `isspace` in the "C" locale.
fn is_space(ch: u8) -> bool {
    matches!(ch, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

pub(crate) fn is_hex(s: &[u8]) -> bool {
    s.len() > 2 && (s.starts_with(b"0x") || s.starts_with(b"0X"))
}

pub(crate) fn is_oct(s: &[u8]) -> bool {
    s.len() > 1 && s[0] == b'0' && s[1] >= b'0' && s[1] < b'8'
}

/// `std::string::substr(1, size - 2)` for a quoted token (the unsigned
/// `size - 2` wraps to `npos` on a one-byte string).
pub(crate) fn inner(s: &[u8]) -> Vec<u8> {
    if s.len() < 2 {
        s.get(1..).unwrap_or(&[]).to_vec()
    } else {
        s[1..s.len() - 1].to_vec()
    }
}

/// `escapeString` (simplecpp.cpp:606).
pub(crate) fn escape_string(s: &[u8]) -> Vec<u8> {
    let mut o = vec![b'"'];
    if s.len() > 2 {
        for &c in &s[1..s.len() - 1] {
            if c == b'\\' || c == b'"' || c == b'\'' {
                o.push(b'\\');
            }
            o.push(c);
        }
    }
    o.push(b'"');
    o
}

impl Ctx {
    // ── token accessors ────────────────────────────────────────────────
    pub fn s(&self, id: Id) -> &[u8] {
        &self.t[id].s
    }
    pub fn sv(&self, id: Id) -> Vec<u8> {
        self.t[id].s.clone()
    }
    pub fn nx(&self, id: Option<Id>) -> Option<Id> {
        id.and_then(|i| self.t[i].next)
    }
    pub fn pv(&self, id: Option<Id>) -> Option<Id> {
        id.and_then(|i| self.t[i].prev)
    }
    /// `op` of an optional token; `'\0'` for none.
    pub fn op(&self, id: Option<Id>) -> u8 {
        id.map_or(0, |i| self.t[i].op)
    }
    pub fn name(&self, id: Option<Id>) -> bool {
        id.is_some_and(|i| self.t[i].name)
    }
    pub fn number(&self, id: Option<Id>) -> bool {
        id.is_some_and(|i| self.t[i].number)
    }
    pub fn is(&self, id: Option<Id>, s: &[u8]) -> bool {
        id.is_some_and(|i| self.t[i].s == s)
    }
    pub fn loc(&self, id: Id) -> Loc {
        self.t[id].loc
    }
    /// The static `sameline(tok1, tok2)` (simplecpp.cpp:153).
    pub fn same(&self, a: Option<Id>, b: Option<Id>) -> bool {
        match (a, b) {
            (Some(a), Some(b)) => self.t[a].loc.sameline(&self.t[b].loc),
            _ => false,
        }
    }
    /// `Token::isOneOf`.
    pub fn one_of(&self, id: Option<Id>, ops: &[u8]) -> bool {
        let op = self.op(id);
        op != 0 && ops.contains(&op)
    }
    /// `Token::startsWithOneOf`: `strchr` also matches the terminator, so an
    /// empty token matches.
    pub fn starts_one_of(&self, id: Id, cs: &[u8]) -> bool {
        match self.t[id].s.first() {
            None => true,
            Some(c) => cs.contains(c),
        }
    }
    pub fn prev_skip_comments(&self, id: Id) -> Option<Id> {
        let mut t = self.t[id].prev;
        while let Some(i) = t
            && self.t[i].comment
        {
            t = self.t[i].prev;
        }
        t
    }
    pub fn next_skip_comments(&self, id: Id) -> Option<Id> {
        let mut t = self.t[id].next;
        while let Some(i) = t
            && self.t[i].comment
        {
            t = self.t[i].next;
        }
        t
    }

    // ── construction / list editing ────────────────────────────────────
    /// Charges `n` token text bytes (saturating: an overflow counts as
    /// exhausted). The one owner of the `Bytes` counter: every token text
    /// that the arena allocates (`mk`, `copy`, `setstr`) comes through here.
    fn charge_bytes(&mut self, n: usize) {
        let b = &mut self.budget;
        b.bytes = b.bytes.saturating_add(n);
        if b.bytes > MAX_ARENA_BYTES && b.exhausted.is_none() {
            b.exhausted = Some(Exhausted::Bytes);
        }
    }
    pub fn mk(&mut self, s: Vec<u8>, loc: Loc, ws: bool) -> Id {
        self.charge_bytes(s.len());
        self.t.push(Tok::new(s, loc, ws));
        self.t.len() - 1
    }
    /// `new Token(*tok)`: every field but the links.
    pub fn copy(&mut self, id: Id) -> Id {
        let mut t = self.t[id].clone();
        t.prev = None;
        t.next = None;
        self.charge_bytes(t.s.len());
        self.t.push(t);
        self.t.len() - 1
    }
    /// Replaces the text of token `id`. The new text is a new allocation, so
    /// it is charged like `mk` (repeated `##` pastes rebuild the text each time).
    pub fn setstr(&mut self, id: Id, s: Vec<u8>) {
        self.charge_bytes(s.len());
        self.t[id].s = s;
        self.t[id].flags();
    }
    pub fn push(&mut self, l: &mut TL, id: Id) {
        match l.b {
            None => l.f = Some(id),
            Some(b) => self.t[b].next = Some(id),
        }
        self.t[id].prev = l.b;
        self.t[id].next = None;
        l.b = Some(id);
    }
    /// `TokenList::deleteToken`.
    pub fn del(&mut self, l: &mut TL, id: Option<Id>) {
        let Some(id) = id else { return };
        let (p, n) = (self.t[id].prev, self.t[id].next);
        if let Some(p) = p {
            self.t[p].next = n;
        }
        if let Some(n) = n {
            self.t[n].prev = p;
        }
        if l.f == Some(id) {
            l.f = n;
        }
        if l.b == Some(id) {
            l.b = p;
        }
    }
    /// `TokenList::takeTokens`.
    pub fn take(&mut self, l: &mut TL, o: &mut TL) {
        let Some(of) = o.f else { return };
        match l.b {
            None => l.f = Some(of),
            Some(b) => {
                self.t[b].next = Some(of);
                self.t[of].prev = Some(b);
            }
        }
        l.b = o.b;
        *o = TL::default();
    }
    pub fn ids(&self, l: &TL) -> Vec<Id> {
        let mut v = Vec::new();
        let mut t = l.f;
        while let Some(i) = t {
            v.push(i);
            t = self.t[i].next;
        }
        v
    }
    /// `TokenList::fileIndex`.
    pub fn file_index(&mut self, name: &[u8]) -> u32 {
        if let Some(i) = self.files.iter().position(|f| f == name) {
            return i as u32;
        }
        self.files.push(name.to_vec());
        (self.files.len() - 1) as u32
    }
    /// `TokenList::file`.
    pub fn file(&self, loc: Loc) -> Vec<u8> {
        self.files.get(loc.file as usize).cloned().unwrap_or_default()
    }

    // ── tokenizer helpers ──────────────────────────────────────────────
    /// `TokenList::lastLineTok` (simplecpp.cpp:1454).
    fn last_line_tok(&self, l: &TL) -> Option<Id> {
        let mut prev = None;
        let mut count = 0;
        let mut tok = l.b;
        while let Some(t) = tok {
            if !self.same(Some(t), l.b) {
                break;
            }
            if !self.t[t].comment {
                count += 1;
                if count > 1000 {
                    return None;
                }
                prev = Some(t);
            }
            tok = self.t[t].prev;
        }
        prev
    }
    /// `TokenList::isLastLinePreprocessor`.
    fn last_line_pp(&self, l: &TL) -> Option<Id> {
        self.last_line_tok(l).filter(|&t| self.t[t].op == b'#')
    }
    /// `TokenList::lineDirective` (simplecpp.cpp:638).
    fn line_directive(&mut self, l: &mut TL, file: u32, line: u32, location: &mut Loc) {
        if file != location.file || line >= location.line {
            location.file = file;
            location.line = line;
            return;
        }
        if line.wrapping_add(2) >= location.line {
            location.line = line;
            while let Some(b) = l.b
                && self.t[b].op != b'#'
            {
                self.del(l, Some(b));
            }
            let b = l.b;
            self.del(l, b);
        }
    }
    /// `TokenList::readUntil` (simplecpp.cpp:1403). Clears the list on error.
    fn read_until(&mut self, l: &mut TL, st: &mut Stream, start: u8, end: u8) -> Vec<u8> {
        let mut ret = vec![start];
        let mut backslash = false;
        let mut ch: u8 = 0;
        while ch != end && ch != b'\r' && ch != b'\n' && st.good() {
            ch = st.read_char();
            if backslash && ch == b'\n' {
                ch = 0;
                backslash = false;
                continue;
            }
            backslash = false;
            ret.push(ch);
            if ch == b'\\' {
                let mut update_ch = false;
                let mut next;
                loop {
                    next = st.read_char();
                    if next == b'\r' || next == b'\n' {
                        ret.pop();
                        backslash = next == b'\r';
                        update_ch = false;
                    } else if next == b'\\' {
                        update_ch = !update_ch;
                    }
                    ret.push(next);
                    if next != b'\\' {
                        break;
                    }
                }
                if update_ch {
                    ch = next;
                }
            }
        }
        if !st.good() || ch != end {
            *l = TL::default();
            return Vec::new();
        }
        ret
    }

    /// `TokenList::readfile` (simplecpp.cpp:657). `file` is
    /// `fileIndex(filename)`, resolved by the caller.
    pub fn readfile(&mut self, l: &mut TL, st: &mut Stream, file: u32) {
        let mut locstack: Vec<Loc> = Vec::new();
        let mut multiline: u32 = 0;
        let mut old_last: Option<Id> = None;
        let mut location = Loc { file, line: 1, col: 1 };
        while st.good() {
            let mut ch = st.read_char();
            if !st.good() {
                break;
            }
            if ch >= 0x80 {
                // UNHANDLED_CHAR_ERROR: the whole list is dropped (cpp:671).
                *l = TL::default();
                return;
            }
            if ch == b'\n' {
                if let Some(b) = l.b
                    && self.t[b].op == b'\\'
                {
                    multiline += 1;
                    self.del(l, Some(b));
                } else {
                    location.line = location.line.wrapping_add(multiline + 1);
                    multiline = 0;
                }
                if multiline == 0 {
                    location.col = 1;
                }
                if old_last != l.b {
                    old_last = l.b;
                    self.directive_at_newline(l, &mut location, &mut locstack);
                }
                continue;
            }
            if ch <= b' ' {
                location.col = location.col.wrapping_add(1);
                continue;
            }

            let mut cur: Vec<u8> = Vec::new();

            // #error / #warning: the rest of the line is one token (cpp:745).
            if let Some(b) = l.b
                && self.t[b].loc.line == location.line
                && let Some(p) = self.t[b].prev
                && self.t[p].op == b'#'
                && (self.t[b].s == b"error" || self.t[b].s == b"warning")
            {
                let mut prev = b' ';
                while st.good() && (prev == b'\\' || (ch != b'\r' && ch != b'\n')) {
                    cur.push(ch);
                    prev = ch;
                    ch = st.read_char();
                }
                st.unget_char();
                let id = self.mk(cur.clone(), location, false);
                self.push(l, id);
                location.adjust(&cur);
                continue;
            }

            if is_name_char(ch) {
                let num = ch.is_ascii_digit();
                while st.good() && is_name_char(ch) {
                    cur.push(ch);
                    ch = st.read_char();
                    if num && ch == b'\'' && is_name_char(st.peek_char()) {
                        ch = st.read_char();
                    }
                }
                st.unget_char();
            } else if ch == b'/' && st.peek_char() == b'/' {
                while st.good() && ch != b'\n' {
                    cur.push(ch);
                    ch = st.read_char();
                    if ch == b'\\' {
                        let mut tmp = Vec::new();
                        let mut tmp_ch = ch;
                        while st.good() && (tmp_ch == b'\\' || tmp_ch == b' ' || tmp_ch == b'\t') {
                            tmp.push(tmp_ch);
                            tmp_ch = st.read_char();
                        }
                        if !st.good() {
                            break;
                        }
                        if tmp_ch != b'\n' {
                            cur.extend_from_slice(&tmp);
                        } else {
                            multiline += 1;
                            tmp_ch = st.read_char();
                            cur.push(b'\n');
                        }
                        ch = tmp_ch;
                    }
                }
                if ch == b'\n' {
                    st.unget_char();
                }
            } else if ch == b'/' && st.peek_char() == b'*' {
                cur = b"/*".to_vec();
                st.read_char();
                ch = st.read_char();
                while st.good() {
                    cur.push(ch);
                    if cur.len() >= 4 && cur.ends_with(b"*/") {
                        break;
                    }
                    ch = st.read_char();
                }
                let mut pos = 0;
                while let Some(p) = find(&cur, b"\\\n", pos) {
                    cur.drain(p..p + 2);
                    multiline += 1;
                    pos = p;
                }
                if multiline > 0 || self.last_line_pp(l).is_some() {
                    let n = cur.iter().filter(|&&c| c == b'\n').count() as u32;
                    cur.retain(|&c| c != b'\n');
                    multiline += n;
                }
            } else if ch == b'"' || ch == b'\'' {
                let mut prefix = Vec::new();
                if let Some(b) = l.b
                    && self.t[b].name
                    && is_string_literal_prefix(&self.t[b].s)
                    && self.t[b].loc.col.wrapping_add(self.t[b].s.len() as u32) == location.col
                    && self.t[b].loc.line == location.line
                {
                    prefix = self.t[b].s.clone();
                }
                if ch == b'"' && prefix.last() == Some(&b'R') {
                    // C++11 raw string literal (cpp:845).
                    let mut delim = Vec::new();
                    cur = vec![ch];
                    prefix.pop();
                    ch = st.read_char();
                    while st.good() && ch != b'(' && ch != b'\n' {
                        delim.push(ch);
                        ch = st.read_char();
                    }
                    if !st.good() || ch == b'\n' {
                        return;
                    }
                    let mut end = vec![b')'];
                    end.extend_from_slice(&delim);
                    end.extend_from_slice(&cur);
                    while st.good() && (!cur.ends_with(&end) || cur.len() <= 1) {
                        cur.push(st.read_char());
                    }
                    if !cur.ends_with(&end) {
                        return;
                    }
                    let cut = cur.len() - end.len();
                    cur.drain(cut..cut + end.len() - 1);
                    let mut lit = prefix;
                    lit.extend(escape_string(&cur));
                    if let Some(b) = l.b {
                        self.setstr(b, lit.clone());
                    }
                    location.adjust(&lit);
                    if !lit.iter().any(|&c| c == b'\r' || c == b'\n') {
                        location.col = location.col.wrapping_add(2 + 2 * delim.len() as u32);
                    } else {
                        location.col = location.col.wrapping_add(1 + delim.len() as u32);
                    }
                    continue;
                }

                cur = self.read_until(l, st, ch, ch);
                if cur.len() < 2 {
                    return;
                }
                let newlines = cur.iter().filter(|&&c| c == b'\r' || c == b'\n').count();
                let s: Vec<u8> = cur.iter().copied().filter(|&c| c != b'\r' && c != b'\n').collect();
                if prefix.is_empty() {
                    let ws = is_space(st.peek_char());
                    let id = self.mk(s.clone(), location, ws);
                    self.push(l, id);
                } else if let Some(b) = l.b {
                    let mut p = prefix;
                    p.extend_from_slice(&s);
                    self.setstr(b, p);
                }
                if newlines > 0
                    && let Some(ll) = self.last_line_tok(l)
                    && self.t[ll].op == b'#'
                    && let Some(n) = self.t[ll].next
                    && (self.t[n].s == b"define" || self.t[n].s == b"pragma")
                    && self.t[n].next.is_some()
                {
                    multiline += newlines as u32;
                    location.adjust(&s);
                    continue;
                }
                location.adjust(&cur);
                continue;
            } else {
                cur.push(ch);
            }

            if cur.first() == Some(&b'<')
                && let Some(ll) = self.last_line_tok(l)
                && self.t[ll].op == b'#'
                && self.is(self.t[ll].next, b"include")
            {
                cur = self.read_until(l, st, b'<', b'>');
                if cur.len() < 2 {
                    return;
                }
            }

            let ws = is_space(st.peek_char());
            let id = self.mk(cur.clone(), location, ws);
            self.push(l, id);
            if multiline > 0 {
                location.col = location.col.wrapping_add(cur.len() as u32);
            } else {
                location.adjust(&cur);
            }
        }
        self.combine_operators(l);
    }

    /// The `#file`, `#line` and `#endfile` handling at a newline
    /// (simplecpp.cpp:690-735).
    fn directive_at_newline(&mut self, l: &mut TL, location: &mut Loc, locstack: &mut Vec<Loc>) {
        let Some(ll) = self.last_line_pp(l) else { return };
        let Some(lln) = self.t[ll].next else { return };
        let Some(lln2) = self.t[lln].next else {
            if self.t[lln].s == b"endfile"
                && let Some(top) = locstack.pop()
            {
                *location = top;
            }
            return;
        };
        let quoted = |cx: &Ctx, id: Option<Id>| id.is_some_and(|i| cx.t[i].s.first() == Some(&b'"'));
        let last_non_comment = |cx: &Ctx, mut t: Option<Id>| {
            while let Some(i) = t
                && cx.t[i].comment
            {
                t = cx.t[i].prev;
            }
            t
        };
        if self.t[lln].s == b"file" && quoted(self, Some(lln2)) {
            let Some(strtok) = last_non_comment(self, l.b) else {
                return;
            };
            locstack.push(*location);
            let name = inner(&self.t[strtok].s);
            location.file = self.file_index(&name);
            location.line = 1;
        } else if (self.t[lln].number && quoted(self, Some(lln2)))
            || (self.t[lln].s == b"line" && self.t[lln2].number && quoted(self, self.t[lln2].next))
        {
            let Some(strtok) = last_non_comment(self, l.b) else {
                return;
            };
            let Some(numtok) = last_non_comment(self, self.t[strtok].prev) else {
                return;
            };
            let name = replace_all(&inner(&self.t[strtok].s), b"\\\\", b"\\");
            let line = atol(&self.t[numtok].s) as u32;
            let file = self.file_index(&name);
            self.line_directive(l, file, line, location);
        } else if self.t[lln].s == b"line" && self.t[lln2].number {
            let Some(numtok) = last_non_comment(self, l.b) else {
                return;
            };
            let line = atol(&self.t[numtok].s) as u32;
            let file = location.file;
            self.line_directive(l, file, line, location);
        }
    }

    /// `TokenList::combineOperators` (simplecpp.cpp:1017).
    fn combine_operators(&mut self, l: &mut TL) {
        let mut scope: Vec<bool> = vec![false];
        let mut tok = l.f;
        while let Some(t) = tok {
            tok = self.combine_one(l, t, &mut scope);
        }
    }

    /// One iteration of the `combineOperators` loop; returns `tok->next`.
    fn combine_one(&mut self, l: &mut TL, t: Id, scope: &mut Vec<bool>) -> Option<Id> {
        let st = Some(t);
        let next_of = |cx: &Ctx| cx.t[t].next;
        if self.t[t].op == b'{' {
            if *scope.last().unwrap_or(&false) {
                scope.push(true);
                return next_of(self);
            }
            let mut prev = self.t[t].prev;
            while prev.is_some() && self.one_of(prev, b";{}()") {
                prev = self.pv(prev);
            }
            scope.push(self.op(prev) == b')');
            return next_of(self);
        }
        if self.t[t].op == b'}' {
            if scope.len() > 1 {
                scope.pop();
            }
            return next_of(self);
        }
        if self.t[t].op == b'.' {
            let n = self.nx(st);
            let nn = self.nx(n);
            if self.op(n) == b'.'
                && self.t[n.unwrap()].loc.col == self.t[t].loc.col.wrapping_add(1)
                && self.op(nn) == b'.'
                && self.t[nn.unwrap()].loc.col == self.t[t].loc.col.wrapping_add(2)
            {
                self.setstr(t, b"...".to_vec());
                self.del(l, n);
                self.del(l, nn);
                return next_of(self);
            }
            let p = self.pv(st);
            if self.number(p) && self.same(p, st) && !self.s(p.unwrap()).iter().any(|&c| c == b'.' || c == b'_') {
                let mut s = self.sv(p.unwrap());
                s.push(b'.');
                self.setstr(t, s);
                self.del(l, p);
                let n = self.nx(st);
                if self.same(st, n)
                    && (is_float_suffix(self, n)
                        || (n.is_some()
                            && self.starts_one_of(n.unwrap(), b"AaBbCcDdEeFfPp")
                            && !self.is_alt_and_bitand_bitor(n.unwrap())))
                {
                    let mut s = self.sv(t);
                    s.extend_from_slice(self.s(n.unwrap()));
                    self.setstr(t, s);
                    self.del(l, n);
                }
            }
            let n = self.nx(st);
            if self.number(n) {
                let mut s = self.sv(t);
                s.extend_from_slice(self.s(n.unwrap()));
                self.setstr(t, s);
                self.del(l, n);
            }
        }
        // [0-9.]+E [+-] [0-9]+
        let last = self.t[t].s.last().copied().unwrap_or(0);
        let s = &self.t[t].s;
        let n = self.nx(st);
        if self.t[t].number
            && !is_oct(s)
            && ((!is_hex(s) && (last == b'E' || last == b'e')) || (is_hex(s) && (last == b'P' || last == b'p')))
            && self.one_of(n, b"+-")
            && self.number(self.nx(n))
        {
            let nn = self.nx(n);
            let mut s = self.sv(t);
            s.push(self.op(n));
            s.extend_from_slice(self.s(nn.unwrap()));
            self.setstr(t, s);
            self.del(l, n);
            self.del(l, nn);
        }

        let n = self.nx(st);
        if self.t[t].op == 0 || n.is_none() || self.op(n) == 0 {
            return next_of(self);
        }
        let n = n.unwrap();
        if !self.same(st, Some(n)) || self.t[t].loc.col.wrapping_add(1) != self.t[n].loc.col {
            return next_of(self);
        }
        let op = self.t[t].op;
        let nop = self.t[n].op;
        if nop == b'=' && b"=!<>+-*/%&|^".contains(&op) {
            if op == b'&' && !*scope.last().unwrap_or(&false) && self.is_anon_ref_default(t) {
                return next_of(self);
            }
            let mut s = self.sv(t);
            s.push(b'=');
            self.setstr(t, s);
            self.del(l, Some(n));
        } else if ((op == b'|' || op == b'&') && op == nop)
            || (op == b':' && nop == b':')
            || (op == b'-' && nop == b'>')
        {
            let mut s = self.sv(t);
            s.extend_from_slice(self.s(n));
            self.setstr(t, s);
            self.del(l, Some(n));
        } else if (op == b'<' || op == b'>') && op == nop {
            let mut s = self.sv(t);
            s.extend_from_slice(self.s(n));
            self.setstr(t, s);
            self.del(l, Some(n));
            let n = self.nx(st);
            let nn = self.nx(n);
            if self.op(n) == b'=' && nn.is_some() && self.op(nn) != b'=' {
                let mut s = self.sv(t);
                s.extend_from_slice(self.s(n.unwrap()));
                self.setstr(t, s);
                self.del(l, n);
            }
        } else if (op == b'+' || op == b'-') && op == nop {
            if self.number(self.pv(st)) || self.number(self.nx(Some(n))) {
                return next_of(self);
            }
            let mut s = self.sv(t);
            s.extend_from_slice(self.s(n));
            self.setstr(t, s);
            self.del(l, Some(n));
        }
        next_of(self)
    }

    /// The "don't combine `&=` in `void f(x&=2)`" check (simplecpp.cpp:1076-1102).
    fn is_anon_ref_default(&self, t: Id) -> bool {
        let mut indent = 0i32;
        let mut start = Some(t);
        while indent >= 0
            && let Some(s) = start
        {
            match self.t[s].op {
                b')' => indent += 1,
                b'(' => indent -= 1,
                _ if self.one_of(start, b";{}") => break,
                _ => {}
            }
            start = self.t[s].prev;
        }
        let Some(ftok) = start.filter(|_| indent == -1) else {
            return false;
        };
        let mut s = ftok;
        let mut is_fd = self.t[ftok].name;
        while is_fd {
            if !self.t[s].name && self.t[s].s != b"::" && self.t[s].op != b'*' && self.t[s].op != b'&' {
                is_fd = false;
            }
            let Some(p) = self.t[s].prev else { break };
            if self.one_of(Some(p), b";{}:") {
                break;
            }
            s = p;
        }
        is_fd && s != ftok && self.t[s].name
    }

    /// `isAlternativeBinaryOp` (simplecpp.cpp:158).
    pub fn is_alt_binary(&self, t: Id, alt: &[u8]) -> bool {
        let p = self.t[t].prev;
        let n = self.t[t].next;
        self.t[t].name
            && self.t[t].s == alt
            && p.is_some()
            && n.is_some()
            && (self.number(p) || self.name(p) || self.op(p) == b')')
            && (self.number(n) || self.name(n) || self.op(n) == b'(')
    }
    /// `isAlternativeUnaryOp` (simplecpp.cpp:168).
    pub fn is_alt_unary(&self, t: Id, alt: &[u8]) -> bool {
        let p = self.t[t].prev;
        let n = self.t[t].next;
        self.t[t].name && self.t[t].s == alt && (p.is_none() || self.op(p) == b'(') && (self.name(n) || self.number(n))
    }
    fn is_alt_and_bitand_bitor(&self, t: Id) -> bool {
        self.is_alt_binary(t, b"and") || self.is_alt_binary(t, b"bitand") || self.is_alt_binary(t, b"bitor")
    }
}

fn is_float_suffix(cx: &Ctx, t: Option<Id>) -> bool {
    let Some(t) = t else { return false };
    let s = cx.s(t);
    s.len() == 1 && matches!(s[0].to_ascii_lowercase(), b'f' | b'l')
}

fn is_string_literal_prefix(s: &[u8]) -> bool {
    matches!(s, b"u" | b"U" | b"L" | b"u8" | b"R" | b"uR" | b"UR" | b"LR" | b"u8R")
}

pub(crate) fn find(h: &[u8], n: &[u8], from: usize) -> Option<usize> {
    if n.is_empty() || from > h.len() {
        return None;
    }
    h[from..].windows(n.len()).position(|w| w == n).map(|p| p + from)
}

/// `replaceAll` (simplecpp.cpp:175).
fn replace_all(s: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut s = s.to_vec();
    let mut pos = find(&s, from, 0);
    while let Some(p) = pos {
        s.splice(p..p + from.len(), to.iter().copied());
        pos = find(&s, from, p + to.len());
    }
    s
}

/// C `atol`: leading blanks, a sign, decimal digits; saturates.
fn atol(s: &[u8]) -> i64 {
    let mut i = 0;
    while i < s.len() && is_space(s[i]) {
        i += 1;
    }
    let neg = i < s.len() && s[i] == b'-';
    if i < s.len() && (s[i] == b'-' || s[i] == b'+') {
        i += 1;
    }
    let mut v: i64 = 0;
    while i < s.len() && s[i].is_ascii_digit() {
        v = v.saturating_mul(10).saturating_add((s[i] - b'0') as i64);
        i += 1;
    }
    if neg { -v } else { v }
}

/// Which `std::istream` flavour backs a [`Stream`]. The three upstream stream
/// classes (simplecpp.cpp:352-470) differ only in their end-of-input state.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StreamKind {
    /// `StdIStream` over `std::istringstream`: the main file.
    IStream,
    /// `StdCharBufStream`: `-D` define strings.
    CharBuf,
    /// `FileStream` (`fgetc`): included headers.
    File,
}

/// `TokenList::Stream` without UTF-16 decoding (see PORTING.md).
pub(crate) struct Stream<'a> {
    d: &'a [u8],
    pos: usize,
    kind: StreamKind,
    eof: bool,
    fail: bool,
    last_ch: i32,
}

const EOF: i32 = -1;

impl<'a> Stream<'a> {
    pub fn new(d: &'a [u8], kind: StreamKind) -> Stream<'a> {
        let mut s = Stream {
            d,
            pos: 0,
            kind,
            eof: false,
            fail: false,
            last_ch: 0,
        };
        // Skip a UTF-8 BOM (getAndSkipBOM, simplecpp.cpp:317).
        if s.d.starts_with(&[0xef, 0xbb, 0xbf]) {
            s.pos = 3;
        }
        s
    }
    pub fn good(&self) -> bool {
        !self.eof && !self.fail
    }
    fn get(&mut self) -> i32 {
        match self.kind {
            StreamKind::IStream => {
                if !self.good() {
                    self.fail = true;
                    return EOF;
                }
                if self.pos >= self.d.len() {
                    self.eof = true;
                    self.fail = true;
                    return EOF;
                }
            }
            StreamKind::CharBuf => {
                if self.pos >= self.d.len() {
                    self.fail = true;
                    return EOF;
                }
            }
            StreamKind::File => {
                if self.pos >= self.d.len() {
                    self.fail = true;
                    self.last_ch = EOF;
                    return EOF;
                }
                self.fail = false;
            }
        }
        let c = self.d[self.pos] as i32;
        self.pos += 1;
        self.last_ch = c;
        c
    }
    fn peek(&mut self) -> i32 {
        match self.kind {
            StreamKind::IStream => {
                if !self.good() {
                    self.fail = true;
                    return EOF;
                }
                if self.pos >= self.d.len() {
                    self.eof = true;
                    return EOF;
                }
            }
            StreamKind::CharBuf => {
                if self.pos >= self.d.len() {
                    self.fail = true;
                    return EOF;
                }
            }
            StreamKind::File => {
                if self.pos >= self.d.len() {
                    return EOF;
                }
            }
        }
        self.d[self.pos] as i32
    }
    fn unget(&mut self) {
        match self.kind {
            StreamKind::IStream => {
                // C++11 unget clears eofbit, then the sentry checks the rest.
                self.eof = false;
                if self.fail || self.pos == 0 {
                    self.fail = true;
                } else {
                    self.pos -= 1;
                }
            }
            StreamKind::CharBuf => self.pos = self.pos.saturating_sub(1),
            StreamKind::File => {
                if self.last_ch != EOF {
                    self.pos = self.pos.saturating_sub(1);
                }
            }
        }
    }
    /// `Stream::readChar`: `\r` and `\r\n` read as `\n`.
    pub fn read_char(&mut self) -> u8 {
        let mut ch = self.get() as u8;
        if ch == b'\r' {
            ch = b'\n';
            let ch2 = self.get();
            if ch2 != b'\n' as i32 {
                self.unget();
            }
        }
        ch
    }
    pub fn peek_char(&mut self) -> u8 {
        let ch = self.peek() as u8;
        if ch == b'\r' { b'\n' } else { ch }
    }
    pub fn unget_char(&mut self) {
        self.unget();
    }
}
