# 0022: Plugin WebStorm ditinggalkan, fokus ke OpenIDEA

- **Tanggal:** 2026-12-24
- **Status:** Diterima
- **Melengkapi:** 0008, 0014, 0021

## Konteks

Pengguna sudah tidak memakai plugin WebStorm (`jund-fauz/app-script-toggle-plugin`).

## Keputusan

- Pengembangan hanya di plugin OpenIDEA. Repo plugin WebStorm diarsipkan dengan versi terakhir 2.4.1; 2.5.0 dan 2.6.0 di-revert.
- `checker.cjs` di sini menjadi satu-satunya yang dikembangkan, tidak lagi disamakan dengan plugin WebStorm.

## Konsekuensi

- Komentar kode yang menyebut `checker.cjs` "kept the same" sudah tidak berlaku; diperbaiki saat berkasnya diubah lagi.

## Dampak SemVer

Tidak ada: hanya dokumentasi.
