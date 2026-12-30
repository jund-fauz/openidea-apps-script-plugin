# Jebakan

## Plugin OpenIDEA pada umumnya

- **Hasil provider yang lebih lama dari 50 ms dibuang tanpa pesan.** Membaca berkas dan mengindeks proyek dilakukan di event (`activate` hanya memanggil `host::schedule`), provider memakai hasil yang sudah ada. Diagnostik lebih aman di-*publish* dari event.
- **`plugin_dir()` hanya untuk berkas datar.** Folder yang belum ada adalah error, dan tidak ada API untuk membuat atau menghapusnya. Nama proyek dimasukkan ke nama berkas.
- **Dialog pilih folder tidak memberi izin baca.** Berkas di luar proyek yang terbuka tetap tidak terbaca.
- **Code action `source.organizeImports` harus membawa edit langsung.** Action yang hanya berisi `data` dilewati oleh Optimize Imports.
- **MockHost hanya menganggap path berawalan `/` sebagai absolut** di `add_file`/`find_files`; root `D:/…` membuat berkas tidak ketemu. Di tes pakai `/work/...`. Path Windows karena itu tidak diuji oleh MockHost.
- **Berkas dengan path relatif di MockHost dimiliki semua proyek.** Pakai path absolut kalau tes punya lebih dari satu proyek.
- **`host::schedule` di bawah 250 ms gagal**, dan `let _ =` menyembunyikannya: 0.1.0 tidak pernah membaca proyek saat start.

- **Proses plugin selalu jalan di folder proyek.** Alat yang harus menulis ke tempat lain perlu diarahkan lewat argumennya (clasp: `-P <berkas konfigurasi>`, `rootDir` relatif ke berkas itu).
- **Program yang dipasang setelah izinnya diberikan gagal dengan "was not found on PATH when this permission was allowed"**, bukan `NotFound`. Izinnya harus dilepas lalu dipilih lagi.
- **`host::watch_paths` tidak rekursif** dan mengganti daftar sebelumnya; maksimal 32 path.
- **`host::run_command` menahan seluruh plugin sampai programnya selesai**, termasuk completion. Pekerjaan berkala memakai `host::start` dan dibaca dari timer. Di MockHost, proses `host::start` baru selesai setelah `child.wait` dengan batas di atas 0 ms; `poll` saja tidak pernah memberi `status`.

## Parser oxc 0.163

- `ParserReturn.panicked` sekarang `fatal_error`; `JSStr` tidak punya `Display`, pakai `.value.display()`.

## TypeScript

- **Satu `module.exports` atau `exports.x` di mana pun dalam berkas `.js` membuat seluruh berkas jadi modul CommonJS**, juga di dalam IIFE. Global `MASTER` hilang dan semua hasil impor library bertipe `any`, tanpa error. Terjadi saat library memuat big.js (`0_Big.js`). `typings.rs` dan `checker.cjs` menulisnya sebagai `(module).exports`, yang tidak dikenali TypeScript sebagai CommonJS.
- Tanpa `jsconfig.json`, vtsls memakai `moduleDetection: "force"`: global tidak dibagi antar berkas.
- Pada berkas JS, completion TypeScript juga berisi semua kata di berkas itu (`kind: "warning"`); saring saat membandingkan hasil di tes.
- Parameter callback pada receiver union (`A[] | B[]`) bertipe `any`.

## JSDoc

- `{A|B}` bukan enum: nama satu huruf besar (boleh diikuti satu angka) dianggap parameter tipe, sama seperti plugin asli.

## Host OpenIDEA (0.8.0-dev.6)

- **`project.write_file` gagal dengan `Invalid` pada dokumen yang belum disimpan.** Pakai edit dokumen. Edit di belakang layar (`apply_document_edits`) tidak masuk riwayat undo; `ctx.editor().apply_edits` masuk. Plugin tidak bisa menyimpan dokumen.
- **Id timer unik per plugin, bukan per jendela.** Menjadwalkan id yang sama dari jendela lain menggantikannya.
- **Ikon item status bar tidak bisa diganti saat jalan.** Deklarasikan satu item per keadaan dan sembunyikan yang lain. Menunya paling banyak 64 entri.
- **Event view hanya punya 5 detik.** Pekerjaan lama butuh `begin_task` atau timer.
- **Teks yang bersebelahan di grid CSS menyatu jadi satu sel.** Bungkus dengan `span`.
- **`host::setting` mengembalikan `None` untuk kunci yang tidak ada di schema.** Nilai setelan yang dihapus tidak bisa dipindahkan di versi yang sama.
- **Host tidak menggabungkan baris completion plugin dan tsserver.** Jangan tawarkan apa yang sudah ditawarkan tsserver.
- **TypeScript mengabaikan komentar JSDoc yang ada setelah kode di baris yang sama.**

## Build

- **`openidea-plugin build` gagal dengan `engines.openidea "^1.26" does not match this IDE's plugin API 1.25.0`.** CLI di `../.tools/bin` lebih lama; pakai `../.tools/nightly/bin/openidea-plugin.exe`.
