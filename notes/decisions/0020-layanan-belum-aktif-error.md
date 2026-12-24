# 0020: Layanan lanjutan yang dipakai tetapi belum aktif adalah error

- **Tanggal:** 2026-12-24
- **Status:** Diterima

## Konteks

Pengguna meminta error saat layanan lanjutan dipanggil padahal belum didaftarkan di `appsscript.json`. Sebelumnya hanya pemeriksa tipe yang melaporkannya, sebagai "possibly undefined" atau "cannot find name".

## Keputusan

1. Pemakaian seperti `Drive.Files` tanpa entri `Drive` di manifest skripnya dilaporkan sebagai error `missing-advanced-service`, dengan quick fix yang menambah layanan itu memakai versi default editor.
2. Nama yang dikenali: identifier default editor, dan yang dipakai dokumentasi Google (`AdminReports`, `VertexAI`, `MerchantApiProducts`, dll.).
3. Tidak dilaporkan kalau nama itu milik proyek, library, atau scope lokal, kalau hanya disebut tanpa mengakses anggotanya, atau kalau skripnya tidak punya `appsscript.json`.
4. Error pemeriksa tipe di tempat yang sama tidak ditampilkan lagi. Tidak ada toggle sendiri; `// noinspection AppsScriptMissingAdvancedService` menyembunyikannya.

## Konsekuensi

- Nama yang hanya dideklarasikan di file `.d.ts` proyek tetap dilaporkan.

## Dampak SemVer

Termasuk 0.8.0: 0.8.0-dev.13.
