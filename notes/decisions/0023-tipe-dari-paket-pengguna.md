# 0023: Tipe layanan lanjutan dari paket pengguna

- **Tanggal:** 2026-12-24
- **Status:** Diterima
- **Menggantikan:** poin 5 di [0019](0019-default-layanan-ikut-editor.md) (sumber `optionalArgs`, dan skema yang hanya Sheets dan Drive v3)

## Konteks

Pengguna ingin paketnya, `@jund-fauz/google-apps-script-types`, didahulukan. Sejak 0.3.0 paket itu berisi skema, method, dan opsi 19 API.

## Keputusan

1. `assets/bundle-types.py` mengambil skema ke-19 API dari paket. Field yang ada di keduanya memakai versi paket, kecuali yang bertipe `Byte[]` di `@types/google-apps-script`.
2. `assets/advanced-options.py` mengisi `optionalArgs` dari paket, tidak lagi dari API directory Google.
3. Method dan koleksi yang tidak ada di `@types` ditambahkan dari paket (150 method, misalnya `Drive.Approvals`). Method yang sudah ada tetap memakai deklarasi `@types`, karena nama `GoogleAppsScript.X.Schema` dan overload-nya dipakai kode pengguna.

## Alternatif yang ditolak

- Mengganti seluruh deklarasi layanan dengan `Service` dari paket: nama seperti `GoogleAppsScript.Sheets.Schema.Request` di JSDoc proyek akan hilang.
- Mengunduh paket saat plugin dipakai: plugin tidak membuat permintaan jaringan.

## Konsekuensi

- Plugin mengikuti versi baru paket hanya setelah `python assets/bundle-types.py` dijalankan dan plugin di-build ulang.
- File tipe: 2,96 MB menjadi 4,69 MB.
- Adsense, Content, dan Dfareporting tidak berubah: paket tidak punya versi API lamanya.

## Dampak SemVer

Termasuk 0.8.0: 0.8.0-dev.15.
