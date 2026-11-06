//! `simplecpp::Macro` (simplecpp.cpp:1495-2444) and `simplecpp::preprocess`
//! (simplecpp.cpp:3322-3845), with the include cache (`FileDataCache`)
//! served from an injected in-memory header map instead of the filesystem.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use crate::token::{Ctx, Id, Loc, Stream, StreamKind, TL, escape_string, inner};

/// The exceptions simplecpp throws. `Macro` is `simplecpp::Macro::Error` and
/// its subclasses; `Runtime` is `std::runtime_error` (incl. `overflow_error`).
/// Each upstream `catch` site matches the same variant here.
#[derive(Clone, Debug)]
pub(crate) enum Fail {
    Macro,
    /// The upstream message, for debugging.
    Runtime(#[allow(dead_code)] String),
}

type Set = BTreeSet<Vec<u8>>;
pub(crate) type MacroMap = BTreeMap<Vec<u8>, Macro>;

/// Header lookup (`openHeader`, `FileDataCache::get`): the include paths, the
/// in-memory header map, and the `__has_include` gate.
pub(crate) struct Headers<'a> {
    pub include_paths: &'a [String],
    pub vfs: Option<&'a BTreeMap<String, Vec<u8>>>,
    /// `isCpp17OrLater(dui) || isGnu(dui)` (simplecpp.cpp:3354).
    pub has_include: bool,
}

/// `dirPath` (simplecpp.cpp:2640).
fn dir_path(p: &[u8]) -> Vec<u8> {
    match p.iter().rposition(|&c| c == b'/' || c == b'\\') {
        Some(i) => p[..=i].to_vec(),
        None => Vec::new(),
    }
}

/// `simplecpp::simplifyPath` (simplecpp.cpp:2510).
pub(crate) fn simplify_path(path: &[u8]) -> Vec<u8> {
    use crate::token::find;
    if path.is_empty() {
        return Vec::new();
    }
    let mut p: Vec<u8> = path.iter().map(|&c| if c == b'\\' { b'/' } else { c }).collect();
    let unc = p.starts_with(b"//");
    let mut pos = 0;
    while let Some(i) = find(&p, b"//", pos) {
        p.remove(i);
        pos = i;
    }
    pos = 0;
    while let Some(i) = find(&p, b"./", pos) {
        if i == 0 || p[i - 1] == b'/' {
            p.drain(i..i + 2);
            pos = i;
        } else {
            pos = i + 2;
        }
    }
    if p.ends_with(b"/.") {
        p.pop();
    }
    pos = 1;
    while let Some(i) = find(&p, b"/..", pos) {
        if i + 3 < p.len() && p[i + 3] != b'/' {
            pos = i + 1;
            continue;
        }
        let pos1 = match p[..i].iter().rposition(|&c| c == b'/') {
            Some(j) => j + 1,
            None => 0,
        };
        if &p[pos1..i] == b".." {
            pos = i + 1;
        } else {
            let end = (i + 4).min(p.len());
            p.drain(pos1..end);
            if p.is_empty() {
                p = b".".to_vec();
            }
            pos = if pos1 == 0 { 1 } else { pos1 - 1 };
        }
    }
    if unc {
        p.insert(0, b'/');
    }
    p
}

impl Headers<'_> {
    fn exists(&self, path: &[u8]) -> bool {
        let Some(vfs) = self.vfs else { return false };
        std::str::from_utf8(path).is_ok_and(|p| vfs.contains_key(p))
    }
    /// The candidate paths `openHeader` / `FileDataCache::get` try, in order.
    fn candidates(&self, sourcefile: &[u8], header: &[u8], system: bool) -> Vec<Vec<u8>> {
        if header.first() == Some(&b'/') {
            return vec![simplify_path(header)];
        }
        let mut v = Vec::new();
        if !system {
            let mut p = dir_path(sourcefile);
            p.extend_from_slice(header);
            v.push(simplify_path(&p));
        }
        for ip in self.include_paths {
            let mut p = ip.as_bytes().to_vec();
            p.push(b'/');
            p.extend_from_slice(header);
            v.push(simplify_path(&p));
        }
        v
    }
    /// `openHeader` (simplecpp.cpp:3051).
    pub fn open_header(&self, sourcefile: &[u8], header: &[u8], system: bool) -> Option<Vec<u8>> {
        self.candidates(sourcefile, header, system)
            .into_iter()
            .find(|p| self.exists(p))
    }
}

/// `FileDataCache` (simplecpp.cpp:3073-3143). A path is its own file id.
#[derive(Default)]
struct Cache {
    names: BTreeMap<Vec<u8>, Option<usize>>,
    data: Vec<(Vec<u8>, TL)>,
}

impl Cache {
    fn tryload(&mut self, cx: &mut Ctx, h: &Headers, path: &[u8]) -> Option<usize> {
        if !h.exists(path) {
            return None;
        }
        let bytes = h.vfs?.get(std::str::from_utf8(path).ok()?)?;
        let mut tl = TL::default();
        let file = cx.file_index(path);
        cx.readfile(&mut tl, &mut Stream::new(bytes, StreamKind::File), file);
        self.data.push((path.to_vec(), tl));
        let id = self.data.len() - 1;
        self.names.insert(path.to_vec(), Some(id));
        Some(id)
    }
    /// `FileDataCache::get` (simplecpp.cpp:3099).
    fn get(&mut self, cx: &mut Ctx, h: &Headers, sourcefile: &[u8], header: &[u8], system: bool) -> Option<usize> {
        let absolute = header.first() == Some(&b'/');
        for path in h.candidates(sourcefile, header, system) {
            match self.names.get(&path) {
                None => {
                    self.names.insert(path.clone(), None);
                    if let Some(id) = self.tryload(cx, h, &path) {
                        return Some(id);
                    }
                }
                Some(e) if absolute => return *e,
                Some(Some(e)) => return Some(*e),
                Some(None) => {}
            }
            if absolute {
                return None;
            }
        }
        None
    }
}

fn macro_err() -> Fail {
    Fail::Macro
}

/// `simplecpp::Macro`. `uid` stands for the macro's address in the
/// `MacroMap` (the identity `Token::mExpandedFrom` stores).
#[derive(Clone, Debug)]
pub(crate) struct Macro {
    pub uid: u32,
    name_tok: Id,
    args: Vec<Vec<u8>>,
    value: Option<Id>,
    end: Option<Id>,
    variadic: bool,
    variadic_opt: bool,
    opt_expand: TL,
    opt_noexpand: TL,
    /// `usageList.size()`.
    usage: Cell<usize>,
}

fn is_replaced(e: &Set) -> bool {
    e.len() > 1
}

impl Macro {
    fn blank(name_tok: Id) -> Macro {
        Macro {
            uid: 0,
            name_tok,
            args: Vec::new(),
            value: None,
            end: None,
            variadic: false,
            variadic_opt: false,
            opt_expand: TL::default(),
            opt_noexpand: TL::default(),
            usage: Cell::new(0),
        }
    }

    /// `Macro(const Token *tok, files)` (simplecpp.cpp:1507): `tok` is the `#`.
    pub fn from_directive(cx: &mut Ctx, hash: Option<Id>) -> Result<Macro, Fail> {
        let bad = || Fail::Runtime("bad macro syntax".into());
        let hash = hash.ok_or_else(bad)?;
        if cx.same(cx.prev_skip_comments(hash), Some(hash)) || cx.t[hash].op != b'#' {
            return Err(bad());
        }
        let d = cx.t[hash].next;
        if !cx.is(d, b"define") {
            return Err(bad());
        }
        let n = cx.nx(d);
        if !cx.name(n) || !cx.same(Some(hash), n) {
            return Err(bad());
        }
        let mut m = Macro::blank(n.unwrap());
        if !m.parse_define(cx, n)? {
            return Err(bad());
        }
        Ok(m)
    }

    /// `Macro(name, value, files)` (simplecpp.cpp:1527): a `-D` define.
    pub fn from_dui(cx: &mut Ctx, name: &[u8], value: &[u8]) -> Result<Macro, Fail> {
        let mut def = name.to_vec();
        def.push(b' ');
        def.extend_from_slice(value);
        let mut tl = TL::default();
        cx.readfile(&mut tl, &mut Stream::new(&def, StreamKind::CharBuf), 0);
        let bad = || Fail::Runtime("bad macro syntax".into());
        let mut m = Macro::blank(tl.f.ok_or_else(bad)?);
        if !m.parse_define(cx, tl.f)? {
            return Err(bad());
        }
        Ok(m)
    }

    pub fn name<'c>(&self, cx: &'c Ctx) -> &'c [u8] {
        cx.s(self.name_tok)
    }

    /// `Macro::functionLike`.
    pub fn function_like(&self, cx: &Ctx) -> bool {
        let n = self.name_tok;
        let p = cx.t[n].next;
        cx.op(p) == b'('
            && cx.same(Some(n), p)
            && cx.t[p.unwrap()].loc.col == cx.t[n].loc.col.wrapping_add(cx.t[n].s.len() as u32)
    }

    /// `Macro::parseDefine` (simplecpp.cpp:1647).
    fn parse_define(&mut self, cx: &mut Ctx, nametoken: Option<Id>) -> Result<bool, Fail> {
        self.variadic = false;
        self.variadic_opt = false;
        self.opt_expand = TL::default();
        self.opt_noexpand = TL::default();
        let Some(nt) = nametoken else {
            self.value = None;
            self.end = None;
            self.args.clear();
            return Ok(false);
        };
        self.name_tok = nt;
        self.args.clear();
        if self.function_like(cx) {
            let mut argtok = cx.nx(cx.nx(Some(nt)));
            while cx.same(Some(nt), argtok) && cx.op(argtok) != b')' {
                let a = argtok.unwrap();
                if cx.s(a) == b"..." && cx.op(cx.t[a].next) == b')' {
                    self.variadic = true;
                    if !cx.name(cx.t[a].prev) {
                        self.args.push(b"__VA_ARGS__".to_vec());
                    }
                    argtok = cx.t[a].next;
                    break;
                }
                if cx.t[a].op != b',' {
                    self.args.push(cx.sv(a));
                }
                argtok = cx.t[a].next;
            }
            if !cx.same(Some(nt), argtok) {
                self.end = cx.pv(argtok);
                self.value = None;
                return Ok(false);
            }
            self.value = cx.nx(argtok);
        } else {
            self.value = cx.t[nt].next;
        }
        if !cx.same(self.value, Some(nt)) {
            self.value = None;
        }
        self.end = self.value;
        while cx.same(self.end, Some(nt)) {
            if self.variadic && cx.is(self.end, b"__VA_OPT__") {
                self.variadic_opt = true;
            }
            self.end = cx.nx(self.end);
        }
        if self.variadic_opt {
            let mut ev = TL::default();
            let mut nev = TL::default();
            let mut tok = self.value;
            while let Some(t) = tok
                && tok != self.end
            {
                if cx.s(t) == b"__VA_OPT__" {
                    let n = cx.t[t].next;
                    if !cx.same(Some(t), n) || cx.op(n) != b'(' {
                        return Err(macro_err());
                    }
                    tok = cx.nx(n);
                    let mut par = 1;
                    while let Some(u) = tok
                        && tok != self.end
                    {
                        match cx.t[u].op {
                            b'(' => par += 1,
                            b')' => par -= 1,
                            _ if cx.s(u) == b"__VA_OPT__" => return Err(macro_err()),
                            _ => {}
                        }
                        if par == 0 {
                            tok = cx.t[u].next;
                            break;
                        }
                        let c = cx.copy(u);
                        cx.push(&mut ev, c);
                        tok = cx.t[u].next;
                    }
                    if par != 0 {
                        return Err(macro_err());
                    }
                } else {
                    let c = cx.copy(t);
                    cx.push(&mut ev, c);
                    let c = cx.copy(t);
                    cx.push(&mut nev, c);
                    tok = cx.t[t].next;
                }
            }
            self.opt_expand = ev;
            self.opt_noexpand = nev;
        }
        Ok(true)
    }

    fn arg_num(&self, s: &[u8]) -> Option<usize> {
        self.args.iter().position(|a| a == s)
    }

    /// `newMacroToken` (simplecpp.cpp:1636).
    fn new_tok(&self, cx: &mut Ctx, s: Vec<u8>, loc: Loc, replaced: bool, from: Option<Id>) -> Id {
        let id = cx.mk(s, loc, false);
        if replaced {
            cx.t[id].mac = cx.sv(self.name_tok);
        }
        if let Some(f) = from {
            let mut set = cx.t[f].from.clone();
            set.insert(self.uid);
            cx.t[id].from = set;
            if cx.t[f].ws {
                cx.t[id].ws = true;
            }
        }
        id
    }

    /// `Macro::expand(output, rawtok, macros, inputFiles)` (simplecpp.cpp:1576),
    /// the entry point `preprocessToken` calls.
    pub fn expand_call(&self, cx: &mut Ctx, output: &mut TL, raw: Id, macros: &MacroMap) -> Result<Option<Id>, Fail> {
        let mut expanded = Set::new();
        let mut o2 = TL::default();
        let mut rawtok: Option<Id>;
        if self.function_like(cx) && cx.op(cx.t[raw].next) == b'(' {
            let r1 = raw;
            let l1 = cx.loc(r1);
            let mut r2 = TL::default();
            let a = cx.mk(cx.sv(raw), l1, cx.t[raw].ws);
            cx.push(&mut r2, a);
            let p = cx.t[raw].next.unwrap();
            let a = cx.mk(cx.sv(p), l1, cx.t[p].ws);
            cx.push(&mut r2, a);
            rawtok = cx.t[p].next;
            let mut par = 1;
            while let Some(t) = rawtok
                && par > 0
            {
                match cx.t[t].op {
                    b'(' => par += 1,
                    b')' => par -= 1,
                    b'#' if !cx.same(cx.t[t].prev, Some(t)) => return Err(macro_err()),
                    _ => {}
                }
                let a = cx.mk(cx.sv(t), l1, cx.t[t].ws);
                cx.push(&mut r2, a);
                rawtok = cx.t[t].next;
            }
            if self
                .expand(cx, &mut o2, l1, r2.f.unwrap(), macros, expanded.clone())?
                .is_some()
            {
                rawtok = cx.t[r1].next;
            }
        } else {
            rawtok = self.expand(cx, &mut o2, cx.loc(raw), raw, macros, expanded.clone())?;
        }
        while let (Some(_), Some(rt)) = (o2.b, rawtok) {
            let mut par = 0u32;
            let mut m2 = o2.b;
            while let Some(x) = m2 {
                if cx.t[x].op == b'(' {
                    if par == 0 {
                        break;
                    }
                    par -= 1;
                } else if cx.t[x].op == b')' {
                    par += 1;
                }
                m2 = cx.t[x].prev;
            }
            if let Some(x) = m2 {
                m2 = cx.t[x].prev;
                expanded.insert(self.name(cx).to_vec());
            } else if cx.t[rt].op == b'(' {
                m2 = o2.b;
            }
            let Some(x) = m2.filter(|&x| cx.t[x].name) else { break };
            if o2.f != o2.b && cx.s(x) == self.name(cx) {
                break;
            }
            let Some(mac) = macros.get(cx.s(x)).filter(|m| m.function_like(cx)) else {
                break;
            };
            let mut r2 = TL::default();
            let l = cx.loc(x);
            let mut m = Some(x);
            while let Some(y) = m {
                let n = cx.t[y].next;
                let a = cx.mk(cx.sv(y), l, false);
                cx.push(&mut r2, a);
                cx.del(&mut o2, Some(y));
                m = n;
            }
            let mut par: u32 = if r2.f != r2.b { 1 } else { 0 };
            let mut rt2 = rawtok;
            while let Some(z) = rt2 {
                let a = cx.mk(cx.sv(z), l, false);
                cx.push(&mut r2, a);
                if cx.t[z].op == b'(' {
                    par += 1;
                } else if cx.t[z].op == b')' {
                    if par <= 1 {
                        break;
                    }
                    par -= 1;
                }
                rt2 = cx.t[z].next;
            }
            let Some(z) = rt2.filter(|_| par == 1) else { break };
            if mac
                .expand(cx, &mut o2, cx.loc(rt), r2.f.unwrap(), macros, expanded.clone())?
                .is_some()
            {
                break;
            }
            rawtok = cx.t[z].next;
        }
        cx.take(output, &mut o2);
        Ok(rawtok)
    }

    /// `getMacroParameters` (simplecpp.cpp:1757).
    fn macro_parameters(&self, cx: &Ctx, ni: Id, called_in_define: bool) -> Vec<Id> {
        let lp = cx.t[ni].next;
        if cx.op(lp) != b'(' || !self.function_like(cx) {
            return Vec::new();
        }
        let mut p = vec![lp.unwrap()];
        let mut par = 0u32;
        let mut tok = cx.nx(lp);
        while let Some(t) = tok {
            if called_in_define && !cx.same(Some(t), Some(ni)) {
                break;
            }
            match cx.t[t].op {
                b'(' => par += 1,
                b')' => {
                    if par == 0 {
                        p.push(t);
                        break;
                    }
                    par -= 1;
                }
                b',' if par == 0 && (!self.variadic || p.len() < self.args.len()) => p.push(t),
                _ => {}
            }
            tok = cx.t[t].next;
        }
        p
    }

    /// `appendTokens` (simplecpp.cpp:1782).
    #[allow(clippy::too_many_arguments)]
    fn append_tokens(
        &self,
        cx: &mut Ctx,
        tokens: &mut TL,
        rawloc: Loc,
        lpar: Option<Id>,
        macros: &MacroMap,
        expanded: &Set,
        params: &[Id],
    ) -> Result<Option<Id>, Fail> {
        let Some(lp) = lpar.filter(|&l| cx.t[l].op == b'(') else {
            return Ok(None);
        };
        let mut par = 0u32;
        let mut tok = Some(lp);
        while cx.same(Some(lp), tok) {
            let t = tok.unwrap();
            let n = cx.t[t].next;
            if cx.t[t].op == b'#' && cx.same(Some(t), n) && cx.op(n) == b'#' && cx.same(Some(t), cx.nx(n)) {
                tok = self.expand_hash_hash(cx, tokens, rawloc, t, macros, expanded, params, false)?;
            } else if cx.t[t].op == b'#' && cx.same(Some(t), n) && cx.op(n) != b'#' {
                tok = self.expand_hash(cx, tokens, rawloc, t, expanded, params)?;
            } else {
                if !self.expand_arg_full(cx, tokens, t, rawloc, macros, expanded, params)? {
                    let c = cx.copy(t);
                    cx.push(tokens, c);
                    if cx.t[t].mac.is_empty() && (par > 0 || cx.s(t) != b"(") {
                        cx.t[c].mac = cx.sv(self.name_tok);
                    }
                }
                if cx.t[t].op == b'(' {
                    par += 1;
                } else if cx.t[t].op == b')' {
                    par = par.wrapping_sub(1);
                    if par == 0 {
                        break;
                    }
                }
                tok = cx.t[t].next;
            }
        }
        let l = cx.loc(lp);
        for id in cx.ids(tokens) {
            cx.t[id].loc = l;
        }
        Ok(if cx.same(Some(lp), tok) { tok } else { None })
    }

    /// The private `expand(output, loc, nameTokInst, macros, expandedmacros)`
    /// (simplecpp.cpp:1825).
    fn expand(
        &self,
        cx: &mut Ctx,
        output: &mut TL,
        loc: Loc,
        ni: Id,
        macros: &MacroMap,
        expanded: Set,
    ) -> Result<Option<Id>, Fail> {
        // Every expansion cycle runs through here, so this is the one place
        // that bounds recursion depth. The depth counter is rebalanced on
        // every exit, error or not.
        cx.budget.depth += 1;
        let r = match cx.charge(true) {
            Ok(()) => self.expand_inner(cx, output, loc, ni, macros, expanded),
            Err(()) => Err(macro_err()),
        };
        cx.budget.depth -= 1;
        r
    }

    fn expand_inner(
        &self,
        cx: &mut Ctx,
        output: &mut TL,
        loc: Loc,
        ni: Id,
        macros: &MacroMap,
        mut expanded: Set,
    ) -> Result<Option<Id>, Fail> {
        expanded.insert(cx.sv(ni));
        self.usage.set(self.usage.get() + 1);
        let builtin = match cx.s(ni) {
            b"__FILE__" => {
                let mut s = vec![b'"'];
                s.extend(cx.file(loc));
                s.push(b'"');
                Some(s)
            }
            b"__LINE__" => Some(loc.line.to_string().into_bytes()),
            b"__COUNTER__" => Some((self.usage.get() - 1).to_string().into_bytes()),
            _ => None,
        };
        if let Some(s) = builtin {
            let id = cx.mk(s, loc, false);
            cx.push(output, id);
            return Ok(cx.t[ni].next);
        }
        let nil = cx.loc(ni);
        let called_in_define = loc.file != nil.file || loc.line < nil.line;
        let p1 = self.macro_parameters(cx, ni, called_in_define);
        let fl = self.function_like(cx);
        if fl {
            let n = cx.t[ni].next;
            if n.is_some() && cx.op(n) != b'(' {
                let id = cx.mk(cx.sv(ni), loc, false);
                cx.push(output, id);
                return Ok(n);
            }
            let ok = if self.variadic {
                p1.len() >= self.args.len()
            } else {
                p1.len() == self.args.len() + if self.args.is_empty() { 2 } else { 1 }
            };
            if !ok {
                return Err(macro_err());
            }
        }

        // __COUNTER__ in the arguments is expanded first (cpp:1859).
        let mut p2: Vec<Id> = Vec::new();
        if let (Some(&first), Some(&last)) = (p1.first(), p1.last()) {
            let mut counter = false;
            let mut t = Some(first);
            while let Some(x) = t
                && x != last
            {
                if cx.s(x) == b"__COUNTER__" {
                    counter = true;
                    break;
                }
                t = cx.t[x].next;
            }
            match macros.get(&b"__COUNTER__"[..]) {
                Some(cm) if counter => {
                    let mut tp = TL::default();
                    let mut par = 0;
                    let mut t = Some(first);
                    while let Some(x) = t
                        && par < p1.len()
                    {
                        if cx.s(x) == b"__COUNTER__" {
                            let id = cx.mk(cm.usage.get().to_string().into_bytes(), cx.loc(x), false);
                            cx.push(&mut tp, id);
                            cm.usage.set(cm.usage.get() + 1);
                        } else {
                            let c = cx.copy(x);
                            cx.push(&mut tp, c);
                            if x == p1[par] {
                                p2.push(c);
                                par += 1;
                            }
                        }
                        t = cx.t[x].next;
                    }
                }
                _ => p2 = p1.clone(),
            }
        }

        let output_end_1 = output.b;
        let (v2, e2) = if self.variadic_opt {
            let i = self.args.len().wrapping_sub(1);
            let expand_opt = p2.len() > self.args.len() && cx.op(cx.nx(p2.get(i).copied())) != b')';
            (
                if expand_opt {
                    self.opt_expand.f
                } else {
                    self.opt_noexpand.f
                },
                None,
            )
        } else {
            (self.value, self.end)
        };

        let rep = is_replaced(&expanded);
        let mut tok = v2;
        while tok != e2 {
            let Some(t) = tok else { break };
            let n = cx.t[t].next;
            if cx.t[t].op != b'#' {
                let nn = cx.nx(n);
                if cx.same(Some(t), n) && cx.op(n) == b'#' && cx.op(nn) == b'#' {
                    let n3 = cx.nx(nn);
                    if !cx.same(Some(t), n3) {
                        return Err(macro_err());
                    }
                    let n3 = n3.unwrap();
                    if self.variadic && cx.t[t].op == b',' && Some(cx.s(n3)) == self.args.last().map(|a| &a[..]) {
                        let comma = self.new_tok(cx, cx.sv(t), loc, rep, Some(t));
                        cx.push(output, comma);
                        tok = self.expand_token(cx, output, loc, n3, macros, &expanded, &p2)?;
                        if output.b == Some(comma) {
                            cx.del(output, Some(comma));
                        }
                        continue;
                    }
                    let mut no = TL::default();
                    if !self.expand_arg_simple(cx, &mut no, t, &p2) {
                        let id = self.new_tok(cx, cx.sv(t), loc, rep, Some(t));
                        cx.push(output, id);
                    } else if no.is_empty() {
                        let id = self.new_tok(cx, Vec::new(), loc, rep, None);
                        cx.push(output, id);
                    } else {
                        for t2 in cx.ids(&no) {
                            let id = self.new_tok(cx, cx.sv(t2), loc, rep, Some(t2));
                            cx.push(output, id);
                        }
                    }
                    tok = n;
                } else {
                    tok = self.expand_token(cx, output, loc, t, macros, &expanded, &p2)?;
                }
                continue;
            }

            let mut nhash = 1;
            let mut ht = n;
            while cx.same(Some(t), ht) && cx.op(ht) == b'#' {
                ht = cx.nx(ht);
                nhash += 1;
            }
            if nhash == 4 && cx.t[n.unwrap()].loc.col.wrapping_add(1) == cx.t[cx.nx(n).unwrap()].loc.col {
                let id = self.new_tok(cx, b"##".to_vec(), loc, rep, None);
                cx.push(output, id);
                tok = ht;
                continue;
            }
            if nhash >= 2 && cx.t[t].loc.col.wrapping_add(1) < cx.t[n.unwrap()].loc.col {
                let c = cx.copy(t);
                cx.push(output, c);
                tok = n;
                continue;
            }
            tok = n;
            if tok == e2 {
                let c = match tok {
                    Some(x) => cx.copy(cx.t[x].prev.unwrap()),
                    None => {
                        let c = cx.copy(ni);
                        cx.setstr(c, b"\"\"".to_vec());
                        c
                    }
                };
                cx.push(output, c);
                break;
            }
            let Some(t2) = tok else { break };
            tok = if cx.t[t2].op == b'#' {
                self.expand_hash_hash(cx, output, loc, t, macros, &expanded, &p2, true)?
            } else {
                self.expand_hash(cx, output, loc, t, &expanded, &p2)?
            };
        }

        if !fl {
            let mut t = match output_end_1 {
                Some(e) => cx.t[e].next,
                None => output.f,
            };
            while let Some(x) = t {
                cx.t[x].mac = cx.sv(ni);
                t = cx.t[x].next;
            }
        }
        Ok(if fl {
            p1.last().and_then(|&l| cx.t[l].next)
        } else {
            cx.t[ni].next
        })
    }

    /// `recursiveExpandToken` (simplecpp.cpp:2068).
    #[allow(clippy::too_many_arguments)]
    fn recursive_expand_token(
        &self,
        cx: &mut Ctx,
        output: &mut TL,
        temp: &mut TL,
        loc: Loc,
        tok: Id,
        macros: &MacroMap,
        expanded: &Set,
        params: &[Id],
    ) -> Result<Option<Id>, Fail> {
        let n = cx.t[tok].next;
        let pass = |cx: &mut Ctx, output: &mut TL, temp: &mut TL| {
            cx.take(output, temp);
            Ok(n)
        };
        if !cx.name(temp.b) || cx.op(n) != b'(' || !cx.same(Some(tok), n) {
            return pass(cx, output, temp);
        }
        let nm = cx.sv(temp.b.unwrap());
        let Some(m) = macros
            .get(&nm)
            .filter(|m| !expanded.contains(&nm) && m.function_like(cx))
        else {
            return pass(cx, output, temp);
        };
        let mut temp2 = TL::default();
        let id = cx.mk(nm, cx.loc(tok), false);
        cx.push(&mut temp2, id);
        let Some(tok2) = self.append_tokens(cx, &mut temp2, loc, n, macros, expanded, params)? else {
            return Ok(n);
        };
        cx.take(output, temp);
        let b = output.b;
        cx.del(output, b);
        m.expand(cx, output, loc, temp2.f.unwrap(), macros, expanded.clone())?;
        Ok(cx.t[tok2].next)
    }

    /// `expandToken` (simplecpp.cpp:2101).
    #[allow(clippy::too_many_arguments)]
    fn expand_token(
        &self,
        cx: &mut Ctx,
        output: &mut TL,
        loc: Loc,
        tok: Id,
        macros: &MacroMap,
        expanded: &Set,
        params: &[Id],
    ) -> Result<Option<Id>, Fail> {
        let plain = |me: &Macro, cx: &mut Ctx, output: &mut TL| {
            let id = me.new_tok(cx, cx.sv(tok), loc, true, Some(tok));
            cx.push(output, id);
            Ok(cx.t[tok].next)
        };
        if !cx.t[tok].name {
            return plain(self, cx, output);
        }
        // Macro parameter.
        let mut temp = TL::default();
        if self.expand_arg_full(cx, &mut temp, tok, loc, macros, expanded, params)? {
            if cx.s(tok) == b"__VA_ARGS__"
                && temp.is_empty()
                && cx.is(output.b, b",")
                && cx.is(cx.next_skip_comments(tok), b")")
            {
                let b = output.b;
                cx.del(output, b);
            }
            return self.recursive_expand_token(cx, output, &mut temp, loc, tok, macros, expanded, params);
        }
        // Macro.
        let s = cx.sv(tok);
        if let Some(m) = macros.get(&s)
            && !expanded.contains(&s)
        {
            let mut e2 = expanded.clone();
            e2.insert(s.clone());
            if !m.function_like(cx) {
                let mut temp = TL::default();
                m.expand(cx, &mut temp, loc, tok, macros, expanded.clone())?;
                return self.recursive_expand_token(cx, output, &mut temp, loc, tok, macros, &e2, params);
            }
            let n = cx.t[tok].next;
            if !cx.same(Some(tok), n) {
                return plain(self, cx, output);
            }
            let mut tokens = TL::default();
            let c = cx.copy(tok);
            cx.push(&mut tokens, c);
            let mut tok2 = None;
            if cx.op(n) == b'(' {
                tok2 = self.append_tokens(cx, &mut tokens, loc, n, macros, expanded, params)?;
            } else if self.expand_arg_full(cx, &mut tokens, n.unwrap(), loc, macros, expanded, params)? {
                cx.t[c].loc = loc;
                if cx.op(cx.t[c].next) == b'(' {
                    tok2 = n;
                }
            }
            let Some(tok2) = tok2 else {
                return plain(self, cx, output);
            };
            let mut temp = TL::default();
            m.expand(cx, &mut temp, loc, c, macros, expanded.clone())?;
            return self.recursive_expand_token(cx, output, &mut temp, loc, tok2, macros, expanded, params);
        }
        if s == b"defined" {
            let t2 = cx.t[tok].next;
            let t3 = cx.nx(t2);
            let t4 = cx.nx(t3);
            let pick = if cx.same(Some(tok), t4) && cx.op(t2) == b'(' && cx.name(t3) && cx.op(t4) == b')' {
                Some((t3.unwrap(), t4.unwrap()))
            } else if cx.same(Some(tok), t2) && cx.name(t2) {
                Some((t2.unwrap(), t2.unwrap()))
            } else {
                None
            };
            if let Some((d, mut last)) = pick {
                let mut mn = cx.sv(d);
                let dn = cx.t[d].next;
                let n3 = cx.nx(cx.nx(dn));
                if cx.op(dn) == b'#' && cx.op(cx.nx(dn)) == b'#' && cx.name(n3) && cx.same(Some(d), n3) {
                    let n3 = n3.unwrap();
                    let mut temp = TL::default();
                    if self.expand_arg_simple(cx, &mut temp, d, params)
                        && let Some(b) = temp.b
                    {
                        mn = cx.sv(b);
                    }
                    if self.expand_arg_simple(cx, &mut temp, n3, params) {
                        if let Some(b) = temp.b {
                            mn.extend_from_slice(cx.s(b));
                        }
                    } else {
                        mn.extend_from_slice(cx.s(n3));
                    }
                    last = n3;
                }
                let v = if macros.contains_key(&mn) { b"1" } else { b"0" };
                let id = self.new_tok(cx, v.to_vec(), loc, true, None);
                cx.push(output, id);
                return Ok(cx.t[last].next);
            }
        }
        plain(self, cx, output)
    }

    /// The 3-argument `expandArg` (simplecpp.cpp:2185): copy the argument.
    fn expand_arg_simple(&self, cx: &mut Ctx, output: &mut TL, tok: Id, params: &[Id]) -> bool {
        if !cx.t[tok].name {
            return false;
        }
        let Some(argnr) = self.arg_num(cx.s(tok)) else {
            return false;
        };
        if self.variadic && argnr + 1 >= params.len() {
            return true;
        }
        let (Some(&a), Some(&b)) = (params.get(argnr), params.get(argnr + 1)) else {
            return true;
        };
        let mut p = cx.t[a].next;
        while let Some(x) = p
            && x != b
        {
            let c = cx.copy(x);
            cx.push(output, c);
            p = cx.t[x].next;
        }
        true
    }

    /// The macro-expanding `expandArg` (simplecpp.cpp:2203).
    #[allow(clippy::too_many_arguments)]
    fn expand_arg_full(
        &self,
        cx: &mut Ctx,
        output: &mut TL,
        tok: Id,
        loc: Loc,
        macros: &MacroMap,
        expanded: &Set,
        params: &[Id],
    ) -> Result<bool, Fail> {
        if !cx.t[tok].name {
            return Ok(false);
        }
        let Some(argnr) = self.arg_num(cx.s(tok)) else {
            return Ok(false);
        };
        if self.variadic && argnr + 1 >= params.len() {
            return Ok(true);
        }
        let (Some(&a), Some(&b)) = (params.get(argnr), params.get(argnr + 1)) else {
            return Ok(true);
        };
        let me = self.name(cx).to_vec();
        let mut p = cx.t[a].next;
        while let Some(x) = p
            && x != b
        {
            let s = cx.sv(x);
            if let Some(m) = macros.get(&s)
                && !cx.t[x].from.contains(&m.uid)
                && (s == me || !expanded.contains(&s))
            {
                let mut e2 = expanded.clone();
                e2.remove(&me);
                p = m.expand(cx, output, loc, x, macros, e2)?;
            } else {
                let id = self.new_tok(cx, s, loc, is_replaced(expanded), Some(x));
                cx.t[id].mac = cx.t[x].mac.clone();
                cx.push(output, id);
                p = cx.t[x].next;
            }
        }
        if cx.t[tok].ws
            && let Some(b) = output.b
        {
            cx.t[b].ws = true;
        }
        Ok(true)
    }

    /// `expandHash`: `#X` => `"X"` (simplecpp.cpp:2236).
    fn expand_hash(
        &self,
        cx: &mut Ctx,
        output: &mut TL,
        loc: Loc,
        tok: Id,
        expanded: &Set,
        params: &[Id],
    ) -> Result<Option<Id>, Fail> {
        let mut thl = TL::default();
        let empty = MacroMap::new();
        let Some(n) = cx.t[tok].next else { return Ok(None) };
        let r = self.expand_token(cx, &mut thl, loc, n, &empty, expanded, params)?;
        let mut s = vec![b'"'];
        let ids = cx.ids(&thl);
        for (i, &h) in ids.iter().enumerate() {
            s.extend_from_slice(cx.s(h));
            if i + 1 < ids.len() && cx.t[h].ws {
                s.push(b' ');
            }
        }
        s.push(b'"');
        let id = self.new_tok(cx, escape_string(&s), loc, is_replaced(expanded), None);
        cx.push(output, id);
        Ok(r)
    }

    /// `expandHashHash`: `A##B` => `AB` (simplecpp.cpp:2264).
    #[allow(clippy::too_many_arguments)]
    fn expand_hash_hash(
        &self,
        cx: &mut Ctx,
        output: &mut TL,
        loc: Loc,
        tok: Id,
        macros: &MacroMap,
        expanded: &Set,
        params: &[Id],
        expand_result: bool,
    ) -> Result<Option<Id>, Fail> {
        let Some(a) = output.b else { return Err(macro_err()) };
        let n = cx.t[tok].next;
        if !cx.same(Some(tok), n) || !cx.same(Some(tok), cx.nx(n)) {
            return Err(macro_err());
        }
        let sa = cx.sv(a);
        let can_eq = cx.one_of(Some(a), b"+-*/%&|^") || sa == b"<<" || sa == b">>";
        let can_str = is_quoted(&sa, b'"') || is_quoted(&sa, b'\'');
        let unexpected_a = !cx.t[a].name && !cx.t[a].number && !sa.is_empty() && !can_eq && !can_str;
        let b = cx.nx(n).unwrap();
        let (bname, bnum, bop) = (cx.t[b].name, cx.t[b].number, cx.t[b].op);
        if !bname && !bnum && bop != 0 && !cx.one_of(Some(b), b"#=") {
            return Err(macro_err());
        }
        if (can_eq && bop != b'=') || (!can_eq && bop == b'=') || (can_str && (bnum || !bname)) {
            return Err(macro_err());
        }
        let mut tb = TL::default();
        let mut next_tok = cx.t[b].next;
        let relocate = |cx: &mut Ctx, tb: &TL| {
            for id in cx.ids(tb) {
                cx.t[id].loc = loc;
            }
        };
        if can_str {
            if !self.expand_arg_simple(cx, &mut tb, b, params) {
                let c = cx.copy(b);
                cx.push(&mut tb, c);
            }
            relocate(cx, &tb);
            cx.take(output, &mut tb);
            return Ok(next_tok);
        }
        let varargs = self.variadic && self.args.last().is_some_and(|l| l[..] == *cx.s(b));
        let str_ab: Vec<u8>;
        if self.expand_arg_simple(cx, &mut tb, b, params) {
            if tb.is_empty() {
                str_ab = sa.clone();
            } else if varargs && cx.t[a].op == b',' {
                str_ab = b",".to_vec();
            } else if varargs && unexpected_a {
                return Err(macro_err());
            } else {
                let mut s = sa.clone();
                s.extend_from_slice(cx.s(tb.f.unwrap()));
                str_ab = s;
                let f = tb.f;
                cx.del(&mut tb, f);
            }
        } else {
            if unexpected_a {
                return Err(macro_err());
            }
            let mut s = sa.clone();
            s.extend_from_slice(cx.s(b));
            str_ab = s;
        }
        if cx.is(cx.t[a].prev, b"\\")
            && ((str_ab.first() == Some(&b'u') && str_ab.len() == 5)
                || (str_ab.first() == Some(&b'U') && str_ab.len() == 9))
        {
            return Err(macro_err());
        }
        if varargs && tb.is_empty() && cx.is(cx.t[tok].prev, b",") {
            cx.del(output, Some(a));
        } else if str_ab != b"," && !macros.contains_key(&str_ab) {
            cx.setstr(a, str_ab);
            relocate(cx, &tb);
            cx.take(output, &mut tb);
        } else if cx.same(Some(b), next_tok)
            && cx.same(Some(b), cx.nx(next_tok))
            && cx.op(next_tok) == b'#'
            && cx.op(cx.nx(next_tok)) == b'#'
        {
            let mut o2 = TL::default();
            let id = cx.mk(str_ab, cx.loc(tok), false);
            cx.push(&mut o2, id);
            next_tok = self.expand_hash_hash(cx, &mut o2, loc, next_tok.unwrap(), macros, expanded, params, true)?;
            cx.del(output, Some(a));
            cx.take(output, &mut o2);
        } else {
            cx.del(output, Some(a));
            let mut tokens = TL::default();
            let id = cx.mk(str_ab.clone(), cx.loc(tok), false);
            cx.push(&mut tokens, id);
            let bn = cx.t[b].next;
            if tb.is_empty()
                && cx.same(Some(b), bn)
                && cx.op(bn) == b'('
                && let Some(m) = macros.get(&str_ab)
                && !expanded.contains(&str_ab)
                && m.function_like(cx)
                && let Some(t2) = self.append_tokens(cx, &mut tokens, loc, bn, macros, expanded, params)?
            {
                next_tok = cx.t[t2].next;
            }
            if expand_result {
                self.expand_token(cx, output, loc, id, macros, expanded, params)?;
            } else {
                cx.take(output, &mut tokens);
            }
            relocate(cx, &tb);
            cx.take(output, &mut tb);
        }
        Ok(next_tok)
    }
}

/// `isStringLiteral` / `isCharLiteral` (simplecpp.cpp:70).
fn is_quoted(s: &[u8], q: u8) -> bool {
    s.len() > 1 && s[0] == q && s[s.len() - 1] == q
}

/// `gotoNextLine` (simplecpp.cpp:2997).
fn goto_next_line(cx: &Ctx, tok: Id) -> Option<Id> {
    let l = cx.loc(tok);
    let mut t = Some(tok);
    while let Some(x) = t
        && cx.t[x].loc.line == l.line
        && cx.t[x].loc.file == l.file
    {
        t = cx.t[x].next;
    }
    t
}

/// `preprocessToken` (simplecpp.cpp:3268). False on a macro error.
fn preprocess_token(cx: &mut Ctx, output: &mut TL, tok1: &mut Option<Id>, macros: &MacroMap) -> bool {
    let Some(tok) = *tok1 else { return true };
    if cx.charge(false).is_err() {
        return false;
    }
    if cx.t[tok].name
        && let Some(m) = macros.get(cx.s(tok))
    {
        let mut value = TL::default();
        match m.expand_call(cx, &mut value, tok, macros) {
            Ok(n) => *tok1 = n,
            Err(_) => return false,
        }
        cx.take(output, &mut value);
    } else {
        if !cx.t[tok].comment {
            let c = cx.copy(tok);
            cx.push(output, c);
        }
        *tok1 = cx.t[tok].next;
    }
    true
}

/// The `DUI` fields the glue sets (preprocessor.cpp:485-516).
pub(crate) struct Dui<'a> {
    pub defines: Vec<Vec<u8>>,
    pub std: &'a str,
    pub headers: Headers<'a>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IfState {
    True,
    ElseIsTrue,
    AlwaysFalse,
}

/// `simplecpp::preprocess` (simplecpp.cpp:3322). `Err` is an exception that
/// escapes upstream's `preprocess` (the glue then returns NULL). Every error
/// upstream catches leaves `output` cleared and returns `Ok`.
pub(crate) fn preprocess(cx: &mut Ctx, output: &mut TL, raw: TL, dui: &Dui) -> Result<(), Fail> {
    let p = 8; // sizeof(void *)
    let sizes: BTreeMap<&[u8], usize> = [
        (&b"char"[..], 1),
        (b"short", 2),
        (b"short int", 2),
        (b"int", 4),
        (b"long", 8),
        (b"long int", 8),
        (b"long long", 8),
        (b"float", 4),
        (b"double", 8),
        (b"long double", 16),
        (b"char *", p),
        (b"short *", p),
        (b"short int *", p),
        (b"int *", p),
        (b"long *", p),
        (b"long int *", p),
        (b"long long *", p),
        (b"float *", p),
        (b"double *", p),
        (b"long double *", p),
    ]
    .into_iter()
    .collect();

    let mut uid = 0u32;
    let mut fresh = || {
        uid += 1;
        uid
    };
    let is_gnu = dui.std.starts_with("gnu");
    let mut macros = MacroMap::new();
    let mut strict_ansi = false;
    for def in &dui.defines {
        let eq = def.iter().position(|&c| c == b'=');
        let par = def.iter().position(|&c| c == b'(');
        let cut = match (eq, par) {
            (Some(a), Some(b)) => a.min(b),
            (a, b) => a.or(b).unwrap_or(def.len()),
        };
        if &def[..cut] == b"__STRICT_ANSI__" {
            strict_ansi = true;
        }
        let lhs = &def[..eq.unwrap_or(def.len())];
        let rhs: &[u8] = match eq {
            None => b"1",
            Some(e) => &def[e + 1..],
        };
        match Macro::from_dui(cx, lhs, rhs) {
            Ok(mut m) => {
                let name = m.name(cx).to_vec();
                // `std::map::insert` keeps an existing entry.
                macros.entry(name).or_insert_with(|| {
                    m.uid = fresh();
                    m
                });
            }
            Err(Fail::Runtime(_)) => {
                *output = TL::default();
                return Ok(());
            }
            Err(e) => return Err(e),
        }
    }
    let mut builtin = |cx: &mut Ctx, macros: &mut MacroMap, name: &[u8], value: &[u8]| -> Result<(), Fail> {
        if !macros.contains_key(name) {
            let mut m = Macro::from_dui(cx, name, value)?;
            m.uid = fresh();
            macros.insert(name.to_vec(), m);
        }
        Ok(())
    };
    if !is_gnu && !strict_ansi {
        builtin(cx, &mut macros, b"__STRICT_ANSI__", b"1")?;
    }
    builtin(cx, &mut macros, b"__FILE__", b"__FILE__")?;
    builtin(cx, &mut macros, b"__LINE__", b"__LINE__")?;
    builtin(cx, &mut macros, b"__COUNTER__", b"__COUNTER__")?;
    // Fixed instead of the local time, for determinism (PORTING.md).
    builtin(cx, &mut macros, b"__DATE__", b"\"Jan 01 1970\"")?;
    builtin(cx, &mut macros, b"__TIME__", b"\"00:00:00\"")?;
    match dui.std {
        "c11" => builtin(cx, &mut macros, b"__STDC_VERSION__", b"201112L")?,
        "c++17" => builtin(cx, &mut macros, b"__cplusplus", b"201703L")?,
        _ => {}
    }
    drop(builtin);

    let hdrs = &dui.headers;
    let mut cache = Cache::default();
    let mut ifstates = vec![IfState::True];
    let mut stack: Vec<Option<Id>> = vec![raw.f];
    let mut pragma_once: BTreeSet<Vec<u8>> = BTreeSet::new();
    let mut rawtok: Option<Id> = None;
    let fail = |output: &mut TL| {
        *output = TL::default();
        Ok(())
    };

    loop {
        let Some(rt) = rawtok else {
            match stack.pop() {
                Some(t) => {
                    rawtok = t;
                    continue;
                }
                None => break,
            }
        };
        let top = *ifstates.last().unwrap();
        if cx.t[rt].op == b'#' && !cx.same(cx.prev_skip_comments(rt), Some(rt)) {
            let n = cx.t[rt].next;
            if !cx.same(Some(rt), n) {
                rawtok = n;
                continue;
            }
            let rt = n.unwrap();
            if !cx.t[rt].name {
                rawtok = goto_next_line(cx, rt);
                continue;
            }
            let d = cx.sv(rt);
            let d = &d[..];
            if ifstates.len() <= 1 && matches!(d, b"elif" | b"else" | b"endif") {
                return fail(output);
            }
            if top == IfState::True && d == b"error" {
                return fail(output);
            }
            if d == b"define" {
                if top == IfState::True {
                    match Macro::from_directive(cx, cx.t[rt].prev) {
                        Ok(mut m) => {
                            let name = m.name(cx).to_vec();
                            m.uid = match macros.get(&name) {
                                Some(old) => old.uid,
                                None => fresh(),
                            };
                            macros.insert(name, m);
                        }
                        Err(_) => return fail(output),
                    }
                }
            } else if top == IfState::True && d == b"include" {
                let mut inc1 = TL::default();
                let mut it = cx.t[rt].next;
                while cx.same(Some(rt), it) {
                    let x = it.unwrap();
                    if !cx.t[x].comment {
                        let c = cx.copy(x);
                        cx.push(&mut inc1, c);
                    }
                    it = cx.t[x].next;
                }
                let mut inc2 = TL::default();
                if cx.name(inc1.f) {
                    let mut it = inc1.f;
                    if !preprocess_token(cx, &mut inc2, &mut it, &macros) {
                        return fail(output);
                    }
                } else {
                    cx.take(&mut inc2, &mut inc1);
                }
                if let Some(f1) = inc1.f
                    && !inc2.is_empty()
                    && cx.op(inc2.f) == b'<'
                    && cx.op(inc2.b) == b'>'
                {
                    let hdr: Vec<u8> = cx.ids(&inc2).iter().flat_map(|&i| cx.s(i).to_vec()).collect();
                    inc2 = TL::default();
                    let id = cx.mk(hdr, cx.loc(f1), false);
                    cx.t[id].op = b'<';
                    cx.push(&mut inc2, id);
                }
                let Some(inctok) = inc2.f.filter(|&i| cx.s(i).len() > 2) else {
                    return fail(output);
                };
                let system = cx.s(inctok)[0] == b'<';
                let header = inner(cx.s(inctok));
                let src = cx.file(cx.loc(rt));
                if let Some(fd) = cache.get(cx, hdrs, &src, &header, system)
                    && stack.len() < 400
                    && !pragma_once.contains(&cache.data[fd].0)
                {
                    stack.push(goto_next_line(cx, rt));
                    rawtok = cache.data[fd].1.f;
                    continue;
                }
            } else if matches!(d, b"if" | b"ifdef" | b"ifndef" | b"elif") {
                let n = cx.t[rt].next;
                if !cx.same(Some(rt), n) {
                    return fail(output);
                }
                let n = n.unwrap();
                let cond = if top == IfState::AlwaysFalse || (top == IfState::ElseIsTrue && d != b"elif") {
                    false
                } else if d == b"ifdef" || d == b"ifndef" {
                    let s = cx.s(n);
                    let def = macros.contains_key(s) || (hdrs.has_include && s == b"__has_include");
                    def == (d == b"ifdef")
                } else {
                    let mut expr = TL::default();
                    if !build_if_expr(cx, &mut expr, rt, &macros, hdrs) {
                        return fail(output);
                    }
                    match cx.evaluate(&mut expr, hdrs, &sizes) {
                        Ok(v) => v != 0,
                        Err(Fail::Runtime(_)) => return fail(output),
                        Err(e) => return Err(e),
                    }
                };
                if d != b"elif" {
                    ifstates.push(if top != IfState::True {
                        IfState::AlwaysFalse
                    } else if cond {
                        IfState::True
                    } else {
                        IfState::ElseIsTrue
                    });
                } else {
                    let t = ifstates.last_mut().unwrap();
                    if *t == IfState::True {
                        *t = IfState::AlwaysFalse;
                    } else if *t == IfState::ElseIsTrue && cond {
                        *t = IfState::True;
                    }
                }
            } else if d == b"else" {
                let t = ifstates.last_mut().unwrap();
                *t = if *t == IfState::ElseIsTrue {
                    IfState::True
                } else {
                    IfState::AlwaysFalse
                };
            } else if d == b"endif" {
                ifstates.pop();
            } else if d == b"undef" {
                if top == IfState::True {
                    let mut t = cx.t[rt].next;
                    while cx.same(Some(rt), t) && cx.t[t.unwrap()].comment {
                        t = cx.nx(t);
                    }
                    if cx.same(Some(rt), t) {
                        let s = cx.sv(t.unwrap());
                        macros.remove(&s);
                    }
                }
            } else if top == IfState::True && d == b"pragma" {
                let n = cx.t[rt].next;
                if cx.is(n, b"once") && cx.same(Some(rt), n) {
                    pragma_once.insert(cx.file(cx.loc(rt)));
                }
            }
            // Upstream jumps via `nextcond` when the state is not True; the
            // line-by-line walk below reaches the same token (PORTING.md).
            rawtok = goto_next_line(cx, rt);
            continue;
        }

        if top != IfState::True {
            rawtok = goto_next_line(cx, rt);
            continue;
        }

        let (mut hash, mut hashhash) = (false, false);
        let n = cx.t[rt].next;
        if cx.t[rt].op == b'#' && cx.same(Some(rt), n) {
            if cx.op(n) != b'#' {
                hash = true;
                rawtok = n;
            } else if cx.same(Some(rt), cx.nx(n)) {
                hashhash = true;
                rawtok = cx.nx(n);
            }
        }
        let loc = cx.loc(rawtok.unwrap());
        let mut tokens = TL::default();
        if !preprocess_token(cx, &mut tokens, &mut rawtok, &macros) {
            return fail(output);
        }
        if hash || hashhash {
            let s: Vec<u8> = cx.ids(&tokens).iter().flat_map(|&i| cx.s(i).to_vec()).collect();
            if hash {
                let mut q = vec![b'"'];
                q.extend(s);
                q.push(b'"');
                let id = cx.mk(q, loc, false);
                cx.push(output, id);
            } else if let Some(b) = output.b {
                let mut v = cx.sv(b);
                v.extend(s);
                cx.setstr(b, v);
            } else {
                let id = cx.mk(s, loc, false);
                cx.push(output, id);
            }
        } else {
            cx.take(output, &mut tokens);
        }
    }
    Ok(())
}

/// The token walk that builds an `#if`/`#elif` expression
/// (simplecpp.cpp:3626-3712). False when upstream clears the output.
fn build_if_expr(cx: &mut Ctx, expr: &mut TL, rt: Id, macros: &MacroMap, hdrs: &Headers) -> bool {
    let rl = cx.loc(rt);
    let mut tok = cx.t[rt].next;
    while let Some(t) = tok
        && cx.t[t].loc.sameline(&rl)
    {
        if !cx.t[t].name {
            let c = cx.copy(t);
            cx.push(expr, c);
            tok = cx.t[t].next;
            continue;
        }
        if cx.s(t) == b"defined" {
            let mut x = cx.t[t].next;
            let par = cx.op(x) == b'(';
            if par {
                x = cx.nx(x);
            }
            if let Some(y) = x {
                let s = cx.s(y);
                let v = macros.contains_key(s) || (hdrs.has_include && s == b"__has_include");
                let id = cx.mk(if v { b"1".to_vec() } else { b"0".to_vec() }, cx.loc(y), false);
                cx.push(expr, id);
            }
            if par {
                x = cx.nx(x);
            }
            if x.is_none() || !cx.same(Some(rt), x) || (par && cx.op(x) != b')') {
                return false;
            }
            tok = cx.nx(x);
            continue;
        }
        if hdrs.has_include && cx.s(t) == b"__has_include" {
            let mut x = cx.t[t].next;
            let par = cx.op(x) == b'(';
            if par {
                x = cx.nx(x);
            }
            let mut closing = false;
            if let Some(y) = x {
                let src = cx.file(rl);
                let system = cx.t[y].op == b'<';
                let mut header = Vec::new();
                if system {
                    x = cx.t[y].next;
                    while let Some(z) = x
                        && cx.t[z].op != b'>'
                    {
                        header.extend_from_slice(cx.s(z));
                        x = cx.t[z].next;
                    }
                    closing = x.is_some();
                } else {
                    header = inner(cx.s(y));
                    closing = true;
                }
                if let Some(z) = x {
                    let found = hdrs.open_header(&src, &header, system).is_some();
                    let id = cx.mk(if found { b"1".to_vec() } else { b"0".to_vec() }, cx.loc(z), false);
                    cx.push(expr, id);
                }
            }
            if par {
                x = cx.nx(x);
            }
            if x.is_none() || !cx.same(Some(rt), x) || (par && cx.op(x) != b')') || !closing {
                return false;
            }
            tok = cx.nx(x);
            continue;
        }
        let mut tmp = Some(t);
        if !preprocess_token(cx, expr, &mut tmp, macros) {
            return false;
        }
        if tmp.is_none() {
            break;
        }
        tok = tmp;
    }
    true
}
