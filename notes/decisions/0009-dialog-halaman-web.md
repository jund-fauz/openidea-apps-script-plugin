# 0009: Pengaturan, library, dan Set Up clasp menjadi dialog halaman web

- **Tanggal:** 2026-12-23
- **Status:** Diterima
- **Mengubah:** 0003 (pengaturan library berupa daftar pilihan; Set Up clasp menyalin perintah untuk dijalankan di terminal)

## Konteks

Pengguna meminta dialog yang sama 1-on-1 dengan plugin WebStorm. Halaman pengaturan web tidak didukung OpenIDEA, tapi tombol di halaman pengaturan boleh membuka dialog.

## Keputusan

1. Lima dialog (`settings`, `add-library`, `edit-library`, `import-libraries`, `clasp`) memakai satu halaman `web/dialog.html`. Isi, validasi, dan penyimpanan ada di Rust (`src/plugin/dialogs.rs`).
2. Halaman memegang perubahan dan mengirim semuanya saat OK, karena IDE membongkar plugin yang menganggur 5 menit. Batal tidak mengubah apa pun.
3. Library yang ditambahkan dari tempat lain selama dialog terbuka tetap disimpan. Nama boleh ditukar.
4. Cek clasp jalan dari timer, karena event view dibatasi 5 detik.
5. Change Library Version tetap daftar pilihan, sama seperti popup di WebStorm.

## Alternatif yang ditolak

- Form edit di dalam halaman pengaturan: di WebStorm itu dialog tersendiri.
- Menyalin lewat halaman web saat izin clipboard ditolak: melangkahi pilihan pengguna.

## Konsekuensi

Yang masih beda di 0.8.0-dev.6 dan sedang dikerjakan: mode cek tipe diubah di Settings, file dipilih satu per satu, belum ada opsi 2 spasi, dan belum ada tombol Apply. Visibility dan jenis file hanya tampilan.

## Dampak SemVer

MINOR. Tidak ada izin baru. Halaman pengaturan kini bernama `checks`.
