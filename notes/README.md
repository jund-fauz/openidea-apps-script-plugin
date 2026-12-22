# Catatan plugin Apps Script Environment (OpenIDEA)

## Struktur

- `decisions/`: satu keputusan desain per berkas. Isinya tidak ditulis ulang; keputusan baru menggantikan yang lama.
- `journal/`: catatan kerja per hari.
- `gotchas.md`: jebakan khusus plugin ini.

## Keputusan

| No. | Judul | Status |
| --- | --- | --- |
| [0001](decisions/0001-arsitektur-port-openidea.md) | Arsitektur port, sumber kecerdasan JS/TS, dan tabel kesetaraan | Berlaku; sumber tipe dasar diubah oleh 0002, `jsconfig.json` dan sumber library oleh 0003 |
| [0002](decisions/0002-tipe-dibawa-plugin.md) | Tipe Apps Script dibawa plugin | Berlaku |
| [0003](decisions/0003-versi-library-dan-sambungan-otomatis.md) | Versi library dari `appsscript.json`, dan tipe tersambung otomatis | Berlaku |

## Jurnal

- [2026-12-22](journal/2026-12-22.md): versi library, sambungan otomatis, 0.3.0
- [2026-12-21](journal/2026-12-21.md): port pertama, 0.1.0; tipe dibawa plugin, 0.2.0
