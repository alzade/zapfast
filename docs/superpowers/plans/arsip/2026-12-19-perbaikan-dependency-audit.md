> **DIARSIPKAN 2026-12-19:** Digabung ke `zapfast/docs/superpowers/plans/2026-12-19-master-cs-zapfast.md`. Rencana aktif ada di file itu.

# Perbaikan Dependency Audit dan License Policy Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `cargo audit` dan `cargo deny check` hijau (atau hanya warning yang didokumentasikan), tanpa regresi build/test.

**Architecture:** Naikkan `serde_json` di lockfile ke versi yang sudah dipatch, lalu tambahkan `deny.toml` dengan allowlist lisensi permissive dan exception per crate. Tidak ada perubahan kode aplikasi.

**Tech Stack:** Rust, Cargo, cargo-audit 0.22.2, cargo-deny 0.20.2.

**Spec:** Hasil verifikasi Task 8 pada branch `cs-quote-typing`: `cargo audit` menemukan 3 vulnerability di `serde_json` 1.0.154 (RUSTSEC-2026-0649, RUSTSEC-2026-0650, RUSTSEC-2026-0659) dan `cargo deny check` gagal di advisories dan licenses. Tidak ada `deny.toml` di repo.

## Global Constraints

- Jangan mengubah kode aplikasi KringKASIR maupun ZapFast; hanya `Cargo.lock` dan `deny.toml`.
- Jangan menurunkan versi crate lain atau menghapus dependency untuk membuat audit hijau.
- `Cargo.lock` tetap di-commit dan build `--locked` harus tetap bekerja.
- Jangan menonaktifkan test atau melemahkan lint.
- Jangan mengabaikan advisory tanpa alasan tertulis di `deny.toml`.
- Gunakan `OPENSSL_DIR=C:\Strawberry\c` dan `OPENSSL_NO_VENDOR=1` untuk perintah cargo yang membangun kode.

## Review Focus

- `cargo update` hanya mengubah satu package (`serde_json`).
- Allowlist lisensi tidak membuka lisensi copyleft seperti GPL atau LGPL secara global.
- Exception lisensi hanya berlaku untuk crate yang benar.
- Advisory unmaintained tidak di-ignore diam-diam; tiap ignore punya alasan dan tanggal.
- `cargo deny` menemukan `deny.toml` saat dijalankan dari root repo.
- Build dan test `--locked` tetap lulus setelah lockfile berubah.

---

### Task 1: Naikkan serde_json

**Files:**
- Modify: `Cargo.lock`

**Interfaces:**
- Consumes: `serde_json` 1.0.154 dari lockfile.
- Produces: `serde_json` 1.0.157, dipakai semua dependent (fastframe-*, mp4, reqwest, rmcp, schemars, wacore, whatsapp-rust).

- [ ] **Step 1: Catat baseline**

Run: `cargo audit`
Expected: 3 vulnerability `serde_json` dengan `Solution: Upgrade to >=1.0.157` (dan >=1.0.156).

- [ ] **Step 2: Update hanya serde_json**

Run: `cargo update -p serde_json --precise 1.0.157`
Expected: `Updating serde_json v1.0.154 -> v1.0.157` dan tidak ada package lain berubah.

- [ ] **Step 3: Verifikasi lockfile**

Run: `git diff --stat Cargo.lock` dan `git diff Cargo.lock`
Expected: hanya satu baris versi `serde_json` yang berubah.

- [ ] **Step 4: Audit ulang**

Run: `cargo audit`
Expected: tidak ada vulnerability. Warning unmaintained (`atomic-polyfill`, `chrono`, `paste`, `ttf-parser`, `zbus_names`, `zvariant`) boleh tetap muncul.

- [ ] **Step 5: Build dan test**

Run: `cargo test --locked --lib mcp::tests`
Expected: PASS.

Run: `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-local.ps1 -Test`
Expected: semua test lulus. Perintah ini butuh belasan menit; jalankan dengan timeout panjang atau di background.

- [ ] **Step 6: Commit**

```bash
git add Cargo.lock
git commit -m "fix(deps): naikkan serde_json ke 1.0.157 (RUSTSEC-2026-0649/0650/0659)"
```

---

### Task 2: Kebijakan lisensi cargo-deny

**Files:**
- Create: `deny.toml`
- Test: `cargo deny check`

**Interfaces:**
- Consumes: daftar lisensi dependency dari `cargo metadata`.
- Produces: `deny.toml` dengan `[licenses]` dan `[advisories]`.

- [ ] **Step 1: Baseline**

Run: `cargo deny check licenses`
Expected: FAIL, hampir semua crate ditolak karena tanpa config cargo-deny memakai default yang sangat ketat.

- [ ] **Step 2: Tulis `deny.toml`**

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

- [ ] **Step 3: Jalankan licenses**

Run: `cargo deny check licenses`
Expected: PASS. Jika masih ada crate ditolak, tambahkan exception per crate, bukan allow global untuk lisensi copyleft.

- [ ] **Step 4: Jalankan semua check**

Run: `cargo deny check`
Expected: advisories hanya warning unmaintained, bans ok, licenses ok, sources ok.

- [ ] **Step 5: Commit**

```bash
git add deny.toml
git commit -m "chore(deps): kebijakan lisensi cargo-deny dan advisory"
```

---

### Task 3: Verifikasi akhir

- [ ] **Audit:** `cargo audit`; catat jumlah vulnerability (harus 0) dan warning unmaintained.
- [ ] **Deny:** `cargo deny check`; catat hasil advisories, bans, licenses, sources.
- [ ] **Format dan lint:** `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings`.
- [ ] **Test:** `cargo test --locked --all-targets` (timeout panjang).
- [ ] **Catat hasil nyata** di laporan. Jangan klaim hijau tanpa output.
