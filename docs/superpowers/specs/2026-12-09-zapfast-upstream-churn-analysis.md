# Analisis Churn Upstream ZapFast untuk MCP Server

Tanggal: 2026-12-09
Tujuan: memastikan MCP server yang dibangun tidak mudah rusak oleh update ZapFast.
Metode: clone penuh (1152 commit, 52 tag v0.1.0 sampai v0.21.3), sampling tag
v0.7.0, v0.12.0, v0.16.0, v0.19.0, v0.21.3, dan HEAD, lalu diff daftar varian
enum, field struct, dan metode `pub`.

## Ringkasan

ZapFast adalah aplikasi (bukan library) dengan rilis sangat cepat: 52 tag dalam
sekitar 80 hari (2026-08-29 sampai 2026-11-17), sekitar 4-5 rilis per minggu,
plus main sekarang 0.22.0. Karena versi masih 0.x, bump minor boleh breaking.
Tidak ada jaminan stabilitas API internal.

Pola yang terukur:

- Interface "tambah data" bertumbuh secara aditif dan tidak pernah stabil:
  `Command` 41 varian (v0.7) menjadi 227 (HEAD); `Event` 20 menjadi 100;
  field `Settings` 15 menjadi 51; metode `pub` `Archive` 43 menjadi 138.
- Varian `Command`/`Event` yang dihapus atau di-rename: tidak ditemukan di titik
  sampling. Namun bentuk field di dalam varian berubah: `SendText` berubah dua
  kali (mentions ditambah di v0.12; `quoting` tipe berubah dari `Option<String>`
  ke `Option<ReplyTarget>` dan `preview` ditambahkan di v0.21.3).
- Field `Settings` pernah dihapus/di-rename di v0.19 (`collapse_chat_list`,
  `label_chips`, `show_sender_pictures`, `names_from_contacts`).
- Metode `Archive` pernah di-rename/dihapus (mis. `set_archived`,
  `set_edited_text` hilang di v0.21.3). Tiga metode yang akan dipakai MCP
  (`chats`, `messages`, `search_messages`) bertahan dengan signature identik
  sejak v0.7 sampai HEAD.
- `Backend::send(&self, Command)`, `Backend::poll() -> Vec<Event>`, dan
  `App::handle_events(&mut self)` bertahan tanpa perubahan signature sejak v0.7.
- Dependency `whatsapp-rust` paling bergejolak: baris dependency-nya berubah 23
  kali, terakhir 2026-12-07 (dua hari sebelum analisis ini), sering berpindah
  antara fork dan upstream main.
- Varian baru `Command` disisipkan di tengah enum, bukan hanya di akhir.

## Implikasi untuk MCP

Titik sentuh rencana MCP (backend.rs, worker.rs, settings.rs, app.rs) justru
empat file paling sering berubah (app.rs 323 commit, worker.rs 235,
backend.rs 137, settings.rs 51). Merge/rebase konflik hampir pasti terjadi,
tapi bisa dibuat dangkal dengan aturan:

1. Isolasi: sebanyak mungkin kode baru hidup di `src/mcp.rs` (modul baru),
   bukan mengubah fungsi upstream yang ada.
2. `Command::Mcp` disisipkan di akhir enum, dan arm match-nya di akhir match,
   supaya sisipan upstream di tengah tidak bertabrakan.
3. Field `Settings` MCP ditambahkan di akhir struct dan `impl Default`;
   `#[serde(default)]` menjaga berkas setelan lama tetap terbaca.
4. Satu titik drain di `app.rs` (di dalam/sekitaf `handle_events`), bukan
   tersebar di banyak tempat.
5. Jangan pernah mengonstruksi varian `Command` yang sudah ada dari kode MCP.
   Kasus utama: `SendText` berubah bentuk dua kali. Worker MCP harus memanggil
   helper kirim internal yang juga dipakai arm `SendText`, sehingga bila field
   berubah, cukup adaptasi di satu tempat.
6. Jangan menyentuh protobuf, `whatsapp-rust`, atau tipe internal WA; semua
   lewat `Archive` dan jalur worker yang ada.
7. Read memakai `Archive::chats/messages/search_messages` (stabil sejak
   v0.7), bukan query SQL langsung ke skema yang bisa bermigrasi.
8. Pin commit upstream di fork; update dilakukan sadar per rilis dengan:
   rebase, `cargo test --locked --all-targets --all-features`,
   `cargo clippy --locked --all-targets --all-features -- -D warnings`,
   lalu uji MCP manual. Diff lokal harus tetap kecil agar rebase murah.
9. Pantau rilis: bila `backend.rs` berubah, cek ulang `Command`/`Event` dan
   jalankan test MCP.

## Rekomendasi revisi rencana

Task 4 rencana MCP saat ini mengonstruksi
`Command::SendText { chat, text, quoting: None, mentions: vec![], preview: None }`
dari luar. Berdasarkan data churn, lebih tahan lama bila handler MCP di worker
memanggil fungsi kirim internal yang sama dengan arm `SendText` (bukan membuat
varian itu sendiri). Rencana sudah direvisi 2026-12-09: Task 4 kini memanggil
`Worker::send_text(...)` langsung (worker.rs:10763).
