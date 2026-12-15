//! The bridge between the MCP server and the worker.
//!
//! The server queues a call with [`Bridge::submit`] and the window takes the
//! queued calls with [`Bridge::drain`], answering each on its own channel.

use serde_json::json;
use tokio::sync::oneshot;
use zapfast::mcp::{Bridge, McpCall, McpTool};

#[tokio::test]
async fn submit_then_drain_returns_call_with_reply_channel() {
    let bridge = Bridge::default();
    let reply: oneshot::Receiver<_> = bridge.submit(McpCall {
        account: None,
        tool: McpTool::ListChats,
    });
    let drained = bridge.drain();
    assert_eq!(drained.len(), 1);
    let (call, sender) = drained.into_iter().next().unwrap();
    assert_eq!(call.account, None);
    assert!(matches!(call.tool, McpTool::ListChats));
    sender.send(Ok(json!([]))).unwrap();
    assert_eq!(reply.await.unwrap(), Ok(json!([])));
}
