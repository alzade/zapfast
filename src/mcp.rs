//! The bridge between the local MCP server and the worker.
//!
//! The server runs beside the window; the window drains queued tool calls
//! and hands each to its account's backend, which answers on the call's own
//! channel.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokio::sync::oneshot;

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
}

impl Bridge {
    /// Queues `call` and returns the channel its answer arrives on.
    pub fn submit(&self, call: McpCall) -> oneshot::Receiver<McpReply> {
        let (reply, answer) = oneshot::channel();
        self.queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push_back((call, reply));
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
