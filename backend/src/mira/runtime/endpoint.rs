//! A private MCP endpoint for one run. A provider process that speaks MCP is pointed
//! at it and finds exactly the tools the run may use. Every call is handed back to the
//! run. It handles its own plan notifications locally and sends operations through
//! `tools::call` so receipts and authority do not depend on the provider.
use super::tools::Content;
use crate::Error;
use axum::{
    Router,
    extract::Request,
    http::{StatusCode, header::AUTHORIZATION},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock,
        Implementation, ListToolsResult, PaginatedRequestParams, ServerCapabilities,
        ServerConfig, Tool,
    },
    service::RequestContext,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService,
        session::local::LocalSessionManager,
    },
};
use serde_json::Value;
use std::sync::Arc;
use subtle::ConstantTimeEq;
use tokio::sync::{mpsc, oneshot};

/// The largest request a provider may send: a tool call with its arguments. A checkout
/// call's arguments become the request the guest takes, which MCP wraps.
const REQUEST_BYTES: usize = homelab_workspace::tool::REQUEST_BYTES + (64 << 10);
/// How many calls may wait for the run at once. A provider that sends several at once
/// has them all taken; the run decides which of them overlap.
const WAITING: usize = 32;
/// The longest call identifier a provider's own is kept as.
const ID_BYTES: usize = 128;
/// Where Claude Code puts the identifier of the model's tool call in a request's
/// metadata. It is not part of MCP, so a call without it is still taken.
const CLAUDE_CALL: &str = "claudecode/toolUseId";

fn unavailable() -> Error {
    Error::precondition("Mira could not open the tool endpoint for this run.")
}

/// One tool call waiting for the run to execute it.
pub(in crate::mira) struct Call {
    /// The provider's identifier for the call, when it sends one, so a call it repeats
    /// is recognised.
    pub id: Option<String>,
    pub tool: String,
    pub arguments: Value,
    reply: oneshot::Sender<Result<Vec<Content>, String>>,
}
impl Call {
    /// Return the outcome to the provider. A failure reaches the model as a tool error,
    /// not as a broken connection, so it can read why and carry on.
    pub(in crate::mira) fn answer(self, result: Result<Vec<Content>, Error>) {
        let _ = self.reply.send(result.map_err(|error| error.1));
    }
}

#[derive(Clone)]
struct Server {
    tools: Arc<Vec<Tool>>,
    calls: mpsc::Sender<Call>,
}
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("homelab", env!("CARGO_PKG_VERSION")))
    }
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools.to_vec()))
    }
    fn get_tool(&self, name: &str) -> Option<Tool> {
        self.tools.iter().find(|tool| tool.name == name).cloned()
    }
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let ended = || ErrorData::internal_error("The run has ended.", None);
        let (reply, outcome) = oneshot::channel();
        let id = context
            .meta
            .get(CLAUDE_CALL)
            .and_then(Value::as_str)
            .filter(|id| {
                !id.is_empty()
                    && id.len() <= ID_BYTES
                    && id.bytes().all(|byte| byte.is_ascii_graphic())
            });
        self.calls
            .send(Call {
                id: id.map(str::to_owned),
                tool: request.name.into_owned(),
                arguments: Value::Object(request.arguments.unwrap_or_default()),
                reply,
            })
            .await
            .map_err(|_| ended())?;
        let result = match outcome.await.map_err(|_| ended())? {
            Ok(content) => CallToolResult::success(
                content
                    .into_iter()
                    .map(|part| match part {
                        Content::Text(text) => ContentBlock::text(text),
                        Content::Image { media_type, data } => {
                            ContentBlock::image(data, media_type)
                        }
                    })
                    .collect(),
            ),
            Err(message) => CallToolResult::error(vec![ContentBlock::text(message)]),
        };
        Ok(result.into())
    }
}

/// The endpoint lives as long as this value. Dropping it closes the listener, so a
/// provider process that outlives its run can no longer call anything.
pub(in crate::mira) struct Endpoint {
    /// Where the provider connects, on the loopback interface.
    pub url: String,
    /// The bearer token the provider must present. It is valid for this run only.
    pub token: String,
    calls: mpsc::Receiver<Call>,
    server: tokio::task::JoinHandle<()>,
}
impl Endpoint {
    /// Listen on a free loopback port and offer `tools` to whoever presents the token.
    pub(in crate::mira) async fn open(tools: Vec<Tool>) -> Result<Self, Error> {
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret).map_err(|_| unavailable())?;
        let token = hex::encode(secret);
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|_| unavailable())?;
        let port = listener.local_addr().map_err(|_| unavailable())?.port();
        let (sender, calls) = mpsc::channel(WAITING);
        let server = Server {
            tools: Arc::new(tools),
            calls: sender,
        };
        let service = StreamableHttpService::new(
            move || Ok(server.clone()),
            Arc::new(LocalSessionManager::default()),
            StreamableHttpServerConfig::default()
                .with_legacy_session_mode(false)
                .with_json_response(true)
                .with_max_request_body_bytes(REQUEST_BYTES),
        );
        let expected = format!("Bearer {token}");
        let router = Router::new().route_service("/mcp", service).route_layer(
            middleware::from_fn(move |request: Request, next: Next| {
                let expected = expected.clone();
                async move { authorize(&expected, request, next).await }
            }),
        );
        let server = tokio::spawn(async move {
            if axum::serve(listener, router).await.is_err() {
                tracing::warn!("The tool endpoint of a run stopped unexpectedly");
            }
        });
        Ok(Self {
            url: format!("http://127.0.0.1:{port}/mcp"),
            token,
            calls,
            server,
        })
    }

    /// The next tool call the provider made.
    pub(in crate::mira) async fn call(&mut self) -> Option<Call> {
        self.calls.recv().await
    }
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn authorize(expected: &str, request: Request, next: Next) -> Response {
    let presented = request
        .headers()
        .get(AUTHORIZATION)
        .map(|value| value.as_bytes())
        .unwrap_or_default();
    if !bool::from(presented.ct_eq(expected.as_bytes())) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    next.run(request).await
}
