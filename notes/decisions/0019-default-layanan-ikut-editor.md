# 0019: Default layanan lanjutan ikut editor Apps Script

- **Tanggal:** 2026-12-24
- **Status:** Diterima; poin 5 digantikan oleh [0023](0023-tipe-dari-paket-pengguna.md)
- **Menggantikan:** sebagian [0018](0018-layanan-lanjutan-google.md) (sumber daftar dan default, tipe Drive v2)

## Konteks

Pengguna meminta default versi dan identifier mengikuti perilaku Apps Script. Daftar di 0018 disusun dari dokumentasi, clasp, dan API directory, dan ternyata berbeda dari dialog "Tambahkan layanan" di editor.

## Keputusan

1. Layanan, pilihan versi, versi default, dan identifier default disalin dari dialog editor (dilihat 2026-12-24 di proyek tanpa layanan): 33 layanan.
2. Identifier default tidak berubah saat versi diganti, sama seperti editor. Contoh: Admin SDK `reports_v1` tetap `AdminDirectory`.
3. Layanan yang sudah aktif bisa ditambah lagi dengan versi lainnya, sama seperti editor.
4. Pemeriksa tipe mengikuti versi yang dipilih (`services::retyped`): `AdminDirectory` dengan `reports_v1` bertipe `AdminReports`, Drive v2 bertipe `Drive_v2`, dan versi tanpa tipe menjadi `any`.

Yang berubah dari 0018: Drive Labels default `v2beta` (bukan `v2`), Vertex AI menjadi Agent Platform (`AgentPlatform`), Admin SDK dan Merchant API masing-masing satu layanan, Content API for Shopping kembali ada, dan versi yang tidak ditawarkan editor dihapus.

5. Tipe bawaan (permintaan pengguna):
   - Skema Sheets v4 dan Drive v3 dari `@jund-fauz/google-apps-script-types` didahulukan atas `@types/google-apps-script`. Pengecualian: `FileContentHintsThumbnail.image` tetap `Byte[]`.
   - `optionalArgs` berisi parameter asli dari dokumen discovery Google (376 signature, `assets/advanced-options.py`), digabung dengan `Record<string, any>`: parameternya tampil dan bisa di-completion, tetapi salah tipe tidak dilaporkan. Bentuk ketat memunculkan error palsu.
   - Enum dari paket tetap ketat, tetapi pemeriksa tidak melaporkan nilai yang hanya dikenal sebagai `string` (`isWidenedValue`). Nilai yang jelas salah tetap error.

## Alternatif yang ditolak

- Mengganti identifier otomatis menurut versi (`AdminReports`, `MerchantApiProducts`): lebih rapi, tetapi bukan perilaku Apps Script.

## Konsekuensi

- Editor tidak menampilkan `serviceId`. ID `aiplatform`, `cloudidentity`, `displayvideo`, dan `doubleclickbidmanager` tetap dari API directory dan belum dicoba.
- Daftar harus dicek ulang kalau Google mengubah dialognya.
- Penggantian tipe hanya berlaku di pemeriksa tipe plugin; completion dari language server tetap memakai tipe versi default.

## Dampak SemVer

Termasuk 0.8.0: 0.8.0-dev.13.
