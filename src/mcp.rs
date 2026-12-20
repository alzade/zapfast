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
    SendMessage {
        chat: String,
        text: String,
        reply_to: Option<String>,
    },
    /// Shows or clears the typing indicator in a chat.
    SetTyping { chat: String, composing: bool },
    /// Sends an image to a chat.
    SendImage {
        chat: String,
        data: String,
        mime: String,
        caption: Option<String>,
    },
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
    /// Why the server last failed to start, for the window to show once.
    start_error: Arc<Mutex<Option<String>>>,
}

impl Bridge {
    /// A bridge that wakes `waker` on every submission.
    pub fn with_waker(waker: crate::backend::Waker) -> Self {
        Self {
            queue: Default::default(),
            wake: Some(waker),
            start_error: Default::default(),
        }
    }

    /// Notes why the server failed to start, for the window to surface.
    pub fn record_error(&self, message: String) {
        if let Ok(mut slot) = self.start_error.lock() {
            *slot = Some(message);
        }
    }

    /// Takes the last recorded start failure, if any.
    pub fn take_error(&self) -> Option<String> {
        self.start_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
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

/// A fresh server token: 32 random bytes, hex. `None` when the system
/// random source refuses, so callers stay stopped rather than start open.
pub fn generate_token() -> Option<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).ok()?;
    Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Whether the app is locked, shared with each worker so a call queued
/// before a lock still refuses its send when the worker runs it.
pub type LockGate = Arc<std::sync::atomic::AtomicBool>;

/// A fresh, unlocked gate.
pub fn new_lock_gate() -> LockGate {
    Arc::new(std::sync::atomic::AtomicBool::new(false))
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
                                    log::error!("the MCP server did not start: {error}");
                                    bridge.record_error(format!(
                                        "the MCP server did not start: {error}"
                                    ));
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
        Ok(ListToolsResult::with_all_items(tool_definitions()))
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
            McpTool::SendMessage { .. } | McpTool::SendImage { .. } => SEND_TIMEOUT,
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

/// One call from the MCP name and arguments a client sent. Arguments are
/// validated strictly: a wrongly typed or hollow value is an error, never a
/// silent fallback to the active account or a first page.
fn parse_call(
    name: &str,
    arguments: Option<&serde_json::Map<String, Value>>,
) -> Result<McpCall, String> {
    let empty = serde_json::Map::new();
    let arguments = arguments.unwrap_or(&empty);
    let account = match arguments.get("account_id") {
        None => None,
        Some(Value::String(id)) if valid_id(id) => Some(id.clone()),
        Some(_) => return Err("account_id must be a non-empty string".to_owned()),
    };
    let text = |key: &str, max: usize| -> Result<String, String> {
        let value = arguments
            .get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{key} is required"))?;
        if value.trim().is_empty() {
            return Err(format!("{key} must not be empty"));
        }
        if value.chars().count() > max {
            return Err(format!("{key} is too long"));
        }
        Ok(value.to_owned())
    };
    let limit = || -> Result<usize, String> {
        match arguments.get("limit") {
            None => Ok(DEFAULT_LIMIT),
            Some(value) => value
                .as_u64()
                .map(|limit| {
                    usize::try_from(limit)
                        .unwrap_or(MAX_LIMIT)
                        .clamp(1, MAX_LIMIT)
                })
                .ok_or_else(|| "limit must be an integer".to_owned()),
        }
    };
    let before = || -> Result<Option<(i64, String)>, String> {
        match arguments.get("before") {
            None => Ok(None),
            Some(before) => {
                let timestamp = before
                    .get("timestamp")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "before.timestamp must be an integer".to_owned())?;
                let id = before
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|id| valid_id(id))
                    .ok_or_else(|| "before.id must be a non-empty string".to_owned())?;
                Ok(Some((timestamp, id.to_owned())))
            }
        }
    };
    let reply_to = || -> Result<Option<String>, String> {
        match arguments.get("reply_to") {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(id))
                if !id.trim().is_empty() && id.trim().chars().count() <= 128 =>
            {
                Ok(Some(id.trim().to_owned()))
            }
            Some(_) => {
                Err("reply_to must be a non-empty string of at most 128 characters".to_owned())
            }
        }
    };
    let caption = || -> Result<Option<String>, String> {
        match arguments.get("caption") {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(caption))
                if !caption.trim().is_empty() && caption.trim().chars().count() <= 200 =>
            {
                Ok(Some(caption.trim().to_owned()))
            }
            Some(_) => {
                Err("caption must be a non-empty string of at most 200 characters".to_owned())
            }
        }
    };
    let tool = match name {
        "list_chats" => McpTool::ListChats,
        "read_messages" => McpTool::ReadMessages {
            chat: text("chat", 256)?,
            limit: limit()?,
            before: before()?,
        },
        "search_messages" => McpTool::SearchMessages {
            query: text("query", 256)?,
            limit: limit()?,
        },
        "send_message" => McpTool::SendMessage {
            chat: text("chat", 256)?,
            text: text("text", 4096)?,
            reply_to: reply_to()?,
        },
        "set_typing" => McpTool::SetTyping {
            chat: text("chat", 256)?,
            composing: match arguments.get("composing") {
                None => return Err("composing is required".to_owned()),
                Some(Value::Bool(composing)) => *composing,
                Some(_) => return Err("composing must be a boolean".to_owned()),
            },
        },
        "send_image" => {
            let mime = text("mime", 32)?;
            if !matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/webp") {
                return Err("mime must be image/png, image/jpeg, or image/webp".to_owned());
            }
            McpTool::SendImage {
                chat: text("chat", 256)?,
                data: text("data", 3_000_000)?,
                mime,
                caption: caption()?,
            }
        }
        other => return Err(format!("unknown tool: {other}")),
    };
    Ok(McpCall { account, tool })
}

/// Whether an id from a client is a usable short identifier.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().count() <= 128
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
                    "reply_to": {
                        "type": "string",
                        "description": "Id of a message in the same chat to quote."
                    },
                    "account_id": account
                },
                "required": ["chat", "text"]
            }),
        ),
        tool(
            "set_typing",
            "Shows or clears the typing indicator in one chat.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "chat": { "type": "string" },
                    "composing": { "type": "boolean" },
                    "account_id": account
                },
                "required": ["chat", "composing"]
            }),
        ),
        tool(
            "send_image",
            "Sends an image to one chat of the account.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "chat": { "type": "string" },
                    "data": {
                        "type": "string",
                        "description": "The image file in base64.",
                        "maxLength": 3_000_000
                    },
                    "mime": {
                        "type": "string",
                        "enum": ["image/png", "image/jpeg", "image/webp"]
                    },
                    "caption": {
                        "type": "string",
                        "description": "Optional caption, at most 200 characters.",
                        "maxLength": 200
                    },
                    "account_id": account
                },
                "required": ["chat", "data", "mime"]
            }),
        ),
    ]
}

/// One tool definition; `schema` is its input JSON Schema.
fn tool(name: &'static str, description: &'static str, schema: Value) -> Tool {
    Tool::new(
        name,
        description,
        Arc::new(schema.as_object().cloned().unwrap_or_default()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(name: &str, value: serde_json::Value) -> Result<McpCall, String> {
        parse_call(name, value.as_object())
    }

    #[test]
    fn valid_calls_parse() {
        let parsed = call("list_chats", json!(null)).unwrap();
        assert_eq!(parsed.account, None);
        assert!(matches!(parsed.tool, McpTool::ListChats));

        let parsed = call(
            "read_messages",
            json!({"chat": "1@s.whatsapp.net", "before": {"timestamp": 5, "id": "m1"}}),
        )
        .unwrap();
        match &parsed.tool {
            McpTool::ReadMessages {
                before: Some((5, id)),
                ..
            } => assert_eq!(id, "m1"),
            other => panic!("expected the before cursor, got {other:?}"),
        }
    }

    #[test]
    fn wrongly_typed_account_is_an_error_not_the_active_account() {
        let error = call("list_chats", json!({"account_id": 123})).unwrap_err();
        assert!(error.contains("account_id"), "{error}");
        let error = call("list_chats", json!({"account_id": ""})).unwrap_err();
        assert!(error.contains("account_id"), "{error}");
    }

    #[test]
    fn malformed_before_is_an_error_not_a_first_page() {
        let error = call(
            "read_messages",
            json!({"chat": "1@s.whatsapp.net", "before": {"timestamp": 5}}),
        )
        .unwrap_err();
        assert!(error.contains("before"), "{error}");
        let error = call(
            "read_messages",
            json!({"chat": "1@s.whatsapp.net", "before": "soon"}),
        )
        .unwrap_err();
        assert!(error.contains("before"), "{error}");
    }

    #[test]
    fn empty_and_overlong_texts_are_errors() {
        assert!(
            call(
                "send_message",
                json!({"chat": "1@s.whatsapp.net", "text": "  "})
            )
            .is_err()
        );
        assert!(
            call(
                "send_message",
                json!({"chat": "1@s.whatsapp.net", "text": "x".repeat(4097)})
            )
            .is_err()
        );
        assert!(call("search_messages", json!({"query": ""})).is_err());
        assert!(call("read_messages", json!({"chat": "x".repeat(257)})).is_err());
    }

    #[test]
    fn limit_must_be_an_integer_and_clamps() {
        assert!(call("search_messages", json!({"query": "hi", "limit": "many"})).is_err());
        let parsed = call("search_messages", json!({"query": "hi", "limit": 99999})).unwrap();
        assert!(matches!(
            parsed.tool,
            McpTool::SearchMessages {
                limit: MAX_LIMIT,
                ..
            }
        ));
    }

    #[test]
    fn token_compare_accepts_only_the_token() {
        assert!(tokens_match("secret", "secret"));
        assert!(!tokens_match("secret", "secre"));
        assert!(!tokens_match("secret", ""));
        assert!(!tokens_match("", "secret"));
    }

    #[test]
    fn reply_to_parses_and_is_strict() {
        let parsed = call(
            "send_message",
            json!({"chat": "c", "text": "hi", "reply_to": "m1"}),
        )
        .unwrap();
        assert!(
            matches!(parsed.tool, McpTool::SendMessage { reply_to: Some(ref id), .. } if id == "m1")
        );
        let tanpa = call("send_message", json!({"chat": "c", "text": "hi"})).unwrap();
        assert!(matches!(
            tanpa.tool,
            McpTool::SendMessage { reply_to: None, .. }
        ));
        let null = call(
            "send_message",
            json!({"chat": "c", "text": "hi", "reply_to": null}),
        )
        .unwrap();
        assert!(matches!(
            null.tool,
            McpTool::SendMessage { reply_to: None, .. }
        ));
        let padded = call(
            "send_message",
            json!({"chat": "c", "text": "hi", "reply_to": " m1 "}),
        )
        .unwrap();
        assert!(
            matches!(padded.tool, McpTool::SendMessage { reply_to: Some(ref id), .. } if id == "m1")
        );
        for bad in [
            json!({"chat": "c", "text": "hi", "reply_to": 5}),
            json!({"chat": "c", "text": "hi", "reply_to": "  "}),
            json!({"chat": "c", "text": "hi", "reply_to": "x".repeat(129)}),
        ] {
            assert_eq!(
                call("send_message", bad).unwrap_err(),
                "reply_to must be a non-empty string of at most 128 characters"
            );
        }
    }

    #[test]
    fn set_typing_parses_and_requires_boolean() {
        let parsed = call("set_typing", json!({"chat": "c", "composing": true})).unwrap();
        assert!(matches!(
            parsed.tool,
            McpTool::SetTyping {
                composing: true,
                ..
            }
        ));
        assert_eq!(
            call("set_typing", json!({"chat": "c"})).unwrap_err(),
            "composing is required"
        );
        assert_eq!(
            call("set_typing", json!({"chat": "c", "composing": "yes"})).unwrap_err(),
            "composing must be a boolean"
        );
    }

    #[test]
    fn send_image_parses_allowed_mimes_and_requires_data() {
        for mime in ["image/png", "image/jpeg", "image/webp"] {
            let parsed = call(
                "send_image",
                json!({
                    "chat": "1@s.whatsapp.net",
                    "data": "aGVsbG8=",
                    "mime": mime,
                    "caption": "Look"
                }),
            )
            .unwrap_or_else(|error| panic!("{mime} should be accepted: {error}"));
            assert_eq!(parsed.account, None);
            assert_eq!(
                parsed.tool,
                McpTool::SendImage {
                    chat: "1@s.whatsapp.net".to_owned(),
                    data: "aGVsbG8=".to_owned(),
                    mime: mime.to_owned(),
                    caption: Some("Look".to_owned()),
                }
            );
        }
        let without_caption = call(
            "send_image",
            json!({"chat": "c", "data": "aGVsbG8=", "mime": "image/png"}),
        )
        .unwrap();
        assert_eq!(
            without_caption.tool,
            McpTool::SendImage {
                chat: "c".to_owned(),
                data: "aGVsbG8=".to_owned(),
                mime: "image/png".to_owned(),
                caption: None,
            }
        );
        let null_caption = call(
            "send_image",
            json!({"chat": "c", "data": "aGVsbG8=", "mime": "image/png", "caption": null}),
        )
        .unwrap();
        assert!(matches!(
            null_caption.tool,
            McpTool::SendImage { caption: None, .. }
        ));
    }

    #[test]
    fn send_image_caption_is_measured_after_trimming() {
        let padded = format!("  {}  ", "x".repeat(200));
        let parsed = call(
            "send_image",
            json!({"chat": "c", "data": "aGVsbG8=", "mime": "image/png", "caption": padded}),
        )
        .unwrap();
        assert_eq!(
            parsed.tool,
            McpTool::SendImage {
                chat: "c".to_owned(),
                data: "aGVsbG8=".to_owned(),
                mime: "image/png".to_owned(),
                caption: Some("x".repeat(200)),
            }
        );
        let overlong = format!("  {}  ", "x".repeat(201));
        let error = call(
            "send_image",
            json!({"chat": "c", "data": "aGVsbG8=", "mime": "image/png", "caption": overlong}),
        )
        .unwrap_err();
        assert!(error.contains("caption"), "{error}");
    }

    #[test]
    fn send_image_rejects_bad_mime_data_and_caption() {
        for mime in ["image/gif", "image/svg+xml", "text/plain", ""] {
            let error = call(
                "send_image",
                json!({"chat": "c", "data": "aGVsbG8=", "mime": mime}),
            )
            .unwrap_err();
            assert!(error.contains("mime"), "{mime}: {error}");
        }
        for arguments in [
            json!({"chat": "c", "mime": "image/png"}),
            json!({"chat": "c", "data": "", "mime": "image/png"}),
            json!({"chat": "c", "data": "x".repeat(3_000_001), "mime": "image/png"}),
        ] {
            let error = call("send_image", arguments).unwrap_err();
            assert!(error.contains("data"), "{error}");
        }
        for caption in [json!(5), json!(""), json!("  "), json!("x".repeat(201))] {
            let error = call(
                "send_image",
                json!({
                    "chat": "c",
                    "data": "aGVsbG8=",
                    "mime": "image/png",
                    "caption": caption
                }),
            )
            .unwrap_err();
            assert!(error.contains("caption"), "{error}");
        }
    }
}
