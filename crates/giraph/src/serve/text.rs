//! The text format of `giraph q --format text` (add-cli-queries D5): one line
//! per hit of the four list tools. It reads the result shape only and holds
//! no tool rule; a new shape of these tools changes this file only.

use serde_json::Value;

/// The tools that have a text format.
const TOOLS: [&str; 4] = ["search_nodes", "callers", "callees", "impact"];

/// The lines of `result` for `tool`, or `None` when the tool has no text
/// format or the result has no list.
pub fn lines(tool: &str, result: &Value) -> Option<Vec<String>> {
    if !TOOLS.contains(&tool) {
        return None;
    }
    if let Some(groups) = result.get("groups").and_then(Value::as_array) {
        // Name-targeted hits of the `brief` shape follow the groups.
        let names = result.get("names").and_then(Value::as_array).into_iter().flatten();
        let names = names.map(|n| format!("\t{}", scalar(n)));
        return Some(groups.iter().flat_map(group_lines).chain(names).collect());
    }
    let items = result.get("items")?.as_array()?;
    Some(items.iter().map(item_line).collect())
}

/// `<file>:<line>\t<name>[\t<extra>]` for each hit of a `brief` group.
fn group_lines(g: &Value) -> Vec<String> {
    let file = g["file"].as_str().unwrap_or("");
    let hits = g["hits"].as_array().map_or(&[][..], Vec::as_slice);
    hits.iter()
        .map(|h| {
            let mut cols = vec![format!("{file}:{}", scalar(&h[1])), scalar(&h[0])];
            if h.get(2).is_some() {
                cols.push(scalar(&h[2]));
            }
            cols.join("\t")
        })
        .collect()
}

/// The tab-separated columns of one item: location, kind, name, depth or
/// count, id. A column with no value is left out.
fn item_line(item: &Value) -> String {
    let node = item.get("node").filter(|n| n.is_object()).unwrap_or(item);
    let mut cols = Vec::new();
    let file = node["file"].as_str().or_else(|| item["file"].as_str());
    if let Some(f) = file {
        cols.push(match node["span"][0].as_u64() {
            Some(l) => format!("{f}:{l}"),
            None => f.to_owned(),
        });
    }
    // An edge kind at the item level wins over the node kind.
    if let Some(k) = item["kind"].as_str().or_else(|| node["kind"].as_str()) {
        cols.push(k.to_owned());
    }
    let name = ["qn", "name"]
        .iter()
        .find_map(|k| node[*k].as_str())
        .or_else(|| item["to_name"].as_str());
    if let Some(n) = name {
        cols.push(n.to_owned());
    } else if node["id"].as_str().is_none() {
        // A hit with no node keeps an identifier.
        cols.extend(["from", "to"].iter().find_map(|k| item[*k].as_str()).map(str::to_owned));
    }
    for k in ["depth", "count"] {
        if let Some(v) = item.get(k).filter(|v| !v.is_null()) {
            cols.push(format!("{k}={}", scalar(v)));
        }
    }
    if let Some(id) = node["id"].as_str() {
        cols.push(id.to_owned());
    }
    cols.join("\t")
}

fn scalar(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn brief_groups() {
        let r = json!({"groups": [{"file": "a.py", "hits": [["f", 1], ["g", 2, "?"]]}], "truncated": false});
        assert_eq!(lines("callers", &r).unwrap(), ["a.py:1\tf", "a.py:2\tg\t?"]);
    }

    #[test]
    fn full_items_and_edge_hits() {
        let n = json!({"id": "ab", "kind": "Function", "file": "a.py", "qn": "a.f", "name": "f", "span": [3, 4]});
        let r = json!({"items": [{"depth": 2, "node": n}], "truncated": false});
        assert_eq!(lines("impact", &r).unwrap(), ["a.py:3\tFunction\ta.f\tdepth=2\tab"]);
        let r = json!({"items": [{"kind": "CALLS", "from": "x", "node": n}]});
        assert_eq!(lines("callers", &r).unwrap(), ["a.py:3\tCALLS\ta.f\tab"]);
        let r = json!({"items": [{"kind": "USAGE", "from": "x", "to_name": "zed"}]});
        assert_eq!(lines("callees", &r).unwrap(), ["USAGE\tzed"]);
    }

    #[test]
    fn brief_names_and_node_less_edge() {
        let r = json!({"groups": [{"file": "a.py", "hits": [["f", 1]]}], "names": ["print"]});
        assert_eq!(lines("callees", &r).unwrap(), ["a.py:1\tf", "\tprint"]);
        let r = json!({"items": [{"kind": "CALLS", "from": "x"}]});
        assert_eq!(lines("callers", &r).unwrap(), ["CALLS\tx"]);
    }

    #[test]
    fn other_tools_have_no_text() {
        assert!(lines("graph_status", &json!({"items": []})).is_none());
    }
}
