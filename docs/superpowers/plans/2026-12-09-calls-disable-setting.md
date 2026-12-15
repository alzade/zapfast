# Setting untuk Mematikan Fitur Call - Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Menambah setting per akun `calls_enabled` (default OFF) yang mematikan seluruh fitur panggilan: tidak ada dering, tidak ada notifikasi panggilan masuk, tombol call dan halaman Calls disembunyikan, dan panggilan masuk ditolak.

**Architecture:** Setting hidup di `AccountSettings` (per akun, seperti `send_read_receipts`), diteruskan ke worker lewat `Command::SetCallsEnabled` (pola sama dengan `SetHistoryPrefetch`, app.rs:7734-7751). Worker menolak offer masuk di `call_signaling` (worker/calls.rs:760) sebelum call dibuat, dan menolak `StartCall`/`JoinCallLink`. UI menyembunyikan rail Calls, tombol call header, dan menu call pesan.

**Tech Stack:** Rust 2024, egui, serde, tokio.

**Spec/analisis terkait:** `docs/superpowers/specs/2026-12-09-zapfast-upstream-churn-analysis.md` (aturan agar perubahan tahan update upstream: titik sentuh minimal, kode baru terkumpul).

## Global Constraints

- Default OFF: `AccountSettings::calls_enabled` default `false`. Berkas setelan lama tetap terbaca (`#[serde(default)]` sudah ada di `AccountSettings`, settings.rs:834).
- Tidak ada perubahan ke whatsapp-rust, protobuf, atau dependency baru.
- Jangan log isi pesan, nomor, atau payload QR (aturan Privacy AGENTS.md).
- Tanpa em dash di teks user-facing.
- Katalog terjemahan `assets/i18n/` tidak disentuh (maintainer regenerasi).
- Selesai hanya bila lulus Definition of Done: `cargo fmt --all --check`, clippy dua mode `-D warnings`, test dua mode, `RUSTDOCFLAGS='-D warnings' cargo doc --locked --all-features --no-deps`.
- Keputusan perilaku:
  - Setting berlaku untuk offer BARU. Panggilan yang sedang berjalan tidak diputus paksa saat toggle dimatikan.
  - Saat OFF, offer masuk dijawab `<reject>` sungguhan (seperti jalur busy, worker/calls.rs:793-811), sehingga pemanggil berhenti berdering dan tidak ada Event::Call/PhoneOnlyCall yang dipancarkan.
  - Saat OFF, `Event::PhoneOnlyCall` tidak pernah dibuat.
  - Group call: setting ini mencakup `GROUP_CALLS_ENABLED`; OFF berarti semua panggilan (1:1 dan grup) ditolak.

## Review Focus

1. Tidak ada offer yang lolos menjadi dering saat OFF: tidak ada Event::Call, tidak ada ringtone, tidak ada notifikasi (Task 3, tes `offer_rejected_when_calls_disabled`).
2. Saat OFF, reject tetap dikirim walau client belum siap: tanpa panic, hanya log (Task 3).
3. Tombol dan halaman call tidak bisa dijangkau saat OFF, termasuk shortcut keyboard Ctrl+Shift+2 (Task 4, tes rail dan `callable`).
4. Toggle ON tidak mengubah perilaku yang sudah ada: semua tes call lama tetap lulus dengan `calls_enabled = true` (Task 3).
5. Berkas setelan lama tanpa field ini terbaca dengan default OFF (Task 1).

---

## File Structure

- **Modify** `src/settings.rs` - field `calls_enabled`, Default, konversi `From<Settings>` (sekitar :857-890).
- **Modify** `src/backend.rs` - varian `Command::SetCallsEnabled { on: bool }` (akhir enum Command).
- **Modify** `src/backend/worker.rs` - arm `SetCallsEnabled` (dekat `SetHistoryPrefetch`, :8308); field `calls_enabled` di `Worker`.
- **Modify** `src/backend/worker/calls.rs` - guard di `call_signaling` (:760), `start_group_call` (:326), dan tempat 1:1 `StartCall` diproses.
- **Modify** `src/account.rs` - `calls_sent: Option<bool>` (dekat `prefetch_sent`, :48, dan init :258).
- **Modify** `src/app.rs` - `sync_calls()` dipanggil di tempat `sync_prefetch()` dipanggil (:11438).
- **Modify** `src/app/calls.rs` - guard `start_call` (:392) dan join link (:419).
- **Modify** `src/ui/rail.rs` - sembunyikan `Destination::Calls` saat OFF (:65-136, daftar di :229).
- **Modify** `src/ui/conversation.rs` - `callable` (:5584) dan `call_menu` (:5595).
- **Modify** `src/ui/settings.rs` - toggle di section Privacy (:611-627).
- **Modify** `src/demo.rs` - sampel untuk kedua state, layout test.
- **Modify** `docs/` - dokumentasi user (setting baru).

Interface yang dipakai ulang (terverifikasi):
- `Command::SetHistoryPrefetch` dan penanganannya (backend.rs:334, worker.rs:8308, app.rs:7744).
- `Worker::call_signaling` (worker/calls.rs:760), `Worker::ring_on_phone_only` (:858).
- `client.voip().reject(incoming)` (worker/calls.rs:799).
- `AccountSettings` (settings.rs:835) dan `account_toggle` (ui/settings.rs:617).

---

### Task 1: Setting `calls_enabled` (default OFF)

**Files:**
- Modify: `src/settings.rs` (:835 struct, :862 Default, :880 konversi)
- Test: unit test di `src/settings.rs`

**Interfaces:**
- Produces: `AccountSettings::calls_enabled: bool`, default `false`.

- [ ] **Step 1: Write the failing test** - `calls_disabled_by_default_and_reads_old_files`: deserialize JSON AccountSettings tanpa field ini -> `calls_enabled == false`; round-trip dengan `true` mempertahankan nilai.
- [ ] **Step 2: Run** `cargo test --locked calls_disabled_by_default` -> FAIL.
- [ ] **Step 3: Implement** field di akhir struct (sebelum `}` :857), entri di `impl Default` (:862+) dan di konversi `From<Settings>` (:880+).
- [ ] **Step 4: Run** test -> PASS.
- [ ] **Step 5: Commit** - `feat(calls): per-account calls setting, off by default`

### Task 2: Propagasi ke worker

**Files:**
- Modify: `src/backend.rs` (varian di akhir `Command`), `src/backend/worker.rs` (field + arm), `src/account.rs` (:48, :258), `src/app.rs` (:7734, :11438)
- Test: `src/app.rs` (unit seperti tes `sync_prefetch` :16118-16141)

**Interfaces:**
- Produces: `Command::SetCallsEnabled { on: bool }`; `Worker::calls_enabled: bool` (default `false`); `Account::calls_sent: Option<bool>`; `App::sync_calls()`.
- Pola: kirim hanya saat berubah; `None` awal memaksa kirim di frame pertama.

- [ ] **Step 1: Write the failing test** - `sync_calls_sends_once_per_change`: akun dengan `calls_enabled=false` -> setelah `sync_calls()` ada satu `Command::SetCallsEnabled { on: false }` di antrean recording; ubah ke `true` -> satu command `on: true`; panggil lagi -> tidak ada command baru.
- [ ] **Step 2: Run** -> FAIL.
- [ ] **Step 3: Implement** varian Command, field worker (set dari arm), `calls_sent`, `sync_calls()` dipanggil di samping `sync_prefetch()` (:11438).
- [ ] **Step 4: Run** -> PASS.
- [ ] **Step 5: Commit** - `feat(calls): send the calls setting to each worker`

### Task 3: Worker menolak panggilan saat OFF

**Files:**
- Modify: `src/backend/worker/calls.rs` (:760 `call_signaling`, `start_group_call` :326, jalur 1:1), `src/backend/worker.rs` (:8067 `Command::StartCall`, `JoinCallLink`)
- Test: `src/backend/worker/calls.rs` (pola tes :1638, :1661, :2138)

**Interfaces:**
- Consumes: `Worker::calls_enabled`.
- Produces: saat OFF, offer ditolak via `client.voip().reject(incoming)` lalu return; `StartCall`/`JoinCallLink` tidak melakukan apa pun (log warn, tanpa panic, tanpa Event).

- [ ] **Step 1: Write the failing test** - `offer_rejected_when_calls_disabled`: worker `calls_enabled = false`, kirim offer masuk -> tidak ada `Event::Call` maupun `Event::PhoneOnlyCall`; dengan client palsu yang merekam, `reject` terpanggil. `start_call_refused_when_disabled`: `Command::StartCall` -> tidak ada event call keluar. `offer_still_rings_when_enabled`: `calls_enabled = true` -> Event::Call seperti tes lama.
- [ ] **Step 2: Run** -> FAIL.
- [ ] **Step 3: Implement** guard di `call_signaling` SETELAH penanganan call yang sudah ada (`mine`, phone_only) dan SETELAH `!calls::is_offer(action)` return, SEBELUM pembuatan `Call::ringing`:
  ```rust
  if !self.calls_enabled {
      match self.client.as_ref() {
          Some(client) => {
              if let Err(error) = client.voip().reject(incoming).await {
                  log::warn!("[CALL] a call could not be refused while calls are off: {error}");
              }
          }
          None => log::warn!("[CALL] no client to refuse a call with while calls are off"),
      }
      return;
  }
  ```
  Tambah guard serupa di awal handler `Command::StartCall` (worker.rs:8067) dan `Command::JoinCallLink`.
- [ ] **Step 4: Run** `cargo test --locked --all-targets` -> PASS; perbaiki tes call lama yang mengandalkan perilaku nyata dengan menyetel `worker.calls_enabled = true` di setup-nya (bukan menambah allow atau menghapus tes).
- [ ] **Step 5: Commit** - `feat(calls): refuse calls in the worker while calls are off`

### Task 4: UI menyembunyikan fitur call saat OFF

**Files:**
- Modify: `src/ui/rail.rs` (:65-136, daftar :229), `src/ui/conversation.rs` (:5584, :5595), `src/app/calls.rs` (:392, :419)
- Test: `src/ui/rail.rs` (tes :497-579), `src/ui/conversation.rs`

**Interfaces:**
- Produces: `Destination::Calls` tidak tampil dan tidak bisa dibuka saat OFF (termasuk Ctrl+Shift+2 dan `Action::Open(Page::Calls)`); `callable(chat, me, calls_enabled)` false saat OFF; `call_menu` tidak menawarkan call back saat OFF; `start_call`/join link no-op.

- [ ] **Step 1: Write the failing test** - `rail_hides_calls_when_disabled` (daftar destination tanpa Calls; actions tidak membuka Page::Calls), `callable_false_when_calls_disabled`, `call_menu_disabled_when_calls_off`.
- [ ] **Step 2: Run** -> FAIL.
- [ ] **Step 3: Implement** guard di rail (iterasi destination dan `Destination::actions`), parameter `calls_enabled` di `callable` (update pemanggil) dan `call_menu`, serta guard di `app/calls.rs` sebelum `backend.send(Command::StartCall ...)`. Bila halaman aktif sedang Calls saat toggle dimatikan, kembali ke Page::Chats.
- [ ] **Step 4: Run** -> PASS.
- [ ] **Step 5: Commit** - `feat(calls): hide call surfaces while calls are off`

### Task 5: Toggle di Pengaturan

**Files:**
- Modify: `src/ui/settings.rs` (section Privacy, setelah :627)
- Test: `src/demo.rs` (layout test headless semua layar)

**Interfaces:**
- Produces: `account_toggle` "Calls" dengan keterangan "Off hides call buttons and the Calls page, and refuses incoming calls." Terikat ke `|settings| &mut settings.calls_enabled`.

- [ ] **Step 1: Write the failing test** - layout test demo mode OFF dan ON (rail dengan/tanpa Calls, halaman Settings kedua state) berjalan tanpa panic.
- [ ] **Step 2: Run** -> FAIL (UI belum ada).
- [ ] **Step 3: Implement** toggle; tambah sampel demo: satu akun `calls_enabled=true` agar halaman Calls tetap diuji layout-nya.
- [ ] **Step 4: Run** `cargo test --locked --all-targets --all-features` + `--demo-shot` untuk cek visual.
- [ ] **Step 5: Commit** - `feat(calls): settings toggle for calls`

### Task 6: Dokumentasi + verifikasi penuh

**Files:**
- Modify: `docs/` (halaman panduan yang mendaftar setting akun)
- Test: -

- [ ] **Step 1:** Update dokumentasi user untuk setting baru (default off, efeknya).
- [ ] **Step 2:** Jalankan Definition of Done lengkap (fmt check, clippy dua mode, test dua mode, doc).
- [ ] **Step 3:** Uji manual singkat: toggle OFF -> telepon nomor uji dari ponsel, tidak berdering dan panggilan ditolak; toggle ON -> berdering normal. Laporkan apa yang dijalankan dan apa yang hanya dikompilasi.
- [ ] **Step 4: Commit** - `docs(calls): document the calls setting`

## Catatan risiko upstream

Sesuai analisis churn, `call_signaling`, `StartCall`, dan rail termasuk bagian yang aktif berubah di upstream. Diff lokal dijaga sekecil mungkin: guard ditaruh di awal fungsi, tanpa mengubah struktur match yang ada, dan kode baru sebisa mungkin terkumpul di satu tempat per file agar rebase murah.
