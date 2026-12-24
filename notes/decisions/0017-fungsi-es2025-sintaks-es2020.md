# 0017: Fungsi sampai ES2025, sintaks sampai ES2020

- **Tanggal:** 2026-12-24
- **Status:** Diterima

## Konteks

Apps Script punya fungsi bawaan sampai ES2025, tetapi hanya menerima sintaks sampai ES2020. Language server hanya diberi library ES2020, dan sintaks yang lebih baru tidak dilaporkan.

## Keputusan

1. Language server mendapat library ES2020 sampai ES2024 dari TypeScript, ditambah `assets/es2025.d.ts` yang dibawa plugin. Berkas itu dibuat `assets/bundle-es2025.py` dari TypeScript 6. Checker memakainya kalau TypeScript-nya belum punya `lib.es2025`.
2. `src/syntax.rs` melaporkan sintaks yang lebih baru sebagai error, tanpa perlu Node.js. Error yang sama dari compiler (`TS1501` dan sejenisnya) disembunyikan.
3. Yang diperiksa hanya `.js` dan `.gs` di folder `appsscript.json`. Berkas dengan `import` atau `export` dilewati, karena diubah dulu oleh alat build.
4. Tidak ada setelan sendiri: ikut toggle GAS (permintaan pengguna).

## Alternatif yang ditolak

- Library `ES2025` milik TypeScript: vtsls membawa 5.9.3, yang belum punya.
- Library `ESNext`: isinya melewati ES2025.
- Fork vtsls atau OpenIDEA: biaya merawatnya besar, dan semua yang dibutuhkan bisa dilakukan plugin.

## Konsekuensi

- `jsconfig.json` yang memakai `extends` butuh TypeScript 5.7 atau lebih baru, karena `ES2024`.

## Dampak SemVer

MINOR, sudah termasuk 0.8.0: 0.8.0-dev.11.
