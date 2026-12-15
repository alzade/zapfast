//! JSON forms of the app's own types, as the MCP tools return them.

use serde_json::{Value, json};

use crate::model::{Chat, Content, Message};

/// A chat as `list_chats` returns it.
pub fn chat_json(chat: &Chat) -> Value {
    let last = chat.last.as_ref().map(|last| {
        json!({
            "text": last.full,
            "from_me": last.from_me,
            // A last message carries no time of its own; the chat's activity
            // is its latest message's timestamp.
            "timestamp": chat.last_activity,
        })
    });
    json!({
        "id": chat.id.as_str(),
        "name": chat.name,
        "kind": kind_json(&chat.kind),
        "unread": chat.unread,
        "archived": chat.archived,
        "pinned": chat.pinned,
        "last_activity": chat.last_activity,
        "last": last,
    })
}

/// A message as the read and search tools return it: its text for text
/// messages, the media kind for media (never a file path), and a marker for
/// content that cannot be read.
pub fn message_json(message: &Message) -> Value {
    let mut value = json!({
        "id": message.id,
        "chat": message.chat.as_str(),
        "sender": message.sender,
        "sender_name": message.sender_name,
        "from_me": message.from_me,
        "timestamp": message.timestamp,
    });
    let object = value.as_object_mut().expect("the value above is an object");
    match &message.content {
        Content::Text { text, .. } => {
            object.insert("text".into(), json!(text));
        }
        Content::Unsupported { .. } => {
            object.insert("unreadable".into(), json!(true));
        }
        content => {
            // The content enum's own tag names each kind, so a kind added
            // upstream needs no change here.
            let kind = serde_json::to_value(content)
                .ok()
                .and_then(|value| value.get("kind").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_else(|| "other".to_owned());
            object.insert("media".into(), json!(kind));
        }
    }
    value
}

/// The chat kind by the enum's own serde name, so a kind added upstream
/// needs no change here.
fn kind_json(kind: &crate::model::ChatKind) -> Value {
    serde_json::to_value(kind).unwrap_or_else(|_| json!("unknown"))
}
