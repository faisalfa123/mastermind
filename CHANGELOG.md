# Changelog

Semua perubahan penting pada **Mastermind** dicatat di file ini.

## Sistem Versi (`A.B.CC`)
- **`A` (Stable / Main Release)**: Rilis stabil yang sudah teruji penuh.
- **`B` (Beta / Unstable Release)**: Rilis dengan penambahan fitur baru lebih banyak daripada perbaikan bug (`-beta`).
- **`CC` (Canary / Nightly Release)**: Rilis perbaikan bug cepat (`01`, `02`, ..., `-canary`).

---

## [2.0.5] - 2026-12-13
### Fixed
- **Reverse Proxy Subpath Seamless (`src/api/integration.rs`, `src/web.rs`)**:
  - Memindahkan handler `/p/<slug>/` & `/p/app-<PORT>/` ke atas static router sehingga `GET /p/...` tidak lagi mengembalikan 404/HTML Mastermind.
  - Menyisipkan JS-Shim ringan pada response `text/html` (dengan `Accept-Encoding: identity` & hitung ulang `Content-Length`) untuk menulis ulang URL root-relative pada `fetch`, `XMLHttpRequest`, dan `WebSocket`.
  - Menambahkan **Referer-Based Fallback Routing** aman-SSRF (hanya untuk port aplikasi terdaftar di Mastermind) untuk aset statis, `<audio>`, `<img>`, CSS/JS.
  - Mendukung streaming audio/video & HTTP `Range` (`206 Partial Content`) tanpa buffering penuh di RAM (`MemoryMax=48M`), serta tunneling **WebSocket Upgrade**.

## [2.0.3] - 2026-12-11
### Changed & Fixed
- **Loading Beranda Instan (`src/web.rs`)**: `GET /api/apps` tidak lagi memanggil GitHub API secara sinkron saat `force == false`, menghilangkan jeda loading 1 menit saat masuk ke Beranda.
- **Penghapusan Total SHA256, Sandbox, & Limitasi (`src/helper.rs`, `src/web.rs`, `web/app.js`)**: Menghapus badge `SHA256 VERIFIED`, tulisan `Sandbox`, verifikasi `checksums.txt`, serta cek pembaruan versi per aplikasi (hanya Mastermind sendiri yang memiliki cek update).
- **Monitoring RAM Aktual & Kartu Seragam (`web/app.js`, `web/style.css`)**: Menampilkan pemakaian RAM aplikasi dibanding total RAM sistem dan menyamakan tinggi seluruh kartu aplikasi (`align-items: stretch` + flex layout).
- **In-Place Auto-Refresh (`web/app.js`)**: Auto-refresh setiap 15 detik hanya memperbarui angka/status di DOM (`refreshMetricsInPlace()`) tanpa memuat ulang satu tab.
- **Tab Help & Flowchart Arsitektur (`web/app.js`, `web/style.css`)**: Menambahkan sub-tab **Help & Arsitektur** di Setelan lengkap dengan diagram flowchart SVG, panduan pemakaian, dan detail teknis.

## [0.3.0-beta] - 2026-11-26
### Added
- **Bumiayu Hall Integration API (`src/web.rs`, `src/store.rs`)**:
  - `GET /api/v1/apps` (Read-Only) & `POST /api/v1/apps/control` (Execution-Only: `start|stop|restart`) terproteksi oleh `X-Bumiayu-Hall-Token`.
  - Header CORS & `frame-ancestors` untuk integrasi aman dengan Bumiayu Hall (`100.79.122.76:1001` / `127.0.0.1:*`).
- **iOS Safari PWA-Safe Open App (`web/app.js`)**: Otomatis menggunakan `/p/{slug}/` dengan `target="_self"` saat berjalan di bawah reverse proxy Bumiayu Hall.

## [0.2.05-canary] - 2026-11-26
### Fixed
- **Keamanan Input Password (`web/app.js`)**: Mengganti `prompt()` bawaan browser pada konfigurasi aplikasi dengan modal in-app (`ask(..., true)` / `<dialog id="dlg">`) agar input password tetap terlindungi di dalam aplikasi.
- **Tipografi, Kontras, & Kebersihan UI (`web/style.css`)**: Meningkatkan ukuran font minimum agar terbaca di layar DPI tinggi, memperbaiki kontras teks error (`.err`), dan mengganti border samping pada `.lock` dengan full border & tint yang bersih.

## [0.2.04-canary] - 2026-11-26
### Fixed
- **Sandbox (`src/systemd.rs`)**: Menambahkan `HOME=/var/lib/mastermind/{id}` dan `XDG_CACHE_HOME=/var/lib/mastermind/{id}/.cache` agar binary sandbox seperti `yt-dlp` (Senandung) dapat berjalan dan menulis cache tanpa gagal.
- **Loading & Login UX (`web/index.html`, `web/app.js`, `web/style.css`)**:
  - Lazy-load seluruh skrip 3D Office World (`three.min.js`, `OrbitControls.js`, `officeWorld.js`, `workers/*`) hanya saat tab Kantor 3D dibuka, mempercepat loading setelah login.
  - Menyembunyikan header, navigasi tab, dan footer saat berada di halaman login (`body.is-login`), lalu menampilkannya dengan animasi halus setelah login berhasil.
  - Menambahkan indikator error visual (`.input-error` + shake) dan pesan error jelas pada form login.
- **UI Theme (`web/style.css`)**: Memperbarui palet warna ke tema **minimalist, modern, & clean** untuk mode siang dan malam.
- **CI/CD (`.github/workflows/ci.yml`)**: Mengaktifkan `generate_release_notes: true` pada GitHub Release.
