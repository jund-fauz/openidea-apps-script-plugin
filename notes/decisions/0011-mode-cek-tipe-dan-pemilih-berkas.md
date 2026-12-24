# 0011: Mode cek tipe, pemilih banyak berkas, dan Apply di dialog

- **Tanggal:** 2026-12-23
- **Status:** Diterima
- **Melengkapi:** 0009
- **Mengubah:** 0008 (mode cek tipe di setting `type-check`)

## Konteks

Pengguna meminta sisa beda dialog dengan plugin WebStorm ditutup.

## Keputusan

1. Mode cek tipe dipilih di dialog dan disimpan di storage plugin untuk semua proyek, karena plugin tidak bisa menulis setelannya sendiri. Kunci `type-check` dihapus dari `settings.schema.json`.
2. Pemilih berkas dan folder dibuat sendiri dari proyek yang terbuka (`attach-files`, `attach-folders`), karena pemilih bawaan IDE hanya mengembalikan satu path. Pemilih bawaan tetap ada lewat "Browse...".
3. Tombol Apply menyimpan tanpa menutup dialog, dan aktif hanya kalau ada yang berubah.

## Konsekuensi

- Nilai `type-check` dari 0.8.0-dev.5 dan 0.8.0-dev.6 tidak terbawa: host tidak memberikan nilai kunci yang tidak ada di schema.
- Opsi indent 2 spasi belum ada. API OpenIDEA tidak punya jalannya selain menulis berkas di proyek pengguna (`.editorconfig` atau `.openidea/settings.toml`); menunggu keputusan pengguna.

## Dampak SemVer

MINOR.
