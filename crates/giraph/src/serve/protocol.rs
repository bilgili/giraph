//! The MCP protocol layer (add-mcp-query-server D12, D15) on `rmcp`, with a
//! hand-written handler: `tools/list` and `tools/call` through the
//! [`Registry`], under the cancellation token of the request and the tool
//! deadline, and `resources/list` and `resources/read` (add-http-mcp-transport
//! D7). `rmcp` runs each request as its own task and drops the response of a
//! cancelled request. Both transports share this handler.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, CustomRequest, CustomResult, ErrorCode,
    Implementation, InitializeResult, JsonObject, ListResourcesResult, ListToolsResult, PaginatedRequestParams,
    ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource, ResourceContents,
    ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use tokio::io::{AsyncRead, AsyncWrite};

use super::frame::framed;
use super::registry::Registry;
use super::skill;

/// Default tool call deadline (D15).
pub const DEADLINE: Duration = Duration::from_secs(60);

/// `GIRAPH_MCP_DEADLINE_SECS`, else [`DEADLINE`].
pub fn deadline_from_env() -> Duration {
    std::env::var("GIRAPH_MCP_DEADLINE_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|s| *s > 0)
        .map_or(DEADLINE, Duration::from_secs)
}

#[derive(Clone)]
pub(crate) struct Mcp {
    registry: Arc<Registry>,
    deadline: Duration,
}

impl Mcp {
    pub(crate) fn new(registry: Arc<Registry>, deadline: Duration) -> Mcp {
        Mcp { registry, deadline }
    }

    /// The one owner of the deadline and the cancel (D15, add-http-mcp-transport
    /// D2), for `tools/call` and `resources/read`: `Err` is "cancelled" or
    /// "timed out". A cancel drops `work`, and with it any open write
    /// transaction, which rolls back.
    async fn bounded<T>(
        &self,
        context: &RequestContext<RoleServer>,
        work: impl Future<Output = T>,
    ) -> Result<T, &'static str> {
        tokio::select! {
            () = context.ct.cancelled() => {
                // Test seam (the HTTP cancel test). Live only with `test-seams`.
                #[cfg(feature = "test-seams")]
                super::log(format_args!("call cancelled"));
                Err("cancelled")
            }
            r = tokio::time::timeout(self.deadline, work) => r.map_err(|_| "timed out"),
        }
    }
}

impl ServerHandler for Mcp {
    fn get_info(&self) -> ServerConfig {
        let mut caps = ServerCapabilities::builder().enable_tools().enable_resources().build();
        // add-mcp-served-skill D2: `{}` is "supported, no optional features";
        // the default `discover` reads this too.
        caps.extensions = Some([(skill::EXTENSION.to_owned(), JsonObject::new())].into());
        let mut info = InitializeResult::new(caps);
        info.server_info = Implementation::new("giraph", env!("CARGO_PKG_VERSION"));
        info.instructions = Some(
            "Code graph of the commit that this worktree has checked out, plus its uncommitted edits \
             when the giraph watcher runs. Each result has a `view` block that names the graph that answered."
                .into(),
        );
        info
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = self
            .registry
            .tools()
            .into_iter()
            .map(|(name, description, schema)| {
                let schema = schema.as_object().cloned().unwrap_or_default();
                Tool::new(name, description, Arc::new(schema))
            })
            .collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let args = request.arguments.unwrap_or_default();
        // Boxed: the dispatch future nests every tool arm; unboxed, its layout
        // passes rustc's query depth limit in release builds.
        let result = match self
            .bounded(&context, Box::pin(self.registry.call(&request.name, args)))
            .await
        {
            Err(why) => CallToolResult::error(vec![ContentBlock::text(why)]),
            Ok(Ok(v)) => CallToolResult::structured(v),
            Ok(Err(e)) => CallToolResult::error(vec![ContentBlock::text(e.0)]),
        };
        Ok(CallToolResponse::Complete(result))
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let list = self.registry.resources().into_iter().map(|(uri, mime)| {
            let name = uri.trim_start_matches("giraph://").to_owned();
            Resource::new(uri, name).with_mime_type(mime)
        });
        Ok(ListResourcesResult::with_all_items(list.collect()))
    }

    /// `skills/list` and `skills/get` (add-mcp-served-skill D4). Any other
    /// method keeps the `rmcp` default error `-32601`.
    async fn on_custom_request(
        &self,
        request: CustomRequest,
        _context: RequestContext<RoleServer>,
    ) -> Result<CustomResult, ErrorData> {
        match request.method.as_str() {
            "skills/list" => Ok(CustomResult::new(skill::list())),
            "skills/get" => skill::get(request.params.as_ref())
                .map(CustomResult::new)
                .map_err(|m| ErrorData::invalid_params(m, None)),
            _ => Err(ErrorData::new(ErrorCode::METHOD_NOT_FOUND, request.method, None)),
        }
    }

    /// A status URI runs `graph_status` under the deadline and the cancel of
    /// a tool call; a tool error is the JSON-RPC error -32603 with its text.
    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let uri = request.uri;
        match self.bounded(&context, Box::pin(self.registry.read(&uri))).await {
            Err(why) => Err(ErrorData::internal_error(why, None)),
            Ok(None) => Err(ErrorData::resource_not_found(format!("unknown resource {uri}"), None)),
            Ok(Some(Err(e))) => Err(ErrorData::internal_error(e.0, None)),
            Ok(Some(Ok((mime, text)))) => {
                Ok(ReadResourceResult::new(vec![ResourceContents::text(text, uri).with_mime_type(mime)]).into())
            }
        }
    }
}

/// Serves MCP on `input` and `output` until `input` closes (D12).
pub async fn run<I, O>(registry: Arc<Registry>, input: I, output: O, deadline: Duration) -> io::Result<()>
where
    I: AsyncRead + Unpin + Send + 'static,
    O: AsyncWrite + Unpin + Send + 'static,
{
    let f = framed(input, output);
    let mcp = Mcp::new(registry.clone(), deadline);
    match mcp.serve(f.library).await {
        Ok(service) => {
            let _ = service.waiting().await;
        }
        // Input closed before `initialize`, or a bad handshake: rmcp has
        // answered what it could; the server still ends cleanly.
        Err(e) => super::log(format_args!("session ended: {e}")),
    }
    f.done.await.map_err(io::Error::other)??;
    registry.close().await;
    Ok(())
}
