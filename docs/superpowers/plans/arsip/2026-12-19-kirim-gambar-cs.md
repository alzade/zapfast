> **DIARSIPKAN 2026-12-19:** Digabung ke `zapfast/docs/superpowers/plans/2026-12-19-master-cs-zapfast.md`. Rencana aktif ada di file itu.

# Kirim Gambar dari CS Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** CS dapat mengirim gambar dari folder aset yang sudah ditetapkan, lewat MCP ZapFast, tanpa pernah membaca path sembarang dari filesystem.

**Architecture:** CS menyimpan gambar di `cs/assets/android/` dan `cs/assets/windows/`, dengan manifest nama file. Model hanya boleh menyebut nama dari manifest. CS membaca file itu, memvalidasi path, lalu mengirim bytes sebagai base64 ke tool MCP baru `send_image`. ZapFast men-decode base64, men-decode gambar, mengecilkan bila perlu, dan memakai jalur `Command::SendImage` yang sudah ada.

**Tech Stack:** Rust (ZapFast, rmcp, image 0.25, base64 0.23), Python 3.12 stdlib (CS).

**Spec:** Permintaan user 2026-12-19: kirim gambar dari file lokal di folder khusus, Android di folder `android`, Windows di folder `windows`. Keputusan desain: base64 lewat MCP; ZapFast tidak menerima path file.

## Global Constraints

- Kode aplikasi KringKASIR (Android, Desktop, Companion, Windows) tidak diubah.
- Perubahan ZapFast hanya untuk fitur kirim gambar MCP yang disetujui.
- ZapFast tidak boleh membaca filesystem untuk gambar; hanya menerima bytes base64.
- CS tidak boleh mengirim path bebas: hanya nama dari manifest di folder platform yang ditetapkan.
- Format yang diizinkan: PNG, JPEG, WebP.
- Ukuran file mentah maksimal 2 MB, caption maksimal 200 karakter.
- Jangan mencatat isi gambar, nama file pelanggan, nomor, atau token di log.

## Review Focus

- Path traversal (`../`, absolute path, symlink) harus ditolak sebelum file dibaca.
- Nama file di luar manifest harus ditolak.
- Base64 rusak atau gambar tidak valid harus menjadi tool error, bukan crash.
- Gambar besar harus ditolak atau dikecilkan tanpa menghabiskan memori.
- Gambar dihitung ke throttle sebagai satu bubble.
- Quote hanya pada bubble teks pertama, bukan pada gambar.
- Manifest platform Android tidak boleh dipakai untuk pelanggan Windows, kecuali model memilih platform yang salah dan runner menolaknya.

---

### Task 1: Skema MCP `send_image`

**Files:**
- Modify: `src/mcp.rs` (`McpTool`, `parse_call`, `tool_definitions`, tests)

**Interfaces:**
- Produces: `McpTool::SendImage { chat: String, data: String, mime: String, caption: Option<String> }`

- [ ] **Step 1: Tulis test yang gagal**

```rust
#[test]
fn send_image_parses_and_is_strict() {
    let parsed = call(
        "send_image",
        json!({"chat": "c", "data": "aGk=", "mime": "image/png"}),
    )
    .unwrap();
    assert!(matches!(parsed.tool, McpTool::SendImage { ref mime, .. } if mime == "image/png"));
    assert_eq!(
        call("send_image", json!({"chat": "c", "data": "aGk=", "mime": "image/gif"})).unwrap_err(),
        "mime must be image/png, image/jpeg, or image/webp"
    );
    assert_eq!(
        call("send_image", json!({"chat": "c", "mime": "image/png"})).unwrap_err(),
        "data is required"
    );
}
```

- [ ] **Step 2: Jalankan test dan pastikan gagal**

Run: `cargo test --locked --lib mcp::tests`
Expected: FAIL karena varian belum ada.

- [ ] **Step 3: Implementasi**

- `chat` lewat `text("chat", 256)?`.
- `data` wajib string non-kosong, maksimal 3.000.000 karakter base64.
- `mime` wajib salah satu dari tiga nilai di atas.
- `caption` opsional, maksimal 200 karakter, tidak kosong bila ada.

- [ ] **Step 4: Jalankan test dan pastikan lolos**

Run: `cargo test --locked --lib mcp::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/mcp.rs
git commit -m "feat(mcp): tambah tool send_image"
```

---

### Task 2: Definisi tool dan daftar integrasi

**Files:**
- Modify: `src/mcp.rs` (`tool_definitions`)
- Test: `tests/mcp.rs`

- [ ] **Step 1: Perbarui test daftar tool**

Daftar yang diharapkan menjadi:

```rust
["list_chats", "read_messages", "search_messages", "send_message", "set_typing", "send_image"]
```

Tambahkan assertion schema `send_image`: properti `chat`, `data`, `mime`, `caption`; `required == ["chat", "data", "mime"]`.

- [ ] **Step 2: Jalankan test dan pastikan gagal**

Run: `cargo test --locked --test mcp`
Expected: FAIL.

- [ ] **Step 3: Implementasi**

Tambahkan definisi `send_image` di `tool_definitions` sesuai schema Task 1.

- [ ] **Step 4: Jalankan test dan pastikan lolos**

Run: `cargo test --locked --test mcp`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/mcp.rs tests/mcp.rs
git commit -m "feat(mcp): definisikan send_image"
```

---

### Task 3: Worker mengirim gambar

**Files:**
- Modify: `src/backend/worker.rs` (match `McpTool::SendImage`, helper decode)
- Test: `src/backend/worker.rs`

**Interfaces:**
- Consumes: `McpTool::SendImage` dari Task 1.
- Produces: pemakaian `send_pasted_image(chat, width, height, rgba, false, caption, Vec::new(), None)`.
- Constants: `MAX_IMAGE_SIDE: u32 = 1600`.

- [ ] **Step 1: Tulis test yang gagal**

```rust
#[tokio::test]
async fn send_image_rejects_bad_base64_and_unknown_chat() {
    let (mut worker, _events, _inbox, _wa) = receipt_tests::worker();
    worker.privacy_ready = true;
    let bad = ask(&mut worker, McpTool::SendImage {
        chat: receipt_tests::PEER.to_owned(),
        data: "bukan base64".to_owned(),
        mime: "image/png".to_owned(),
        caption: None,
    }).await;
    assert_eq!(bad, Err("data is not valid base64".to_owned()));
    let unknown = ask(&mut worker, McpTool::SendImage {
        chat: "999@s.whatsapp.net".to_owned(),
        data: TINY_PNG_BASE64.to_owned(),
        mime: "image/png".to_owned(),
        caption: None,
    }).await;
    assert_eq!(unknown, Err("unknown chat".to_owned()));
}
```

Sediakan `TINY_PNG_BASE64` sebagai konstanta 1x1 PNG di modul test.

- [ ] **Step 2: Jalankan test dan pastikan gagal**

Run: `cargo test --locked --lib send_image`
Expected: FAIL karena varian belum ditangani.

- [ ] **Step 3: Implementasi**

- Periksa `mcp_locked` dan `archive.chat(&chat)` seperti `SendMessage`.
- Decode base64 dengan `base64::Engine` (`STANDARD`). Gagal -> `Err("data is not valid base64")`.
- Format gambar dari `mime` (`Png`, `Jpeg`, `WebP`), lalu `image::load_from_memory_with_format`. Gagal -> `Err("data is not a valid image")`.
- Bila sisi terlebar > `MAX_IMAGE_SIDE`, `resize(MAX_IMAGE_SIDE, MAX_IMAGE_SIDE, FilterType::Triangle)`.
- Ambil `to_rgba8()`, lalu panggil `self.send_pasted_image(...)` dengan `view_once=false`, `mentions=Vec::new()`, `quoting=None`.
- Balas `Ok(serde_json::json!({"sent": true, "chat": chat}))`.

- [ ] **Step 4: Jalankan test dan pastikan lolos**

Run: `cargo test --locked --lib send_image`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/backend/worker.rs
git commit -m "feat(worker): kirim gambar dari MCP lewat jalur SendImage"
```

---

### Task 4: Dokumentasi tool MCP

**Files:**
- Modify: `docs/_guide/mcp-server.md`
- Modify: `AGENTS.md` bagian "Integrasi CS KringKASIR"

- [ ] **Step 1: Catat kontrak**

- `send_image` menerima `chat`, `data` (base64 PNG/JPEG/WebP), `mime`, dan `caption` opsional.
- ZapFast tidak menerima path file; hanya bytes.
- Ukuran maksimal 2 MB mentah, caption 200 karakter.
- Tidak menandai pesan dibaca.

- [ ] **Step 2: Commit**

```bash
git add docs/_guide/mcp-server.md AGENTS.md
git commit -m "docs(mcp): catat send_image"
```

---

### Task 5: Folder aset dan resolver CS

**Files:**
- Create: `cs/assets/android/manifest.json`, `cs/assets/windows/manifest.json`
- Create: `cs/assets/README.md`
- Modify: `cs/runner.py` (`_resolve_image`, `_image_manifest`)
- Test: `cs/tests/test_images.py` (baru)

**Interfaces:**
- Produces: `Runner._resolve_image(platform, name) -> (Path, str | None)` yang mengembalikan path tervalidasi dan caption manifest.

- [ ] **Step 1: Tulis manifest**

```json
{
  "images": {
    "qris-bukti": {
      "file": "qris-bukti.png",
      "caption": "Contoh bukti QRIS"
    }
  }
}
```

File gambar sebenarnya ditambahkan operator nanti; manifest boleh menunjuk file yang belum ada, dan resolver menolaknya dengan pesan jelas.

- [ ] **Step 2: Tulis test yang gagal**

```python
TINY_PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="

def test_resolve_rejects_traversal_and_unknown_name(self):
    runner = self.make_runner(image_assets_dir=str(self.base_dir / "assets"))
    with self.assertRaises(ValueError):
        runner._resolve_image("android", "../../secret.png")
    with self.assertRaises(ValueError):
        runner._resolve_image("android", "tidak-ada")

def test_resolve_accepts_manifest_entry(self):
    root = self.base_dir / "assets"
    (root / "android").mkdir(parents=True)
    (root / "android" / "manifest.json").write_text(
        json.dumps({"images": {"qris-bukti": {
            "file": "qris-bukti.png", "caption": "Contoh bukti QRIS"}}})
    )
    (root / "android" / "qris-bukti.png").write_bytes(base64.b64decode(TINY_PNG))
    runner = self.make_runner(image_assets_dir=str(root))
    path, caption = runner._resolve_image("android", "qris-bukti")
    self.assertEqual(path.name, "qris-bukti.png")
    self.assertEqual(caption, "Contoh bukti QRIS")
```

- [ ] **Step 3: Jalankan test dan pastikan gagal**

Run: `python -m unittest cs.tests.test_images -v`
Expected: FAIL karena method belum ada.

- [ ] **Step 4: Implementasi**

- `platform` hanya `android` atau `windows`.
- Baca `manifest.json` di folder platform.
- `name` harus ada di manifest.
- `file` hanya nama dasar, tanpa `/`, `\`, atau `..`.
- Resolve `(root / platform / file).resolve()` dan pastikan masih di bawah `root.resolve()`.
- Ekstensi hanya `.png`, `.jpg`, `.jpeg`, `.webp`.
- File harus ada, ukuran <= `max_image_bytes` (default 2 MB).
- Kembalikan `(path, caption)`.

- [ ] **Step 5: Jalankan test dan pastikan lolos**

Run: `python -m unittest cs.tests.test_images -v`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add cs/assets cs/runner.py cs/tests/test_images.py
git commit -m "feat(cs): manifest dan resolver gambar per platform"
```

---

### Task 6: Model boleh meminta gambar

**Files:**
- Modify: `cs/.opencode/agents/cs.md` (schema output)
- Modify: `cs/validators.py` (`validate_reply`)
- Test: `cs/tests/test_validation.py`

**Interfaces:**
- Produces: field opsional `gambar` pada item model:
  `{"platform": "android|windows", "nama": "<manifest key>", "caption": "..." | null}`

- [ ] **Step 1: Tulis test yang gagal**

```python
def test_invalid_gambar_shape_is_rejected(self):
    ok, reason = validate_reply(make_item(gambar={"platform": "ios", "nama": "x"}), BATCH)
    self.assertFalse(ok)
    self.assertEqual(reason, "gambar tidak valid")
```

- [ ] **Step 2: Jalankan test dan pastikan gagal**

Run: `python -m unittest cs.tests.test_validation -v`
Expected: FAIL.

- [ ] **Step 3: Implementasi**

- `gambar` boleh tidak ada atau null.
- Bila ada: dict dengan `platform` di `{"android","windows"}`, `nama` string 1-100 karakter tanpa `/`, `\`, `..`, dan `caption` opsional string <= 200.
- Selain itu -> `(False, "gambar tidak valid")`.
- Tambahkan `gambar` ke schema agent `cs.md`.

- [ ] **Step 4: Jalankan test dan pastikan lolos**

Run: `python -m unittest cs.tests.test_validation -v`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add cs/validators.py cs/.opencode/agents/cs.md cs/tests/test_validation.py
git commit -m "feat(cs): validasi permintaan gambar dari model"
```

---

### Task 7: Kirim gambar dari runner

**Files:**
- Modify: `cs/runner.py` (`_send_customer_bubbles`, config)
- Modify: `cs/config.example.json`
- Test: `cs/tests/test_runner.py`

**Interfaces:**
- Consumes: `_resolve_image` dan field `gambar`.
- Produces: `_send_customer_bubbles(..., image=None)` yang mengirim teks lalu gambar, dan `send_image` MCP call.

- [ ] **Step 1: Tulis test yang gagal**

```python
def test_image_is_sent_after_text_and_counts_as_bubble(self):
    root = self.base_dir / "assets"
    (root / "android").mkdir(parents=True)
    (root / "android" / "manifest.json").write_text(
        json.dumps({"images": {"qris-bukti": {"file": "qris-bukti.png"}}})
    )
    (root / "android" / "qris-bukti.png").write_bytes(base64.b64decode(TINY_PNG))
    self.mcp.add_chat("chat-1", last_activity=100)
    self.mcp.add_message("chat-1", "m1", 100, "Minta contoh")
    self.model.set_output([reply_item("chat-1", "m1", balasan="Ini contohnya.", gambar={"platform": "android", "nama": "qris-bukti"})])
    runner = self.make_runner(image_assets_dir=str(root), max_replies_per_minute=100, max_replies_per_chat_per_minute=100, reply_delay_seconds=0)
    runner.run_once()
    calls = [c for c in self.mcp.calls if c["name"] in ("send_message", "send_image")]
    self.assertEqual([c["name"] for c in calls], ["send_message", "send_image"])
    self.assertEqual(calls[1]["arguments"]["mime"], "image/png")
    self.assertEqual(calls[1]["arguments"]["chat"], "chat-1")
    self.assertNotIn("reply_to", calls[1]["arguments"])
```

Tambahkan `send_image` ke `FakeMcpClient.call_tool` yang mengembalikan `{"sent": True, "chat": arguments["chat"]}` dan mencatatnya.

- [ ] **Step 2: Jalankan test dan pastikan gagal**

Run: `python -m unittest cs.tests.test_runner.ModeAndEscalationTest.test_image_is_sent_after_text_and_counts_as_bubble -v`
Expected: FAIL.

- [ ] **Step 3: Implementasi**

- Config baru: `image_assets_dir` (default `""` = nonaktif), `max_image_bytes` (default `2097152`).
- `_send_customer_bubbles` menerima `image=None`.
- Setelah bubble teks terkirim dan `image` ada: jeda `_reply_delay(config)`, baca file, base64, panggil `send_image` dengan `chat`, `data`, `mime` dari ekstensi, dan `caption`.
- `sent_count += 1` untuk gambar.
- Bila gambar gagal, return `False` dan catat log tanpa path/nama file.
- `_process_items` meneruskan `image=self._resolve_image(...)` bila item punya `gambar`; resolver gagal -> eskalasi.
- Quote hanya pada bubble teks pertama; `send_image` tidak memakai `reply_to`.

- [ ] **Step 4: Jalankan test dan pastikan lolos**

Run: `python -m unittest cs.tests.test_runner.ModeAndEscalationTest -v`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add cs/runner.py cs/config.example.json cs/tests/test_runner.py
git commit -m "feat(cs): kirim gambar dari manifest setelah teks"
```

---

### Task 8: Verifikasi akhir

- [ ] **ZapFast:** `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked --test mcp`, `cargo test --locked --lib send_image`.
- [ ] **CS:** `python -m unittest discover -s cs/tests -p "test_*.py"` dari root `WA`.
- [ ] **Red team:** `python cs/redteam/run.py`, semua LULUS.
- [ ] **Smoke manual:** kirim gambar uji dari `cs/assets/android/` ke nomor owner, pastikan teks lalu gambar diterima.
- [ ] Catat hasil nyata di laporan.
