//! The marker editor (add-agent-install D4): pure functions on text. It owns
//! the lines between a begin marker and an end marker, and no other byte.

/// The two marker styles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// `<!-- giraph:begin -->` in `CLAUDE.md` and `AGENTS.md`.
    Markdown,
    /// `# giraph:begin` in `config.toml`.
    Hash,
}

impl Style {
    fn begin(self) -> &'static str {
        match self {
            Style::Markdown => "<!-- giraph:begin -->",
            Style::Hash => "# giraph:begin",
        }
    }
    fn end(self) -> &'static str {
        match self {
            Style::Markdown => "<!-- giraph:end -->",
            Style::Hash => "# giraph:end",
        }
    }
}

/// `(start, end)` of each line, `end` after the line break.
fn lines(text: &str) -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    let mut s = 0;
    while s < text.len() {
        let e = text[s..].find('\n').map_or(text.len(), |i| s + i + 1);
        v.push((s, e));
        s = e;
    }
    v
}

fn content(text: &str, (s, e): (usize, usize)) -> &str {
    text[s..e].trim_end_matches('\n').trim_end_matches('\r')
}

/// The block: `(begin line start, begin line end, end line start, end line end)`.
/// `None` when the block is absent. Any other count or order is a refusal.
fn find(text: &str, style: Style) -> Result<Option<[usize; 4]>, String> {
    let ls = lines(text);
    let at = |m: &str| {
        ls.iter()
            .filter(|l| content(text, **l) == m)
            .copied()
            .collect::<Vec<_>>()
    };
    let (b, e) = (at(style.begin()), at(style.end()));
    match (b.as_slice(), e.as_slice()) {
        ([], []) => Ok(None),
        ([b], [e]) if b.0 < e.0 => Ok(Some([b.0, b.1, e.0, e.1])),
        _ => Err(format!(
            "unpaired markers {} and {}: fix them by hand",
            style.begin(),
            style.end()
        )),
    }
}

fn eol(text: &str) -> &'static str {
    match text.find('\n') {
        Some(i) if text[..i].ends_with('\r') => "\r\n",
        _ => "\n",
    }
}

/// True for a TOML table header line. A line that ends in `,` (the item of a
/// multi-line array) is not a header.
// ponytail: line-based; a bare `[x]` item that ends a multi-line array reads as a header.
fn is_header(line: &str) -> bool {
    let t = line.trim_start();
    let code = t.split('#').next().unwrap_or("").trim_end();
    t.starts_with('[') && code.ends_with(']')
}

/// Puts `body` between the markers of `text`. See D4 steps 1 to 4.
pub fn upsert(text: &str, style: Style, body: &str) -> Result<String, String> {
    let nl = eol(text);
    let body = body.replace("\r\n", "\n").replace('\n', nl);
    let block = format!("{}{nl}{body}{nl}{}{nl}", style.begin(), style.end());
    if let Some([_, inner, end_line, _]) = find(text, style)? {
        return Ok(format!("{}{body}{nl}{}", &text[..inner], &text[end_line..]));
    }
    if style == Style::Hash
        && let Some(&(s, _)) = lines(text).iter().find(|l| is_header(content(text, **l)))
    {
        return Ok(format!("{}{block}{}", &text[..s], &text[s..]));
    }
    if text.is_empty() {
        return Ok(block);
    }
    Ok(format!("{text}{nl}{block}"))
}

/// Deletes the block. The result is `text` when the block is absent. See D4.
pub fn remove(text: &str, style: Style) -> Result<String, String> {
    let Some([s, _, _, e]) = find(text, style)? else {
        return Ok(text.to_owned());
    };
    let mut start = s;
    if e == text.len() && s > 0 {
        start -= if text[..s].ends_with("\r\n") { 2 } else { 1 };
    }
    Ok(format!("{}{}", &text[..start], &text[e..]))
}

/// True when `text`, outside the markers, defines `mcp_servers` or
/// `mcp_servers.giraph` (D2): TOML forbids a second definition.
pub fn defines_mcp_servers(text: &str, style: Style) -> Result<bool, String> {
    let rest = remove(text, style)?;
    Ok(rest.lines().any(|l| {
        let t = l.trim_start();
        [
            "[mcp_servers]",
            "[mcp_servers.giraph",
            "mcp_servers =",
            "mcp_servers.giraph",
        ]
        .iter()
        .any(|p| t.starts_with(p))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Style::*;

    const BODY: &str = "one\ntwo";
    fn up(t: &str) -> String {
        upsert(t, Markdown, BODY).unwrap()
    }

    #[test]
    fn round_trip_is_exact() {
        for t in ["", "a", "a\n", "a\n\n", "a\r\nb\r\n", "a\r\nb", "\n"] {
            let u = up(t);
            assert_eq!(remove(&u, Markdown).unwrap(), t, "{t:?}");
            assert_eq!(up(&u), u, "idempotent {t:?}");
        }
    }

    #[test]
    fn crlf_block_uses_crlf() {
        assert_eq!(
            up("a\r\n"),
            "a\r\n\r\n<!-- giraph:begin -->\r\none\r\ntwo\r\n<!-- giraph:end -->\r\n"
        );
    }

    #[test]
    fn changed_body_replaces_only_the_inner_lines() {
        let u = format!("top\n{}tail\n", up("").as_str());
        let v = upsert(&u, Markdown, "new").unwrap();
        assert_eq!(v, "top\n<!-- giraph:begin -->\nnew\n<!-- giraph:end -->\ntail\n");
    }

    #[test]
    fn user_line_after_the_block_stays_a_line() {
        let u = format!("{}More", up("# Notes"));
        assert_eq!(remove(&u, Markdown).unwrap(), "# Notes\nMore");
        let u = format!("{}b\n", up("a"));
        assert_eq!(remove(&u, Markdown).unwrap(), "a\nb\n");
    }

    #[test]
    fn unpaired_markers_are_refused() {
        let (b, e) = (Markdown.begin(), Markdown.end());
        for t in [
            format!("{b}\n{b}\n{e}\n"),
            format!("{e}\n"),
            format!("{e}\n{b}\n"),
            format!("{b}\n"),
        ] {
            assert!(upsert(&t, Markdown, "x").is_err(), "{t:?}");
            assert!(remove(&t, Markdown).is_err(), "{t:?}");
        }
    }

    #[test]
    fn hash_block_goes_before_the_first_header() {
        let t = "x = 1\n[a]\ny = 2\n";
        let u = upsert(t, Hash, "k = 1").unwrap();
        assert_eq!(u, "x = 1\n# giraph:begin\nk = 1\n# giraph:end\n[a]\ny = 2\n");
        assert_eq!(remove(&u, Hash).unwrap(), t);
        let v = format!("{u}z = 3\n");
        assert!(v.contains("# giraph:end\n[a]"));
        // A multi-line array item is not a header.
        let t = "x = [\n  [1, 2],\n]\n";
        assert!(upsert(t, Hash, "k").unwrap().starts_with(t));
    }

    #[test]
    fn mcp_servers_outside_the_markers_is_found() {
        assert!(defines_mcp_servers("[mcp_servers.giraph]\n", Hash).unwrap());
        assert!(defines_mcp_servers("mcp_servers = {}\n", Hash).unwrap());
        assert!(!defines_mcp_servers("[mcp_servers.other]\n", Hash).unwrap());
        let inside = upsert("", Hash, "mcp_servers.giraph.command = \"giraph\"").unwrap();
        assert!(!defines_mcp_servers(&inside, Hash).unwrap());
    }
}
