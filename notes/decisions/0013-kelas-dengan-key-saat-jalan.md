# 0013: Kelas yang menulis `this[key]` punya anggota dengan nama apa pun

- **Tanggal:** 2026-12-24
- **Status:** Diterima
- **Melengkapi:** 0008, 0012

## Konteks

`MLObject` di `master-library` menyalin key objek ke dirinya (`this[key] = value`). TypeScript tidak mengenali itu, jadi `const { LastFunc } = MASTER.initObject({ LastFunc: '…' })` menjadi error TS2339 padahal benar saat jalan.

## Keputusan

- Kelas yang menulis `this[key] = …` mendapat `[key: string]: any`, di `checker.cjs` (library dan proyek) dan di salinan library (`typings.rs`).
- Hanya kalau `this` memang objek kelas itu: bukan di method `static`, bukan di fungsi yang punya `this` sendiri, dan bukan key yang ditulis langsung (`this['a']`).
- Kelas dengan `extends` tidak ikut: di turunan `Array`, `this[index]` adalah item.

## Alternatif yang ditolak

- Menyembunyikan TS2339 untuk kelas itu: salah ketik pada hasil method-nya tetap harus dilaporkan, dan pesannya tidak cukup untuk membedakan.
- Menebak bahwa hasil fungsi berisi key argumennya: itu tugas JSDoc library, dengan `@template`.

## Konsekuensi

- Nama anggota yang salah ketik langsung pada objek kelas itu tidak lagi dilaporkan.
- Key-nya bertipe `any` dan tidak ditawarkan completion, selama JSDoc library tidak menyebutnya.

## Dampak SemVer

PATCH: 0.8.0-dev.7 menjadi 0.8.0-dev.8.
