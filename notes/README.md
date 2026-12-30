# Catatan plugin Apps Script Environment (OpenIDEA)

## Struktur

- `decisions/`: satu keputusan desain per berkas. Isinya tidak ditulis ulang; keputusan baru menggantikan yang lama.
- `journal/`: catatan kerja per hari.
- `gotchas.md`: jebakan khusus plugin ini.

## Keputusan

| No. | Judul | Status |
| --- | --- | --- |
| [0001](decisions/0001-arsitektur-port-openidea.md) | Arsitektur port, sumber kecerdasan JS/TS, dan tabel kesetaraan | Berlaku; sumber tipe dasar diubah oleh 0002, `jsconfig.json` dan sumber library oleh 0003, `jsconfig.json` dihapus oleh 0006 |
| [0002](decisions/0002-tipe-dibawa-plugin.md) | Tipe Apps Script dibawa plugin | Berlaku; setting folder tipe dihapus oleh 0006 |
| [0003](decisions/0003-versi-library-dan-sambungan-otomatis.md) | Versi library dari `appsscript.json`, dan tipe tersambung otomatis | Berlaku; sumber library diubah oleh 0005, `jsconfig.json` diganti oleh 0006, pengaturan dan Set Up clasp oleh 0009 |
| [0004](decisions/0004-id-publisher-jund-fauz.md) | ID plugin memakai publisher `jund-fauz` | Berlaku |
| [0005](decisions/0005-import-dari-appsscript-json.md) | Library diimpor dari `appsscript.json`, tanpa memilih folder | Berlaku; Enable diubah oleh 0010, unduhan HEAD oleh 0024 |
| [0006](decisions/0006-library-skrip-lewat-api.md) | Tipe dan library lewat API library skrip, tanpa `jsconfig.json` | Berlaku |
| [0007](decisions/0007-schema-dari-paket-jsr.md) | Tipe bawaan ditambah schema dari `@jund-fauz/google-apps-script-types` | Berlaku |
| [0008](decisions/0008-cek-tipe-dengan-compiler-typescript.md) | Cek tipe dengan compiler TypeScript di proses Node.js | Berlaku |
| [0009](decisions/0009-dialog-halaman-web.md) | Pengaturan, library, dan Set Up clasp menjadi dialog halaman web | Berlaku; dilengkapi oleh 0011 |
| [0010](decisions/0010-enable-mengikuti-auto-enable.md) | Enable mengikuti pilihan otomatis, dan versi lama dipakai sampai yang baru ada | Berlaku |
| [0011](decisions/0011-mode-cek-tipe-dan-pemilih-berkas.md) | Mode cek tipe, pemilih banyak berkas, dan Apply di dialog | Berlaku |
| [0012](decisions/0012-salinan-library-mengikuti-checker.md) | Salinan library untuk language server mengikuti `checker.cjs` | Berlaku; dilengkapi oleh 0013 |
| [0013](decisions/0013-kelas-dengan-key-saat-jalan.md) | Kelas yang menulis `this[key]` punya anggota dengan nama apa pun | Berlaku |
| [0014](decisions/0014-objek-sebagai-string.md) | Objek kelas boleh dipakai sebagai argumen string | Berlaku; dilengkapi oleh 0021 |
| [0015](decisions/0015-centang-menambah-ke-appsscript-json.md) | Mencentang library menambahkannya ke `appsscript.json` | Berlaku |
| [0016](decisions/0016-nomor-build-yang-belum-dirilis.md) | Build yang belum dirilis bernomor `-dev.N` | Berlaku |
| [0017](decisions/0017-fungsi-es2025-sintaks-es2020.md) | Fungsi sampai ES2025, sintaks sampai ES2020 | Berlaku |
| [0018](decisions/0018-layanan-lanjutan-google.md) | Layanan lanjutan Google dipilih di dialog | Sebagian digantikan 0019 |
| [0019](decisions/0019-default-layanan-ikut-editor.md) | Default layanan lanjutan ikut editor Apps Script | Berlaku; poin 5 digantikan 0023 |
| [0020](decisions/0020-layanan-belum-aktif-error.md) | Layanan yang dipakai tetapi belum aktif adalah error | Berlaku |
| [0021](decisions/0021-number-untuk-method-string.md) | Number untuk method string bawaan JavaScript hanya peringatan | Berlaku |
| [0022](decisions/0022-plugin-webstorm-ditinggalkan.md) | Plugin WebStorm ditinggalkan, fokus ke OpenIDEA | Berlaku |
| [0023](decisions/0023-tipe-dari-paket-pengguna.md) | Tipe layanan lanjutan dari paket pengguna | Berlaku |
| [0024](decisions/0024-head-diunduh-ulang-selama-dipakai.md) | HEAD diunduh ulang di latar belakang selama dipakai | Berlaku |

## Jurnal

- [2026-12-30](journal/2026-12-30.md): rilis publik 0.8.0; HEAD diunduh ulang di latar belakang, 0.9.0-dev.1
- [2026-12-29](journal/2026-12-29.md): library yang memuat big.js tidak lagi bertipe `any`, 0.8.0-dev.16
- [2026-12-24](journal/2026-12-24.md): key hasil `initObject` tidak lagi error, 0.8.0-dev.8; objek kelas sebagai argumen string, 0.8.0-dev.9; mencentang library menambahkannya ke `appsscript.json`, 0.8.0-dev.10; nomor `-dev.N`; fungsi ES2025 dan sintaks ES2020, 0.8.0-dev.11; layanan lanjutan Google, 0.8.0-dev.12; number untuk method string, 0.8.0-dev.14; tipe dari paket pengguna, 0.8.0-dev.15; plugin WebStorm ditinggalkan
- [2026-12-23](journal/2026-12-23.md): import dari `appsscript.json`, 0.6.0; ikon plugin, 0.7.0; tanpa `jsconfig.json`, 0.8.0-dev.1; schema dari paket JSR, 0.8.0-dev.2; cek tipe dengan compiler TypeScript, 0.8.0-dev.5; dialog, perilaku dan tipe seperti plugin WebStorm, 0.8.0-dev.6; sisa dialog dan tipe, 0.8.0-dev.7
- [2026-12-22](journal/2026-12-22.md): versi library, sambungan otomatis, 0.3.0; ID baru, 0.4.0; siap registry, 0.5.0
- [2026-12-21](journal/2026-12-21.md): port pertama, 0.1.0; tipe dibawa plugin, 0.2.0
