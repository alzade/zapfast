> **DIARSIPKAN 2026-12-19:** Digabung ke `zapfast/docs/superpowers/plans/2026-12-19-master-cs-zapfast.md`. Rencana aktif ada di file itu.

# Diagnostik Presence Indikator Mengetik Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Memastikan apakah presence "sedang mengetik" dari HP pelanggan benar-benar sampai ke ZapFast, dan bila sampai, di titik mana ia hilang sebelum tampil di UI.

**Architecture:** Tambahkan log diagnostik sementara di tiga titik ZapFast: saat subscribe presence, saat stanza presence masuk, dan saat event typing di-emit. Rebuild inkremental ke `target\cs-build`, jalankan exe itu, ulangi uji ketik dari HP, lalu baca `zapfast.log`. Setelah kesimpulan, log diagnostik dihapus.

**Tech Stack:** Rust (ZapFast, whatsapp-rust), PowerShell, log crate.

**Spec:** Hasil uji 2026-12-19: mengetik dari HP 082225127217 tidak memunculkan indikator di ZapFast. Kode sudah punya jalur subscribe presence (`src/backend/worker.rs:11536`), event typing (`:4958`), dan tampilan UI (`src/ui/conversation.rs:1023`). Penyebabnya belum diketahui.

## Global Constraints

- Kode aplikasi KringKASIR tidak diubah.
- Log diagnostik bersifat sementara dan harus dihapus setelah diagnosis.
- Jangan mencatat nomor telepon, isi pesan, token, atau kunci. Cukup jenis chat, activity, dan hasil boolean.
- Build memakai target terpisah `target\cs-build` agar exe yang berjalan tidak terkunci.
- Setiap restart ZapFast harus punya rollback ke exe sebelumnya.
- Gunakan `OPENSSL_DIR=C:\Strawberry\c` dan `OPENSSL_NO_VENDOR=1` untuk build.

## Review Focus

- Log tidak membocorkan PII.
- Titik log cukup untuk membedakan: belum subscribe, subscribe gagal, stanza tidak datang, stanza datang tetapi event tidak di-emit, event di-emit tetapi UI tidak tampil.
- Rebuild inkremental tidak menyentuh `target\debug` milik app yang berjalan.
- Restart app tidak menghilangkan sesi WhatsApp.
- Setelah selesai, tidak ada log diagnostik yang tertinggal.

---

### Task 1: Titik log diagnostik presence

**Files:**
- Modify sementara: `src/backend/worker.rs` (subscribe presence sekitar `:11536`, inbound presence sekitar `:4958`, reset sekitar `:5407`)

**Interfaces:**
- Tidak ada signature baru. Hanya `log::info!` sementara.

- [ ] **Step 1: Catat rencana log tanpa PII**

Tambahkan tiga log:

```rust
// saat membuka chat direct dan akan subscribe
log::info!(
    "presence: subscribe diminta direct={}",
    ChatKind::from_id(&chat) == ChatKind::Direct
);

// hasil subscribe
log::info!("presence: subscribe result ok={}", result.is_ok());

// saat stanza presence masuk sebelum emit
log::info!("presence: inbound activity={activity:?}");
```

- [ ] **Step 2: Verifikasi tidak ada nomor/isi pesan**

Periksa diff: tidak boleh ada `chat_id`, JID, nomor, atau teks pesan di format log.

- [ ] **Step 3: Jalankan test presence yang ada**

Run: `cargo test --locked --test presence`
Expected: PASS seperti baseline.

- [ ] **Step 4: Commit sementara**

```bash
git add src/backend/worker.rs
git commit -m "debug(presence): log sementara subscribe dan inbound typing"
```

---

### Task 2: Rebuild inkremental exe diagnostik

**Files:**
- Build: `target\cs-build\debug\zapfast.exe`

- [ ] **Step 1: Backup exe yang berjalan**

Copy `target\cs-build\debug\zapfast.exe` ke `target\cs-build\debug\zapfast.before-diagnostic.exe`.

- [ ] **Step 2: Build**

Run: `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-local.ps1 -TargetDir target\cs-build`
Expected: selesai tanpa error. Karena target hangat, tidak perlu build dependency dari awal.

- [ ] **Step 3: Restart ZapFast ke exe diagnostik**

1. Catat PID `zapfast`.
2. Stop proses itu.
3. Jalankan `target\cs-build\debug\zapfast.exe`.
4. Tunggu MCP port 8971 hidup.

Expected: proses baru berjalan dan MCP merespons.

- [ ] **Step 4: Rollback bila gagal**

Bila exe diagnostik tidak hidup dalam 20 detik, jalankan `zapfast.before-diagnostic.exe` lagi dan catat kegagalannya.

---

### Task 3: Uji presence dan ambil log

- [ ] **Step 1: Siapkan uji**

Buka chat Maryo S di ZapFast. Pastikan jendela ZapFast aktif.

- [ ] **Step 2: Ketik dari HP**

Dari HP 082225127217, buka chat ke nomor CS, ketik beberapa huruf tanpa mengirim, lalu hapus.

- [ ] **Step 3: Baca log**

Run:

```powershell
Get-Content "$env:LOCALAPPDATA\paolino\zapfast\data\zapfast.log" -Tail 200 |
  Select-String -Pattern "presence:"
```

Expected minimal:

```text
presence: subscribe diminta direct=True
presence: subscribe result ok=True
presence: inbound activity=Typing
```

- [ ] **Step 4: Simpulkan**

| Hasil log | Kesimpulan | Langkah |
| --- | --- | --- |
| Tidak ada "subscribe diminta" | Chat belum dibuka atau filter presence | Pastikan chat Maryo S benar-benar terbuka |
| Subscribe diminta, result ok=False | Presence ditolak server | Periksa koneksi dan error |
| Subscribe ok, tidak ada "inbound" | HP tidak mengirim / server tidak meneruskan | Periksa setelan privasi presence HP, online, dan fokus chat |
| Inbound ada, UI tidak tampil | Bug UI/state ZapFast | Lanjutkan ke perbaikan UI |

---

### Task 4: Bersihkan log diagnostik

- [ ] **Step 1: Hapus tiga `log::info!` diagnostik**
- [ ] **Step 2: Rebuild**

Run: `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-local.ps1 -TargetDir target\cs-build`
Expected: PASS.

- [ ] **Step 3: Test**

Run: `cargo test --locked --test presence`
Expected: PASS.

- [ ] **Step 4: Commit**

```bash
git add src/backend/worker.rs
git commit -m "debug(presence): hapus log diagnostik"
```
