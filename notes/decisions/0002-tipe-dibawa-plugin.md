# 0002: Tipe Apps Script dibawa plugin

- **Tanggal:** 2026-12-21
- **Status:** Diterima
- **Mengubah:** 0001, bagian `@types/google-apps-script` "bila ada" di Lapis B

## Konteks

0.1.0 mencari `@types/google-apps-script` di `node_modules` proyek dan menampilkan peringatan `npm install` kalau tidak ada. Pengguna meminta perilaku WebStorm: di sana satu salinan tipe disimpan di tingkat IDE dan dipakai semua proyek, tanpa memasang apa pun di proyek.

## Keputusan

- `@types/google-apps-script` 2.0.19 (MIT) digabung menjadi satu berkas oleh `assets/bundle-types.py`, ditanam di wasm, dan ditulis ke `plugin_dir` saat dibutuhkan.
- Urutan sumber: setelan `baseTypes`, lalu `node_modules` proyek, lalu salinan plugin.
- Peringatan "types were not found" dihapus. Notifikasi Enable punya tombol **Create jsconfig.json...** selama proyek belum tersambung.

## Alternatif yang ditolak

- **Mengunduh dari npm saat dibutuhkan.** Butuh izin jaringan dan gagal saat offline.
- **Menyuntik tipe ke tsserver tanpa `jsconfig.json`.** `globalPlugins` dan `tsserver_project_extras` hanya diisi IDE, tidak terbuka untuk plugin (API 1.25).

## Konsekuensi

- Beda yang tersisa dari WebStorm: Enable saja belum cukup; language server hanya membaca tipe lewat `jsconfig.json`/`tsconfig.json`.
- wasm bertambah sekitar 2,3 MB. Tipe diperbarui bersama rilis plugin.

## Dampak API/SemVer

Fitur baru: 0.2.0.
