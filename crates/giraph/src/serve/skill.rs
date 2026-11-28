//! The skill `giraph` over the MCP Skills extension (add-mcp-served-skill
//! D1, D3, D4): the entry of `skills/list` and `skills/get`, and the bytes of
//! `resources/read`. The bytes are `agent::skill()`, the same text that
//! `giraph agent install` writes, so the two cannot drift.

use std::fmt::Write as _;
use std::sync::LazyLock;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::agent;

/// The extension identifier of SEP-2640.
pub const EXTENSION: &str = "io.modelcontextprotocol/skills";

/// The `SKILL.md` URI; its last path segment is the skill name.
pub const URI: &str = "skill://giraph/SKILL.md";

/// Cache hint of both results (D4): the example value of the specification.
const TTL_MS: u64 = 300_000;

struct Skill {
    text: String,
    entry: Value,
}

static SKILL: LazyLock<Skill> = LazyLock::new(|| {
    let text = agent::skill();
    let entry = json!({
        "uri": URI,
        "frontmatter": {"name": agent::NAME, "description": agent::DESCRIPTION},
        "resources": [{"uri": URI, "digest": digest(text.as_bytes()), "size": text.len()}],
    });
    Skill { text, entry }
});

/// `sha256:` and the 64 lowercase hex characters of the SHA-256 of `bytes`.
fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().fold(String::from("sha256:"), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// The bytes of `SKILL.md`.
pub fn text() -> &'static str {
    &SKILL.text
}

/// The result of `skills/list`.
pub fn list() -> Value {
    json!({"resultType": "complete", "skills": [&SKILL.entry], "ttlMs": TTL_MS, "cacheScope": "public"})
}

/// The result of `skills/get`; `Err` is the message of the error `-32602`.
pub fn get(params: Option<&Value>) -> Result<Value, String> {
    match params.and_then(|p| p.get("uri")) {
        Some(Value::String(u)) if u == URI => {
            Ok(json!({"resultType": "complete", "skill": &SKILL.entry, "ttlMs": TTL_MS, "cacheScope": "public"}))
        }
        Some(Value::String(u)) => Err(format!("unknown skill {u}")),
        _ => Err("skills/get needs the string argument uri".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_known_answer() {
        assert_eq!(
            digest(b"abc"),
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn entry_matches_the_installed_bytes() {
        let bytes = agent::skill();
        assert_eq!(text(), bytes);
        assert!(bytes.starts_with(&format!(
            "---\nname: {}\ndescription: {}\n---\n",
            agent::NAME,
            agent::DESCRIPTION
        )));
        let l = list();
        assert_eq!(l["resultType"], "complete");
        assert_eq!(l["ttlMs"], TTL_MS);
        assert_eq!(l["cacheScope"], "public");
        let e = &l["skills"][0];
        assert_eq!(l["skills"].as_array().unwrap().len(), 1);
        assert_eq!(e["uri"], URI);
        assert!(URI.ends_with(&format!("/{}/SKILL.md", agent::NAME)));
        assert_eq!(
            e["frontmatter"],
            json!({"name": agent::NAME, "description": agent::DESCRIPTION})
        );
        let r = &e["resources"];
        assert_eq!(r.as_array().unwrap().len(), 1);
        assert_eq!(r[0]["uri"], URI);
        assert_eq!(r[0]["size"], bytes.len());
        let d = r[0]["digest"].as_str().unwrap();
        let hex = d.strip_prefix("sha256:").unwrap();
        assert!(
            hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "{d}"
        );
        assert_eq!(d, digest(bytes.as_bytes()));
    }

    #[test]
    fn get_and_its_errors() {
        let ok = get(Some(&json!({"uri": URI}))).unwrap();
        assert_eq!(ok["skill"], list()["skills"][0]);
        assert_eq!(ok["resultType"], "complete");
        assert_eq!(ok["ttlMs"], TTL_MS);
        assert_eq!(ok["cacheScope"], "public");
        for bad in [
            Some(json!({"uri": "skill://other/SKILL.md"})),
            Some(json!({})),
            Some(json!({"uri": 7})),
            None,
        ] {
            assert!(get(bad.as_ref()).is_err(), "{bad:?}");
        }
    }

    /// D3: a plain YAML scalar, so a host's YAML parse gives the same string.
    #[test]
    fn description_is_a_plain_yaml_scalar() {
        let d = agent::DESCRIPTION;
        assert!(d.starts_with(|c: char| c.is_ascii_alphabetic()), "{d}");
        assert!(d.chars().all(|c| c.is_ascii_alphanumeric() || " ,.".contains(c)), "{d}");
        assert!(d.contains(' '), "{d}");
    }
}
