# 0018: Layanan lanjutan Google dipilih di dialog

- **Tanggal:** 2026-12-24
- **Status:** Sebagian digantikan oleh [0019](0019-default-layanan-ikut-editor.md) (sumber daftar dan default, tipe Drive v2)

## Konteks

Pengguna meminta cara menambah layanan lanjutan (Advanced Google Services) seperti "Services" di editor Apps Script.

## Keputusan

1. Satu dialog berisi semua layanan. Centang menambah ke `enabledAdvancedServices`, menghapus centang membuang entrinya. Versi dan identifier bisa diubah. Yang ditulis hanya setelah OK.
2. Daftarnya tetap, di `src/services.rs`. Nama dari dokumentasi Apps Script, ID dari sumber clasp, versi dari API directory Google. Layanan yang sudah ditutup Google tidak ditawarkan, tetapi yang sudah ada di manifest tetap tampil dan tidak diubah.
3. Identifier yang tidak ada di tipe Apps Script dideklarasikan plugin (`<kunci>.services.d.ts`), supaya tidak menjadi error "cannot find name". Tipenya mengikuti layanan aslinya kalau versinya cocok, selain itu `any`.

## Alternatif yang ditolak

- `clasp enable-api`: juga mengubah proyek Google Cloud, dan menulis ulang format `appsscript.json`.
- Mengambil daftar dari internet: plugin tidak membuat permintaan jaringan.

## Konsekuensi

- Daftar harus diperbarui di plugin kalau Google menambah layanan atau versi.
- ID `aiplatform`, `cloudidentity`, `displayvideo`, dan `doubleclickbidmanager` diambil dari nama API di API directory; dokumentasi Apps Script tidak menyebutnya.
- `Drive` versi v2 tetap bertipe v3, karena nama itu sudah dideklarasikan `@types`. Dengan identifier lain tipenya `any`.

## Dampak SemVer

MINOR, sudah termasuk 0.8.0: 0.8.0-dev.12.
