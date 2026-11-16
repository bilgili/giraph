//! The MCP protocol layer (add-mcp-query-server D12, D15) on `rmcp`, with a
//! hand-written handler: `tools/list` from `serve::tools::list`, and
//! `tools/call` through `Session::call` under the cancellation token of the
//! request and the tool deadline. `rmcp` runs each request as its own task
//! and drops the response of a cancelled request.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, InitializeResult,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use tokio::io::{AsyncRead, AsyncWrite};

use super::Session;
use super::frame::framed;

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

struct Mcp {
    session: Arc<Session>,
    deadline: Duration,
}

impl ServerHandler for Mcp {
    fn get_info(&self) -> ServerConfig {
        let mut info = InitializeResult::new(ServerCapabilities::builder().enable_tools().build());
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
            .session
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
        let work = tokio::time::timeout(self.deadline, self.session.call(&request.name, &args));
        // A cancel drops `work`, and with it any open write transaction,
        // which rolls back (D15).
        let result = tokio::select! {
            () = context.ct.cancelled() => CallToolResult::error(vec![ContentBlock::text("cancelled")]),
            r = work => match r {
                Err(_) => CallToolResult::error(vec![ContentBlock::text("timed out")]),
                Ok(Ok(v)) => CallToolResult::structured(v),
                Ok(Err(e)) => CallToolResult::error(vec![ContentBlock::text(e.0)]),
            },
        };
        Ok(CallToolResponse::Complete(result))
    }
}

/// Serves MCP on `input` and `output` until `input` closes (D12).
pub async fn run<I, O>(session: Session, input: I, output: O, deadline: Duration) -> io::Result<()>
where
    I: AsyncRead + Unpin + Send + 'static,
    O: AsyncWrite + Unpin + Send + 'static,
{
    let session = Arc::new(session);
    let f = framed(input, output);
    let mcp = Mcp {
        session: session.clone(),
        deadline,
    };
    match mcp.serve(f.library).await {
        Ok(service) => {
            let _ = service.waiting().await;
        }
        // Input closed before `initialize`, or a bad handshake: rmcp has
        // answered what it could; the server still ends cleanly.
        Err(e) => super::log(format_args!("session ended: {e}")),
    }
    f.done.await.map_err(io::Error::other)??;
    session.close().await;
    Ok(())
}
