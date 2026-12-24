# 0010: Enable mengikuti pilihan otomatis, dan versi lama dipakai sampai yang baru ada

- **Tanggal:** 2026-12-23
- **Status:** Diterima
- **Mengubah:** 0005 (poin 4: Enable mengosongkan `imported`)

## Konteks

Enable menyalakan semua library di `appsscript.json`, juga yang diset "Don't Enable Automatically", dan menyalakan satu item saat environment mati menyalakan semuanya. Mengganti versi menghilangkan library sampai download selesai, atau seterusnya kalau gagal. Plugin WebStorm tidak begitu.

## Keputusan

1. Enable hanya menyalakan library yang otomatis, yang ada di manifest atau punya berkas.
2. Menyalakan satu item saat environment mati mendaftarkan library manifest, tapi hanya menyalakan item itu.
3. "Import Libraries from appsscript.json" menyalakan semua library di manifest, dan hanya perintah itu yang mengembalikan library yang dihapus.
4. Library baru otomatis secara default.
5. Versi terakhir yang berhasil diingat per library dan dipakai sampai yang baru di-download; lalu HEAD, lalu berkas yang dilampirkan.

## Konsekuensi

0.8.0-dev.5 dan sebelumnya menyimpan "tidak otomatis" untuk library yang diimpor. Library tanpa berkas jadi otomatis sekali saat update, jadi pilihan "Don't Enable Automatically" pada library seperti itu harus diset ulang sekali.

## Dampak SemVer

MINOR.
