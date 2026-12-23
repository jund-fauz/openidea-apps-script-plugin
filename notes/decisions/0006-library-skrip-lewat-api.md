# 0006: Tipe dan library lewat API library skrip, tanpa `jsconfig.json`

- **Tanggal:** 2026-12-23
- **Status:** Diterima
- **Mengubah:** 0002 (setting folder tipe), 0003 (butir 1 dan 2: `jsconfig.json` dibuat saat Enable dan tertinggal saat Disable)

## Konteks

PR kita ke OpenIDEA ([#12132](https://github.com/l0ng-ai/openidea/pull/12132), API 1.26) di-merge 2026-12-22: `Project::set_script_libraries` memberi berkas `.d.ts`/`.js`, `lib`, dan global bersama ke proyek tanpa `jsconfig.json`/`tsconfig.json`. Pengguna meminta cara kerja plugin disederhanakan dengan API itu.

## Keputusan

1. **Berkas yang dibuat plugin diserahkan lewat `set_script_libraries`** (`lib: ES2020`, global bersama). Tidak ada berkas yang ditulis ke proyek untuk tipe. Disable mengosongkannya.
2. **`project.structure` jadi izin wajib**, karena tanpa itu fungsi utamanya tidak jalan.
3. **Perintah "Create jsconfig.json..." dihapus.** Proyek dengan konfigurasi sendiri tidak terjangkau API ini, jadi `<kunci>.base.json` tetap ditulis di folder plugin dan notifikasi Enable menunjukkan baris `extends`-nya.
4. **`jsconfig.json` buatan versi lama** tetap jalan selama ada, karena yang ditunjuknya tetap diperbarui. Plugin tidak bisa menghapus berkas, jadi pengguna diberi tahu sekali, dan lagi setiap Enable.
5. **Setting `baseTypes` (folder tipe sendiri) dihapus.** Host menolak berkas yang tidak boleh dibaca plugin. Pilihannya tinggal `node_modules` proyek, lalu tipe bawaan plugin.

## Alternatif yang ditolak

- `project.structure` opsional: menambah keadaan "tidak diizinkan" yang harus dijelaskan, untuk plugin yang tidak berguna tanpanya.
- Berkas `.d.ts` di folder plugin yang me-`reference` folder dari `baseTypes`: mengakali pemeriksaan izin host.

## Konsekuensi

- Butuh OpenIDEA 0.1.63 atau nightly mulai 2026-12-22. Registry menunggu rilis stabil yang memuat API 1.26.
- Opsi compiler sekarang milik OpenIDEA: `strictNullChecks` menyala, jadi hover menampilkan `string | null`.
- Batas host: `.js` library maksimal 4 MiB per proyek.
- Folder library yang ada di dalam proyek tidak lagi dikecualikan dari language server, jadi isinya juga terlihat sebagai global.
