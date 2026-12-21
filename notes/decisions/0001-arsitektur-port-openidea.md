# 0001: Arsitektur port plugin Apps Script ke OpenIDEA

- **Tanggal:** 2026-12-21
- **Status:** Diterima
- **Asal:** `internal-tools/apps-script-plugin` (Kotlin, WebStorm)

## Konteks

Plugin WebStorm menumpang pada mesin JavaScript WebStorm (PSI, resolve, tipe, inspeksi). OpenIDEA tidak punya mesin seperti itu. Yang ditemukan di kode OpenIDEA (`openidea/src`, API plugin 1.25):

| Fakta | Bukti |
| --- | --- |
| JS/TS dilayani language server **vtsls** (tsserver), cadangannya typescript-language-server | `src/languages/javascript.toml` |
| `.gs` tidak termasuk ekstensi JavaScript; pengguna harus memetakannya di Settings > File Types | berkas yang sama |
| Proyek tanpa `jsconfig.json`/`tsconfig.json` didaftarkan sebagai "external project" dengan `moduleDetection: "force"`: tiap berkas jadi modul, jadi **global tidak dibagi antar berkas**. Tipe DOM ada, `checkJs` mati | `crates/ide-lsp/src/external_project.rs` |
| Kalau ada `jsconfig.json`, konfigurasi itu yang dipakai | berkas yang sama |
| Plugin hanya boleh membaca lewat API `lsp_hover_info`, `lsp_definition`, `lsp_references`, dll. `workspace/executeCommand` dan `didChangeConfiguration` ditolak, jadi plugin tidak bisa menyuntik library atau opsi ke tsserver | `crates/ide-lsp/src/plugin_requests.rs` |
| Tidak ada API untuk menyaring diagnostik atau item completion milik server | WIT dan SDK 1.25 |
| Provider editor: hasil yang lebih lama dari 50 ms dibuang | `docs/en/plugins/architecture.mdx` |
| Diagnostik yang di-*publish* dari event tidak kena batas 50 ms dan bisa disegarkan kapan saja | `docs/en/plugins/guides/diagnostics.mdx` |
| Code lens tampil satu baris di atas fungsi; semua lens satu fungsi berbagi baris itu. Inlay hint hanya di dalam baris | `src/editor/lsp/codeLens.ts` |
| Dialog pilih folder tidak memberi izin baca. Berkas hanya terbaca kalau ada di proyek yang sedang terbuka (jendela mana pun) atau lewat izin `fs.read:<path>` yang tetap di manifest | `plugins/README.md`, `host.rs` |
| `host::fs::plugin_dir()` bisa ditulis tanpa izin tambahan dan path-nya nyata, jadi tsserver bisa membacanya | `docs/en/plugins/lifecycle.mdx` |

**clasp** (3.4.1, terpasang di PC ini, `build/src/core/files.js` dan `clasp.js`): yang diunggah hanya ekstensi skrip (`.js`, `.gs`), `.html`, dan JSON **yang bernama `appsscript`**. `jsconfig.json` tidak ikut terunggah; berkas `.js` atau `.html` baru di proyek **akan** ikut.

**Uji dengan TypeScript 6.0.3 asli** (language service, dijalankan dengan bun): sebuah `jsconfig.json` yang meng-`extends` konfigurasi di luar proyek dengan `moduleDetection: "legacy"`, `lib: ["ES2020"]`, dan deklarasi library memberi secara bawaan: global antar berkas, `const { initStorage } = MASTER` bertipe benar, completion nilai enum string, completion key objek, tanpa DOM.

## Keputusan

Dua lapis.

### Lapis A: selalu jalan saat environment aktif, tidak menulis apa pun ke proyek

Mesin kecil di plugin: parser **oxc** (crate Rust, 0,83 MB sebagai wasm), pohon sintaks yang bisa disimpan di memori, resolusi nama per scope, dan penilai nilai/tipe yang sangat terbatas.

Mesin sendiri dibenarkan hanya untuk yang terbukti tidak bisa diberikan tsserver lewat API plugin:

| Fitur | Kenapa bukan dari server |
| --- | --- |
| Auto-import `const { x } = MASTER` | Bentuk import Apps Script, bukan ES module; server tidak mengenalnya |
| Inspeksi import hilang, "unused" lintas berkas, optimize imports | Sama; dan API tidak memberi pohon sintaks. Cukup sintaks + scope, tanpa tipe |
| Hint spreadsheet | Mengikuti nilai (variabel, parameter dari pemanggil, template), bukan tipe |
| Error enum string dan rest yang diratakan | Server hanya bisa lewat `checkJs`, yang menyalakan semua error tipe dan tidak bisa disaring plugin. Aturan `T \| T[]` untuk rest yang diratakan tidak ada di TypeScript |
| Mengganti key yang sudah ada saat completion | Server menyisipkan, tidak mengganti sisa key |

Yang **tidak** dibuat sendiri: inferensi generik, narrowing, tipe callback, tipe bawaan ECMAScript, hover, rename, go to definition umum. Penilai tipe hanya mengenal literal, konstanta, `new`, objek/array literal, dan `@return`/`@type`/`@param` JSDoc yang langsung; selain itu tipenya "tidak diketahui" dan plugin **diam**. Salah lapor lebih buruk daripada tidak melapor.

Diagnostik di-*publish* dari event (`document-changed` dengan jeda, `file-opened`, `files-changed`), bukan lewat provider: bebas batas 50 ms, dan bisa disegarkan saat environment atau berkas lain berubah.

### Lapis B: perintah "Create jsconfig.json for Apps Script", dengan konfirmasi

Menulis satu berkas `jsconfig.json` ke proyek, yang isinya `extends` ke konfigurasi di `plugin_dir`. Konfigurasi itu memuat ES2020 tanpa DOM, `@types/google-apps-script` bila ada, dan salinan library yang dibungkus:

```js
var MASTER = (() => { /* sumber library */ return { initStorage, response } })()
```

Bukan modul ES, supaya vtsls tidak menawarkan `import … from` ke folder plugin, dan nama library tidak bocor jadi global. Kelas library dijadikan alias tipe global supaya JSDoc `{Storage}` terbaca.

- Perlu izin `project.write`, dijadikan **opsional**.
- `jsconfig.json`/`tsconfig.json` yang sudah ada tidak pernah ditimpa; pengguna diberi baris `extends` untuk ditambahkan sendiri.

### Library

Disimpan di `host::storage` (berlaku untuk semua proyek), aktivasinya per proyek. Sumbernya dibaca selama foldernya ada di proyek yang sedang terbuka, lalu salinannya disimpan di `plugin_dir` supaya tetap jalan setelah jendela itu ditutup. Kalau belum terbuka, perintah Import menawarkan membuka foldernya.

UI memakai kontrol bawaan (menu status bar, picker, input, halaman settings). Tidak perlu web view.

## Alternatif yang ditolak

- **Hanya mengandalkan tsserver lewat `lsp_*`.** Tidak memberi pohon sintaks, tidak bisa mengatur server, dan tiap panggilan terlalu lambat untuk batas 50 ms.
- **`checkJs: true` untuk error enum.** Menampilkan semua error tipe pada kode Apps Script lama, tanpa cara menyaringnya.
- **Menulis `.d.ts` atau salinan library ke proyek.** Mengotori proyek, dan salinan `.js` akan diunggah clasp.
- **Izin baca seluruh home/drive.** Terlalu luas; satu drive penuh bahkan ditolak manifest.
- **Language server sendiri.** Tidak bisa menggantikan vtsls dan butuh Node.
- **Parser tulisan sendiri.** oxc sudah ada, murni Rust, dan kecil.

## Tabel kesetaraan

| Fitur asli | Status | Keterangan |
| --- | --- | --- |
| Toggle environment per proyek, menu Tools | Dipindah | |
| Status bar `GAS: OFF/ON/ON (n)` dengan menu | Dipindah | |
| Toggle per library, auto-enable | Dipindah | |
| Notifikasi aktif/nonaktif dan library-nya | Dipindah | |
| Tambah, ubah nama, hapus library; URL dokumentasi | Disesuaikan | Lewat picker dan input, bukan dialog tabel |
| Import library dari WebStorm; visibility Global/Project; Debug/Release | Tidak mungkin | Konsep registry library WebStorm; OpenIDEA tidak punya |
| Library di luar proyek | Disesuaikan | Foldernya harus pernah terbuka di sebuah jendela |
| ES2020 tanpa DOM, `@types/google-apps-script`, tipe library | Disesuaikan | Lapis B, atas perintah pengguna |
| Global dibagi antar berkas | Disesuaikan | Plugin sendiri: selalu. Server: lewat Lapis B |
| Completion auto-import + sisip import | Dipindah | |
| Anggota `MASTER.` dan global berkas lain di completion | Dipindah | Dari plugin sebelum Lapis B, dari server sesudahnya |
| Go to Definition ke sumber library dan global berkas lain | Dipindah | Provider `definition`; bila Lapis B aktif, server juga menunjuk ke salinan di folder plugin |
| Item lokal di atas item auto-import | Disesuaikan | Lewat `sort_text`; urutan akhir ditentukan editor |
| Inspeksi import hilang + quick fix | Dipindah | |
| "Unused" lintas berkas | Disesuaikan | Peringatan plugin sendiri; tanda abu-abu server tidak bisa dimatikan |
| Optimize imports | Disesuaikan | Perintah sendiri dan code action; lihat catatan gotchas |
| Find Usages lintas berkas | Disediakan IDE | Setelah Lapis B |
| Hint spreadsheet di atas fungsi | Disesuaikan | Code lens: Spreadsheet dan Sheet satu baris, tanpa tooltip |
| Enum string JSDoc: error dan completion | Dipindah | |
| Mematikan peringatan bawaan soal enum | Tidak perlu | tsserver tanpa `checkJs` tidak melaporkannya |
| Rest yang diratakan: error, key tak dikenal, completion key | Dipindah | Diam bila tipenya tidak diketahui |
| Error array pada rest yang tidak diratakan | Tidak dipindah | Itu pemeriksaan bawaan WebStorm |
| Tipe generik callback (`find` di dalam `map`) | Disediakan IDE | tsserver |
| Parameter callback pada receiver union | Tidak mungkin | tsserver memberi `any`; tidak ada hook tipe |
| Hint tipe parameter bertahan setelah library berubah | Tidak perlu | Bug khusus WebStorm |
| Indent 2 spasi | Disediakan IDE | Bawaan JavaScript OpenIDEA sudah 2 spasi; tidak ada API code style |

## Konsekuensi

- Tanpa Lapis B, tipe library tidak muncul di hover dan completion `MASTER.` milik server.
- Salinan library basi selama foldernya tidak terbuka di jendela mana pun.
- oxc 0.x bisa berubah API-nya; versinya dikunci di `Cargo.lock`.

## Dampak API/SemVer

Versi pertama, 0.1.0. Id plugin, id perintah, dan format `host::storage` menjadi kontrak; mengubahnya menaikkan MINOR selama masih 0.x. Butuh OpenIDEA API `^1.25`.
