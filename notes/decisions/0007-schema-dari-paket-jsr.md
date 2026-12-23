# 0007: Tipe bawaan ditambah schema dari `@jund-fauz/google-apps-script-types`

- **Tanggal:** 2026-12-23
- **Status:** Diterima
- **Melengkapi:** 0002 (tipe dibawa plugin)

## Konteks

Pengguna meminta tipe diarahkan ke repo miliknya, yang sudah rilis di [JSR](https://jsr.io/@jund-fauz/google-apps-script-types). Paket itu hanya berisi schema Sheets v4 dan Drive v3, dibuat dari discovery document Google. `SpreadsheetApp` dan method layanan tidak ada di sana, jadi ia melengkapi `@types/google-apps-script`, bukan menggantikannya.

## Keputusan

`assets/bundle-types.py` mengambil paket itu dari JSR dan menyisipkan yang belum ada ke namespace `GoogleAppsScript.Sheets.Schema` dan `GoogleAppsScript.Drive_v3.Drive.V3.Schema`. Field yang sudah ada di `@types` tidak diubah. Versi keduanya ada di `BUNDLED_NAME`.

Dengan 2.0.19 dan 0.2.0: Sheets bertambah 81 schema dan 91 field, Drive v3 bertambah 24 schema dan 18 field. Request baru seperti `trimWhitespace` tidak lagi dilaporkan sebagai "Unknown key".

## Alternatif yang ditolak

- Hanya memakai paket JSR: `SpreadsheetApp` dan layanan bawaan lain hilang.
- Berkas terpisah yang digabung TypeScript (declaration merging): pemeriksa plugin tidak mengikuti interface yang dideklarasikan dua kali, jadi ceknya mati untuk tipe itu.
- Mengunduh dari JSR saat plugin jalan: perlu izin jaringan, dan penggabungannya harus dikerjakan di plugin.

## Konsekuensi

- Versi baru di JSR masuk setelah `bundle-types.py` dijalankan dan plugin dirilis lagi.
- Proyek yang punya `@types/google-apps-script` sendiri di `node_modules` tetap memakai salinannya, tanpa tambahan ini.
