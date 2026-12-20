> **SELESAI 2026-12-20:** Diarsipkan.

# Master Plan CS dan ZapFast (lanjutan)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Menyatukan lima rencana lanjutan menjadi satu urutan kerja: dependency audit bersih, `set_typing` benar-benar terlihat, sisa verifikasi quote/typing, fitur kirim gambar, dan operasional watcher/push.

**Architecture:** Kerjakan ZapFast lebih dulu karena lockfile, MCP, dan rebuild memengaruhi semua verifikasi. Setelah MCP stabil, kerjakan CS (manifest gambar, validasi, pengiriman). Tiap tahap punya gate test sendiri.

**Tech Stack:** Rust (ZapFast, rmcp, image, base64), Python 3.12 stdlib (CS), PowerShell.

**Spec:** Rencana lama di `zapfast/docs/superpowers/plans/arsip/` dan `cs/docs/superpowers/plans/arsip/`. Status 2026-12-19:

| Rencana lama | Status |
| --- | --- |
| Perbaikan dependency audit | Belum |
| Diagnostik presence mengetik | Belum |
| Kirim gambar dari CS | Belum |
| Quote dan indikator mengetik | Quote jalan; `set_typing` belum terlihat |
| CS push/update-resistant | Watcher jalan lewat Run key; task ONLOGON belum |

## Global Constraints

- Kode aplikasi KringKASIR (Android, Desktop, Companion, Windows) tidak diubah.
- Perubahan ZapFast hanya untuk integrasi CS yang sudah disetujui: quote, typing, kirim gambar.
- Jangan mencatat isi pesan, nomor telepon, token, kunci, nama file pelanggan, atau isi gambar di log.
- Build memakai `OPENSSL_DIR=C:\Strawberry\c` dan `OPENSSL_NO_VENDOR=1`.
- `Cargo.lock` tetap di-commit dan build `--locked` harus bekerja.
- CS hanya membaca gambar dari manifest platform; tidak ada path bebas.
- Jangan menjalankan dua implementer pada file yang sama secara paralel.

## Review Focus

- `set_typing`: apakah stanza dikirim, diterima, lalu hilang di UI.
- Quote hanya di bubble teks pertama; gambar tidak memakai quote.
- Gambar: path traversal, nama di luar manifest, ukuran, dan format.
- Dependency: allowlist lisensi tidak membuka GPL/LGPL global.
- Log diagnostik tidak membocorkan PII.
- Rebuild tidak mengunci exe yang sedang berjalan.

## Urutan Eksekusi

1. **Dependency audit** - cepat, membuka `cargo audit`/`deny` untuk semua verifikasi.
2. **Diagnostik presence dan perbaikan `set_typing`** - bug yang terlihat pengguna.
3. **Sisa quote/typing** - verifikasi positif dan artefak all-features.
4. **Kirim gambar** - fitur terbesar, bergantung pada MCP yang stabil.
5. **Operasional watcher dan push** - sisa deployment.
6. **Verifikasi akhir gabungan**.

---

### Task 1: Dependency audit

**Files:**
- Modify: `Cargo.lock`
- Create: `deny.toml`

- [ ] **Step 1: Baseline**

Run: `cargo audit`
Expected: 3 vulnerability `serde_json` (RUSTSEC-2026-0649/0650/0659).

- [ ] **Step 2: Naikkan serde_json**

Run: `cargo update -p serde_json --precise 1.0.157`
Expected: hanya `serde_json` berubah.

- [ ] **Step 3: Buat `deny.toml`**

```toml
[advisories]
yanked = "warn"

[licenses]
allow = [
    "0BSD",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "CC0-1.0",
    "CDLA-Permissive-2.0",
    "ISC",
    "MIT",
    "MIT-0",
    "MPL-2.0",
    "Unicode-3.0",
    "Unlicense",
    "Zlib",
]
exceptions = [
    { allow = ["OFL-1.1"], crate = "fastframe-fonts" },
    { allow = ["OFL-1.1", "Ubuntu-font-1.0"], crate = "epaint_default_fonts" },
    { allow = ["blessing", "WTFPL"], crate = "sqlcipher-src" },
]
```

- [ ] **Step 4: Verifikasi**

Run: `cargo audit`
Expected: 0 vulnerability; warning unmaintained boleh.

Run: `cargo deny check`
Expected: advisories hanya warning, bans ok, licenses ok, sources ok.

Run: `cargo test --locked --lib mcp::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add Cargo.lock deny.toml
git commit -m "fix(deps): serde_json 1.0.157 dan kebijakan lisensi cargo-deny"
```

---

### Task 2: Presence dan perbaikan `set_typing`

**Files:**
- Modify sementara: `src/backend/worker.rs` (subscribe presence, inbound activity, emit typing)
- Build: `target\cs-build`

- [ ] **Step 1: Tambah log diagnostik sementara tanpa PII**

```rust
log::info!("presence: subscribe diminta direct={}", ChatKind::from_id(&chat) == ChatKind::Direct);
log::info!("presence: subscribe result ok={}", result.is_ok());
log::info!("presence: inbound activity={activity:?}");
```

Jangan log chat id, JID, nomor, atau isi pesan.

- [ ] **Step 2: Rebuild inkremental**

Backup `target\cs-build\debug\zapfast.exe`, lalu:

Run: `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-local.ps1 -TargetDir target\cs-build`
Expected: selesai tanpa error.

- [ ] **Step 3: Restart dengan rollback**

Stop proses `zapfast`, jalankan exe baru, tunggu port 8971. Bila gagal dalam 20 detik, jalankan exe backup.

- [ ] **Step 4: Uji**

Buka chat Maryo S di ZapFast, ketik dari HP tanpa kirim, lalu:

Run: `Get-Content "$env:LOCALAPPDATA\paolino\zapfast\data\zapfast.log" -Tail 200 | Select-String "presence:"`

- [ ] **Step 5: Putuskan**

| Log | Kesimpulan | Aksi |
| --- | --- | --- |
| Tidak ada subscribe | Chat belum dibuka | Pastikan chat terbuka |
| subscribe ok=false | Presence ditolak | Periksa koneksi/error |
| Subscribe ok, tidak ada inbound | HP/server tidak mengirim | Periksa privasi presence dan fokus chat HP |
| Inbound ada, UI tidak tampil | Bug UI/state | Perbaiki mapping typing di app |
| `set_typing` ok=true, inbound tidak ada | Stanza keluar tidak diterima | Cek JID tujuan (phone vs LID) dan log chatstate |

- [ ] **Step 6: Perbaiki sesuai hasil, lalu hapus log diagnostik**

Rebuild dan jalankan `cargo test --locked --test presence`.

- [ ] **Step 7: Commit**

```bash
git add src/backend/worker.rs
git commit -m "fix(presence): pastikan indikator mengetik tampil"
```

---

### Task 3: Sisa verifikasi quote/typing

- [ ] **Step 1: Uji positif client terhubung**

Cek apakah `whatsapp-rust` menyediakan test hook publik. Bila tidak ada, catat sebagai batasan yang diterima di laporan; jangan inventarisasi infrastructure.

- [ ] **Step 2: Verifikasi all-features all-targets sekali, bersih**

Run: `scripts\build-local.ps1 -Test` untuk default, lalu `cargo test --locked --all-targets --all-features` tanpa proses build lain.

Expected: lulus. Bila muncul E0786 lagi, jalankan ulang sekali pada target dir bersih `target\all-features-check` dan catat hasilnya. Bila tetap gagal, catat sebagai masalah artefak lingkungan, bukan kegagalan assertion.

- [ ] **Step 3: Commit bila ada perubahan**

---

### Task 4: Kirim gambar dari CS

**Files ZapFast:**
- Modify: `src/mcp.rs`, `src/backend/worker.rs`, `tests/mcp.rs`
- Docs: `docs/_guide/mcp-server.md`, `AGENTS.md`

**Files CS:**
- Create: `assets/android/manifest.json`, `assets/windows/manifest.json`, `assets/README.md`
- Modify: `runner.py`, `validators.py`, `config.example.json`, `.opencode/agents/cs.md`
- Test: `tests/test_images.py`, `tests/test_validation.py`, `tests/test_runner.py`

**Interfaces:**
- ZapFast: `McpTool::SendImage { chat: String, data: String, mime: String, caption: Option<String> }`
- CS: field model `gambar: {"platform": "android|windows", "nama": "<manifest key>", "caption": "..." | null}`

- [ ] **Step 1: ZapFast MCP parse dan tool definition**

Test gagal dulu: `send_image` valid, mime selain PNG/JPEG/WebP ditolak, `data` wajib. Lalu implementasi `parse_call` dan `tool_definitions`. Perbarui daftar tool di `tests/mcp.rs`.

- [ ] **Step 2: ZapFast worker**

Test gagal dulu: base64 rusak -> `Err("data is not valid base64")`; chat tak dikenal -> `Err("unknown chat")`. Implementasi: decode base64, `image::load_from_memory_with_format`, resize maksimal 1600 px, `to_rgba8`, lalu `send_pasted_image(chat, width, height, rgba, false, caption, Vec::new(), None)`. Periksa `mcp_locked` dan `archive.chat`.

- [ ] **Step 3: CS resolver**

Test gagal dulu: traversal `../../secret.png` ditolak, nama di luar manifest ditolak, manifest valid diterima. Implementasi `_resolve_image(platform, name)` dengan root `image_assets_dir`, hanya ekstensi PNG/JPEG/WebP, ukuran maksimal `max_image_bytes` (default 2 MB), dan `path.resolve()` harus di bawah root.

- [ ] **Step 4: CS validasi output model**

Test gagal dulu: `gambar` dengan platform `ios` ditolak. Aturan: `platform` android/windows, `nama` tanpa `/`, `\`, `..`, caption maksimal 200.

- [ ] **Step 5: CS pengiriman**

Test gagal dulu: teks lalu gambar terkirim, gambar dihitung satu bubble, dan `send_image` tidak membawa `reply_to`. Implementasi: setelah bubble teks, jeda, baca file, base64, panggil `send_image` dengan `chat`, `data`, `mime`, `caption`.

- [ ] **Step 6: Verifikasi**

Run: `cargo test --locked --test mcp`, `cargo test --locked --lib send_image`, `python -m unittest cs.tests.test_images cs.tests.test_validation cs.tests.test_runner -v`.

- [ ] **Step 7: Commit per repo**

```bash
git add src/mcp.rs src/backend/worker.rs tests/mcp.rs docs/_guide/mcp-server.md AGENTS.md
git commit -m "feat(mcp): kirim gambar dari CS"

git -C ../cs add assets runner.py validators.py config.example.json .opencode/agents/cs.md tests
git -C ../cs commit -m "feat(cs): kirim gambar dari manifest per platform"
```

---

### Task 5: Operasional watcher dan push

- [ ] **Step 1: Watcher permanen**

Sudah berjalan lewat `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` dengan `pythonw.exe watcher.py`. Task Scheduler ONLOGON hanya bila Anda menjalankan terminal sebagai admin; jangan minta elevasi sendiri.

- [ ] **Step 2: Push ZapFast**

Run: `powershell -File scripts\push-safe.ps1 -Branch cs-quote-typing`
Expected: push fast-forward ke `alzade/zapfast`, bukan `crmne/zapfast`.

- [ ] **Step 3: Push CS**

Run dari `cs`: `powershell -File tools\push-safe.ps1 -Remote origin -Branch master`
Expected: berhasil ke repo privat yang sudah ditetapkan. Riwayat masih memuat nomor owner; repo harus privat atau riwayat dibersihkan lebih dulu.

---

### Task 6: Verifikasi akhir gabungan

- [ ] **ZapFast:** `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked --all-targets`, `cargo audit`, `cargo deny check`.
- [ ] **CS:** `python -m unittest discover -s cs/tests -p "test_*.py"` dari root `WA`.
- [ ] **Red team:** `python cs/redteam/run.py`, semua LULUS.
- [ ] **Smoke manual:** sapaan, quote, typing, dan satu gambar dari `cs/assets/android/` ke nomor owner.
- [ ] Catat hasil nyata, termasuk kegagalan, di laporan.
