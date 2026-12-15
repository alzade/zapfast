# ZapFast MCP Server — Design

## Intent and why

ZapFast di-fork lokal untuk mendukung otomasi (batas "No automation" sudah
diubah di AGENTS.md/PRODUCT.md/CONTRIBUTING.md). Tujuan: agar klien MCP
(asisten AI lokal) dapat berbicara langsung dengan backend ZapFast: mendaftar
chat, membaca dan mencari isi chat, serta mengirim pesan pada akun milik
user sendiri. Semuanya berjalan lokal, opt-in, dan default mati.

## Goals

- Server MCP Streamable HTTP di `127.0.0.1`, token acak sebagai
  `Authorization: Bearer`, dijalankan di dalam proses ZapFast.
- Tool awal: `list_chats`, `read_messages`, `search_messages`,
  `send_message`.
- Baca tidak pernah mengirim read receipt; request ditolak selama app lock.
- Tidak ada isi pesan/ nomor/ key/ QR di log.

## Non-goals

- Wrapper stdio `zapfast mcp` (pendekatan B, fase berikut).
- Tool media, edit/hapus pesan, react, forward massal.
- Auto-start ZapFast dari klien saat aplikasi belum berjalan.
- Server yang bisa diakses dari luar loopback.

## Approaches considered

1. **A (terpilih): In-process Streamable HTTP.** Server rmcp hidup di
   proses GUI, thread runtime sendiri. Plus: akses langsung ke `Backend`
   tanpa IPC baru, tetap hidup saat window hidden, satu proses (sesuai
   aturan single-instance). Minus: dependency `rmcp` baru; klien harus
   mendukung transport HTTP.
2. **B: Proses stdio terpisah yang mem-proxy ke instance berjalan.**
   Cocok untuk klien stdio-only, tetapi butuh protokol IPC baru di atas
   slot single-instance yang kini hanya menerima verb kecil. Ditunda ke
   fase 2.
3. **C: Server MCP mandiri dengan akses archive sendiri.** Ditolak:
   melanggar aturan satu-proses-per-pengguna dan isolasi SQLCipher per
   akun.

## Decisions (dipilih saat brainstorming)

- Transport: **A**, port default 8971, bind hanya `127.0.0.1`.
- Klien diasumsikan mendukung Streamable HTTP (Claude Desktop, Cursor,
  opencode). Asumsi ini bisa dikoreksi user.
- Tool awal **termasuk kirim pesan** (`send_message`), bukan baca-saja.
- Pemetaan arsitektur: server → `Bridge` antrean → `App` drain tiap frame →
  validasi (setting on, tidak terkunci, akun ada) → `Command::Mcp` →
  Worker → `Archive`/whatsapp-rust → balas lewat `oneshot`.
- Pola request/response memakai `oneshot` di dalam `Command`, mirip pola
  `request: u64` yang sudah ada (`ExportChat`).
- Efek samping ke UI tetap lewat `Event` biasa agar UI sinkron.
- Dependency hanya dari crates.io (`rmcp`); tidak menyalin source dependency.

## Constraints

- Default mati; opt-in lewat Settings.
- Tanpa log isi pesan, nomor, key, atau QR (AGENTS.md Privacy).
- Read tool tanpa read receipt (cermin `events_hidden`).
- Tolak semua request selama app lock (pola `allowed_while_locked`).
- Trunk-based di `main`; selesai hanya bila seluruh Definition of Done lulus.

## What's left to the builder

Detail implementasi task per task ada di
`docs/superpowers/plans/2026-12-09-zapfast-mcp-server.md`: signature
tepat, nama fungsi, dan tes yang membuktikan tiap perilaku.
