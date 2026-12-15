# ZapFast MCP Server — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Server MCP lokal di dalam ZapFast (opt-in, default mati) agar klien MCP (asisten AI) dapat mendaftar/membaca/mencari isi chat dan mengirim pesan pada akun user sendiri, melalui HTTP localhost dengan token.

**Architecture:** Modul baru `src/mcp.rs` menjalankan server rmcp (Streamable HTTP) di thread tokio sendiri, bind `127.0.0.1` saja. Handler meneruskan panggilan sebagai `Command::Mcp { call, reply: oneshot }` ke Worker akun terkait; App menguras antrean request tiap frame (pola sama seperti queue single-instance + `Waker`), memvalidasi (aktif? tidak terkunci? akun ada?), lalu Worker mengeksekusi terhadap `Archive`/whatsapp-rust dan membalas lewat oneshot. Efek samping ke UI tetap lewat `Event` biasa.

**Tech Stack:** Rust 2024, `rmcp` (crates.io, transport streamable-http), tokio yang sudah ada, `Archive` SQLCipher, UI Settings egui.

**Spec:** `docs/superpowers/specs/2026-12-09-zapfast-mcp-server-design.md` (ditulis dari brainstorming; pendekatan terpilih: **A** in-process HTTP).

## Global Constraints

- Opt-in, **default mati**; bind hanya `127.0.0.1:<port>` (default 8971), tidak pernah `0.0.0.0`.
- Token acak (pakai `getrandom` yang sudah jadi dependency), wajib sebagai header `Authorization: Bearer …`; salah/kosong → HTTP 401.
- Isi pesan TIDAK PERNAH di-log (aturan Privacy di AGENTS.md: tanpa body pesan, nomor, key, QR).
- Read tool tidak mengirim read receipt (cermin aturan `events_hidden`).
- Request DITOLAK selama app lock aktif (pola `app_lock.is_locked()` + `allowed_while_locked`, app.rs:7970/13442).
- Tidak menyentuh protobuf dari sisi UI/server; semua eksekusi di Worker (aturan arsitektur repo).
- Dependency baru hanya dari crates.io (`rmcp`); git dependency hanya dari repo maintainer (kebijakan dependency repo).
- Trunk-based di `main`, tanpa branch kecuali maintainer meminta.
- Selesai hanya bila lulus: `cargo fmt --all --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked --all-targets --all-features`, `cargo doc --locked --all-features --no-deps` dengan `-D warnings`.
- Tanpa em dash pada teks user-facing (aturan repo).

## Review Focus

1. Request MCP tiba saat app terkunci → harus ditolak, tidak dieksekusi diam-diam (Task 6, tes `mcp_rejected_while_locked`).
2. Token salah/kosong atau koneksi dari non-loopback → ditolak; server tidak pernah bind `0.0.0.0` (Task 5, tes `wrong_token_is_401`, `binds_loopback_only`).
3. `read_messages` pada chat yang sedang dibuka user → tidak boleh menandai terbaca / mengirim receipt (Task 3, tes `read_tool_sends_no_receipt`).
4. `account_id` tidak ada / akun belum ter-link → error bersih, tanpa panic dan tanpa tertukar antar-akun (Task 6, tes `unknown_account_errors`).
5. Toggle dimatikan di tengah request menggantung → request pending selesai dengan error, tidak hang, port bebas (Task 6, tes `pending_request_fails_on_disable`).

---

## File Structure

- **Create** `src/mcp.rs` — server rmcp, auth token, bridge queue (`submit`), lifecycle start/stop.
- **Create** `src/mcp/tools.rs` — definisi `McpTool`/parameter, pemetaan hasil `Chat`/`Message` → JSON.
- **Modify** `src/lib.rs` — `pub mod mcp;`
- **Modify** `src/backend.rs` — varian `Command::Mcp` + tipe `McpCall`/`McpReply` (atau di `mcp.rs`, di-re-export); `Command` saat ini hanya `#[derive(Debug)]` (backend.rs:167), bungkus oneshot bila perlu `Debug` manual.
- **Modify** `src/backend/worker.rs` — handler `Command::Mcp`: read via `Archive`, write via jalur kirim yang ada.
- **Modify** `src/settings.rs` — field `mcp_enabled: bool`, `mcp_port: u16`, `mcp_token: Option<String>` + default di `impl Default` (settings.rs:564); `#[serde(default)]` membuat berkas lama tetap terbaca.
- **Modify** `src/app.rs` — start/stop server saat setting berubah; drain antrean di samping `handle_events()` (app.rs:4081); gate app-lock.
- **Modify** `src/ui/settings.rs` — toggle, port, tampil/regenerasi token, snippet konfigurasi klien yang bisa disalin.
- **Modify** `Cargo.toml` — tambah `rmcp` dari crates.io.
- **Test** `tests/mcp.rs` — integrasi server + bridge dengan `Backend::recording()` (pola tes yang sudah ada: `commands.try_recv()`).

**Interfaces yang dipakai ulang (terverifikasi):**
- `Backend::send(&self, command: Command)` — backend.rs:2050
- `Backend::poll(&self) -> Vec<Event>` — backend.rs:2119
- `Archive::chats(&self) -> Result<Vec<Chat>>` — archive.rs:1428
- `Archive::messages(&self, chat: &str, before: Option<(i64, &str)>, limit: usize) -> Result<Vec<Message>>` — archive.rs:2105
- `Archive::search_messages(&self, needle: &str, limit: usize) -> Result<Vec<Message>>` — archive.rs:2251
- `model::Chat { id, name, kind, last_activity, unread, archived, pinned, muted_until, last, favorite, participants, locked, .. }` — model.rs:295
- `Command::SendText { chat, text, quoting, mentions, preview }` — backend.rs:219

---

### Task 1: Settings untuk MCP

**Files:**
- Modify: `src/settings.rs` (setelah `keep_running_in_background`, ±:493; `impl Default` :564)
- Test: `src/settings.rs` (unit test dalam modul)

**Interfaces:**
- Produces: `Settings { mcp_enabled: bool /*default false*/, mcp_port: u16 /*default 8971*/, mcp_token: Option<String> /*default None*/ }`

- [ ] **Step 1: Write the failing test** — `settings_without_mcp_fields_load_with_defaults`: deserialize JSON tanpa ketiga field → `mcp_enabled == false`, `mcp_port == 8971`, `mcp_token == None`; dan round-trip serialize → deserialize mempertahankan nilai.
- [ ] **Step 2: Run test to verify it fails** — `cargo test --locked settings_without_mcp_fields_load_with_defaults` → FAIL (field belum ada).
- [ ] **Step 3: Implement** tiga field + entri di `impl Default for Settings`; token dibuat lazily saat pertama diaktifkan (Task 6), bukan di sini.
- [ ] **Step 4: Run test to verify it passes.**
- [ ] **Step 5: Commit** — `feat(mcp): settings fields for local MCP server (off by default)`

### Task 2: Tipe jembatan + varian Command

**Files:**
- Create: `src/mcp.rs` (bagian tipe saja dulu: `McpTool`, `McpCall`, `McpReply`, `Bridge`)
- Modify: `src/lib.rs`, `src/backend.rs` (varian `Command::Mcp { call: McpCall, reply: oneshot::Sender<McpReply> }`)
- Test: `tests/mcp.rs`

**Interfaces:**
- Produces:
  - `enum McpTool { ListChats, ReadMessages { chat: String, limit: usize, before: Option<(i64,String)> }, SearchMessages { query: String, limit: usize }, SendMessage { chat: String, text: String } }`
  - `struct McpCall { account: Option<String>, tool: McpTool }`
  - `type McpReply = Result<serde_json::Value, String>`
  - `Bridge::submit(&self, call: McpCall) -> oneshot::Receiver<McpReply>` (clone-able, dipegang server)
  - `Bridge::drain(&self) -> Vec<(McpCall, oneshot::Sender<McpReply>)>` (dipakai App)
- Consumes: pola queue `single_instance::Queue` (Arc<Mutex<Vec<_>>>) untuk antrean.

- [ ] **Step 1: Write the failing test** — `submit_then_drain_returns_call_with_reply_channel`: submit `ListChats` → `drain()` mengembalikan call yang sama → kirim `Ok(json!([]))` lewat sender → receiver menerima.
- [ ] **Step 2: Run test to verify it fails.**
- [ ] **Step 3: Implement** tipe + `Bridge` (Arc<Mutex<VecDeque>>); tambah varian `Command::Mcp`; sesuaikan `Debug` bila derive gagal karena oneshot.
- [ ] **Step 4: Run test to verify it passes.**
- [ ] **Step 5: Commit** — `feat(mcp): bridge types and Command::Mcp variant`

### Task 3: Worker — read tools

**Files:**
- Modify: `src/backend/worker.rs` (match `Command::Mcp` di loop utama)
- Modify: `src/mcp/tools.rs` (fungsi `chat_json(&Chat)`, `message_json(&Message)`)
- Test: `src/backend/worker.rs` (unit test dengan archive fixture, kredensial mock saja)

**Interfaces:**
- Consumes: `Archive::chats/messages/search_messages` (signature di atas), `McpTool`, `McpReply`.
- Produces: JSON — chat: `{id, name, kind, unread, archived, pinned, last_activity, last: {text, from_me, timestamp}}`; pesan: `{id, chat, sender, sender_name, from_me, timestamp, text}` (text hanya untuk konten teks; media → `{media: kind}` tanpa path). Pesan terenkripsi/unsupported → `{unreadable: true}`.
- Tidak memanggil `MarkRead`/receipt apa pun (Review Focus #3).

- [ ] **Step 1: Write the failing test** — `read_tool_sends_no_receipt`: fixture archive berisi chat+pesan → kirim `Command::Mcp(ListChats)` dan `ReadMessages` → reply berisi data → pastikan TIDAK ada `Event`/command receipt yang terpicu dan status pesan tidak berubah.
- [ ] **Step 2: Run test to verify it fails.**
- [ ] **Step 3: Implement** pemetaan `Chat`/`Message` → JSON + cabang handler read di Worker.
- [ ] **Step 4: Run test to verify it passes.**
- [ ] **Step 5: Commit** — `feat(mcp): read tools in worker (list/read/search, no receipts)`

### Task 4: Worker — send tool

**Files:**
- Modify: `src/backend/worker.rs`
- Test: `src/backend/worker.rs`

**Interfaces:**
- Consumes: `Worker::send_text(&mut self, chat: ChatId, text: String, quoting: Option<ReplyTarget>, mentions: Vec<String>, preview: Option<ComposedPreview>)` (worker.rs:10763), helper yang juga dipanggil arm `Command::SendText` (worker.rs:8176). Panggil `self.send_text(chat, text, None, Vec::new(), None)`.
- **Jangan** mengonstruksi `Command::SendText` dari kode MCP. Analisis churn upstream (`docs/superpowers/specs/2026-12-09-zapfast-upstream-churn-analysis.md`) menunjukkan field varian itu sudah berubah dua kali (mentions di v0.12; tipe `quoting` + `preview` di v0.21.3), jadi satu-satunya titik adaptasi harus di dalam worker.
- Produces: reply `Ok({sent: true, chat})`; bila chat tidak dikenal → `Err("unknown chat")` tanpa panic.

- [ ] **Step 1: Write the failing test** — `send_message_replies_and_uses_existing_send_path`: dengan backend recording, `SendMessage` menghasilkan pesan terkirim lewat jalur yang sama dengan `send_text` (assert pesan tersimpan/terkirim dan tidak ada panik); chat tak dikenal → `Err`.
- [ ] **Step 2: Run test to verify it fails.**
- [ ] **Step 3: Implement** cabang `SendMessage` memanggil `self.send_text(...)` langsung (jangan duplikasi logika protobuf, jangan buat varian `Command` baru di luar `Command::Mcp`).
- [ ] **Step 4: Run test to verify it passes.**
- [ ] **Step 5: Commit** — `feat(mcp): send_message tool reuses worker send path`

### Task 5: Server rmcp + auth

**Files:**
- Modify: `src/mcp.rs` (server, middleware token, pendaftaran tool)
- Modify: `Cargo.toml` (`rmcp` crates.io dengan fitur server + streamable-http)
- Test: `tests/mcp.rs`

**Interfaces:**
- Produces: `McpServer::start(bridge: Bridge, port: u16, token: String) -> Result<Handle, McpError>`, `Handle::shutdown().await`; bind `127.0.0.1:port`; timeout reply bridge 30 dtk (read) / 60 dtk (send) → `Err("timeout")`. Tool terdaftar persis `list_chats`, `read_messages`, `search_messages`, `send_message` dengan skema parameter dari Task 2.

- [ ] **Step 1: Write the failing test** — `wrong_token_is_401`, `binds_loopback_only` (assert alamat bind), `tools_list_and_call_round_trip` (client HTTP test: `tools/list`, lalu `list_chats` dengan bridge palsu membalas `[]`).
- [ ] **Step 2: Run test to verify it fails.**
- [ ] **Step 3: Implement** dengan rmcp: router HTTP + cek header `Authorization`; handler menerjemahkan JSON params → `McpTool` → `bridge.submit(...)` → await oneshot dengan timeout.
- [ ] **Step 4: Run test to verify it passes.**
- [ ] **Step 5: Commit** — `feat(mcp): rmcp streamable-http server on loopback with token auth`

### Task 6: Wiring App (lifecycle, drain, app-lock, akun)

**Files:**
- Modify: `src/app.rs` (start/stop saat `settings.mcp_enabled` berubah; drain antrean bersebelahan dengan `handle_events()` app.rs:4081; resolusi akun: `account` eksplisit atau akun aktif via `self.accounts[index]`)
- Test: `tests/mcp.rs` (level App dengan `Backend::recording()`)

**Interfaces:**
- Consumes: `Bridge::drain`, `Account`/`Backend::send(Command::Mcp)`, `self.app_lock.is_locked()`, `Waker`.
- Produces: Perilaku — terkunci → semua reply `Err("locked")`; akun tak dikenal → `Err("unknown account")` (Review Focus #1/#4); disable di tengah jalan → request pending dibalas error dan listener berhenti (Review Focus #5).

- [ ] **Step 1: Write the failing test** — `mcp_rejected_while_locked`, `unknown_account_errors`, `disabled_by_default_sends_no_command`, `pending_request_fails_on_disable`.
- [ ] **Step 2: Run test to verify it fails.**
- [ ] **Step 3: Implement** — bangun `Bridge` di `App::new`; thread server hanya start bila `mcp_enabled && !demo`; token dibuat sekali dengan `getrandom` saat pertama aktif dan disimpan ke settings; drain tiap frame sebelum/sesudah `handle_events`, teruskan sebagai `Command::Mcp` ke backend akun yang benar.
- [ ] **Step 4: Run test to verify it passes.**
- [ ] **Step 5: Commit** — `feat(mcp): wire bridge into App with lock/account guards`

### Task 7: UI Settings

**Files:**
- Modify: `src/ui/settings.rs` (bagian baru mengikuti pola toggle yang ada; string via `gettext` seperti tetangga)
- Test: `src/demo.rs` (layout test headless otomatis menjalankan layar Settings; verifikasi visual `--demo-shot`)

**Interfaces:**
- Produces: toggle "Local MCP server" (default mati), field port, tampilan token (dengan tombol regenerate + copy), snippet JSON konfigurasi klien (URL + header) yang bisa disalin. Port terpakai → toast error dari Task 5/6, bukan panic.

- [ ] **Step 1: Write the failing test** — jalankan `cargo test --locked --all-features` dan pastikan layout test demo menjalankan layar Settings baru (atau screenshot `--demo-shot` sebelum/sesudah untuk bukti PR).
- [ ] **Step 2: Implement** UI mengikuti pola kontrol tetangga; jangan tambah setting lain tanpa kebutuhan (aturan repo).
- [ ] **Step 3: Run** test layout demo + `--demo-shot` untuk screenshot layar Settings baru (data sintetis saja).
- [ ] **Step 4: Commit** — `feat(mcp): settings UI for local MCP server`

### Task 8: Verifikasi penuh + dokumentasi

**Files:**
- Modify: `docs/` (halaman user: cara mengaktifkan + snippet konfigurasi) — sesuai Definition of Done repo
- Modify: `AGENTS.md` bila ada keputusan arsitektur baru yang perlu dicatat (singkat)

**Interfaces:** —

- [ ] **Step 1:** Jalankan rangkaian penuh Definition of Done (fmt/check, clippy dua mode, test dua mode, doc) — semua hijau.
- [ ] **Step 2:** Uji manual: aktifkan toggle → hubungkan klien MCP contoh → `tools/list` → `list_chats`/`read_messages`/`send_message` ke nomor sendiri; pastikan tidak ada receipt dari read dan UI tetap sinkron.
- [ ] **Step 3:** Uji negatif manual: kunci app → panggil tool → ditolak; matikan toggle saat request menggantung → error bersih.
- [ ] **Step 4: Commit** — `docs(mcp): user guide for local MCP server`

## Out of Scope (fase berikut)

- Wrapper stdio `zapfast mcp` yang mem-proxy ke HTTP (pendekatan B).
- Tool media (kirim file/gambar), edit/hapus pesan, react, forward massal.
- Auto-start ZapFast dari klien MCP saat aplikasi belum berjalan.
