//! The MCP server and the bridge between it and the worker.
//!
//! The server queues a call with [`Bridge::submit`] and the window takes the
//! queued calls with [`Bridge::drain`], answering each on its own channel. A
//! client reaches the server over loopback with the token.

use rmcp::{
    ServiceExt,
    model::{CallToolRequestParams, ClientConfig, ContentBlock},
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::json;
use tokio::sync::oneshot;
use zapfast::mcp::{Bridge, Handle, McpCall, McpServer, McpTool};

const TOKEN: &str = "test-token";

/// Installs the crypto provider reqwest's rustls needs outside the app.
fn crypto_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

fn start(bridge: Bridge) -> Handle {
    McpServer::start(bridge, 0, TOKEN.to_owned()).expect("the server starts")
}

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

#[tokio::test]
async fn wrong_token_is_401() {
    crypto_provider();
    let handle = start(Bridge::default());
    let response = reqwest::Client::new()
        .post(format!("http://{}/mcp", handle.addr()))
        .header("Authorization", "Bearer wrong")
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .body(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"1.0"}}}"#,
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::UNAUTHORIZED);
    handle.shutdown().await;
}

#[tokio::test]
async fn binds_loopback_only() {
    let handle = start(Bridge::default());
    assert!(handle.addr().ip().is_loopback(), "{}", handle.addr());
    handle.shutdown().await;
}

#[tokio::test]
async fn tools_list_and_call_round_trip() {
    crypto_provider();
    let bridge = Bridge::default();
    let handle = start(bridge.clone());
    let answering = tokio::spawn(async move {
        loop {
            for (call, reply) in bridge.drain() {
                let answer = match call.tool {
                    McpTool::ListChats => Ok(json!([{ "id": "chat-1" }])),
                    _ => Err("unexpected tool".to_owned()),
                };
                let _ = reply.send(answer);
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    });

    let transport = StreamableHttpClientTransport::from_config(
        StreamableHttpClientTransportConfig::with_uri(format!("http://{}/mcp", handle.addr()))
            .auth_header(TOKEN),
    );
    let client = ClientConfig::default().serve(transport).await.unwrap();

    let listed = client.list_tools(Default::default()).await.unwrap();
    let names: Vec<String> = listed
        .tools
        .iter()
        .map(|tool| tool.name.to_string())
        .collect();
    assert_eq!(
        names,
        [
            "list_chats",
            "read_messages",
            "search_messages",
            "send_message",
            "set_typing",
            "send_image"
        ]
    );
    let send = listed
        .tools
        .iter()
        .find(|tool| tool.name == "send_message")
        .unwrap();
    let send_schema = send.input_schema.as_ref();
    let send_props = send_schema.get("properties").unwrap();
    assert_eq!(
        send_props.get("reply_to").unwrap().get("type").unwrap(),
        "string"
    );
    assert_eq!(
        send_schema.get("required").unwrap(),
        &json!(["chat", "text"])
    );
    let typing = listed
        .tools
        .iter()
        .find(|tool| tool.name == "set_typing")
        .unwrap();
    let typing_schema = typing.input_schema.as_ref();
    assert_eq!(
        typing_schema.get("required").unwrap(),
        &json!(["chat", "composing"])
    );
    let typing_props = typing_schema.get("properties").unwrap();
    assert_eq!(
        typing_props.get("chat").unwrap().get("type").unwrap(),
        "string"
    );
    assert_eq!(
        typing_props.get("composing").unwrap().get("type").unwrap(),
        "boolean"
    );
    let image = listed
        .tools
        .iter()
        .find(|tool| tool.name == "send_image")
        .unwrap();
    let image_schema = image.input_schema.as_ref();
    let image_props = image_schema.get("properties").unwrap();
    for property in ["chat", "data", "mime", "caption"] {
        assert_eq!(
            image_props.get(property).unwrap().get("type").unwrap(),
            "string"
        );
    }
    assert_eq!(
        image_props.get("data").unwrap().get("maxLength").unwrap(),
        &json!(3_000_000)
    );
    assert_eq!(
        image_props
            .get("caption")
            .unwrap()
            .get("maxLength")
            .unwrap(),
        &json!(200)
    );
    assert!(
        image_props
            .get("caption")
            .unwrap()
            .get("description")
            .and_then(|description| description.as_str())
            .is_some_and(|description| !description.is_empty()),
        "caption must carry a description"
    );
    assert_eq!(
        image_props.get("mime").unwrap().get("enum").unwrap(),
        &json!(["image/png", "image/jpeg", "image/webp"])
    );
    assert_eq!(
        image_schema.get("required").unwrap(),
        &json!(["chat", "data", "mime"])
    );

    let result = client
        .call_tool(CallToolRequestParams::new("list_chats"))
        .await
        .unwrap();
    let text = result.content.iter().find_map(|block| match block {
        ContentBlock::Text(text) => Some(text.text.clone()),
        _ => None,
    });
    assert!(text.unwrap().contains("chat-1"));

    client.cancel().await.unwrap();
    answering.abort();
    handle.shutdown().await;
}

#[tokio::test]
async fn shutdown_frees_the_port() {
    let first = McpServer::start(Bridge::default(), 0, TOKEN.to_owned()).unwrap();
    let port = first.addr().port();
    first.shutdown().await;
    let second = McpServer::start(Bridge::default(), port, TOKEN.to_owned())
        .expect("the freed port binds again");
    second.shutdown().await;
}

#[tokio::test]
async fn a_failed_start_is_recorded_on_the_bridge() {
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let bridge = Bridge::default();
    let orders = zapfast::mcp::spawn_thread(bridge.clone());
    orders
        .send(zapfast::mcp::McpControl::Start {
            port,
            token: TOKEN.to_owned(),
        })
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut error = None;
    while std::time::Instant::now() < deadline {
        if let Some(message) = bridge.take_error() {
            error = Some(message);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let _ = orders.send(zapfast::mcp::McpControl::Stop);
    assert!(
        error.is_some(),
        "the busy port is reported, not panicked on"
    );
}
