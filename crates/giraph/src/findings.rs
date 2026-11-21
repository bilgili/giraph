//! Local work memory (add-work-memory D1 to D5): `findings.jsonl` in the
//! state directory of a source worktree. One JSON line per finding, appended
//! with one write call. This module knows no graph and no MCP: the server
//! checks the node ids against its view.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::graph::model::NodeId;
use crate::state;

/// The file name in `<git dir>/giraph/`.
pub const FILE: &str = "findings.jsonl";
/// The largest record, both newlines included (D3).
pub const MAX_LINE: usize = 4096;
/// The append refuses a file of this size or larger (D4).
pub const MAX_FILE: u64 = 8 << 20;
/// The most node ids of one finding (D3).
pub const MAX_IDS: usize = 20;

/// The outcome of a lead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Useful,
    DeadEnd,
    Corrected,
}

impl Outcome {
    pub const ALL: [Outcome; 3] = [Outcome::Useful, Outcome::DeadEnd, Outcome::Corrected];

    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Useful => "useful",
            Outcome::DeadEnd => "dead_end",
            Outcome::Corrected => "corrected",
        }
    }

    pub fn parse(s: &str) -> Option<Outcome> {
        Outcome::ALL.into_iter().find(|o| o.as_str() == s)
    }
}

/// One line of the file. The fields are in sorted key order (D3), so the
/// line does not depend on the `preserve_order` feature of `serde_json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// Unix seconds at the append; information only.
    pub at: u64,
    /// The source commit of the view.
    pub commit: Option<String>,
    pub node_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub outcome: Outcome,
    pub question: String,
    /// The line version: 1.
    pub v: u32,
}

impl Finding {
    /// Whether a read line is a finding of version 1 with good node ids.
    fn valid(&self) -> bool {
        self.v == 1
            && (1..=MAX_IDS).contains(&self.node_ids.len())
            && self.node_ids.iter().all(|id| NodeId::parse(id).is_some())
    }
}

/// The bytes of one append: `"\n" + line + "\n"` (D4). The leading newline
/// ends a torn prefix of an earlier short write. Errors when the record is
/// longer than [`MAX_LINE`].
pub fn record(f: &Finding) -> io::Result<Vec<u8>> {
    let mut rec = vec![b'\n'];
    serde_json::to_writer(&mut rec, f)?;
    rec.push(b'\n');
    if rec.len() > MAX_LINE {
        return Err(io::Error::other(format!(
            "finding too large: {} bytes; the limit is {MAX_LINE}",
            rec.len()
        )));
    }
    Ok(rec)
}

/// Appends `f` to the file of the worktree at `top` with one write call
/// (D4). It never writes twice: a second call can follow a write of another
/// server. A short write is an error, and its prefix can stay in the file.
pub fn append(top: &Path, f: &Finding) -> io::Result<()> {
    let rec = record(f)?;
    let path = state::dir(top)?.join(FILE);
    let mut file = state::open(&path, OpenOptions::new().create(true).append(true))?;
    if file.metadata()?.len() >= MAX_FILE {
        return Err(io::Error::other(format!("{FILE} is full; delete it or move it")));
    }
    let n = file.write(&rec)?;
    if n != rec.len() {
        return Err(io::Error::other(format!(
            "short write to {FILE}: {n} of {} bytes",
            rec.len()
        )));
    }
    Ok(())
}

/// The findings of the worktree at `top`, in file order (D5). No state
/// directory or no file is an empty list; the read creates nothing. It
/// skips an empty part, a last part with no newline, and a bad line.
pub fn read(top: &Path) -> io::Result<Vec<Finding>> {
    let dir = state::git_dir(top)?.join("giraph");
    match fs::symlink_metadata(&dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
        Ok(_) => {}
    }
    let dir = state::private_dir(&dir)?;
    let file = match state::open(&dir.join(FILE), OpenOptions::new().read(true)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        r => r?,
    };
    // D4: two servers can both pass the size check, so allow some lines more.
    let mut buf = Vec::new();
    file.take(MAX_FILE + (1 << 20)).read_to_end(&mut buf)?;
    let Some(end) = buf.iter().rposition(|&b| b == b'\n') else {
        return Ok(Vec::new());
    };
    Ok(buf[..end]
        .split(|&b| b == b'\n')
        .filter(|part| !part.is_empty())
        .filter_map(|part| serde_json::from_slice::<Finding>(part).ok())
        .filter(Finding::valid)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir(t.path().join(".git")).unwrap();
        t
    }

    fn finding(question: &str) -> Finding {
        Finding {
            at: 1794047889,
            commit: Some("c".repeat(40)),
            node_ids: vec!["ab".repeat(16)],
            note: None,
            outcome: Outcome::DeadEnd,
            question: question.into(),
            v: 1,
        }
    }

    fn file(t: &tempfile::TempDir) -> std::path::PathBuf {
        t.path().join(".git/giraph").join(FILE)
    }

    #[test]
    fn line_format_in_key_order() {
        let rec = String::from_utf8(record(&finding("q")).unwrap()).unwrap();
        let ids = "ab".repeat(16);
        let sha = "c".repeat(40);
        assert_eq!(
            rec,
            format!(
                "\n{{\"at\":1794047889,\"commit\":\"{sha}\",\"node_ids\":[\"{ids}\"],\"outcome\":\"dead_end\",\"question\":\"q\",\"v\":1}}\n"
            )
        );
        let mut f = finding("a\nb");
        f.note = Some("n".into());
        f.commit = None;
        let rec = String::from_utf8(record(&f).unwrap()).unwrap();
        assert!(
            rec.contains("\"commit\":null,") && rec.contains("\"note\":\"n\","),
            "{rec}"
        );
        assert_eq!(rec.matches('\n').count(), 2, "a newline in a text is escaped");
    }

    #[test]
    fn record_limit_counts_both_newlines() {
        let base = record(&finding("")).unwrap().len();
        assert_eq!(record(&finding(&"x".repeat(MAX_LINE - base))).unwrap().len(), MAX_LINE);
        let err = record(&finding(&"x".repeat(MAX_LINE - base + 1))).unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("finding too large: {} bytes; the limit is 4096", MAX_LINE + 1)
        );
    }

    #[test]
    fn append_and_read_back() {
        let t = top();
        assert_eq!(read(t.path()).unwrap(), Vec::new());
        assert!(!t.path().join(".git/giraph").exists(), "the read creates nothing");
        append(t.path(), &finding("one")).unwrap();
        append(t.path(), &finding("two")).unwrap();
        let got: Vec<String> = read(t.path()).unwrap().into_iter().map(|f| f.question).collect();
        assert_eq!(got, ["one", "two"]);
        fs::remove_file(file(&t)).unwrap();
        assert_eq!(read(t.path()).unwrap(), Vec::new(), "a deleted file is an empty list");
    }

    #[test]
    fn full_file_refuses_the_append() {
        let t = top();
        append(t.path(), &finding("one")).unwrap();
        OpenOptions::new()
            .write(true)
            .open(file(&t))
            .unwrap()
            .set_len(MAX_FILE)
            .unwrap();
        let err = append(t.path(), &finding("two")).unwrap_err();
        assert_eq!(err.to_string(), "findings.jsonl is full; delete it or move it");
    }

    #[test]
    fn bad_lines_and_torn_records_are_skipped() {
        let t = top();
        append(t.path(), &finding("one")).unwrap();
        let mut v2 = String::from_utf8(record(&finding("v2")).unwrap()).unwrap();
        v2 = v2.replace("\"v\":1", "\"v\":2");
        let bad_id = String::from_utf8(record(&finding("bad")).unwrap())
            .unwrap()
            .replace(&"ab".repeat(16), "zz");
        let whole = record(&finding("torn")).unwrap();
        let torn = &whole[..whole.len() / 2];
        let mut f = OpenOptions::new().append(true).open(file(&t)).unwrap();
        f.write_all(format!("{v2}not json\n{bad_id}").as_bytes()).unwrap();
        f.write_all(torn).unwrap();
        drop(f);
        append(t.path(), &finding("two")).unwrap();
        // A torn record at the end of the file, with no newline, is skipped too.
        let mut f = OpenOptions::new().append(true).open(file(&t)).unwrap();
        f.write_all(torn).unwrap();
        drop(f);
        let got: Vec<String> = read(t.path()).unwrap().into_iter().map(|f| f.question).collect();
        assert_eq!(got, ["one", "two"]);
    }

    #[test]
    #[cfg_attr(
        wine,
        ignore = "Wine does not make a FILE_APPEND_DATA write atomic; docs/release.md has the manual Windows check"
    )]
    fn concurrent_appends_keep_every_line() {
        let t = top();
        let path = t.path().to_path_buf();
        let threads: Vec<_> = (0..2)
            .map(|k| {
                let path = path.clone();
                std::thread::spawn(move || {
                    for i in 0..1000 {
                        append(&path, &finding(&format!("{k}-{i}"))).unwrap();
                    }
                })
            })
            .collect();
        threads.into_iter().for_each(|h| h.join().unwrap());
        assert_eq!(read(&path).unwrap().len(), 2000);
        let text = fs::read_to_string(file(&t)).unwrap();
        for line in text.split('\n').filter(|l| !l.is_empty()) {
            serde_json::from_str::<Finding>(line).unwrap_or_else(|e| panic!("{e}: {line}"));
        }
    }
}
