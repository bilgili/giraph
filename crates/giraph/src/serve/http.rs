//! `giraph mcp --http <addr>` (add-http-mcp-transport D2, D3, D4): the
//! listener, the connection limit, the header read timeout, the gate (path
//! and bearer token), the `Host` and `Origin` rules, and the shutdown. MCP
//! itself is the `rmcp` Streamable HTTP service in stateless JSON mode, over
//! the protocol handler that standard input and output also uses.
//!
//! The gate runs before the body is read, so a peer without the token never
//! reaches `rmcp`. The server logs no request line and no header.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::Path;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty};
use hyper::body::Incoming;
use hyper::header::{AUTHORIZATION, CONNECTION, HeaderValue, WWW_AUTHENTICATE};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};

use super::log;
use super::protocol::Mcp;
use super::registry::Registry;

/// The one path of the server.
pub const PATH: &str = "/mcp";
/// The environment variable of the token (D3).
pub const TOKEN_ENV: &str = "GIRAPH_MCP_TOKEN";
/// The start error without a token (D3).
pub const NO_TOKEN: &str = "refusing to serve http without a token: set --token-file or GIRAPH_MCP_TOKEN";
/// The shortest token (D3).
pub const MIN_TOKEN: usize = 16;
/// Open connections; a connection over the limit waits in the kernel backlog (D2).
const MAX_CONNECTIONS: usize = 64;
/// A peer that sends no complete request head in this time loses the
/// connection (D2). hyper restarts it at each wait for a next head, so it is
/// also the idle limit of a keep-alive connection.
pub const HEADER_TIMEOUT: Duration = Duration::from_secs(10);
/// The pause after a failed `accept`.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);
/// The body limit: the line limit of standard input.
const MAX_BODY: usize = 1 << 20;
const LOOPBACK: [&str; 3] = ["localhost", "127.0.0.1", "::1"];

type Body = BoxBody<Bytes, Infallible>;
type Service = StreamableHttpService<Mcp, NeverSessionManager>;

/// The hash of the token from `--token-file`, else from `GIRAPH_MCP_TOKEN`
/// (`env`). The server keeps only the hash: `blake3::Hash` equality is
/// constant time, and the hash hides the length.
pub fn read_token(file: Option<&Path>, env: Option<String>) -> Result<blake3::Hash, String> {
    let token = match (file, env) {
        (Some(f), _) => {
            warn_on_loose_mode(f);
            let text = std::fs::read_to_string(f).map_err(|e| format!("token file {}: {e}", f.display()))?;
            text.trim_end().to_owned()
        }
        (None, Some(t)) => t,
        (None, None) => return Err(NO_TOKEN.into()),
    };
    if token.len() < MIN_TOKEN {
        return Err(format!("the token is shorter than {MIN_TOKEN} bytes"));
    }
    Ok(blake3::hash(token.as_bytes()))
}

#[cfg(unix)]
fn warn_on_loose_mode(f: &Path) {
    use std::os::unix::fs::MetadataExt;
    if std::fs::metadata(f).is_ok_and(|m| m.mode() & 0o077 != 0) {
        log(format_args!(
            "warning: token file {} is readable by the group or others",
            f.display()
        ));
    }
}

#[cfg(not(unix))]
fn warn_on_loose_mode(_: &Path) {}

/// Serves MCP over HTTP on `addr` until Ctrl+C or SIGTERM (D2). `hosts`:
/// the `--allowed-host` names.
pub async fn serve(
    addr: SocketAddr,
    token: blake3::Hash,
    hosts: Vec<String>,
    registry: Arc<Registry>,
    deadline: Duration,
) -> Result<(), String> {
    #[allow(unused_mut)]
    let mut header_timeout = HEADER_TIMEOUT;
    // Test seam (D11, the idle-connection test). Live only with `test-seams`.
    #[cfg(feature = "test-seams")]
    if let Some(ms) = std::env::var("GIRAPH_MCP_HEADER_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        header_timeout = Duration::from_millis(ms);
    }
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("bind {addr}: {e}"))?;
    let bound = listener.local_addr().map_err(|e| e.to_string())?;
    let config = StreamableHttpServerConfig::default()
        .enforce_origin_validation()
        .with_max_request_body_bytes(MAX_BODY)
        .with_legacy_session_mode(false)
        .with_json_response(true);
    let config = match (hosts.is_empty(), addr.ip().is_loopback()) {
        (false, _) => config.with_allowed_hosts(LOOPBACK.into_iter().map(str::to_owned).chain(hosts)),
        (true, true) => config.with_allowed_hosts(LOOPBACK),
        (true, false) => config.disable_allowed_hosts(),
    };
    let mcp = Mcp::new(registry.clone(), deadline);
    let service: Service = StreamableHttpService::new(move || Ok(mcp.clone()), Arc::default(), config);
    let names = registry.names();
    let projects = if names.is_empty() {
        String::new()
    } else {
        format!(" (projects: {})", names.join(", "))
    };
    log(format_args!("serving http://{bound}{PATH}{projects}"));
    if !addr.ip().is_loopback() {
        log(format_args!(
            "warning: plain HTTP on a non-loopback address; put a TLS proxy in front"
        ));
    }

    let permits = Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS));
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(());
    let mut stop = pin!(stop_signal());
    loop {
        let permit = tokio::select! {
            p = permits.clone().acquire_owned() => p.expect("the semaphore is never closed"),
            () = &mut stop => break,
        };
        let stream = tokio::select! {
            r = listener.accept() => match r {
                Ok((s, _)) => s,
                Err(e) => {
                    // A lasting error (EMFILE) must not spin the one runtime
                    // thread and starve the connections that free handles.
                    log(format_args!("accept failed: {}", e.kind()));
                    tokio::time::sleep(ACCEPT_BACKOFF).await;
                    continue;
                }
            },
            () = &mut stop => break,
        };
        let (service, mut stop_rx) = (service.clone(), stop_rx.clone());
        tokio::spawn(async move {
            let svc = hyper::service::service_fn(move |req| {
                let service = service.clone();
                async move { Ok::<_, Infallible>(handle(req, &service, &token).await) }
            });
            let mut builder = hyper::server::conn::http1::Builder::new();
            builder.timer(TokioTimer::new()).header_read_timeout(header_timeout);
            let mut conn = pin!(builder.serve_connection(TokioIo::new(stream), svc));
            let r = tokio::select! {
                r = conn.as_mut() => r,
                _ = stop_rx.changed() => {
                    conn.as_mut().graceful_shutdown();
                    conn.await
                }
            };
            // A header read timeout is the routine end of an idle connection.
            if let Err(e) = r
                && !e.is_timeout()
            {
                log(format_args!("connection closed: {}", error_kind(&e)));
            }
            drop(permit);
        });
    }
    // Stop new requests; wait for the open ones at most one tool deadline.
    let _ = stop_tx.send(());
    let _ = tokio::time::timeout(deadline, permits.acquire_many(MAX_CONNECTIONS as u32)).await;
    registry.close().await;
    Ok(())
}

/// The gate (D3), then `rmcp`. Each 401, 403, and 404 closes the connection.
async fn handle(req: Request<Incoming>, service: &Service, token: &blake3::Hash) -> Response<Body> {
    let mut res = match gate(&req, token) {
        Some(r) => r,
        None => service.handle(req).await,
    };
    if matches!(
        res.status(),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ) {
        res.headers_mut().insert(CONNECTION, HeaderValue::from_static("close"));
    }
    res
}

/// 404 for another path, 401 without `Authorization: Bearer <token>`; `None`
/// passes the request on. Runs before the body is read.
fn gate<B>(req: &Request<B>, token: &blake3::Hash) -> Option<Response<Body>> {
    let empty = |status| {
        let mut r = Response::new(Empty::<Bytes>::new().boxed());
        *r.status_mut() = status;
        r
    };
    if req.uri().path() != PATH {
        return Some(empty(StatusCode::NOT_FOUND));
    }
    let presented = req.headers().get(AUTHORIZATION).map(HeaderValue::as_bytes);
    let ok = presented
        .filter(|v| v.len() > 7 && v[..7].eq_ignore_ascii_case(b"bearer "))
        .is_some_and(|v| blake3::hash(&v[7..]) == *token);
    if ok {
        return None;
    }
    let mut r = empty(StatusCode::UNAUTHORIZED);
    r.headers_mut()
        .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    Some(r)
}

/// The kind of a connection error, never its text (D3: no request data in logs).
fn error_kind(e: &hyper::Error) -> &'static str {
    if e.is_parse() {
        "bad request head"
    } else if e.is_incomplete_message() {
        "incomplete message"
    } else {
        "io error"
    }
}

/// Ctrl+C, or SIGTERM on Unix. A handler that does not install never fires.
async fn stop_signal() {
    #[cfg(unix)]
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
    let ctrl_c = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let term = async {
        match term.as_mut() {
            Some(t) => {
                t.recv().await;
            }
            None => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = term => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "0123456789abcdef";

    fn req(path: &str, auth: Option<&str>) -> Request<()> {
        let mut b = Request::post(path);
        if let Some(a) = auth {
            b = b.header(AUTHORIZATION, a);
        }
        b.body(()).unwrap()
    }

    /// D11: 404 for another path, 401 without a header, with a wrong token,
    /// and with a token of another length; the right token passes.
    #[test]
    fn gate_rules() {
        let h = blake3::hash(TOKEN.as_bytes());
        assert_eq!(gate(&req("/other", None), &h).unwrap().status(), StatusCode::NOT_FOUND);
        let none = gate(&req(PATH, None), &h).unwrap();
        assert_eq!(none.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(none.headers()[WWW_AUTHENTICATE], "Bearer");
        for bad in [
            "Bearer 0123456789abcdeX",
            "Bearer 0123456789abcdef0",
            "Basic 0123456789abcdef",
            "Bearer",
        ] {
            assert_eq!(
                gate(&req(PATH, Some(bad)), &h).unwrap().status(),
                StatusCode::UNAUTHORIZED,
                "{bad}"
            );
        }
        assert!(gate(&req(PATH, Some(&format!("Bearer {TOKEN}"))), &h).is_none());
        assert!(gate(&req(PATH, Some(&format!("bearer {TOKEN}"))), &h).is_none());
    }

    #[test]
    fn token_rules() {
        assert_eq!(read_token(None, None).unwrap_err(), NO_TOKEN);
        assert!(read_token(None, Some(String::new())).is_err());
        assert!(read_token(None, Some("short".into())).is_err());
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("t");
        std::fs::write(&f, format!("{TOKEN}\n")).unwrap();
        // The file wins over the environment, without its trailing newline.
        assert_eq!(
            read_token(Some(&f), Some("another-token-of-16".into())).unwrap(),
            blake3::hash(TOKEN.as_bytes())
        );
        assert!(read_token(Some(&dir.path().join("none")), None).is_err());
    }
}
