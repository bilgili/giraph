#!/usr/bin/env python3
"""Generate `src/rows.rs` from the pinned upstream sources (design D4, task 4.2).

Usage: python3 -I tools/gen_rows.py <codebase-memory-mcp checkout> > src/rows.rs

Reads, as text only (nothing from upstream runs):
  internal/cbm/cbm.h          the CBMLanguage enum (row names)
  internal/cbm/lang_specs.c   the node-type arrays, embedded-language arrays, and the spec table
  src/discover/language.c     EXT_TABLE and FILENAME_TABLE (extensions)
Every row is a `pub const` with `grammar: None`. A linked language module
(`src/lang/<name>.rs`) builds its row from the const with struct update syntax
and adds the grammar and hooks; `ALL_ROWS` lists the data rows.
"""
import re
import sys

PIN = "d4980ad7570b"


def strip_comments(s):
    out, i, n = [], 0, len(s)
    while i < n:
        c = s[i]
        if c == '"':
            j = i + 1
            while s[j] != '"':
                j += 2 if s[j] == "\\" else 1
            out.append(s[i : j + 1])
            i = j + 1
        elif s.startswith("/*", i):
            i = s.index("*/", i) + 2
            out.append(" ")
        elif s.startswith("//", i):
            while i < n and s[i] != "\n":
                i += 1
        else:
            out.append(c)
            i += 1
    return "".join(out)


def match_brace(s, i):
    """Index just past the brace block that opens at s[i] == '{'."""
    depth, n = 0, len(s)
    while i < n:
        c = s[i]
        if c == '"':
            i += 1
            while s[i] != '"':
                i += 2 if s[i] == "\\" else 1
        elif c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    raise ValueError("unbalanced braces")


def split_top(body):
    fields, depth, cur, i = [], 0, [], 0
    while i < len(body):
        c = body[i]
        if c == '"':
            j = i + 1
            while body[j] != '"':
                j += 2 if body[j] == "\\" else 1
            cur.append(body[i : j + 1])
            i = j + 1
            continue
        if c in "{(":
            depth += 1
        elif c in "})":
            depth -= 1
        if c == "," and depth == 0:
            fields.append("".join(cur).strip())
            cur = []
        else:
            cur.append(c)
        i += 1
    tail = "".join(cur).strip()
    if tail:
        fields.append(tail)
    return fields


def strings(text):
    return re.findall(r'"((?:[^"\\]|\\.)*)"', text)


def rs(items):
    return "&[" + ", ".join('"%s"' % x for x in items) + "]"


def main(root):
    cbm_h = strip_comments(open(root + "/internal/cbm/cbm.h").read())
    enum_body = re.search(r"typedef enum \{(.*?CBM_LANG_COUNT.*?)\} CBMLanguage;", cbm_h, re.S).group(1)
    langs = [m for m in re.findall(r"CBM_LANG_(\w+)", enum_body) if m != "COUNT"]
    slug = {l: l.lower() for l in langs}

    spec_c = strip_comments(open(root + "/internal/cbm/lang_specs.c").read())
    arrays = {
        m.group(1): strings(m.group(2))
        for m in re.finditer(r"static const char \*(\w+)\[\]\s*=\s*\{(.*?)\};", spec_c, re.S)
    }
    arrays["empty_types"] = arrays.get("empty_types", [])
    embedded = {}
    for m in re.finditer(r"static const CBMEmbeddedLangSpec (\w+)\[\]\s*=\s*\{(.*?)\n\};", spec_c, re.S):
        embedded[m.group(1)] = [
            (a, b, c)
            for a, b, c in re.findall(r'\{"([^"]+)",\s*"([^"]+)",\s*CBM_LANG_(\w+)\}', m.group(2))
        ]

    start = spec_c.index("static const CBMLangSpec lang_specs[CBM_LANG_COUNT] = {")
    table_open = spec_c.index("{", start + len("static const CBMLangSpec lang_specs[CBM_LANG_COUNT] ="))
    table_end = match_brace(spec_c, table_open)
    table = spec_c[table_open + 1 : table_end - 1]
    rows, pos = {}, 0
    for m in re.finditer(r"\[CBM_LANG_(\w+)\]\s*=\s*\{", table):
        if m.start() < pos:
            continue
        open_i = m.end() - 1
        end_i = match_brace(table, open_i)
        pos = end_i
        rows[m.group(1)] = split_top(table[open_i + 1 : end_i - 1])

    def array(field):
        field = field.strip()
        if field == "NULL":
            return []
        if field.startswith("(const char *[])"):
            return strings(field)
        if field in arrays:
            return arrays[field]
        raise ValueError("unknown array " + field)

    lang_c = strip_comments(open(root + "/src/discover/language.c").read())
    exts = {}
    for table_name, strip_dot in (("EXT_TABLE", True), ("FILENAME_TABLE", False)):
        t = re.search(r"static const \w+ %s\[\]\s*=\s*\{(.*?)\n\};" % table_name, lang_c, re.S).group(1)
        for key, lang in re.findall(r'\{"([^"]+)",\s*CBM_LANG_(\w+)\}', t):
            if strip_dot and key.startswith("."):
                key = key[1:]
            exts.setdefault(lang, [])
            if key not in exts[lang]:
                exts[lang].append(key)
    seen = {}
    for lang, keys in exts.items():
        for k in keys:
            assert k not in seen, "extension %s claimed by %s and %s" % (k, seen[k], lang)
            seen[k] = lang

    out = []
    w = out.append
    w("//! Every upstream `LangSpec` row as data (design D4, task 4.2).\n//!")
    w("//! Generated by `tools/gen_rows.py` from upstream `internal/cbm/lang_specs.c`")
    w("//! and `src/discover/language.c` @ %s (MIT). Do not edit by hand." % PIN)
    w("//!")
    w("//! Every row is data: `grammar: None`, no hooks. A linked language module")
    w("//! (`src/lang/<name>.rs`) builds its row from the const here with struct")
    w("//! update syntax and adds the grammar and the hooks.")
    w("//! Upstream has no row for: %s." % ", ".join(l for l in langs if l not in rows))
    w("")
    w("use crate::spec::{EmbeddedLangSpec, LangSpec, NO_HOOKS};")
    w("")
    for lang in langs:
        if lang not in rows:
            continue
        f = rows[lang]
        assert len(f) == 18, (lang, len(f))
        assert f[0].strip() == "CBM_LANG_" + lang, (lang, f[0])
        ident = lang
        emb = []
        if f[17].strip() != "NULL":
            emb = [
                '    EmbeddedLangSpec { script_node_type: "%s", content_node_type: "%s", language: "%s" },'
                % (a, b, slug[c])
                for a, b, c in embedded[f[17].strip()]
            ]
        throws = strings(f[12])
        w("pub const %s: LangSpec = LangSpec {" % ident)
        w('    name: "%s",' % slug[lang])
        w("    extensions: %s," % rs(exts.get(lang, [])))
        w("    grammar: None,")
        for fname, idx in (
            ("function_node_types", 1),
            ("class_node_types", 2),
            ("field_node_types", 3),
            ("module_node_types", 4),
            ("call_node_types", 5),
            ("import_node_types", 6),
            ("import_from_types", 7),
            ("branching_node_types", 8),
            ("variable_node_types", 9),
            ("assignment_node_types", 10),
            ("throw_node_types", 11),
        ):
            w("    %s: %s," % (fname, rs(array(f[idx]))))
        w("    throws_clause_field: %s," % ('Some("%s")' % throws[0] if throws else "None"))
        w("    decorator_node_types: %s," % rs(array(f[13])))
        if emb:
            w("    embedded: &[")
            out.extend(emb)
            w("    ],")
        else:
            w("    embedded: &[],")
        w("    hooks: &NO_HOOKS,")
        w("    resolver: None,")
        w("    version: 1,")
        w("};")
        w("")
    w("/// Every row, in upstream enum order.")
    w("pub static ALL_ROWS: &[&LangSpec] = &[")
    for lang in langs:
        if lang in rows:
            w("    &%s," % lang)
    w("];")
    sys.stdout.write("\n".join(out) + "\n")
    sys.stderr.write("rows: %d, enum: %d, extension keys: %d\n" % (len(rows), len(langs), len(seen)))


main(sys.argv[1])
