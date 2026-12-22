# 0003: Versi library dari `appsscript.json`, dan tipe tersambung otomatis

- **Tanggal:** 2026-12-22
- **Status:** Diterima
- **Mengubah:** 0001 (`jsconfig.json` hanya atas permintaan; library hanya dari proyek terbuka; versi library belum ada)

## Konteks

Pengguna meminta plugin ini berperilaku sama dengan plugin JetBrains (2.2.1). Di 0.2.0 environment bisa ON tanpa efek yang terlihat: tipe baru tersambung setelah perintah terpisah, library di luar proyek terbuka tidak terbaca, dan versi di `appsscript.json` diabaikan.

## Keputusan

1. **Enable langsung membuat `jsconfig.json`**, tanpa konfirmasi (izin pengguna, 2026-12-22). Berkas buatan plugin yang tidak diubah boleh ditulis ulang; milik pengguna tidak pernah disentuh, hanya ditampilkan baris `extends`-nya. Berkas yang dihapus pengguna baru dibuat lagi saat Enable berikutnya.
2. **Disable tidak menghapus berkas itu**, karena API plugin tidak bisa menghapus berkas proyek. Isi yang ditunjuknya diganti dengan setelan bawaan OpenIDEA tanpa tipe Apps Script.
3. **Versi library**: entri di `appsscript.json` dengan `version` > 0 dan tanpa `developmentMode` memakai versi itu, selain itu berkas library sendiri (HEAD). Diunduh sekali per versi lewat `clasp pull --versionNumber`, dari timer, bukan dari provider. `.d.ts` tetap dari folder library, karena Apps Script tidak menyimpannya.
4. **Proses hanya jalan di folder proyek**, jadi clasp diarahkan dengan `-P <plugin_dir>/clasp.<id>.<versi>.json` yang `rootDir`-nya di folder plugin. clasp sekaligus membuat foldernya. Snapshot JSON baru ditulis setelah unduhan lengkap, jadi unduhan yang terputus tidak pernah terpakai.
5. **`fs.read:D:/PROGRAM/@App-Script`** jadi izin opsional, supaya library tidak perlu dibuka sebagai proyek.
6. **`@types/google-apps-script` punya sakelar sendiri.** Environment ON selama tipe itu atau satu library aktif, sama seperti plugin asli.

## Alternatif yang ditolak

- Tetap bertanya sebelum membuat `jsconfig.json`: itu yang membuat plugin terasa tidak jalan.
- Menyuntik tipe ke language server: API 1.25 tidak punya jalannya. Diajukan ke OpenIDEA sebagai PR; sampai dirilis, `jsconfig.json` tetap dipakai.
- Mengunduh lewat Apps Script API langsung: perlu mengelola kredensial sendiri.

## Beda yang tersisa dengan plugin JetBrains

- Pengaturan library berupa daftar pilihan, bukan halaman tabel.
- `jsconfig.json` ada di folder proyek, dan tetap ada setelah Disable.
- Set Up clasp menyalin perintah untuk dijalankan di terminal.

## Konsekuensi

Izin opsional baru: `process:clasp`, `clipboard`, `fs.read:...`. `doc_url` di storage dipindah ke `doc_urls` saat dibaca.
