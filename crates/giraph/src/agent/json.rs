//! The JSON editor (add-agent-install D5): pure functions on text. The whole
//! file parses with `serde_json` first. A small scanner then finds the byte
//! span of each member and item on the edit path, so every other byte stays.

use serde_json::Value;

struct Member {
    key: String,
    start: usize,
    node: Node,
}

enum Body {
    Obj(Vec<Member>),
    Arr(Vec<Node>),
    Other,
}

struct Node {
    start: usize,
    end: usize,
    body: Body,
}

/// The result of a removal.
#[derive(Debug, PartialEq, Eq)]
pub enum Out {
    /// The new text (the old text when nothing matched).
    Text(String),
    /// The file is now empty: delete it.
    Delete,
}

fn ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// The end of the string that starts at `i`.
fn string_end(b: &[u8], mut i: usize) -> usize {
    i += 1;
    while b[i] != b'"' {
        i += if b[i] == b'\\' { 2 } else { 1 };
    }
    i + 1
}

/// Scans the value at `i` of a text that `serde_json` accepted.
fn scan(text: &str, i: usize) -> Node {
    let b = text.as_bytes();
    let comma = |j: usize| {
        let j = ws(b, j);
        if b[j] == b',' { ws(b, j + 1) } else { j }
    };
    match b[i] {
        b'{' => {
            let (mut members, mut j) = (Vec::new(), ws(b, i + 1));
            while b[j] != b'}' {
                let ke = string_end(b, j);
                let key = serde_json::from_str(&text[j..ke]).unwrap_or_default();
                let colon = ws(b, ke);
                let node = scan(text, ws(b, colon + 1));
                let next = comma(node.end);
                members.push(Member { key, start: j, node });
                j = next;
            }
            Node {
                start: i,
                end: j + 1,
                body: Body::Obj(members),
            }
        }
        b'[' => {
            let (mut items, mut j) = (Vec::new(), ws(b, i + 1));
            while b[j] != b']' {
                let n = scan(text, j);
                j = comma(n.end);
                items.push(n);
            }
            Node {
                start: i,
                end: j + 1,
                body: Body::Arr(items),
            }
        }
        b'"' => Node {
            start: i,
            end: string_end(b, i),
            body: Body::Other,
        },
        _ => {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b',' | b'}' | b']') && !b[j].is_ascii_whitespace() {
                j += 1;
            }
            Node {
                start: i,
                end: j,
                body: Body::Other,
            }
        }
    }
}

fn parse(text: &str) -> Result<Node, String> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(_)) => Ok(scan(text, ws(text.as_bytes(), 0))),
        Ok(_) => Err("the top value is not an object".into()),
        Err(e) => Err(format!("does not parse as JSON: {e}")),
    }
}

fn members(n: &Node) -> &[Member] {
    match &n.body {
        Body::Obj(m) => m,
        _ => &[],
    }
}

/// `chain[i]` is the node at `path[..i]`; the chain ends at the first absent key.
fn walk<'a>(root: &'a Node, path: &[&str]) -> Result<Vec<&'a Node>, String> {
    let mut chain = vec![root];
    for key in path {
        let cur = chain[chain.len() - 1];
        if !matches!(cur.body, Body::Obj(_)) {
            return Err(format!("the value before `{key}` is not an object"));
        }
        let mut hit = members(cur).iter().filter(|m| m.key == *key);
        let Some(m) = hit.next() else { break };
        if hit.next().is_some() {
            return Err(format!("the key `{key}` occurs twice"));
        }
        chain.push(&m.node);
    }
    Ok(chain)
}

fn line_indent(text: &str, pos: usize) -> &str {
    let s = text[..pos].rfind('\n').map_or(0, |i| i + 1);
    let t = &text[s..];
    &t[..t.len() - t.trim_start_matches([' ', '\t']).len()]
}

fn key(k: &str) -> String {
    Value::String(k.to_owned()).to_string()
}

/// `"k1": {"k2": value}` for the path `[k1, k2]`.
fn nested(path: &[&str], value: &str) -> String {
    match path {
        [k] => format!("{}: {value}", key(k)),
        [k, rest @ ..] => format!("{}: {{{}}}", key(k), nested(rest, value)),
        [] => value.to_owned(),
    }
}

/// A new file: a fixed two-space layout and a final line break.
fn new_file(path: &[&str], value: &str) -> String {
    format!("{{\n  {}\n}}\n", nested(path, value))
}

/// Inserts a member into the object `obj`.
fn insert_member(text: &str, obj: &Node, member: &str) -> String {
    let ms = members(obj);
    let base = line_indent(text, obj.start);
    let Some(last) = ms.last() else {
        let inner = &text[obj.start + 1..obj.end - 1];
        let new = if inner.contains('\n') {
            format!("{{\n{base}  {member}\n{base}}}")
        } else {
            format!("{{{member}}}")
        };
        return format!("{}{new}{}", &text[..obj.start], &text[obj.end..]);
    };
    let sep = if text[obj.start..ms[0].start].contains('\n') {
        let own = &text[text[..last.start].rfind('\n').map_or(0, |i| i + 1)..last.start];
        let indent = if own.trim().is_empty() {
            own.to_owned()
        } else {
            format!("{base}  ")
        };
        format!(",\n{indent}")
    } else {
        ", ".to_owned()
    };
    let at = last.node.end;
    format!("{}{sep}{member}{}", &text[..at], &text[at..])
}

/// Adds the member at `path` with the raw JSON `value`, and creates the missing
/// objects. `None`: the member is present, and stays as it is.
pub fn set_member(text: &str, path: &[&str], value: &str) -> Result<Option<String>, String> {
    if text.is_empty() {
        return Ok(Some(new_file(path, value)));
    }
    let root = parse(text)?;
    let chain = walk(&root, path)?;
    let depth = chain.len() - 1;
    if depth == path.len() {
        return Ok(None);
    }
    Ok(Some(insert_member(text, chain[depth], &nested(&path[depth..], value))))
}

/// True when the member at `path` is present.
pub fn has_member(text: &str, path: &[&str]) -> Result<bool, String> {
    if text.is_empty() {
        return Ok(false);
    }
    let root = parse(text)?;
    Ok(walk(&root, path)?.len() == path.len() + 1)
}

fn cut(text: &str, (a, b): (usize, usize)) -> String {
    format!("{}{}", &text[..a], &text[b..])
}

/// The span to delete for the element `idx` of a list of `(start, end)` spans.
fn span(spans: &[(usize, usize)], idx: usize) -> (usize, usize) {
    if idx + 1 < spans.len() {
        (spans[idx].0, spans[idx + 1].0)
    } else {
        (spans[idx - 1].1, spans[idx].1)
    }
}

/// Deletes the member at `path`, and each object on the path that this leaves empty.
pub fn remove_member(text: &str, path: &[&str]) -> Result<Out, String> {
    if text.is_empty() {
        return Ok(Out::Text(String::new()));
    }
    let root = parse(text)?;
    let chain = walk(&root, path)?;
    if chain.len() != path.len() + 1 {
        return Ok(Out::Text(text.to_owned()));
    }
    let mut p = path.len();
    while p > 1 && members(chain[p - 1]).len() == 1 {
        p -= 1;
    }
    let ms = members(chain[p - 1]);
    if p == 1 && ms.len() == 1 {
        return Ok(Out::Delete);
    }
    let idx = ms.iter().position(|m| m.key == path[p - 1]).unwrap_or(0);
    let spans: Vec<_> = ms.iter().map(|m| (m.start, m.node.end)).collect();
    Ok(Out::Text(cut(text, span(&spans, idx))))
}

fn items_of<'a>(root: &'a Node, path: &[&str]) -> Result<Option<&'a [Node]>, String> {
    let chain = walk(root, path)?;
    if chain.len() != path.len() + 1 {
        return Ok(None);
    }
    match &chain[path.len()].body {
        Body::Arr(a) => Ok(Some(a)),
        _ => Err("the value is not an array".into()),
    }
}

fn is_ours(text: &str, n: &Node, ours: &dyn Fn(&Value) -> bool) -> bool {
    serde_json::from_str::<Value>(&text[n.start..n.end]).is_ok_and(|v| ours(&v))
}

/// Appends `item` (raw JSON) to the array at `path`, and creates the missing
/// array and objects. `None`: an item for which `ours` is true is present.
pub fn push_item(
    text: &str,
    path: &[&str],
    item: &str,
    ours: &dyn Fn(&Value) -> bool,
) -> Result<Option<String>, String> {
    let created = || set_member(text, path, &format!("[{item}]"));
    if text.is_empty() {
        return created();
    }
    let root = parse(text)?;
    let Some(items) = items_of(&root, path)? else {
        return created();
    };
    if items.iter().any(|n| is_ours(text, n, ours)) {
        return Ok(None);
    }
    let arr = walk(&root, path)?[path.len()];
    let Some(last) = items.last() else {
        return Ok(Some(format!("{}[{item}]{}", &text[..arr.start], &text[arr.end..])));
    };
    let sep = if text[arr.start..items[0].start].contains('\n') {
        let own = &text[text[..last.start].rfind('\n').map_or(0, |i| i + 1)..last.start];
        let indent = if own.trim().is_empty() {
            own.to_owned()
        } else {
            format!("{}  ", line_indent(text, arr.start))
        };
        format!(",\n{indent}")
    } else {
        ", ".to_owned()
    };
    Ok(Some(format!("{}{sep}{item}{}", &text[..last.end], &text[last.end..])))
}

/// Deletes each item of the array at `path` for which `ours` is true, and each
/// container that this leaves empty.
pub fn remove_item(text: &str, path: &[&str], ours: &dyn Fn(&Value) -> bool) -> Result<Out, String> {
    let mut cur = text.to_owned();
    loop {
        if cur.is_empty() {
            return Ok(Out::Text(cur));
        }
        let root = parse(&cur)?;
        let Some(items) = items_of(&root, path)? else {
            return Ok(Out::Text(cur));
        };
        let Some(idx) = items.iter().position(|n| is_ours(&cur, n, ours)) else {
            return Ok(Out::Text(cur));
        };
        if items.len() == 1 {
            match remove_member(&cur, path)? {
                Out::Delete => return Ok(Out::Delete),
                Out::Text(t) => cur = t,
            }
        } else {
            let spans: Vec<_> = items.iter().map(|n| (n.start, n.end)).collect();
            cur = cut(&cur, span(&spans, idx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const V: &str = r#"{"command": "giraph", "args": ["mcp"]}"#;
    const P: &[&str] = &["mcpServers", "giraph"];

    fn set(t: &str) -> String {
        set_member(t, P, V).unwrap().unwrap()
    }
    fn del(t: &str) -> Out {
        remove_member(t, P).unwrap()
    }

    #[test]
    fn missing_file_gets_the_fixed_layout() {
        let s = set("");
        assert_eq!(s, format!("{{\n  \"mcpServers\": {{\"giraph\": {V}}}\n}}\n"));
        assert_eq!(del(&s), Out::Delete);
    }

    #[test]
    fn other_members_stay_byte_identical() {
        for t in [
            "{}",
            r#"{"a": 1}"#,
            "{\n  \"a\": 1,\n  \"b\": [1, 2]\n}\n",
            "{\n    \"mcpServers\": {\n        \"x\": {\"command\": \"x\"}\n    },\n    \"k\": \"v\"\n}",
            "{ \"mcpServers\": { \"x\": 1 } }",
        ] {
            let s = set(t);
            serde_json::from_str::<Value>(&s).unwrap_or_else(|e| panic!("{s}: {e}"));
            assert_eq!(
                serde_json::from_str::<Value>(&s).unwrap()["mcpServers"]["giraph"]["command"],
                "giraph"
            );
            if t != "{}" {
                assert_eq!(del(&s), Out::Text(t.to_owned()), "{t}");
            }
        }
        assert_eq!(del(&set("{}")), Out::Delete);
    }

    #[test]
    fn present_member_stays() {
        let t = r#"{"mcpServers": {"giraph": {"command": "/x/giraph", "args": ["mcp", "--store", "s"]}}}"#;
        assert_eq!(set_member(t, P, V).unwrap(), None);
        assert!(has_member(t, P).unwrap());
    }

    #[test]
    fn bad_input_is_refused() {
        assert!(set_member("{", P, V).is_err());
        assert!(set_member("[]", P, V).is_err());
        assert!(set_member(r#"{"mcpServers": {}, "mcpServers": {}}"#, P, V).is_err());
        assert!(set_member(r#"{"mcpServers": 3}"#, P, V).is_err());
    }

    #[test]
    fn removal_drops_empty_containers() {
        assert_eq!(
            del(r#"{"mcpServers": {"giraph": 1}, "a": 2}"#),
            Out::Text(r#"{"a": 2}"#.into())
        );
        assert_eq!(
            del(r#"{"mcpServers": {"giraph": 1, "b": 2}}"#),
            Out::Text(r#"{"mcpServers": {"b": 2}}"#.into())
        );
        assert_eq!(
            del(r#"{"mcpServers": {"b": 2}}"#),
            Out::Text(r#"{"mcpServers": {"b": 2}}"#.into())
        );
    }

    fn ours(v: &Value) -> bool {
        v["hooks"]
            .as_array()
            .is_some_and(|a| a.iter().any(|h| h["command"] == "giraph agent nudge"))
    }
    const ITEM: &str = r#"{"matcher": "Grep|Glob", "hooks": [{"type": "command", "command": "giraph agent nudge"}]}"#;
    const H: &[&str] = &["hooks", "PreToolUse"];

    #[test]
    fn nudge_item_round_trips_with_other_hooks() {
        for t in [
            "{}",
            r#"{"permissions": {"allow": []}}"#,
            "{\n  \"hooks\": {\n    \"PreToolUse\": [\n      {\"matcher\": \"Bash\", \"hooks\": []}\n    ],\n    \"Stop\": []\n  }\n}\n",
            "{\"hooks\": {\"PreToolUse\": []}}",
        ] {
            let s = push_item(t, H, ITEM, &ours).unwrap().unwrap();
            serde_json::from_str::<Value>(&s).unwrap();
            assert_eq!(push_item(&s, H, ITEM, &ours).unwrap(), None);
            match remove_item(&s, H, &ours).unwrap() {
                // A container that was empty before the install is dropped too (D5).
                Out::Delete => assert!(t == "{}" || t.ends_with("[]}}"), "{t}"),
                Out::Text(r) => assert_eq!(r, t),
            }
        }
        let s = push_item("", H, ITEM, &ours).unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&s).unwrap()["hooks"]["PreToolUse"][0]["matcher"],
            json!("Grep|Glob")
        );
        assert_eq!(remove_item(&s, H, &ours).unwrap(), Out::Delete);
    }
}
