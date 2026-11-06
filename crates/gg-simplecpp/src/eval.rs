//! `#if` expression evaluation: `evaluate` and the `TokenList::constFold*`
//! passes (simplecpp.cpp:966-1390, 2583-2995).

use std::collections::BTreeMap;

use crate::macros::{Fail, Headers};
use crate::token::{Ctx, Id, TL, inner, is_hex, is_oct};

fn rt(msg: &str) -> Fail {
    Fail::Runtime(msg.to_string())
}

/// `std::istream >> long long` after the base prefix is stripped: blanks, a
/// sign, digits; no digit reads 0; overflow saturates.
fn parse_ll(s: &[u8], radix: u32) -> i64 {
    let mut i = 0;
    while i < s.len() && matches!(s[i], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
        i += 1;
    }
    let neg = s.get(i) == Some(&b'-');
    if matches!(s.get(i), Some(b'-' | b'+')) {
        i += 1;
    }
    if radix == 16 && s.len() > i + 1 && s[i] == b'0' && (s[i + 1] | 0x20) == b'x' {
        i += 2;
    }
    let mut v: i128 = 0;
    while let Some(d) = s.get(i).and_then(|&c| (c as char).to_digit(radix)) {
        v = (v * radix as i128 + d as i128).min(i64::MAX as i128 + 1);
        i += 1;
    }
    let v = if neg { -v } else { v };
    v.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

/// `stringToLL` (simplecpp.cpp:120).
pub(crate) fn string_to_ll(s: &[u8]) -> i64 {
    if is_hex(s) {
        parse_ll(&s[2..], 16)
    } else if is_oct(s) {
        parse_ll(&s[1..], 8)
    } else {
        parse_ll(s, 10)
    }
}

/// `stringToULL` (simplecpp.cpp:134), rendered back to decimal.
fn string_to_ull(s: &[u8]) -> u64 {
    let (body, radix) = if is_hex(s) {
        (&s[2..], 16)
    } else if is_oct(s) {
        (&s[1..], 8)
    } else {
        (s, 10)
    };
    let (v, _) = strtoull(body, radix);
    v
}

/// C `strtoull`: returns the value and the number of bytes consumed (0 when
/// no digit was read). Overflow saturates to `u64::MAX`.
fn strtoull(s: &[u8], radix: u32) -> (u64, usize) {
    let mut i = 0;
    while i < s.len() && matches!(s[i], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
        i += 1;
    }
    let neg = s.get(i) == Some(&b'-');
    if matches!(s.get(i), Some(b'-' | b'+')) {
        i += 1;
    }
    if radix == 16
        && s.len() > i + 2
        && s[i] == b'0'
        && (s[i + 1] | 0x20) == b'x'
        && (s[i + 2] as char).is_ascii_hexdigit()
    {
        i += 2;
    }
    let start = i;
    let mut v: u64 = 0;
    let mut over = false;
    while let Some(d) = s.get(i).and_then(|&c| (c as char).to_digit(radix)) {
        match v.checked_mul(radix as u64).and_then(|x| x.checked_add(d as u64)) {
            Some(x) => v = x,
            None => over = true,
        }
        i += 1;
    }
    if i == start {
        return (0, 0);
    }
    if over {
        return (u64::MAX, i);
    }
    (if neg { v.wrapping_neg() } else { v }, i)
}

/// `stringToULLbounded` (simplecpp.cpp:2743).
fn ull_bounded(s: &[u8], pos: &mut usize, base: u32, minlen: usize, maxlen: usize) -> Result<u64, Fail> {
    let sub = &s[(*pos).min(s.len())..];
    let sub = &sub[..maxlen.min(sub.len())];
    let (v, used) = strtoull(sub, base);
    *pos += used;
    if used < minlen {
        return Err(rt("expected digit"));
    }
    Ok(v)
}

/// `simplecpp::characterLiteralToLL` (simplecpp.cpp:2761).
pub(crate) fn character_literal_to_ll(s: &[u8]) -> Result<i64, Fail> {
    let (mut narrow, mut utf8, mut utf16) = (false, false, false);
    let mut pos;
    if s.first() == Some(&b'\'') {
        narrow = true;
        pos = 1;
    } else if s.len() >= 2 && s[0] == b'u' && s[1] == b'\'' {
        utf16 = true;
        pos = 2;
    } else if s.len() >= 3 && s[0] == b'u' && s[1] == b'8' && s[2] == b'\'' {
        utf8 = true;
        pos = 3;
    } else if s.len() >= 2 && (s[0] == b'L' || s[0] == b'U') && s[1] == b'\'' {
        pos = 2;
    } else {
        return Err(rt("expected a character literal"));
    }
    let mut multivalue: u64 = 0;
    let mut nbytes = 0usize;
    while pos + 1 < s.len() {
        if s[pos] == b'\'' || s[pos] == b'\n' {
            return Err(rt("raw single quotes and newlines not allowed in character literals"));
        }
        if nbytes >= 1 && !narrow {
            return Err(rt("multiple characters only supported in narrow character literals"));
        }
        let mut value: u64;
        if s[pos] == b'\\' {
            pos += 1;
            let escape = s[pos];
            pos += 1;
            if pos >= s.len() {
                return Err(rt("unexpected end of character literal"));
            }
            value = match escape {
                b'%' | b'(' | b'[' | b'{' | b'\'' | b'"' | b'?' | b'\\' => escape as u64,
                b'a' => 0x07,
                b'b' => 0x08,
                b'f' => 0x0c,
                b'n' => b'\n' as u64,
                b'r' => b'\r' as u64,
                b't' => b'\t' as u64,
                b'v' => 0x0b,
                b'e' | b'E' => 0x1b,
                b'0'..=b'7' => {
                    pos -= 1;
                    ull_bounded(s, &mut pos, 8, 1, 3)?
                }
                b'x' => ull_bounded(s, &mut pos, 16, 1, usize::MAX)?,
                b'u' | b'U' => {
                    let nd = if escape == b'u' { 4 } else { 8 };
                    let v = ull_bounded(s, &mut pos, 16, nd, nd)?;
                    if ((narrow || utf8) && v > 0x7f) || (utf16 && v > 0xffff) || v > 0x10ffff {
                        return Err(rt("code point too large"));
                    }
                    if (0xd800..=0xdfff).contains(&v) {
                        return Err(rt("surrogate code points not allowed in universal character names"));
                    }
                    v
                }
                _ => return Err(rt("invalid escape sequence")),
            };
        } else {
            value = s[pos] as u64;
            pos += 1;
            if !narrow && value >= 0x80 {
                let bad = || rt("assumed UTF-8 encoded source, but sequence is invalid");
                let mut additional: i32 = if value >= 0xf5 {
                    return Err(bad());
                } else if value >= 0xf0 {
                    3
                } else if value >= 0xe0 {
                    2
                } else if value >= 0xc2 {
                    1
                } else {
                    return Err(bad());
                };
                value &= (1u64 << (6 - additional)) - 1;
                while additional > 0 {
                    additional -= 1;
                    if pos + 1 >= s.len() {
                        return Err(rt(
                            "assumed UTF-8 encoded source, but character literal ends unexpectedly",
                        ));
                    }
                    let c = s[pos];
                    pos += 1;
                    if (c >> 6) != 2
                        || (value == 0 && additional == 1 && c < 0xa0)
                        || (value == 0 && additional == 2 && c < 0x90)
                    {
                        return Err(bad());
                    }
                    value = (value << 6) | (c as u64 & 0x7f);
                }
                if (0xd800..=0xdfff).contains(&value) {
                    return Err(bad());
                }
                if (utf8 && value > 0x7f) || (utf16 && value > 0xffff) || value > 0x10ffff {
                    return Err(rt("code point too large"));
                }
            }
        }
        if ((narrow || utf8) && value > 0xff) || (utf16 && value >> 16 != 0) || value >> 32 != 0 {
            return Err(rt("numeric escape sequence too large"));
        }
        multivalue = (multivalue << 8) | value;
        nbytes += 1;
    }
    if pos + 1 != s.len() || s[pos] != b'\'' {
        return Err(rt("missing closing quote in character literal"));
    }
    if nbytes == 0 {
        return Err(rt("empty character literal"));
    }
    if narrow && nbytes == 1 {
        return Ok(multivalue as u8 as i8 as i64);
    }
    if narrow {
        return Ok(multivalue as u32 as i32 as i64);
    }
    Ok(multivalue as i64)
}

/// A binary fold: the operator test, returning the arithmetic.
type BinFold = fn(&mut Ctx, Id) -> Option<fn(i64, i64) -> i64>;

fn ll(v: i64) -> Vec<u8> {
    v.to_string().into_bytes()
}

impl Ctx {
    /// Replace `prev op next` by `result` (the shared tail of the binary folds).
    fn fold3(&mut self, l: &mut TL, op: Id, result: i64) -> Option<Id> {
        let p = self.t[op].prev.unwrap();
        self.setstr(p, ll(result));
        let n = self.t[p].next;
        self.del(l, n);
        let n = self.t[p].next;
        self.del(l, n);
        Some(p)
    }
    fn num_operands(&self, t: Id) -> Option<(i64, i64)> {
        let (p, n) = (self.t[t].prev, self.t[t].next);
        if self.number(p) && self.number(n) {
            Some((string_to_ll(self.s(p.unwrap())), string_to_ll(self.s(n.unwrap()))))
        } else {
            None
        }
    }

    /// `constFoldUnaryNotPosNeg` (simplecpp.cpp:1147).
    fn fold_unary(&mut self, l: &mut TL, start: Id) {
        let mut tok = Some(start);
        while let Some(t) = tok
            && self.t[t].op != b')'
        {
            if self.is_alt_unary(t, b"not") {
                self.t[t].op = b'!';
            } else if self.is_alt_unary(t, b"compl") {
                self.t[t].op = b'~';
            }
            let n = self.t[t].next;
            if self.t[t].op == b'!' && self.number(n) {
                let v = if self.s(n.unwrap()) == b"0" { b"1" } else { b"0" };
                self.setstr(t, v.to_vec());
                self.del(l, n);
            } else if self.t[t].op == b'~' && self.number(n) {
                let v = !string_to_ll(self.s(n.unwrap()));
                self.setstr(t, ll(v));
                self.del(l, n);
            } else {
                let p = self.t[t].prev;
                if !(self.number(p) || self.name(p)) && self.number(n) {
                    match self.t[t].op {
                        b'+' => {
                            let s = self.sv(n.unwrap());
                            self.setstr(t, s);
                            self.del(l, n);
                        }
                        b'-' => {
                            let mut s = vec![b'-'];
                            s.extend_from_slice(self.s(n.unwrap()));
                            self.setstr(t, s);
                            self.del(l, n);
                        }
                        _ => {}
                    }
                }
            }
            tok = self.t[t].next;
        }
    }

    /// `constFoldMulDivRem` (simplecpp.cpp:1182).
    fn fold_muldiv(&mut self, l: &mut TL, start: Id) -> Result<(), Fail> {
        let mut tok = Some(start);
        while let Some(t) = tok
            && self.t[t].op != b')'
        {
            let mut cur = t;
            if let Some((a, b)) = self.num_operands(t) {
                let r = match self.t[t].op {
                    b'*' => Some(a.wrapping_mul(b)),
                    b'/' | b'%' => {
                        if b == 0 {
                            return Err(Fail::Runtime("division/modulo by zero".into()));
                        }
                        if b == -1 && a == i64::MIN {
                            return Err(Fail::Runtime("division overflow".into()));
                        }
                        Some(if self.t[t].op == b'/' { a / b } else { a % b })
                    }
                    _ => None,
                };
                if let Some(r) = r {
                    cur = self.fold3(l, t, r).unwrap();
                }
            }
            tok = self.t[cur].next;
        }
        Ok(())
    }

    /// `constFoldAddSub`, `constFoldShift`, `constFoldComparison` and
    /// `constFoldLogicalOp` (simplecpp.cpp:1216-1361): one left-to-right pass.
    fn fold_binary(&mut self, l: &mut TL, start: Id, f: BinFold) {
        let mut tok = Some(start);
        while let Some(t) = tok
            && self.t[t].op != b')'
        {
            let mut cur = t;
            if let Some(g) = f(self, t)
                && let Some((a, b)) = self.num_operands(t)
            {
                cur = self.fold3(l, t, g(a, b)).unwrap();
            }
            tok = self.t[cur].next;
        }
    }

    /// `constFoldBitwise` (simplecpp.cpp:1300).
    fn fold_bitwise(&mut self, l: &mut TL, start: Id) {
        for (op, alt) in [(b'&', &b"bitand"[..]), (b'^', &b"xor"[..]), (b'|', &b"bitor"[..])] {
            let mut tok = Some(start);
            while let Some(t) = tok
                && self.t[t].op != b')'
            {
                let mut cur = t;
                if (self.t[t].op == op || self.is_alt_binary(t, alt))
                    && let Some((a, b)) = self.num_operands(t)
                {
                    let r = match op {
                        b'&' => a & b,
                        b'^' => a ^ b,
                        _ => a | b,
                    };
                    cur = self.fold3(l, t, r).unwrap();
                }
                tok = self.t[cur].next;
            }
        }
    }

    /// `constFoldQuestionOp` (simplecpp.cpp:1363).
    fn fold_question(&mut self, l: &mut TL, tok1: &mut Id) -> Result<(), Fail> {
        let mut tok = Some(*tok1);
        while let Some(t) = tok
            && self.t[t].op != b')'
        {
            tok = self.t[t].next;
            if self.t[t].s != b"?" {
                continue;
            }
            let (p, n) = (self.t[t].prev, self.t[t].next);
            if p.is_none() || n.is_none() || self.nx(n).is_none() {
                return Err(rt("invalid expression"));
            }
            if !self.number(p) || self.op(self.nx(n)) != b':' {
                continue;
            }
            let (cond, tr) = (p.unwrap(), n.unwrap());
            let Some(fa) = self.nx(self.nx(Some(tr))) else {
                return Err(rt("invalid expression"));
            };
            let zero = self.t[cond].s == b"0";
            if cond == *tok1 {
                *tok1 = if zero { fa } else { tr };
            }
            let q = self.t[cond].next;
            self.del(l, q);
            let c = self.t[tr].next;
            self.del(l, c);
            self.del(l, Some(if zero { tr } else { fa }));
            self.del(l, Some(cond));
            tok = Some(*tok1);
        }
        Ok(())
    }

    /// `TokenList::constFold` (simplecpp.cpp:966).
    fn const_fold(&mut self, l: &mut TL) -> Result<(), Fail> {
        // Upstream rescans from the back for the last `(` on every round, which
        // is quadratic for `((((1))))`. No `(` follows the one found, and a
        // round only edits tokens from it onward, so the next search can
        // start just before it.
        let mut from = l.b;
        while l.f.is_some() {
            let mut tok = from;
            while let Some(t) = tok
                && self.t[t].op != b'('
            {
                tok = self.t[t].prev;
            }
            let mut tok = tok.or(l.f).unwrap();
            self.fold_unary(l, tok);
            self.fold_muldiv(l, tok)?;
            self.fold_binary(l, tok, |cx, t| match cx.t[t].op {
                b'+' => Some(i64::wrapping_add),
                b'-' => Some(i64::wrapping_sub),
                _ => None,
            });
            self.fold_binary(l, tok, |cx, t| match cx.s(t) {
                b"<<" => Some(|a: i64, b: i64| a.wrapping_shl(b as u32)),
                b">>" => Some(|a: i64, b: i64| a.wrapping_shr(b as u32)),
                _ => None,
            });
            self.fold_binary(l, tok, |cx, t| {
                if cx.is_alt_binary(t, b"not_eq") {
                    cx.setstr(t, b"!=".to_vec());
                }
                if !cx.starts_one_of(t, b"<>=!") {
                    return None;
                }
                match cx.s(t) {
                    b"==" => Some(|a, b| (a == b) as i64),
                    b"!=" => Some(|a, b| (a != b) as i64),
                    b">" => Some(|a, b| (a > b) as i64),
                    b">=" => Some(|a, b| (a >= b) as i64),
                    b"<" => Some(|a, b| (a < b) as i64),
                    b"<=" => Some(|a, b| (a <= b) as i64),
                    _ => None,
                }
            });
            self.fold_bitwise(l, tok);
            self.fold_binary(l, tok, |cx, t| {
                if cx.t[t].name {
                    if cx.is_alt_binary(t, b"and") {
                        cx.setstr(t, b"&&".to_vec());
                    } else if cx.is_alt_binary(t, b"or") {
                        cx.setstr(t, b"||".to_vec());
                    }
                }
                match cx.s(t) {
                    b"||" => Some(|a, b| (a != 0 || b != 0) as i64),
                    b"&&" => Some(|a, b| (a != 0 && b != 0) as i64),
                    _ => None,
                }
            });
            self.fold_question(l, &mut tok)?;
            if self.t[tok].op != b'(' {
                break;
            }
            let n = self.t[tok].next;
            if n.is_none() || self.op(self.nx(n)) != b')' {
                break;
            }
            let n = n.unwrap();
            let p = self.t[n].prev;
            from = p.and_then(|p| self.t[p].prev);
            self.del(l, p);
            let nn = self.t[n].next;
            self.del(l, nn);
        }
        Ok(())
    }

    /// `simplifySizeof` (simplecpp.cpp:2583).
    fn simplify_sizeof(&mut self, l: &mut TL, sizes: &BTreeMap<&[u8], usize>) -> Result<(), Fail> {
        let mut tok = l.f;
        while let Some(t) = tok {
            tok = self.t[t].next;
            if self.t[t].s != b"sizeof" {
                continue;
            }
            let Some(mut t1) = self.t[t].next else {
                return Err(rt("missing sizeof argument"));
            };
            let Some(mut t2) = self.t[t1].next else {
                return Err(rt("missing sizeof argument"));
            };
            if self.t[t1].op == b'(' {
                t1 = t2;
                while self.t[t2].op != b')' {
                    t2 = self.t[t2].next.ok_or_else(|| rt("invalid sizeof expression"))?;
                }
            }
            let mut ty: Vec<u8> = Vec::new();
            let mut tt = Some(t1);
            while let Some(x) = tt
                && x != t2
            {
                tt = self.t[x].next;
                let s = &self.t[x].s;
                if (s == b"unsigned" || s == b"signed") && self.name(self.t[x].next) {
                    continue;
                }
                if s == b"*" && ty.contains(&b'*') {
                    continue;
                }
                if !ty.is_empty() {
                    ty.push(b' ');
                }
                ty.extend_from_slice(s);
            }
            let Some(&sz) = sizes.get(&ty[..]) else { continue };
            self.setstr(t, sz.to_string().into_bytes());
            let end = self.t[t2].next;
            while self.t[t].next != end && self.t[t].next.is_some() {
                let n = self.t[t].next;
                self.del(l, n);
            }
            tok = self.t[t].next;
        }
        Ok(())
    }

    /// `simplifyHasInclude` (simplecpp.cpp:2654).
    fn simplify_has_include(&mut self, l: &mut TL, hdrs: &Headers) -> Result<(), Fail> {
        if !hdrs.has_include {
            return Ok(());
        }
        let mut tok = l.f;
        while let Some(t) = tok {
            tok = self.t[t].next;
            if self.t[t].s != b"__has_include" {
                continue;
            }
            let Some(mut t1) = self.t[t].next else {
                return Err(rt("missing __has_include argument"));
            };
            let Some(mut t2) = self.t[t1].next else {
                return Err(rt("missing __has_include argument"));
            };
            if self.t[t1].op == b'(' {
                t1 = t2;
                while self.t[t2].op != b')' {
                    t2 = self.t[t2].next.ok_or_else(|| rt("invalid __has_include expression"))?;
                }
            }
            let sourcefile = self.file(self.t[t].loc);
            let system = self.t[t1].op == b'<';
            let header = if system {
                let mut t3 = self.t[t1]
                    .next
                    .ok_or_else(|| rt("missing __has_include closing angular bracket"))?;
                while self.t[t3].op != b'>' {
                    t3 = self.t[t3].next.ok_or_else(|| rt("invalid __has_include expression"))?;
                }
                let mut h = Vec::new();
                let mut x = self.t[t1].next;
                while let Some(y) = x
                    && y != t3
                {
                    h.extend_from_slice(&self.t[y].s);
                    x = self.t[y].next;
                }
                h
            } else {
                inner(&self.t[t1].s)
            };
            let found = hdrs.open_header(&sourcefile, &header, system).is_some();
            self.setstr(t, if found { b"1".to_vec() } else { b"0".to_vec() });
            let end = self.t[t2].next;
            while self.t[t].next != end && self.t[t].next.is_some() {
                let n = self.t[t].next;
                self.del(l, n);
            }
            tok = self.t[t].next;
        }
        Ok(())
    }

    /// `simplifyName` (simplecpp.cpp:2713).
    fn simplify_name(&mut self, l: &mut TL) -> Result<(), Fail> {
        for t in self.ids(l) {
            if !self.t[t].name {
                continue;
            }
            let s = self.sv(t);
            if matches!(
                &s[..],
                b"and" | b"or" | b"bitand" | b"bitor" | b"compl" | b"not" | b"not_eq" | b"xor"
            ) {
                let alt = if s == b"not" || s == b"compl" {
                    self.is_alt_unary(t, &s)
                } else {
                    self.is_alt_binary(t, &s)
                };
                if alt {
                    continue;
                }
            }
            if self.is(self.t[t].next, b"(") {
                let mut m = String::from("undefined function-like macro invocation: ");
                m.push_str(&String::from_utf8_lossy(&s));
                m.push_str("( ... )");
                return Err(Fail::Runtime(m));
            }
            self.setstr(t, b"0".to_vec());
        }
        Ok(())
    }

    /// `simplifyNumbers` (simplecpp.cpp:2958).
    fn simplify_numbers(&mut self, l: &mut TL) -> Result<(), Fail> {
        for t in self.ids(l) {
            let s = &self.t[t].s;
            if s.len() == 1 {
                continue;
            }
            if s.starts_with(b"0x") {
                let v = string_to_ull(s);
                self.setstr(t, v.to_string().into_bytes());
            } else if !self.t[t].number && s.contains(&b'\'') {
                let v = character_literal_to_ll(s)?;
                self.setstr(t, ll(v));
            }
        }
        Ok(())
    }

    /// `evaluate` (simplecpp.cpp:2985).
    pub(crate) fn evaluate(&mut self, l: &mut TL, hdrs: &Headers, sizes: &BTreeMap<&[u8], usize>) -> Result<i64, Fail> {
        for t in self.ids(l) {
            if self.t[t].comment {
                self.del(l, Some(t));
            }
        }
        self.simplify_sizeof(l, sizes)?;
        self.simplify_has_include(l, hdrs)?;
        self.simplify_name(l)?;
        self.simplify_numbers(l)?;
        self.const_fold(l)?;
        Ok(match (l.f, l.b) {
            (Some(f), Some(b)) if f == b && self.t[f].number => string_to_ll(&self.t[f].s),
            _ => 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_literals() {
        assert_eq!(character_literal_to_ll(b"'a'").unwrap(), 97);
        assert_eq!(character_literal_to_ll(b"'\\n'").unwrap(), 10);
        assert_eq!(character_literal_to_ll(b"'\\377'").unwrap(), -1);
        assert_eq!(character_literal_to_ll(b"'\\x41'").unwrap(), 65);
        assert_eq!(character_literal_to_ll(b"'ab'").unwrap(), 0x6162);
        assert_eq!(character_literal_to_ll(b"u'\\u00e9'").unwrap(), 0xe9);
        assert!(character_literal_to_ll(b"''").is_err());
        assert!(character_literal_to_ll(b"'\\q'").is_err());
    }

    #[test]
    fn string_to_ll_bases() {
        assert_eq!(string_to_ll(b"0x1F"), 31);
        assert_eq!(string_to_ll(b"017"), 15);
        assert_eq!(string_to_ll(b"10UL"), 10);
        assert_eq!(string_to_ll(b"-5"), -5);
        assert_eq!(string_to_ll(b"99999999999999999999"), i64::MAX);
        assert_eq!(string_to_ll(b"08"), 8);
    }
}
