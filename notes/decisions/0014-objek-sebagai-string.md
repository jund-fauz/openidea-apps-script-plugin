# 0014: Objek kelas boleh dipakai sebagai argumen string

- **Tanggal:** 2026-12-24
- **Status:** Diterima
- **Melengkapi:** 0008

## Konteks

Saat jalan, JavaScript memanggil `toString()` ketika objek dipakai sebagai string. TypeScript tetap melaporkan TS2345. Pengguna minta: kalau kelasnya punya `toString()`, error-nya hilang; kalau tidak, jadi peringatan "implicitly cast to string".

## Keputusan

- Berlaku untuk argumen (fungsi, method, konstruktor, juga overload) yang parameternya menerima `string`.
- Kelas dengan `toString()` sendiri atau warisan, selain milik `Object`: tidak dilaporkan. Termasuk `Date` dan turunan `Array`.
- Kelas atau interface tanpa itu: peringatan, dengan kode TypeScript aslinya.
- Tetap error: angka, boolean, objek literal, array biasa, fungsi, kelasnya sendiri (bukan objeknya), dan parameter yang hanya menerima teks tertentu (`'x'|'y'`).
- TypeScript hanya melaporkan argumen salah yang pertama. Karena itu argumen yang diterima ditulis ulang sebagai string lalu berkasnya dicek lagi (maksimal 10 putaran), supaya argumen berikutnya tetap dilaporkan.

## Alternatif yang ditolak

- Menyaring TS2345 saja: kesalahan pada argumen lain di panggilan yang sama ikut hilang.
- Menerima semua objek: `{ a: 1 }` atau fungsi yang lupa dipanggil hampir selalu salah tulis.

## Konsekuensi

- Fungsi yang menerima objeknya tetap menerima objek, bukan string: `a.trim()` di dalamnya bisa gagal saat jalan.
- Penugasan dan `return` (TS2322) tidak berubah.
- `checker.cjs` di plugin WebStorm ikut berubah (2.5.0).

## Dampak SemVer

MINOR: 0.8.0-dev.8 menjadi 0.8.0-dev.9.
