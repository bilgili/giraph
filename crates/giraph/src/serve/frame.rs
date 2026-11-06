//! The stdio line framer under the MCP library (add-mcp-query-server D12,
//! N13). It owns the line rules, so they do not depend on the codec of the
//! library: a line over 1 MiB gets a JSON-RPC error, a line that is not JSON
//! gets `-32700`, and every other line goes to the library through an
//! in-memory duplex. One writer task owns standard output, so library
//! responses and framer errors never interleave inside a line.

use std::io;

use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, DuplexStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// Longest request line, without its newline.
pub const MAX_LINE: usize = 1 << 20;

enum Line {
    Text(Vec<u8>),
    TooLong,
    Eof,
}

/// One line without its `\n`; a line over `max` bytes is read to its end
/// and dropped, so memory stays bounded.
async fn read_line<R: AsyncBufRead + Unpin>(r: &mut R, max: usize) -> io::Result<Line> {
    let mut line = Vec::new();
    let mut over = false;
    loop {
        let buf = r.fill_buf().await?;
        if buf.is_empty() {
            return Ok(match (line.is_empty() && !over, over) {
                (true, _) => Line::Eof,
                (false, true) => Line::TooLong,
                (false, false) => Line::Text(line),
            });
        }
        let (chunk, done) = match buf.iter().position(|b| *b == b'\n') {
            Some(i) => (&buf[..i], Some(i + 1)),
            None => (buf, None),
        };
        if !over {
            if line.len() + chunk.len() > max {
                over = true;
                line.clear();
            } else {
                line.extend_from_slice(chunk);
            }
        }
        let used = done.unwrap_or(buf.len());
        r.consume(used);
        if done.is_some() {
            return Ok(if over { Line::TooLong } else { Line::Text(line) });
        }
    }
}

fn error_line(code: i64, message: &str) -> Vec<u8> {
    let mut v =
        serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": Value::Null, "error": {"code": code, "message": message}}))
            .expect("static JSON");
    v.push(b'\n');
    v
}

/// The running framer: `library` is the stream the MCP library serves;
/// `done` ends when standard input closed and every response is written.
pub struct Framed {
    pub library: DuplexStream,
    pub done: JoinHandle<io::Result<()>>,
}

/// Frames `input` and `output` (standard input and output in production).
pub fn framed<I, O>(input: I, output: O) -> Framed
where
    I: AsyncRead + Unpin + Send + 'static,
    O: AsyncWrite + Unpin + Send + 'static,
{
    let (library, ours) = tokio::io::duplex(1 << 16);
    let (from_library, mut to_library) = tokio::io::split(ours);
    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(64);

    let writer = tokio::spawn(async move {
        let mut out = output;
        while let Some(line) = rx.recv().await {
            out.write_all(&line).await?;
            out.flush().await?;
        }
        io::Result::Ok(())
    });

    let responses = tx.clone();
    let pump = tokio::spawn(async move {
        let mut r = BufReader::new(from_library);
        loop {
            let mut line = Vec::new();
            if r.read_until(b'\n', &mut line).await? == 0 {
                return io::Result::Ok(());
            }
            if !line.ends_with(b"\n") {
                line.push(b'\n');
            }
            if responses.send(line).await.is_err() {
                return Ok(());
            }
        }
    });

    let done = tokio::spawn(async move {
        let mut r = BufReader::new(input);
        loop {
            match read_line(&mut r, MAX_LINE).await? {
                Line::Eof => break,
                Line::TooLong => {
                    let _ = tx.send(error_line(-32600, "request line over 1 MiB")).await;
                }
                Line::Text(t) if t.iter().all(u8::is_ascii_whitespace) => {}
                Line::Text(t) => {
                    if serde_json::from_slice::<Value>(&t).is_err() {
                        let _ = tx.send(error_line(-32700, "Parse error")).await;
                    } else {
                        to_library.write_all(&t).await?;
                        to_library.write_all(b"\n").await?;
                    }
                }
            }
        }
        // End of input: the library sees end of file and stops; then the
        // pump ends, the last sender drops, and the writer drains.
        to_library.shutdown().await?;
        drop(tx);
        pump.await.map_err(io::Error::other)??;
        writer.await.map_err(io::Error::other)?
    });
    Framed { library, done }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in library: answers each request line with `ok <line>`.
    async fn echo(lib: DuplexStream) {
        let (r, mut w) = tokio::io::split(lib);
        let mut r = BufReader::new(r);
        let mut line = String::new();
        while r.read_line(&mut line).await.unwrap() > 0 {
            w.write_all(format!("ok {}", line).as_bytes()).await.unwrap();
            line.clear();
        }
    }

    #[test]
    fn framer_owns_the_line_rules() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let out = rt.block_on(async {
            let mut input = Vec::new();
            input.extend_from_slice(b"{\"a\":1}\n");
            input.extend_from_slice(b"not json\n\n");
            input.extend(std::iter::repeat_n(b'x', MAX_LINE + 10));
            input.extend_from_slice(b"\n{\"b\":2}");
            let (out_w, mut out_r) = tokio::io::duplex(1 << 20);
            let f = framed(std::io::Cursor::new(input), out_w);
            let lib = tokio::spawn(echo(f.library));
            f.done.await.unwrap().unwrap();
            lib.await.unwrap();
            let mut s = String::new();
            tokio::io::AsyncReadExt::read_to_string(&mut out_r, &mut s)
                .await
                .unwrap();
            s
        });
        let mut lines: Vec<&str> = out.lines().collect();
        lines.sort();
        assert_eq!(lines.len(), 4, "{out}");
        assert!(lines.contains(&"ok {\"a\":1}"));
        assert!(
            lines.contains(&"ok {\"b\":2}"),
            "a last line without a newline still counts"
        );
        assert!(lines.iter().any(|l| l.contains("-32700")));
        assert!(lines.iter().any(|l| l.contains("-32600") && l.contains("1 MiB")));
    }
}
