# 0024: HEAD diunduh ulang di latar belakang selama dipakai

- **Tanggal:** 2026-12-30
- **Status:** Diterima
- **Mengubah:** 0005 (poin 2: HEAD diunduh sekali per sesi)

## Konteks

Perubahan library di HEAD tidak terlihat sampai Import dijalankan atau OpenIDEA dibuka ulang. Pengguna ingin perubahan itu masuk sendiri, tanpa terus-menerus mengunduh.

## Keputusan

1. Saat berkas skrip dibuka, difokuskan, atau diubah, HEAD yang berumur 5 menit atau lebih diunduh ulang. Tidak ada timer yang jalan saat editor tidak dipakai.
2. clasp dijalankan dengan `host::start` dan dibaca lewat timer, satu library sekali jalan, supaya completion tidak menunggu.
3. Hasilnya dibandingkan dengan salinan lama. Library dibaca ulang hanya kalau isinya berubah.
4. Kalau gagal, salinan lama tetap dipakai, pengguna diberi tahu sekali, dan dicoba lagi paling cepat 5 menit kemudian.
5. Perintah **Refresh HEAD Libraries** melakukannya saat itu juga dan menyebutkan hasilnya.
6. Library dengan folder terlampir yang terbaca tetap memakai foldernya. Unduhan pertama di setiap sesi tidak berubah.

## Alternatif yang ditolak

- Memakai diff ASPM: `fetch_remote` di ASPM juga menjalankan `clasp clone` penuh, dan app ASPM harus menyala.
- Mengecek `updateTime` dari Apps Script API: plugin harus memakai token login clasp, dan belum diuji apakah nilainya selalu berubah setelah push.
- Hanya perintah manual: pengguna harus ingat menjalankannya.

## Konsekuensi

- Perubahan HEAD terlihat paling lambat sekitar 5 menit setelah di-push, selama skrip sedang dikerjakan.
- clasp tidak punya perintah cek tanpa unduh, jadi setiap pengecekan tetap satu unduhan penuh.

## Dampak SemVer

Fitur baru, termasuk 0.9.0: 0.9.0-dev.1 (awalnya diberi nomor 0.8.0-dev.17).
