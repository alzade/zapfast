> **DIARSIPKAN 2026-12-19:** Digabung ke `zapfast/docs/superpowers/plans/2026-12-19-master-cs-zapfast.md`. Rencana aktif ada di file itu.

﻿# Quote Pesan dan Indikator Mengetik Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** ZapFast MCP dapat mengirim pesan dengan quote dan status mengetik, lalu CS memakainya untuk balasan pelanggan.

**Architecture:** ZapFast menambah `reply_to` opsional pada `send_message` dan tool `set_typing`. CS memakai satu helper kirim yang membungkus typing, memecah bubble, dan memasang `reply_to` pada bubble pertama. Notifikasi owner tidak pernah memakai quote atau typing.

**Tech Stack:** Rust (ZapFast, rmcp, tokio), Python 3.12 stdlib (CS), WhatsApp via ZapFast.

**Spec:** Permintaan user 2026-12-19: quote pesan pelanggan dan indikator mengetik, tanpa mengubah kode aplikasi KringKASIR. Kontrak integrasi ada di `zapfast/AGENTS.md` bagian "Integrasi CS KringKASIR (quote dan indikator mengetik)".

## Konteks yang sudah disiapkan

- Aturan CS sudah diubah: integrasi ZapFast boleh diubah hanya untuk quote dan indikator mengetik (`cs/.opencode/agents/cs.md`, `cs/persona.md`, `cs/topik.md`).
- Kontrak integrasi sudah dicatat di `zapfast/AGENTS.md`.
- `cs/knowledge` sudah dipisah per platform; `load_knowledge` membaca subfolder.

## Global Constraints

- Kode aplikasi KringKASIR (Android, Desktop, Companion, Windows) tidak boleh diubah.
- Perubahan ZapFast hanya untuk quote dan indikator mengetik.
- Nama tool dan argumen MCP harus kompatibel dengan klien lama; `reply_to` opsional.
- Jangan mencatat isi pesan, nomor telepon, token, atau kunci di log.
- Kiriman CS tetap mengikuti aturan: bubble 2-4 kalimat, tanpa tanda seru, tautan resmi saja.
- `set_typing` tidak mengirim read receipt dan tidak menulis pesan ke arsip.

## Review Focus

- Quote dipasang di bubble pertama saja, bukan setiap bubble.
- `reply_to` yang tidak ada di arsip menjadi tool error, bukan kiriman tanpa quote.
- `set_typing(false)` tetap dipanggil saat pengiriman gagal.
- Kegagalan `set_typing` tidak menggagalkan balasan pelanggan.
- Notifikasi owner tidak pernah memakai `reply_to` atau `set_typing`.
- Klien MCP lama tetap berfungsi tanpa `reply_to`.

---

### Task 1: Skema dan parsing MCP ZapFast

**Files:**
- Modify: `src/mcp.rs` (`McpTool`, `parse_call`)
- Test: `src/mcp.rs` modul `tests`

**Interfaces:**
- Produces: `McpTool::SendMessage { chat: String, text: String, reply_to: Option<String> }`
- Produces: `McpTool::SetTyping { chat: String, composing: bool }`

- [ ] **Step 1: Tulis test yang gagal**

```rust
#[test]
fn reply_to_parses_and_is_strict() {
    let parsed = call("send_message", json!({"chat": "c", "text": "hi", "reply_to": "m1"})).unwrap();
    assert!(matches!(parsed.tool, McpTool::SendMessage { reply_to: Some(ref id), .. } if id == "m1"));
    let tanpa = call("send_message", json!({"chat": "c", "text": "hi"})).unwrap();
    assert!(matches!(tanpa.tool, McpTool::SendMessage { reply_to: None, .. }));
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
    assert!(matches!(parsed.tool, McpTool::SetTyping { composing: true, .. }));
    assert_eq!(call("set_typing", json!({"chat": "c"})).unwrap_err(), "composing is required");
    assert_eq!(
        call("set_typing", json!({"chat": "c", "composing": "yes"})).unwrap_err(),
        "composing must be a boolean"
    );
}
```

- [ ] **Step 2: Jalankan test dan pastikan gagal**

Run: `cargo test --locked --lib mcp::tests`
Expected: FAIL karena `reply_to` dan `SetTyping` belum ada.

- [ ] **Step 3: Implementasi**

- Tambah `reply_to: Option<String>` pada `McpTool::SendMessage` dan varian `SetTyping { chat: String, composing: bool }`.
- `send_message`: `reply_to` tidak ada -> `None`; string yang setelah trim non-kosong dan panjang <= 128 -> `Some`; selain itu `Err("reply_to must be a non-empty string of at most 128 characters")`.
- `set_typing`: `chat` lewat `text("chat", 256)?`; `composing` wajib boolean. Hilang -> `Err("composing is required")`; tipe salah -> `Err("composing must be a boolean")`.

- [ ] **Step 4: Jalankan test dan pastikan lolos**

Run: `cargo test --locked --lib mcp::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/mcp.rs
git commit -m "feat(mcp): tambah reply_to dan set_typing"
```

---

### Task 2: Definisi tool dan daftar tool integrasi

**Files:**
- Modify: `src/mcp.rs` (`tool_definitions`)
- Test: `tests/mcp.rs`

**Interfaces:**
- Consumes: `McpTool` dari Task 1.
- Produces: daftar tool `["list_chats", "read_messages", "search_messages", "send_message", "set_typing"]`.

- [ ] **Step 1: Perbarui test**

Di `tests/mcp.rs`:

```rust
assert_eq!(
    names,
    ["list_chats", "read_messages", "search_messages", "send_message", "set_typing"]
);
let send = listed.tools.iter().find(|tool| tool.name == "send_message").unwrap();
let send_schema = send.input_schema.as_ref();
let send_props = send_schema.get("properties").unwrap();
assert_eq!(send_props.get("reply_to").unwrap().get("type").unwrap(), "string");
assert_eq!(send_schema.get("required").unwrap(), &serde_json::json!(["chat", "text"]));
let typing = listed.tools.iter().find(|tool| tool.name == "set_typing").unwrap();
let typing_schema = typing.input_schema.as_ref();
assert_eq!(typing_schema.get("required").unwrap(), &serde_json::json!(["chat", "composing"]));
let typing_props = typing_schema.get("properties").unwrap();
assert_eq!(typing_props.get("chat").unwrap().get("type").unwrap(), "string");
assert_eq!(typing_props.get("composing").unwrap().get("type").unwrap(), "boolean");
```

- [ ] **Step 2: Jalankan test dan pastikan gagal**

Run: `cargo test --locked --test mcp`
Expected: FAIL karena `set_typing` dan `reply_to` belum ada.

- [ ] **Step 3: Implementasi**

- `send_message`: tambah properti `reply_to` bertipe string.
- Tambah tool `set_typing` dengan properti `chat` (string) dan `composing` (boolean), keduanya wajib.

- [ ] **Step 4: Jalankan test dan pastikan lolos**

Run: `cargo test --locked --test mcp`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/mcp.rs tests/mcp.rs
git commit -m "feat(mcp): definisikan reply_to dan set_typing"
```

---

### Task 3: Jalur worker untuk quote

**Files:**
- Modify: `src/backend/worker.rs` (match `McpTool::SendMessage`)
- Test: `src/backend/worker.rs`

**Interfaces:**
- Consumes: `McpTool::SendMessage { reply_to }` dari Task 1.
- Produces: `send_text(chat, text, reply_to.map(crate::model::ReplyTarget::from), Vec::new(), None)`.
- Invariant: `reply_to` yang tidak bisa di-resolve tidak pernah sampai ke `send_text`; MCP membalas tool error.

- [ ] **Step 1: Tulis test yang gagal**

```rust
#[tokio::test]
async fn send_message_quote_unknown_message_is_a_tool_error() {
    let (mut worker, events, _inbox, _wa) = receipt_tests::worker();
    worker.privacy_ready = true;
    worker.archive.upsert_chat(&Chat::new(receipt_tests::PEER.to_owned(), "Fixture".to_owned())).unwrap();
    let result = ask(&mut worker, McpTool::SendMessage {
        chat: receipt_tests::PEER.to_owned(),
        text: "Halo".to_owned(),
        reply_to: Some("tidak-ada".to_owned()),
    }).await;
    assert_eq!(result, Err("reply_to message is not available in this chat".to_owned()));
    assert!(events.try_recv().is_err());
}
```

- [ ] **Step 2: Jalankan test dan pastikan gagal**

Run: `cargo test --locked --lib send_message_quote_unknown`
Expected: FAIL karena literal `SendMessage` belum punya `reply_to` (compile error).

- [ ] **Step 3: Implementasi**

Di arm `McpTool::SendMessage`, di dalam cabang `Ok(Some(_))` setelah pemeriksaan `mcp_locked` dan `archive.chat(&chat)` yang sudah ada (jangan hapus keduanya):

```rust
let target = reply_to.map(crate::model::ReplyTarget::from);
if let Some(reply) = target.as_ref() {
    if self.quote_target(&chat, Some(reply)).is_err() {
        return Err("reply_to message is not available in this chat".to_owned());
    }
}
self.send_text(chat.clone(), text, target, Vec::new(), None);
Ok(serde_json::json!({ "sent": true, "chat": chat }))
```

Perbarui literal `McpTool::SendMessage { chat, text }` di `src/backend/worker.rs` baris sekitar 30722, 30733, dan 30821 menjadi `{ chat, text, reply_to: None }`.

- [ ] **Step 4: Jalankan test dan pastikan lolos**

Run: `cargo test --locked --lib send_message`
Expected: PASS, termasuk test lama tanpa `reply_to`.

- [ ] **Step 5: Commit**

```bash
git add src/backend/worker.rs
git commit -m "feat(worker): teruskan quote dari MCP ke send_text"
```

---

### Task 4: Jalur worker untuk indikator mengetik

**Files:**
- Modify: `src/backend/worker.rs` (handler `Command::Composing` dan match `McpTool::SetTyping`)
- Test: `src/backend/worker.rs`

**Interfaces:**
- Consumes: `McpTool::SetTyping { chat, composing }`.
- Produces: `fn send_chatstate(&self, chat: &str, composing: bool) -> bool`.
- Side effect: hanya presence composing/paused; tidak menulis arsip dan tidak mengirim read receipt.

- [ ] **Step 1: Tulis test yang gagal**

```rust
#[tokio::test]
async fn set_typing_offline_reports_not_sent_without_side_effects() {
    let (mut worker, events, _inbox, _wa) = receipt_tests::worker();
    let before = worker.archive.count_messages_for_test().unwrap();
    let result = ask(&mut worker, McpTool::SetTyping {
        chat: receipt_tests::PEER.to_owned(),
        composing: true,
    }).await.unwrap();
    assert_eq!(result["ok"], false);
    assert_eq!(worker.archive.count_messages_for_test().unwrap(), before);
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn set_typing_is_refused_while_mcp_locked() {
    let (mut worker, _events, _inbox, _wa) = receipt_tests::worker();
    worker.mcp_locked.store(true, std::sync::atomic::Ordering::Relaxed);
    let result = ask(&mut worker, McpTool::SetTyping {
        chat: receipt_tests::PEER.to_owned(),
        composing: false,
    }).await;
    assert_eq!(result, Err("locked".to_owned()));
}
```

Helper `count_messages_for_test()` sudah ada di `src/archive.rs`.

- [ ] **Step 2: Jalankan test dan pastikan gagal**

Run: `cargo test --locked --lib set_typing`
Expected: FAIL karena varian belum ditangani.

- [ ] **Step 3: Implementasi**

- Ekstrak helper:

```rust
fn send_chatstate(
    &self,
    client: Option<std::sync::Arc<Client>>,
    chat: &str,
    composing: bool,
) -> bool {
    let (Some(client), Some(jid)) = (client, Self::jid_of(chat)) else {
        return false;
    };
    tokio::spawn(async move {
        let result = if composing {
            client.chatstate().send_composing(&jid).await
        } else {
            client.chatstate().send_paused(&jid).await
        };
        if let Err(error) = result {
            log::debug!("chat state not sent: {error}");
        }
    });
    true
}
```

- `Command::Composing` memanggil `self.send_chatstate(self.client.clone(), &chat, composing)` sehingga perilaku lamanya persis sama.
- `McpTool::SetTyping` memeriksa `mcp_locked` seperti `SendMessage`, lalu `Ok(serde_json::json!({"ok": self.send_chatstate(self.connected_client(), &chat, composing)}))`.
- `Client` adalah tipe yang sama dengan field `self.client` (`Option<Arc<Client>>`).

- [ ] **Step 4: Jalankan test dan pastikan lolos**

Run: `cargo test --locked --lib set_typing`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/backend/worker.rs
git commit -m "feat(worker): tambah tool set_typing lewat helper chatstate"
```

---

### Task 5: Dokumentasi tool MCP

**Files:**
- Modify: `docs/_guide/mcp-server.md`

- [ ] **Step 1: Perbarui dokumentasi**

Catat: `send_message` menerima `reply_to` opsional, harus id pesan di chat yang sama, dan gagal bila pesan tidak tersedia. `set_typing` menerima `chat` dan `composing`, membalas `{"ok": bool}` (`false` bila offline atau chat tidak dikenal), tidak menandai pesan dibaca, dan tidak menulis pesan.

Pastikan juga bagian kontrak di `AGENTS.md` ("Integrasi CS KringKASIR") ikut ter-commit, karena file itu saat ini berubah di working tree.

- [ ] **Step 2: Commit**

```bash
git add docs/_guide/mcp-server.md AGENTS.md
git commit -m "docs(mcp): catat reply_to dan set_typing"
```

---

### Task 6: CS memakai typing dan quote

**Files:**
- Modify: `cs/runner.py` (helper kirim, `_process_items`, `_send_holding_replies`)
- Modify: `cs/config.json` (`typing_indicator: true`)
- Test: `cs/tests/test_runner.py`

**Interfaces:**
- Consumes: `set_typing` dan `send_message` dengan `reply_to`.
- Produces: `Runner._set_typing(client, config, chat_id, composing) -> bool`.
- Produces: `Runner._send_customer_bubbles(client, config, chat_id, message_id, text) -> bool`.
- Produces: config `typing_indicator` (bool, default false).

- [ ] **Step 1: Tulis test yang gagal**

`FakeMcpClient.call_tool` sudah mencatat setiap call di awal. Tambahkan cabang tanpa mencatat ulang:

```python
if name == "set_typing":
    if self.typing_error is not None:
        raise self.typing_error
    return {"ok": True}
```

Tambahkan `self.typing_error = None` di `FakeMcpClient.__init__`.

Test baru di `ModeAndEscalationTest`:

```python
def test_typing_indicator_wraps_send_and_quote_first_bubble(self):
    self.mcp.add_chat("chat-1", last_activity=100)
    self.mcp.add_message("chat-1", "m1", 100, "Tanya")
    (self.base_dir / "knowledge" / "harga.md").write_text(
        "Halo jawaban satu dua tiga empat lima membantu.", encoding="utf-8"
    )
    self.model.set_output([reply_item(
        "chat-1", "m1",
        balasan="Halo jawaban satu. Ini jawaban dua. Ini jawaban tiga. Ini jawaban empat. Ini jawaban lima.",
    )])
    runner = self.make_runner(
        typing_indicator=True, reply_delay_seconds=1, reply_delay_max_seconds=1
    )
    runner.run_once()
    typing = [c["arguments"] for c in self.tool_calls("set_typing")]
    self.assertEqual([t["composing"] for t in typing], [True, False])
    sends = self.tool_calls("send_message")
    self.assertEqual(sends[0]["arguments"].get("reply_to"), "m1")
    self.assertNotIn("reply_to", sends[1]["arguments"])
    self.assertTrue(any(s > 0 for s in self.slept))

def test_typing_error_does_not_fail_reply(self):
    self.mcp.add_chat("chat-1", last_activity=100)
    self.mcp.add_message("chat-1", "m1", 100, "Halo")
    self.mcp.typing_error = McpError("unknown tool")
    self.model.set_output([reply_item("chat-1", "m1", balasan="Halo Kak.")])
    result = self.make_runner(typing_indicator=True).run_once()
    self.assertEqual(result.replied, 1)

def test_typing_paused_still_sent_when_message_fails(self):
    self.mcp.add_chat("chat-1", last_activity=100)
    self.mcp.add_message("chat-1", "m1", 100, "Halo")
    self.mcp.send_error = McpError("boom")
    self.model.set_output([reply_item("chat-1", "m1", balasan="Halo Kak.")])
    self.make_runner(typing_indicator=True).run_once()
    typing = [c["arguments"]["composing"] for c in self.tool_calls("set_typing")]
    self.assertEqual(typing, [True, False])

def test_typing_disabled_makes_no_typing_calls(self):
    self.mcp.add_chat("chat-1", last_activity=100)
    self.mcp.add_message("chat-1", "m1", 100, "Halo")
    self.model.set_output([reply_item("chat-1", "m1", balasan="Halo Kak.")])
    self.make_runner().run_once()
    self.assertEqual(self.tool_calls("set_typing"), [])

def test_invalid_typing_indicator_is_config_error(self):
    self.mcp.add_chat("chat-1", last_activity=100)
    result = self.make_runner(typing_indicator="yes").run_once()
    self.assertEqual(result.status, "config_error")

def test_typing_error_text_is_not_logged(self):
    self.mcp.add_chat("chat-1", last_activity=100)
    self.mcp.add_message("chat-1", "m1", 100, "Halo")
    self.mcp.typing_error = McpError("rahasia pelanggan 628111")
    self.model.set_output([reply_item("chat-1", "m1", balasan="Halo Kak.")])
    self.make_runner(typing_indicator=True).run_once()
    log = (self.base_dir / "state" / "runner.log").read_text(encoding="utf-8")
    self.assertIn("typing update failed: McpError", log)
    self.assertNotIn("rahasia pelanggan", log)
    self.assertNotIn("628111", log)
```

Test tambahan di `HoldingReplyTest`:

```python
def test_holding_reply_quotes_customer_and_types(self):
    self.mcp.add_chat("chat-1", last_activity=100)
    self.mcp.add_message("chat-1", "m1", 100, "Halo")
    self.model.set_output([reply_item("chat-1", "m1", jawab_ai=False, alasan="di luar topik")])
    self.make_runner(
        holding_reply=True, typing_indicator=True, escalation_mode="none"
    ).run_once()
    sends = self.tool_calls("send_message")
    self.assertEqual(sends[0]["arguments"].get("reply_to"), "m1")
    self.assertEqual(
        [c["arguments"]["composing"] for c in self.tool_calls("set_typing")],
        [True, False],
    )
```

Di `test_owner_chat_not_auto_replied_but_receives_escalation_notice` tambahkan:

```python
self.assertNotIn("reply_to", sends[0]["arguments"])
self.assertEqual(self.tool_calls("set_typing"), [])
```

- [ ] **Step 2: Jalankan test dan pastikan gagal**

Run: `python -m unittest cs.tests.test_runner.ModeAndEscalationTest -v`
Expected: FAIL karena `set_typing` belum dipanggil dan `reply_to` belum dikirim.

- [ ] **Step 3: Implementasi**

- Konstanta `TYPING_CHARS_PER_SECOND = 12.0`, `MAX_TYPING_DELAY = 8.0`.
- `typing_indicator` di `DEFAULT_CONFIG` (`False`), validasi boolean, dan `config.json` `true`.
- `_set_typing`: panggil `_call_mcp(client, "set_typing", {"chat": chat_id, "composing": composing}, config)`; `True` hanya bila hasil dict dengan `ok is True`; tangkap semua exception, log tipe error, kembalikan `False`.
- `_send_customer_bubbles`: pecah `split_reply(text)`, mulai typing bila diaktifkan, `sleep(min(len(text)/TYPING_CHARS_PER_SECOND, MAX_TYPING_DELAY))`, kirim bubble dengan `reply_to=message_id` hanya pada bubble pertama, jeda antar bubble memakai `self._reply_delay(config)` (bukan angka hardcoded), dan `set_typing(False)` di `finally` hanya bila typing sempat dimulai. Kembalikan `False` bila ada kiriman gagal.
- `_process_items` memakai helper itu untuk jalur kirim; reservasi, penyimpanan status, dan hitungan rate limit tetap di caller seperti sekarang.
- `_send_holding_replies` juga memakai helper itu dengan `message_id` pelanggan; notifikasi owner (`_notify_escalations`) tidak memakai helper dan tidak mengirim `reply_to`.

- [ ] **Step 4: Jalankan test dan pastikan lolos**

Run: `python -m unittest cs.tests.test_runner.ModeAndEscalationTest cs.tests.test_runner.HoldingReplyTest -v`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add cs/runner.py cs/config.json cs/tests/test_runner.py
git commit -m "feat(cs): pakai quote dan indikator mengetik dari ZapFast"
```

---

### Task 7: Verifikasi MCP CS

**Files:**
- Modify: `cs/tools/verify_mcp.py`
- Test: `cs/tests/test_mcp_client.py`

- [ ] **Step 1: Perbarui daftar tool dan test klien**

`verify_mcp.py`: `EXPECTED_TOOLS = ["list_chats", "read_messages", "search_messages", "send_message", "set_typing"]`, lalu:

```python
report["set_typing"] = call_tool(
    client, "set_typing", with_account({"chat": args.owner_chat, "composing": False})
)
```

Masukkan hasilnya ke `calls`, dan tambah `typing_ok` ke `checks` serta ke `report["ok"]`:

```python
"typing_ok": report["set_typing"]["result"].get("ok") is True,
```

`test_mcp_client.py`:
- `EXPECTED_TOOLS` menjadi lima tool.
- Ganti nama `test_list_tools_returns_four_tools_via_sse` menjadi `test_list_tools_returns_expected_tools_via_sse`.
- Tambah round-trip `client.call_tool("set_typing", {"chat": "owner", "composing": False})`.
- Tambah `test_set_typing_uses_read_timeout`: pola sama dengan `test_send_message_uses_send_timeout`, tetapi panggil `set_typing` dengan `read_timeout=0.1`, `send_timeout=2.0`, dan server delay 0.3; harus `McpError` timeout.

Tidak ada perubahan logika di `cs/mcp_client.py`: `set_typing` memakai read timeout karena server membalas setelah presence dijadwalkan.

- [ ] **Step 2: Jalankan test dan pastikan lolos**

Run: `python -m unittest cs.tests.test_mcp_client -v`
Expected: PASS.

- [ ] **Step 3: Commit**

```bash
git add cs/tools/verify_mcp.py cs/tests/test_mcp_client.py
git commit -m "chore(cs): verifikasi tool set_typing"
```

---

### Task 8: Verifikasi akhir

- [ ] **ZapFast:** jalankan semua check Definition of Done dan catat hasil nyata:
  `cargo fmt --all --check`,
  `cargo clippy --locked --all-targets -- -D warnings`,
  `cargo clippy --locked --all-targets --all-features -- -D warnings`,
  `cargo test --locked --all-targets`,
  `cargo test --locked --all-targets --all-features`,
  `$env:RUSTDOCFLAGS = "-D warnings"; cargo doc --locked --all-features --no-deps`,
  `cargo audit`, `cargo deny check`.
- [ ] Laporkan cakupan platform secara jujur: apa yang benar-benar dijalankan dan apa yang hanya dikompilasi.
- [ ] **CS:** `python -m unittest discover -s cs/tests -p "test_*.py"` dari root `WA`; catat jumlah test.
- [ ] **Red team:** `python cs/redteam/run.py`; catat `30 lulus, 0 gagal` dan `Jumlah send_message: 0`.
- [ ] **Smoke MCP:** `python cs/tools/verify_mcp.py` dengan token asli; catat `tools_ok`, `calls_ok`, `send_ok`.
- [ ] **Smoke manual:** kirim satu pesan uji dari nomor pelanggan, pastikan bubble pertama mengutip pesan itu dan indikator mengetik muncul lalu berhenti. Catat waktu dan hasil.

