# 0021: Number untuk method string bawaan JavaScript hanya peringatan

- **Tanggal:** 2026-12-24
- **Status:** Diterima
- **Melengkapi:** 0014

## Konteks

`'a'.replaceAll('a', 5)` dilaporkan sebagai error, padahal method string bawaan JavaScript selalu mengubah argumennya jadi string dulu. Pengguna minta peringatan "implicitly cast to string", bukan dihilangkan.

## Keputusan

- Number (juga di dalam union seperti `number|string`) untuk parameter string milik method `String` bawaan: peringatan `Implicitly cast to string: this is a number.`, dengan kode TypeScript aslinya.
- Method dikenali dari deklarasinya: `interface String` di berkas lib TypeScript.
- Fungsi sendiri, library, dan layanan Google tetap error: number tidak berubah saat dikirim, jadi `a + 1`, `a === '5'` atau `a.trim()` di dalamnya bisa salah.
- Boolean, `null`, dan lainnya tetap error.

## Konsekuensi

- `checker.cjs` di plugin WebStorm ikut berubah (2.6.0).

## Dampak SemVer

MINOR: 0.8.0-dev.13 menjadi 0.8.0-dev.14.
