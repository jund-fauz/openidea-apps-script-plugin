# 0012: Salinan library untuk language server mengikuti `checker.cjs`

- **Tanggal:** 2026-12-23
- **Status:** Diterima

## Konteks

`checker.cjs` menyesuaikan kode library sebelum dibaca compiler, sedangkan `typings.rs` hanya menyesuaikan rest yang diratakan. Akibatnya `MLArray` bertipe `any` di hover dan completion, padahal cek tipenya benar.

## Keputusan

1. `typings.rs` melakukan penyesuaian yang sama dengan `findEdits` di `checker.cjs`. Keduanya harus diubah bersama.
2. Typedef dan `@callback` library tetap berupa JSDoc di salinan library, supaya TypeScript membacanya sendiri.
3. Tambahan `Array.prototype` ditulis sebagai `interface Array<T>` bertipe `any`, kecuali yang sudah ada di `.d.ts` atau ES2020.
4. Method Array pada kelas `@extends Array<T>` tetap mengembalikan kelasnya.
5. `LIB` tetap ES2020, sama dengan plugin WebStorm.

## Konsekuensi

- `.at()` dan `toSorted()` tidak dikenal di editor, tapi dikenal cek tipe.
- Parameter `...x` di fungsi proyek sendiri tetap bertipe salah di hover: berkas proyek tidak bisa ditulis ulang.

## Dampak SemVer

MINOR.
