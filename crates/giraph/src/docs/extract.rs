//! The extractor client, protocol version 1 (add-document-ingest D3), and
//! the extractor fingerprint (D4). One process per request; the process
//! tree belongs to [`platform::WorkerTree::spawn_extractor`].

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::domain::Doc;
use super::entry::{self, Concept};
use crate::platform::{self, GRACE, WorkerTree};

pub const PROTOCOL: u32 = 1;
/// The time limit of one extractor run.
pub const EXTRACT_TIMEOUT: Duration = Duration::from_secs(120);
/// The size limit of one answer.
pub const MAX_ANSWER: usize = 1 << 20;
/// The kept end of the standard error of one run.
const STDERR_TAIL: usize = 4096;
const MAX_VERSION: usize = 256;

/// The time limit; the test seam `GIRAPH_DOCS_TIMEOUT_MS` shortens it.
fn timeout() -> Duration {
    if cfg!(feature = "test-seams")
        && let Some(ms) = std::env::var("GIRAPH_DOCS_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
    {
        return Duration::from_millis(ms);
    }
    EXTRACT_TIMEOUT
}

/// `hex(blake3(lp("giraph-doc-extractor") ‖ lp("1") ‖ lp(line) ‖
/// lp(version))[0..16])`: 32 hex characters (D4).
pub fn fingerprint(line: &str, version: &str) -> String {
    let mut h = blake3::Hasher::new();
    let proto = PROTOCOL.to_string();
    for f in ["giraph-doc-extractor", proto.as_str(), line, version] {
        let len = u32::try_from(f.len()).expect("field under 4 GiB");
        h.update(&len.to_le_bytes());
        h.update(f.as_bytes());
    }
    h.finalize().as_bytes()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Standard base64 with padding (RFC 4648 section 4).
pub fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n =
            (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            out.push(if i <= c.len() {
                A[(n >> shift) as usize & 63] as char
            } else {
                '='
            });
        }
    }
    out
}

/// Whether `v` is a version string of the protocol: 1 to 256 bytes, no
/// control character.
fn valid_version(v: &str) -> bool {
    !v.is_empty() && v.len() <= MAX_VERSION && !v.chars().any(char::is_control)
}

/// A failed run: the reason and the end of the standard error.
#[derive(Debug)]
pub struct Fail {
    pub why: String,
    pub stderr: String,
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let tail = self.stderr.trim();
        if tail.is_empty() {
            f.write_str(&self.why)
        } else {
            write!(f, "{}: {tail}", self.why)
        }
    }
}

fn fail(why: impl Into<String>) -> Fail {
    Fail {
        why: why.into(),
        stderr: String::new(),
    }
}

/// A good extract answer. The caller compares `version` with the probe.
pub struct Answer {
    pub version: String,
    pub concepts: Vec<Concept>,
}

/// The configured extractor command line and the worktree top it runs in.
pub struct Extractor {
    pub line: String,
    pub top: PathBuf,
}

impl Extractor {
    pub fn new(line: &str, top: &Path) -> Extractor {
        Extractor {
            line: line.to_owned(),
            top: top.to_owned(),
        }
    }

    /// The version request.
    pub fn version(&self) -> Result<String, Fail> {
        let (v, stderr) = self.ask(&json!({"protocol": PROTOCOL, "op": "version"}))?;
        match v.get("version").and_then(Value::as_str) {
            Some(s) if valid_version(s) => Ok(s.to_owned()),
            _ => Err(Fail {
                why: "the version answer has no valid version string".into(),
                stderr,
            }),
        }
    }

    /// One extract request for `doc` with its bytes.
    pub fn extract(&self, doc: &Doc, bytes: &[u8]) -> Result<Answer, Fail> {
        let req = json!({"protocol": PROTOCOL, "op": "extract", "path": doc.path, "blob": doc.blob,
                         "media_type": doc.media_type, "content_base64": base64(bytes)});
        let (v, stderr) = self.ask(&req)?;
        let bad = |why: String| Fail {
            why,
            stderr: stderr.clone(),
        };
        let version = match v.get("version").and_then(Value::as_str) {
            Some(s) if valid_version(s) => s.to_owned(),
            _ => return Err(bad("the answer has no valid version string".into())),
        };
        let concepts = entry::validate(v.get("concepts").unwrap_or(&Value::Null)).map_err(bad)?;
        Ok(Answer { version, concepts })
    }

    /// One process: the request on standard input, one JSON object on
    /// standard output within the time limit, and a zero exit status.
    fn ask(&self, req: &Value) -> Result<(Value, String), Fail> {
        let mut cmd = platform::shell(&self.line);
        cmd.current_dir(&self.top)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, _) in std::env::vars_os() {
            if k.as_encoded_bytes().starts_with(b"GIT_") {
                cmd.env_remove(k);
            }
        }
        let limit = timeout();
        let end = Instant::now() + limit;
        let mut tree =
            WorkerTree::spawn_extractor(cmd).map_err(|e| fail(format!("cannot start the extractor: {e}")))?;
        let (stdin, stdout, stderr) = tree.take_pipes();
        let body = serde_json::to_vec(req).expect("a JSON value serializes");
        if let Some(mut w) = stdin {
            // The drop at the end of the thread closes standard input.
            std::thread::spawn(move || {
                let _ = w.write_all(&body);
            });
        }
        let (out_tx, out_rx) = mpsc::channel();
        if let Some(r) = stdout {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let res = r.take(MAX_ANSWER as u64 + 1).read_to_end(&mut buf).map(|_| buf);
                let _ = out_tx.send(res);
            });
        }
        let (err_tx, err_rx) = mpsc::channel();
        if let Some(mut r) = stderr {
            std::thread::spawn(move || {
                let (mut tail, mut chunk) = (Vec::new(), [0u8; 4096]);
                while let Ok(n) = r.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    tail.extend_from_slice(&chunk[..n]);
                    if tail.len() > STDERR_TAIL {
                        tail.drain(..tail.len() - STDERR_TAIL);
                    }
                }
                let _ = err_tx.send(String::from_utf8_lossy(&tail).into_owned());
            });
        }
        let out = out_rx.recv_timeout(limit);
        if out.is_ok() {
            while !tree.leader_exited() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let exited = tree.leader_exited();
        let status = tree.terminate(GRACE).ok().flatten();
        // The pipes close when the tree ends; a holder outside the tree
        // costs only the tail.
        let stderr = err_rx.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
        let with = |why: String| Fail {
            why,
            stderr: stderr.clone(),
        };
        let bytes = match out {
            Ok(Ok(b)) => b,
            Ok(Err(e)) => return Err(with(format!("cannot read the answer: {e}"))),
            Err(_) => return Err(with(format!("no answer within {} s", limit.as_secs()))),
        };
        if bytes.len() > MAX_ANSWER {
            return Err(with("the answer is over 1 MiB".into()));
        }
        match status {
            Some(s) if exited && s.success() => {}
            Some(s) if exited => return Err(with(format!("the extractor ended with {s}"))),
            _ => return Err(with(format!("the extractor did not exit within {} s", limit.as_secs()))),
        }
        let v: Value = serde_json::from_slice(&bytes).map_err(|e| with(format!("the answer is not JSON: {e}")))?;
        if !v.is_object() {
            return Err(with("the answer is not a JSON object".into()));
        }
        Ok((v, stderr))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_rfc_4648_vectors() {
        for (i, o) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(i.as_bytes()), o, "{i}");
        }
        assert_eq!(base64(&[0xff, 0xfe, 0xfd]), "//79");
    }

    #[test]
    fn fingerprint_names_the_line_and_the_version() {
        let a = fingerprint("x", "1");
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        assert_eq!(a, fingerprint("x", "1"));
        assert_ne!(a, fingerprint("x ", "1"));
        assert_ne!(a, fingerprint("x", "2"));
        // The length prefix keeps the fields apart.
        assert_ne!(fingerprint("ab", "c"), fingerprint("a", "bc"));
    }

    #[test]
    fn version_rule() {
        assert!(valid_version("my-extractor 0.3 claude-x"));
        assert!(!valid_version(""));
        assert!(!valid_version("a\nb"));
        assert!(valid_version(&"v".repeat(256)));
        assert!(!valid_version(&"v".repeat(257)));
    }

    #[cfg(unix)]
    #[test]
    fn a_run_reads_the_answer_and_the_exit_status() {
        let t = tempfile::tempdir().unwrap();
        let ok = Extractor::new(r#"cat >/dev/null; echo '{"version": "v1"}'"#, t.path());
        assert_eq!(ok.version().unwrap(), "v1");
        let bad = Extractor::new(
            r#"cat >/dev/null; echo oops >&2; echo '{"version": "v1"}'; exit 3"#,
            t.path(),
        );
        let e = bad.version().unwrap_err();
        assert!(e.why.contains("ended with"), "{e}");
        assert_eq!(e.stderr.trim(), "oops");
        let junk = Extractor::new("cat >/dev/null; echo '[1]'", t.path());
        assert!(junk.version().unwrap_err().why.contains("not a JSON object"));
        let pwd = Extractor::new(r#"cat >/dev/null; printf '{"version": "%s"}' "$(pwd -P)""#, t.path());
        assert_eq!(
            pwd.version().unwrap(),
            t.path().canonicalize().unwrap().to_str().unwrap()
        );
    }
}
