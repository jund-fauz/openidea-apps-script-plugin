# 0005: Library diimpor dari `appsscript.json`, tanpa memilih folder

- **Tanggal:** 2026-12-23
- **Status:** Diterima
- **Mengubah:** 0003 (poin 3: HEAD memakai berkas library sendiri; library harus dibuka sebagai proyek sekali)

## Konteks

Plugin hanya boleh membaca berkas di proyek yang terbuka, jadi folder library harus dipilih dan dibuka sekali. Pengguna meminta import diurus plugin sepenuhnya, dibaca dari `appsscript.json`.

## Keputusan

1. **Nama, script ID, dan versi library dibaca dari `appsscript.json`.** Terjadi saat Enable, saat proyek yang sudah ON dibaca, dan saat berkas itu berubah. Tidak ada dialog.
2. **HEAD juga diunduh lewat clasp**, sekali per sesi dan setiap kali Import dijalankan. Salinan lama dipakai sampai unduhan baru selesai.
3. **Folder yang dilampirkan jadi opsional** (Configure > library > Attach). Untuk HEAD, folder itu didahulukan selama bisa dibaca; untuk versi bernomor hanya `.d.ts`-nya yang dipakai.
4. **`ProjectConfig.imported`** mencatat nama yang sudah diimpor, supaya library yang dimatikan atau dihapus pengguna tidak hidup lagi sendiri. Enable dan Import mengosongkannya.
5. Library yang hilang dari `appsscript.json` dimatikan, kecuali punya folder. Berkas yang sedang bukan JSON sah diabaikan.

## Alternatif yang ditolak

- Izin baca untuk folder yang dipilih di dialog: perlu PR ke OpenIDEA, dan pengguna tetap harus memilih folder.

## Konsekuensi

- Tanpa izin `process:clasp`, atau tanpa login clasp, library tidak punya isi; notifikasinya membuka Set Up clasp.
- Perubahan library yang belum di-`clasp push` tidak terlihat, dan `.d.ts` tidak ada, kecuali foldernya dilampirkan.
- Library yang dipakai di luar `appsscript.json` tidak bisa ditambah lagi; yang sudah tersimpan tetap jalan.
- Fitur baru: 0.6.0.
