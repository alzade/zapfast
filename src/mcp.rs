//! The bridge between the local MCP server and the worker.
//!
//! The server runs beside the window; the window drains queued tool calls
//! and hands each to its account's backend, which answers on the call's own
//! channel.

use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use rmcp::ErrorData;
use rmcp::RoleServer;
use rmcp::ServerHandler;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use serde_json::Value;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

pub mod tools;

/// One tool the MCP server exposes.
#[derive(Debug, PartialEq, Eq)]
pub enum McpTool {
    /// The account's chats.
    ListChats,
    /// Messages of one chat, ending before a page key when one is given.
    ReadMessages {
        chat: String,
        limit: usize,
        before: Option<(i64, String)>,
    },
    /// Messages matching a query.
    SearchMessages { query: String, limit: usize },
    /// Sends text to a chat.
    SendMessage { chat: String, text: String },
}

/// One tool call: for a named account, or the active one when `None`.
#[derive(Debug, PartialEq, Eq)]
pub struct McpCall {
    /// The account the call is for, or the active account when `None`.
    pub account: Option<String>,
    pub tool: McpTool,
}

/// A tool's JSON result, or why it failed.
pub type McpReply = Result<Value, String>;

/// Calls waiting to be drained, each with the channel its answer goes to.
type Queue = Arc<Mutex<VecDeque<(McpCall, oneshot::Sender<McpReply>)>>>;

/// Hands calls from the MCP server to the window: the server submits, the
/// window drains.
#[derive(Clone, Default)]
pub struct Bridge {
    queue: Queue,
    /// Wakes the window when a call lands, so it drains without waiting for
    /// a repaint. Unset in tests, which drain by hand.
    wake: Option<crate::backend::Waker>,
}

impl Bridge {
    /// A bridge that wakes `waker` on every submission.
    pub fn with_waker(waker: crate::backend::Waker) -> Self {
        Self {
            queue: Default::default(),
            wake: Some(waker),
        }
    }

    /// Queues `call` and returns the channel its answer arrives on.
    pub fn submit(&self, call: McpCall) -> oneshot::Receiver<McpReply> {
        let (reply, answer) = oneshot::channel();
        self.queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push_back((call, reply));
        if let Some(wake) = &self.wake {
            wake.wake();
        }
        answer
    }

    /// Takes every queued call, oldest first.
    pub fn drain(&self) -> Vec<(McpCall, oneshot::Sender<McpReply>)> {
        self.queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .drain(..)
            .collect()
    }
}

/// How long a read tool may wait for the worker's answer.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a send may wait: it goes to the network.
const SEND_TIMEOUT: Duration = Duration::from_secs(60);
/// Most messages one read or search answers with.
const MAX_LIMIT: usize = 200;
/// Page size of the read and search tools when the caller names none.
const DEFAULT_LIMIT: usize = 50;

/// A fresh server token: 32 random bytes, hex.
pub fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the system random generator is unavailable");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// One order for the server thread.
#[derive(Debug)]
pub enum McpControl {
    /// Serve `bridge` on `port`, requiring `token`.
    Start { port: u16, token: String },
    /// Stop serving; queued calls stay queued for the window to fail.
    Stop,
}

/// Runs the server on its own thread and runtime, ordered over the channel.
pub fn spawn_thread(bridge: Bridge) -> tokio::sync::mpsc::UnboundedSender<McpControl> {
    let (orders, mut inbox) = tokio::sync::mpsc::unbounded_channel();
    let spawned = std::thread::Builder::new()
        .name("mcp-server".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let Ok(runtime) = runtime else {
                log::error!("the MCP server's runtime could not be built");
                return;
            };
            runtime.block_on(async move {
                let mut handle: Option<Handle> = None;
                while let Some(order) = inbox.recv().await {
                    match order {
                        McpControl::Start { port, token } => {
                            if let Some(old) = handle.take() {
                                old.shutdown().await;
                            }
                            match McpServer::start(bridge.clone(), port, token) {
                                Ok(started) => handle = Some(started),
                                Err(error) => {
                                    log::error!("the MCP server did not start: {error}")
                                }
                            }
                        }
                        McpControl::Stop => {
                            if let Some(old) = handle.take() {
                                old.shutdown().await;
                            }
                        }
                    }
                }
                if let Some(old) = handle.take() {
                    old.shutdown().await;
                }
            });
        });
    if spawned.is_err() {
        log::error!("the MCP server's thread could not be spawned");
    }
    orders
}

/// The error the server's own API reports.
pub type McpError = ErrorData;

/// The local MCP server: automation's entry to the worker's tools.
pub struct McpServer;

impl McpServer {
    /// Starts the server on the loopback address at `port` (0 picks a free
    /// one), requiring `token` as a bearer authorization. Must run within
    /// the app's tokio runtime.
    pub fn start(bridge: Bridge, port: u16, token: String) -> Result<Handle, McpError> {
        let listener =
            std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|error| {
                McpError::internal_error(format!("MCP server could not bind: {error}"), None)
            })?;
        listener.set_nonblocking(true).map_err(|error| {
            McpError::internal_error(format!("MCP server listener: {error}"), None)
        })?;
        let addr = listener.local_addr().map_err(|error| {
            McpError::internal_error(format!("MCP server address: {error}"), None)
        })?;
        let shutdown = CancellationToken::new();
        let config = StreamableHttpServerConfig::default()
            .with_sse_keep_alive(None)
            .with_cancellation_token(shutdown.child_token());
        let handler = Handler { bridge };
        let service: StreamableHttpService<Handler, LocalSessionManager> =
            StreamableHttpService::new(move || Ok(handler.clone()), Default::default(), config);
        let router = axum::Router::new().route_service("/mcp", service).layer(
            middleware::from_fn_with_state(Arc::<str>::from(token), authorize),
        );
        let closing = shutdown.clone();
        let task = tokio::spawn(async move {
            match tokio::net::TcpListener::from_std(listener) {
                Ok(listener) => {
                    let _ = axum::serve(listener, router)
                        .with_graceful_shutdown(closing.cancelled_owned())
                        .await;
                }
                Err(error) => {
                    log::error!("the MCP server's listener could not be opened: {error}")
                }
            }
        });
        Ok(Handle {
            addr,
            shutdown,
            task,
        })
    }
}

/// A running MCP server.
pub struct Handle {
    addr: SocketAddr,
    shutdown: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

impl Handle {
    /// The loopback address the server listens on.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Stops the server, waiting for its listener to close.
    pub async fn shutdown(self) {
        self.shutdown.cancel();
        let _ = self.task.await;
    }
}

/// Answers only a request carrying the server's token.
async fn authorize(State(token): State<Arc<str>>, request: Request, next: Next) -> Response {
    let presented = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    match presented {
        Some(presented) if tokens_match(presented, &token) => next.run(request).await,
        _ => (StatusCode::UNAUTHORIZED, "unauthorized").into_response(),
    }
}

/// Compares a presented token without an early exit, over digests so even the
/// lengths say nothing.
fn tokens_match(presented: &str, expected: &str) -> bool {
    use sha2::{Digest, Sha256};

    let presented = Sha256::digest(presented.as_bytes());
    let expected = Sha256::digest(expected.as_bytes());
    let mut different = 0u8;
    for (a, b) in presented.iter().zip(expected.iter()) {
        different |= a ^ b;
    }
    different == 0
}

/// The server's tools, answered by the worker through the bridge.
#[derive(Clone)]
struct Handler {
    bridge: Bridge,
}

impl ServerHandler for Handler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("zapfast", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Tools over the user's own WhatsApp account in ZapFast. \
                 Every call is answered by the running app; nothing leaves this computer.",
            )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        let mut result = ListToolsResult::default();
        result.tools = tool_definitions();
        Ok(result)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let call = match parse_call(request.name.as_ref(), request.arguments.as_ref()) {
            Ok(call) => call,
            Err(message) => return Ok(tool_error(message)),
        };
        let timeout = match &call.tool {
            McpTool::SendMessage { .. } => SEND_TIMEOUT,
            _ => READ_TIMEOUT,
        };
        let answer = self.bridge.submit(call);
        match tokio::time::timeout(timeout, answer).await {
            Ok(Ok(Ok(value))) => {
                Ok(CallToolResult::success(vec![ContentBlock::text(value.to_string())]).into())
            }
            Ok(Ok(Err(message))) => Ok(tool_error(message)),
            Ok(Err(_)) => Ok(tool_error("the app dropped the call".to_owned())),
            Err(_) => Ok(tool_error("timeout".to_owned())),
        }
    }
}

/// A tool failure the caller can read.
fn tool_error(message: String) -> CallToolResponse {
    CallToolResult::error(vec![ContentBlock::text(message)]).into()
}

/// One call from the MCP name and arguments a client sent.
fn parse_call(
    name: &str,
    arguments: Option<&serde_json::Map<String, Value>>,
) -> Result<McpCall, String> {
    let empty = serde_json::Map::new();
    let arguments = arguments.unwrap_or(&empty);
    let account = arguments
        .get("account_id")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let text = |key: &str| -> Result<String, String> {
        arguments
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("{key} is required"))
    };
    let limit = || {
        arguments
            .get("limit")
            .and_then(Value::as_u64)
            .map(|limit| {
                usize::try_from(limit)
                    .unwrap_or(MAX_LIMIT)
                    .clamp(1, MAX_LIMIT)
            })
            .unwrap_or(DEFAULT_LIMIT)
    };
    let tool = match name {
        "list_chats" => McpTool::ListChats,
        "read_messages" => McpTool::ReadMessages {
            chat: text("chat")?,
            limit: limit(),
            before: arguments.get("before").and_then(|before| {
                Some((
                    before.get("timestamp")?.as_i64()?,
                    before.get("id")?.as_str()?.to_owned(),
                ))
            }),
        },
        "search_messages" => McpTool::SearchMessages {
            query: text("query")?,
            limit: limit(),
        },
        "send_message" => McpTool::SendMessage {
            chat: text("chat")?,
            text: text("text")?,
        },
        other => return Err(format!("unknown tool: {other}")),
    };
    Ok(McpCall { account, tool })
}

/// The tools as a client sees them.
fn tool_definitions() -> Vec<Tool> {
    let account = serde_json::json!({
        "type": "string",
        "description": "The linked account's id; the active account when left out."
    });
    vec![
        tool(
            "list_chats",
            "Lists the account's chats with their latest activity.",
            serde_json::json!({
                "type": "object",
                "properties": { "account_id": account }
            }),
        ),
        tool(
            "read_messages",
            "Reads one chat's messages, newest page first, without marking them read.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "chat": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": MAX_LIMIT },
                    "before": {
                        "type": "object",
                        "description": "Ends the page before this message.",
                        "properties": {
                            "timestamp": { "type": "integer" },
                            "id": { "type": "string" }
                        },
                        "required": ["timestamp", "id"]
                    },
                    "account_id": account
                },
                "required": ["chat"]
            }),
        ),
        tool(
            "search_messages",
            "Searches the archive for messages matching a query.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": MAX_LIMIT },
                    "account_id": account
                },
                "required": ["query"]
            }),
        ),
        tool(
            "send_message",
            "Sends a text message to one chat of the account.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "chat": { "type": "string" },
                    "text": { "type": "string" },
                    "account_id": account
                },
                "required": ["chat", "text"]
            }),
        ),
    ]
}

/// One tool definition; `schema` is its input JSON Schema.
fn tool(name: &'static str, description: &'static str, schema: Value) -> Tool {
    let mut definition = Tool::default();
    definition.name = name.into();
    definition.description = Some(description.into());
    definition.input_schema = Arc::new(schema.as_object().cloned().unwrap_or_default());
    definition
}
