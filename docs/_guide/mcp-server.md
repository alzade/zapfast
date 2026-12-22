---
title: Local MCP server
description: Let a program on this computer read and send your chats through ZapFast's local MCP server.
nav_order: 6
---

## What it is

ZapFast can serve a small local MCP (Model Context Protocol) server that
lets another program on this computer, such as an AI assistant you run,
read your chats and send messages through ZapFast. It is off by default,
runs only on your machine, and acts only on the accounts you have linked
in ZapFast. Message content is never sent anywhere but WhatsApp itself.

Turning it on is your decision and risk: WhatsApp's terms may forbid
automated use and may ban accounts for it.

## Turn it on

In **Settings**, open the **Local MCP server** section and switch
**Local MCP server** on. ZapFast makes a token the first time and listens
on this computer only (`127.0.0.1`), port `8971` by default. Change the
port there if another program already uses it. The **Token** row shows
the token, with **Regenerate** for a fresh one and **Copy** to put it on
the clipboard. **Copy config** copies a ready client configuration.

Switching the server off stops new connections and fails any call still
waiting to be handed to the app; a call already running finishes or times
out. While the app lock is on, every call is refused.

## Tools

- `list_chats`: the account's chats, newest activity first.
- `read_messages`: one chat's messages, newest page first. Reading marks
  nothing read and sends no receipts.
- `search_messages`: messages in the archive matching a query.
  A message that replies to another carries its quote as
  `quoted: {"id", "summary", "labelled"?}`: the quoted text, or a content
  label such as `Photo`, never the quoted sender or media.
- `send_message`: sends a text message to one chat. An optional `reply_to`
  quotes a message, given as a message id from the same chat; the call fails
  when that message is not available.
- `send_image`: sends an image to one chat. `data` is the image file in
  base64, at most 3,000,000 characters; `mime` is `image/png`, `image/jpeg`
  or `image/webp`; and an optional `caption` is at most 200 characters.
  Pictures with a side longer than 1600 pixels are scaled down. It returns
  `{"sent": true, "chat": ...}` and marks nothing read.
- `set_typing`: takes a `chat` and a `composing` boolean and shows or clears
  the typing indicator. It returns `{"ok": bool}`, which is `false` when the
  account is offline or the chat id is not valid. It marks no messages read and
  sends no message.

Every call may name an `account_id`; left out, it uses the account on
screen.

## Connect a client

Copy the config from Settings into your MCP client's configuration and
restart the client. A typical entry looks like this:

```json
{
  "mcpServers": {
    "zapfast": {
      "type": "streamable-http",
      "url": "http://127.0.0.1:8971/mcp",
      "headers": { "Authorization": "Bearer YOUR_TOKEN" }
    }
  }
}
```

A connection without the token is refused. Keep the token secret: anyone
who has it can read and send as your account through ZapFast.
