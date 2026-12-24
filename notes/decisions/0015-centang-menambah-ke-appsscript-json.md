# 0015: Mencentang library menambahkannya ke `appsscript.json`

- **Tanggal:** 2026-12-24
- **Status:** Diterima
- **Mengubah:** 0005 (konsekuensi "library di luar `appsscript.json` tidak bisa ditambah")

## Konteks

Mencentang library hanya menyalakannya di editor. Kalau `appsscript.json` belum mencantumkannya, skripnya tetap gagal di Apps Script. Pengguna meminta import-nya ditambahkan saat dicentang, dengan versi yang bisa diatur.

## Keputusan

1. Mencentang library yang belum ada di `appsscript.json` menambah entrinya, setelah pengguna memilih versi atau HEAD. Berlaku di menu GAS dan di kolom "Active in Project" pada dialog Configure. Di dialog, tidak ada yang ditulis sebelum OK atau Apply.
2. Script ID dicari di `appsscript.json` proyek yang sudah dibaca, lalu unduhan terakhir proyek lain, lalu `.clasp.json` milik folder yang dilampirkan. Kalau tidak ada, pengguna mengisi ID atau URL-nya. Kalau ada lebih dari satu, pengguna memilih.
3. Tombol "Version..." di dialog mengatur versi library yang dipilih.
4. Pilihan "Only switch it on here" menyalakan library tanpa mengubah `appsscript.json`.
5. Mematikan library tidak menghapus entrinya, karena skripnya mungkin masih memakainya.
6. Hanya centang pengguna yang menulis. Enable otomatis tidak menambah apa pun.
7. Entri disisipkan sebagai teks, supaya format berkas yang lain tidak berubah.

## Alternatif yang ditolak

- Menulis ulang seluruh JSON: format dan urutan key milik pengguna berubah.
- Langsung memakai versi terbaru tanpa bertanya: versi harus bisa diatur.

## Konsekuensi

- Tanpa clasp, daftar versi tidak ada, tetapi HEAD tetap bisa dipilih.
- Proyek tanpa `appsscript.json` berperilaku seperti sebelumnya.
- Plugin WebStorm belum punya fitur ini.

## Dampak SemVer

MINOR: 0.8.0-dev.9 menjadi 0.8.0-dev.10.
