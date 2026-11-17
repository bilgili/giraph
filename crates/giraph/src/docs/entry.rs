//! The entry format and the concept limits (add-document-ingest D5, D3).
//! giraph writes an entry only from these structs, so the field order is the
//! declaration order, whatever the `serde_json` features are.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SCHEMA: u32 = 1;
pub const MAX_CONCEPTS: usize = 1000;
pub const MAX_NAME: usize = 256;
pub const MAX_SUMMARY: usize = 4096;
pub const MAX_MENTIONS: usize = 64;
pub const MAX_MENTION: usize = 256;

/// One concept of a document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Concept {
    pub name: String,
    pub summary: String,
    /// `[first, last]`: lines from 1, pages from 1, or `[0, 0]`.
    pub span: [u64; 2],
    pub mentions: Vec<String>,
}

impl Concept {
    /// The entry order: `span`, then `name`, `summary`, `mentions` (bytes).
    fn key(&self) -> (&[u64; 2], &str, &str, &[String]) {
        (&self.span, &self.name, &self.summary, &self.mentions)
    }
}

/// One entry file `<fp>/<blob>.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub schema: u32,
    pub blob: String,
    pub fp: String,
    pub media_type: String,
    pub concepts: Vec<Concept>,
}

impl Entry {
    /// The entry bytes: one JSON line.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = serde_json::to_vec(self).expect("plain structs serialize");
        v.push(b'\n');
        v
    }

    /// The entry of `bytes`, when it is valid JSON and matches its file name.
    pub fn parse(bytes: &[u8], fp: &str, blob: &str) -> Result<Entry, String> {
        let e: Entry = serde_json::from_slice(bytes).map_err(|e| format!("not an entry: {e}"))?;
        if e.schema != SCHEMA || e.fp != fp || e.blob != blob {
            return Err("the entry does not match its file name".into());
        }
        Ok(e)
    }
}

fn string<'a>(o: &'a serde_json::Map<String, Value>, what: &str) -> Result<&'a str, String> {
    o.get(what)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{what} is not a string"))
}

/// The concepts of an extract answer, checked against the limits, sorted,
/// and with identical concepts removed. A break rejects the whole answer.
pub fn validate(concepts: &Value) -> Result<Vec<Concept>, String> {
    let list = concepts.as_array().ok_or("concepts is not a list")?;
    if list.len() > MAX_CONCEPTS {
        return Err(format!("{} concepts: over the limit of {MAX_CONCEPTS}", list.len()));
    }
    let mut out = Vec::with_capacity(list.len());
    for (i, c) in list.iter().enumerate() {
        let at = |m: String| format!("concept {i}: {m}");
        let o = c.as_object().ok_or_else(|| at("not an object".into()))?;
        let name = string(o, "name").map_err(at)?;
        if name.is_empty() || name.len() > MAX_NAME {
            return Err(at(format!("name must have 1 to {MAX_NAME} bytes")));
        }
        let summary = string(o, "summary").map_err(at)?;
        if summary.len() > MAX_SUMMARY {
            return Err(at(format!("summary over {MAX_SUMMARY} bytes")));
        }
        let span = o
            .get("span")
            .and_then(Value::as_array)
            .filter(|s| s.len() == 2)
            .and_then(|s| Some([s[0].as_u64()?, s[1].as_u64()?]))
            .filter(|[a, b]| a <= b)
            .ok_or_else(|| at("span must be [first, last] with 0 <= first <= last".into()))?;
        let mentions = o
            .get("mentions")
            .and_then(Value::as_array)
            .ok_or_else(|| at("mentions is not a list".into()))?;
        if mentions.len() > MAX_MENTIONS {
            return Err(at(format!(
                "{} mentions: over the limit of {MAX_MENTIONS}",
                mentions.len()
            )));
        }
        let mentions = mentions
            .iter()
            .map(|m| match m.as_str() {
                Some(s) if !s.is_empty() && s.len() <= MAX_MENTION => Ok(s.to_owned()),
                _ => Err(at(format!("a mention must be a string of 1 to {MAX_MENTION} bytes"))),
            })
            .collect::<Result<Vec<_>, _>>()?;
        out.push(Concept {
            name: name.to_owned(),
            summary: summary.to_owned(),
            span,
            mentions,
        });
    }
    out.sort_by(|a, b| a.key().cmp(&b.key()));
    out.dedup();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn c(name: &str, span: [u64; 2]) -> Value {
        json!({"name": name, "summary": "s", "span": span, "mentions": ["M"]})
    }

    #[test]
    fn limits_at_the_bound_and_one_above() {
        let ok = |v: Value| validate(&v).map(|c| c.len());
        let many = |n: usize| Value::Array((0..n).map(|i| c(&format!("n{i}"), [1, 1])).collect());
        assert_eq!(ok(many(MAX_CONCEPTS)), Ok(MAX_CONCEPTS));
        let e = validate(&many(MAX_CONCEPTS + 1)).unwrap_err();
        assert!(e.contains("1001 concepts") && e.contains("limit"), "{e}");
        let one = |f: &dyn Fn(&mut Value)| {
            let mut v = c("n", [1, 2]);
            f(&mut v);
            validate(&json!([v]))
        };
        assert!(one(&|v| v["name"] = json!("x".repeat(MAX_NAME))).is_ok());
        assert!(one(&|v| v["name"] = json!("x".repeat(MAX_NAME + 1))).is_err());
        assert!(one(&|v| v["name"] = json!("")).is_err());
        assert!(one(&|v| v["summary"] = json!("x".repeat(MAX_SUMMARY))).is_ok());
        assert!(one(&|v| v["summary"] = json!("x".repeat(MAX_SUMMARY + 1))).is_err());
        assert!(one(&|v| v["span"] = json!([0, 0])).is_ok());
        assert!(one(&|v| v["span"] = json!([3, 2])).is_err());
        assert!(one(&|v| v["span"] = json!([-1, 2])).is_err());
        assert!(one(&|v| v["span"] = json!([1])).is_err());
        assert!(one(&|v| v["mentions"] = json!(vec!["m"; MAX_MENTIONS])).is_ok());
        assert!(one(&|v| v["mentions"] = json!(vec!["m"; MAX_MENTIONS + 1])).is_err());
        assert!(one(&|v| v["mentions"] = json!(["x".repeat(MAX_MENTION)])).is_ok());
        assert!(one(&|v| v["mentions"] = json!(["x".repeat(MAX_MENTION + 1)])).is_err());
        assert!(one(&|v| v["mentions"] = json!([""])).is_err());
        assert!(one(&|v| v["mentions"] = json!([1])).is_err());
        assert!(validate(&json!({})).is_err());
    }

    #[test]
    fn sort_and_identical_concepts() {
        let got = validate(&json!([c("b", [2, 3]), c("a", [2, 3]), c("z", [1, 9]), c("a", [2, 3])])).unwrap();
        let names: Vec<_> = got.iter().map(|c| (c.name.as_str(), c.span)).collect();
        assert_eq!(names, [("z", [1, 9]), ("a", [2, 3]), ("b", [2, 3])]);
    }

    #[test]
    fn bytes_do_not_depend_on_the_answer_order() {
        let e = |v: Value| Entry {
            schema: SCHEMA,
            blob: "b".repeat(40),
            fp: "f".repeat(32),
            media_type: "text/markdown".into(),
            concepts: validate(&v).unwrap(),
        };
        let a = e(json!([c("x", [1, 1]), c("y", [2, 2])])).to_bytes();
        let b = e(json!([c("y", [2, 2]), c("x", [1, 1])])).to_bytes();
        assert_eq!(a, b);
        let s = String::from_utf8(a).unwrap();
        assert!(s.starts_with(r#"{"schema":1,"blob":""#), "{s}");
        assert!(
            s.contains(r#"{"name":"x","summary":"s","span":[1,1],"mentions":["M"]}"#),
            "{s}"
        );
        let back = Entry::parse(s.as_bytes(), &"f".repeat(32), &"b".repeat(40)).unwrap();
        assert_eq!(back.concepts.len(), 2);
        assert!(Entry::parse(s.as_bytes(), &"e".repeat(32), &"b".repeat(40)).is_err());
        assert!(Entry::parse(b"{", &"f".repeat(32), &"b".repeat(40)).is_err());
    }
}
