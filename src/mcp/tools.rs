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
    let mut object = serde_json::Map::new();
    object.insert("id".into(), json!(message.id));
    object.insert("chat".into(), json!(message.chat.as_str()));
    object.insert("sender".into(), json!(message.sender));
    object.insert("sender_name".into(), json!(message.sender_name));
    object.insert("from_me".into(), json!(message.from_me));
    object.insert("timestamp".into(), json!(message.timestamp));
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
    Value::Object(object)
}

/// The chat kind by the enum's own serde name, so a kind added upstream
/// needs no change here.
fn kind_json(kind: &crate::model::ChatKind) -> Value {
    serde_json::to_value(kind).unwrap_or_else(|_| json!("unknown"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Delivery, Media, MediaState};

    fn message(content: Content) -> Message {
        Message {
            id: "m1".into(),
            chat: "1@s.whatsapp.net".into(),
            sender: "1@s.whatsapp.net".into(),
            sender_name: None,
            from_me: false,
            timestamp: 10,
            content,
            status: Delivery::Delivered,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            history_order: None,
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        }
    }

    #[test]
    fn every_content_kind_maps_without_panicking() {
        let text = message_json(&message(Content::Text {
            text: "Halo".into(),
            preview: None,
        }));
        assert_eq!(text["text"], "Halo");

        let unreadable = message_json(&message(Content::Unsupported {
            what: "sealed".into(),
        }));
        assert_eq!(unreadable["unreadable"], true);

        let image = message_json(&message(Content::Image {
            caption: None,
            media: Media {
                mime: "image/jpeg".into(),
                size: 7,
                width: None,
                height: None,
                album: None,
                path: None,
                state: MediaState::Idle,
            },
            motion: None,
        }));
        assert_eq!(image["media"], "image");
    }
}
