# 0008: Cek tipe dengan compiler TypeScript di proses Node.js

- **Tanggal:** 2026-12-23
- **Status:** Diterima; tempat mode disimpan diubah oleh 0011
- **Melengkapi:** 0001 (sumber kecerdasan JS/TS)

## Konteks

Plugin WebStorm 2.4.0 mengecek skrip dengan compiler TypeScript (keputusan 0003 di repo itu), dan fitur itu dipindahkan ke sini. Language server OpenIDEA tidak melaporkan kesalahan tipe di berkas JavaScript karena `checkJs` mati. Cek milik plugin sendiri hanya mencakup enum string JSDoc dan rest yang diratakan.

## Keputusan

- **`assets/checker.cjs` sama persis dengan milik plugin WebStorm**, jadi aturannya juga sama: rest yang diratakan, enum string, dan library sebagai namespace. Perubahan dibuat di plugin WebStorm, lalu disalin.
- **`assets/start-checker.cjs` mencari `typescript.js`**: di folder alat OpenIDEA (dipasang untuk language server-nya), lalu di `node_modules` proyek.
- **Satu proses Node.js per proyek, dibiarkan jalan**, supaya setelah cek pertama hanya yang berubah yang dicek lagi. Paling banyak 6, karena host membatasi 8 proses per plugin. Kalau penuh, proses proyek lain dihentikan dan dijalankan lagi saat dibutuhkan.
- **Jawaban diambil oleh timer 250 ms.** Panggilan ke satu instance plugin tidak pernah berjalan bersamaan, jadi menunggu di dalam event akan menahan completion.
- **Yang dicek adalah berkas `.js` dan `.gs` yang terbuka**, satu per satu, bersama semua berkas di folder `appsscript.json` yang sama. Teks yang belum disimpan ikut dikirim. Sambil menunggu jawaban, error lama digeser mengikuti ketikan, dan yang berada di bagian yang diubah disembunyikan.
- **Hanya jalan kalau tipe Google aktif.** Tanpa itu setiap `SpreadsheetApp` menjadi error.
- **Setting `type-check`**: `off`, `on` (default), `strict` (opsi `strict` TypeScript).
- **Izin opsional baru `process:node`.**
- **Setelah compiler menjawab, cek `jsdoc-string-enum` dan `flattened-rest` milik plugin dimatikan** supaya error tidak dobel. Pengecualiannya "Unknown key": TypeScript tidak mencarinya di objek yang dikembalikan callback.
- **Tiga kegagalan berturut-turut menghentikan cek dengan satu peringatan.** Proses yang berakhir, atau tidak menjawab sekitar satu menit, dihitung gagal. Kalau TypeScript atau Node.js tidak ditemukan, atau izinnya tidak diberikan, cek langsung berhenti. Peringatan soal Node.js dan izinnya tidak diulang di sesi berikutnya. Mengubah setting plugin membuatnya dicoba lagi.

## Alternatif yang ditolak

- Diagnostik dari language server OpenIDEA lewat `checkJs`: penyesuaian `checker.cjs` untuk rest yang diratakan, enum string, dan lingkup library tidak bisa diterapkan di sana.
- Proses baru untuk setiap cek: compiler dimuat ulang setiap kali.

## Konsekuensi

- Butuh Node.js dan izin `process:node`. Tanpa keduanya fitur lain tetap jalan, dan cek milik plugin sendiri tetap dipakai.
- Lokasi folder alat OpenIDEA ditulis langsung di `start-checker.cjs`. Kalau OpenIDEA memindahkannya, berkas itu harus diubah.
- JSDoc library yang tidak tepat menjadi error di proyek pemakainya.
- Mematikan setting `jsdoc-string-enum` atau `flattened-rest` tidak menyembunyikan error yang sama dari compiler.

## Dampak SemVer

MINOR: fitur baru yang kompatibel, 0.8.0-dev.4 menjadi 0.8.0-dev.5.
