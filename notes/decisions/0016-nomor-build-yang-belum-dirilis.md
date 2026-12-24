# 0016: Build yang belum dirilis bernomor `-dev.N`

- **Tanggal:** 2026-12-24
- **Status:** Diterima

## Konteks

Setiap build lokal diberi nomor rilis baru, padahal rilis publik terakhir 0.7.0. Rilis publik berikutnya akan melompat ke 0.14.0. Pengguna tidak mau nomor publiknya melompat.

## Keputusan

1. Build yang belum dirilis memakai nomor rilis publik berikutnya ditambah `-dev.N`. `N` naik di setiap build yang diberikan ke pengguna.
2. Nomor rilis publik berikutnya ditentukan dari perubahan terbesar sejak rilis publik terakhir. Saat rilis, `-dev.N` dibuang dan change notes-nya digabung.
3. Versi yang sudah dibuat dinomori ulang satu per satu, juga di catatan lama:

| Dulu | Sekarang |
| --- | --- |
| 0.8.0 | 0.8.0-dev.1 |
| 0.9.0 | 0.8.0-dev.2 |
| 0.9.1 | 0.8.0-dev.3 |
| 0.9.2 | 0.8.0-dev.4 |
| 0.10.0 | 0.8.0-dev.5 |
| 0.11.0 | 0.8.0-dev.6 |
| 0.12.0 | 0.8.0-dev.7 |
| 0.12.1 | 0.8.0-dev.8 |
| 0.13.0 | 0.8.0-dev.9 |
| 0.14.0 | 0.8.0-dev.10 |

## Alternatif yang ditolak

- Menggabungkan semuanya menjadi satu `0.8.0-dev.1`: ditolak pengguna, tidak konsisten.

## Konsekuensi

- Pesan commit dan berkas `.oiplugin` lama masih memakai nomor dulu; tabel di atas menghubungkannya.
- OpenIDEA yang sudah memasang 0.8.0 sampai 0.14.0 lama mungkin menganggap versi `-dev` lebih lama.

## Dampak SemVer

Tidak ada perubahan kode. Rilis publik berikutnya 0.8.0.
