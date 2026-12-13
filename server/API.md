# API — kontrak, perilaku, dan keputusan desain

Seluruh API bermuara di satu alamat, `POST /api`, ditambah `GET /api` untuk pemeriksaan hidup (*health check*). Setiap permintaan berisi `{action, idToken, payload}`, dan setiap respons adalah HTTP 200 berbentuk `{ok, data}` atau `{ok:false, error:{code, message}}`. Panduan menjalankan dan menyebarkan API ada di [README.md](README.md).

Tiga aturan pokok:

1. Urutan pemeriksaan: *body* → `action` → token → pembatasan domain → aksi (bagian 1).
2. Dua batas berlaku sebelum token diperiksa: *body* 24 MiB dan 1.000 nilai JSON (bagian 1).
3. Satu tiket = satu pembayaran. Skor dibulatkan; skor ≤ `batasLulusSimilarity` (nilai bawaan 25) berarti `Lulus`. Menghapus tiket, satu per satu atau massal, bersifat permanen dan tanpa surel, serta nomor tiket tidak dipakai ulang (bagian 5 dan 6).

**Pilih tujuan Anda:**

1. Memanggil API dari aplikasi web: [1. Kontrak HTTP](#1-kontrak-http), [2. Aksi](#2-aksi), [3. getBootstrap](#3-getbootstrap)
2. Mengurus berkas dan tiket: [4. Berkas](#4-berkas), [5. Tiket, Status, Riwayat Cek](#5-tiket-status-riwayat-cek)
3. Menelusuri atau menghapus riwayat: [6. Riwayat Admin](#6-riwayat-admin-gethistory)
4. Mengubah pengaturan: [7. Pengaturan](#7-pengaturan)
5. Mencari alasan di balik perilaku: [8. Perilaku yang Perlu Diketahui](#8-perilaku-yang-perlu-diketahui) dan [9. Keputusan Desain](#9-keputusan-desain). Cara menguji: [10. Tes](#10-tes)

## 1. Kontrak HTTP

Semua aksi dikirim ke satu alamat, `POST /api`, dengan *body* JSON `{action, idToken, payload}` dan *header* `Content-Type: text/plain`. Tipe konten ini dipilih agar peramban tidak menjalankan *preflight* CORS.

| *Field* | Isi | Bila tidak sah |
| --- | --- | --- |
| `action` | Nama aksi (bagian 2) | Kosong: `BAD_REQUEST` "Parameter action wajib diisi." |
| `idToken` | ID token Google Sign-In | Kosong atau bukan string: `UNAUTHORIZED` "Token autentikasi Google tidak ditemukan." |
| `payload` | Argumen aksi | Nilai *falsy*: dibaca sebagai `{}` |

*Body* kosong dijawab `BAD_REQUEST` "Payload kosong.". *Body* yang bukan JSON yang sah dijawab `INTERNAL_ERROR`.

**Respons selalu HTTP 200.** Aplikasi web menampilkan `message` dan mencabang menurut `code`:

```json
{ "ok": true,  "data": { } }
{ "ok": false, "error": { "code": "NOT_FOUND", "message": "Tiket tidak ditemukan." } }
```

Kode yang mungkin muncul ada 15: `BAD_REQUEST`, `UNKNOWN_ACTION`, `UNAUTHORIZED`, `TOKEN_EXPIRED`, `FORBIDDEN`, `NOT_FOUND`, `VALIDATION_ERROR`, `INVALID_STATE`, `PROFILE_REQUIRED`, `QUEUE_LIMIT_REACHED`, `REVISION_LIMIT_REACHED`, `DOMAIN_RESTRICTED`, `BUSY`, `INTERNAL_ERROR`, dan `CONFIG_ERROR`. `CONFIG_ERROR` sudah dideklarasikan, tetapi belum ada jalur yang mengembalikannya.

**Urutan pemeriksaan:** *body* → `action` → token → pembatasan domain → aksi.

**Nilai JSON dibaca dengan semantik JavaScript.** *Field* yang absen setara dengan `undefined`; gabungan `x || y` mengikuti aturan JavaScript; `String(0 || '')` menjadi `''`; `Number(null)` menjadi `0`; `parseInt('20abc')` menjadi `20`. *Body* yang bukan objek (`"abc"` atau `[]`) dibaca sebagai semua *field* kosong, sehingga menghasilkan `BAD_REQUEST`; *body* `null` menghasilkan `INTERNAL_ERROR`.

**Dua batas berlaku sebelum token diperiksa**, karena *body* dibaca lebih dulu:

| Batas | Bila terlampaui |
| --- | --- |
| *Body* 24 MiB | HTTP 413 dari transport (Caddy atau API), di luar kontrak `ok/error` |
| 1.000 nilai JSON (`MAX_JSON_VALUES`) | `BAD_REQUEST` "Permintaan terlalu rumit untuk dibaca." |

Unggahan sah terbesar adalah ± 20 MiB dalam bentuk base64 (naskah 10 MiB + surat PDF 5 MiB), jadi masih di bawah batas *body*. Permintaan dari aplikasi web mengandung paling banyak ± 20 nilai JSON. Berkas yang melewati batas ukurannya sedikit ditolak dengan `VALIDATION_ERROR` yang jelas.

## 2. Aksi

"Staf" adalah akun aktif di tabel `staff`, didaftarkan lewat perintah `staff` dan tidak lewat API. "Pemilik" adalah pengguna yang surelnya sama dengan surel pada tiket.

Dalam kolom Aturan, `A → KODE` berarti: bila syarat A gagal, API menjawab `KODE`. Syarat diperiksa berurutan dari kiri.

| `action` | Siapa | Aturan | `data` |
| --- | --- | --- | --- |
| `getBootstrap` | semua pengguna yang masuk | — | bagian 3 |
| `saveProfile` | mahasiswa | staf → `FORBIDDEN`; `namaLengkap`, `nim`, `prodi`, `noWhatsapp` wajib; nomor WhatsApp harus cocok `^08\d{7,13}$` setelah normalisasi (`+62` atau `62` menjadi `0`) | sama seperti `getBootstrap` |
| `submitTicket` | mahasiswa | profil belum terisi → `PROFILE_REQUIRED`; `jenisDokumen` dan `judulSingkat` wajib; `naskah` dan `buktiBayar` wajib, format dan ukuran diperiksa (bagian 4); jumlah tiket aktif di bawah `maksAntreanAktif`, selain itu → `QUEUE_LIMIT_REACHED` | `{ticket}` + surel konfirmasi |
| `submitFix` | pemilik | `ticketId` wajib; tiket harus ada; status `Perlu Perbaikan`; berkas yang diminta `targetPerbaikan` wajib diganti | `{ticket}` |
| `submitRevision` | pemilik | `ticketId` wajib; tiket harus ada; status `Revisi`; kuota tersisa, selain itu → `REVISION_LIMIT_REACHED`; `naskah` wajib | `{ticket}` + surel |
| `claimTicket` | staf | tiket harus ada; status `Menunggu` atau `Diproses` | `{ticket, file}`; `file` = naskah saat ini |
| `releaseTicket` | staf | tiket harus ada; status `Diproses` | `{ticket}` |
| `requestFix` | staf | `targetPerbaikan` harus `Naskah`, `Bukti_Bayar`, atau `Keduanya`; `alasan` atau `catatanTambahan` wajib diisi (salah satu cukup); tiket harus ada; status `Menunggu` atau `Diproses` | `{ticket}` + surel |
| `submitResult` | staf | `skorSimilarity` 0–100; `fileHasil` wajib (PDF); tiket harus ada; status `Menunggu` atau `Diproses`; kuota tersisa | `{ticket}` + surel hasil |
| `cancelTicket` | staf | `alasan` wajib; tiket harus ada; status `Menunggu`, `Diproses`, atau `Perlu Perbaikan`, atau `Revisi` yang masih bersisa kuota | `{ticket}` + surel pembatalan |
| `deleteTicket` | staf | tiket harus ada; status apa pun | `{ticketId, deletedFiles, deletedBytes}` (bagian 5), tanpa surel |
| `getFileBlob` | pemilik atau staf | tiket harus ada; `fileType` harus `naskah`, `bukti`, atau `hasil`; `putaran` opsional (bagian 5) | `{base64, mimeType, fileName}` |
| `getHistory` | staf | `pageSize` 1–100 (nilai bawaan 20), `page`, `search`, `status`, `prodi`, `tanggalDari`, `tanggalSampai` (bagian 6) | `{items, page, pageSize, totalItems, totalPages}` |
| `previewDeleteHistory` | staf | saringan `getHistory` (bagian 6); lebih dari 10.000 tiket cocok → `VALIDATION_ERROR` | `{tickets, files, bytes}` (bagian 6) |
| `deleteHistory` | staf | saringan yang sama; maksimal 10.000; `expectedTickets` opsional; jumlah berbeda → `VALIDATION_ERROR`, tanpa menghapus | `{deletedTickets, deletedFiles, bytes}` (bagian 6), tanpa surel |

Tiket "aktif" berarti berstatus `Menunggu` atau `Diproses`.

Aturan yang gagal menghasilkan kode menurut jenisnya: aturan status → `INVALID_STATE`; bukan pemilik atau bukan staf → `FORBIDDEN`; nilai di luar pilihan (`targetPerbaikan`, `fileType`) → `VALIDATION_ERROR`; tiket tidak ditemukan → `NOT_FOUND`.

**Batas teks.** Panjang dihitung dalam karakter setelah *trim*.

| *Field* | Label pada pesan | Batas (karakter) |
| --- | --- | --- |
| `namaLengkap` | `Nama Lengkap` | 150 |
| `nim` | `NIM` | 32 |
| `prodi` | `Program Studi` | 100 |
| `jenisDokumen` | `Jenis dokumen` | 100 |
| `judulSingkat` | `Judul singkat` | 200 |
| `alasan` pada `requestFix` | `Alasan perbaikan` | 2.000 |
| `catatanTambahan` pada `requestFix` | `Catatan tambahan` | 2.000 |
| `catatanStaff` pada `submitResult` | `Catatan admin` | 2.000 |
| `alasan` pada `cancelTicket` | `Alasan pembatalan` | 2.000 |

Pesan untuk teks yang terlalu panjang: "`LABEL` terlalu panjang (maksimal N karakter).", misalnya `Nama Lengkap terlalu panjang (maksimal 150 karakter).` Pesan untuk karakter kontrol (selain tab, baris baru, dan `\r`): "`LABEL` mengandung karakter kontrol yang tidak diizinkan." Karakter kontrol diperiksa lebih dulu, baru panjang. Keduanya menghasilkan `VALIDATION_ERROR`.

Untuk `namaLengkap`, `nim`, `prodi`, `jenisDokumen`, dan `judulSingkat`, batas panjang diperiksa sebelum syarat wajib; untuk `alasan` dan `catatanTambahan`, sesudahnya. Kode galatnya sama; hanya pesan yang muncul lebih dulu yang berbeda. Mode Demo tidak memeriksa batas ini. Aturan ini hanya berlaku di API.

## 3. getBootstrap

Satu permintaan `getBootstrap` memberi tahu aplikasi web peran pengguna dan data awalnya. Peran diperiksa berurutan: staf, lalu mahasiswa, lalu *onboarding*.

| Peran | Syarat | Isi `data` |
| --- | --- | --- |
| `staff` | surel terdaftar di `staff` dan aktif | `user` (lengkap dengan `staffRole`), `profile: null`, `settings`, `tickets` = semua tiket yang belum selesai **tertua lebih dulu** (termasuk `Perlu Perbaikan` dan `Revisi` yang masih bersisa kuota), `storageBytes` |
| `student` | profil sudah terisi | `user`, `profile` (`email`, `nim`, `namaLengkap`, `prodi`, `noWhatsapp`), `settings`, `tickets` = miliknya **terbaru lebih dulu** |
| `onboarding` | profil belum terisi | `user`, `profile: null`, `settings`, `tickets: []` |

Untuk peran `student`, permintaan ini juga mencatat waktu masuk terakhir di profil, maksimal satu kali per hari Jakarta, supaya penyegaran tetap ringan.

`storageBytes` adalah total ukuran semua berkas di registri tabel `files` (naskah, surat, dan PDF hasil, baik aktif maupun selesai), dipakai untuk kartu `Ukuran berkas`. Angkanya berasal dari registri, bukan dari disk: berkas yang gagal dihapus di disk (bagian 9) tidak terhitung. Aplikasi web mengurangi `deletedBytes` atau `bytes` setelah penghapusan, dan menambah ukuran PDF setelah `submitResult`. Total yang tepat diambil ulang pada *bootstrap* berikutnya.

## 4. Berkas

| Berkas | Format | Batas ukuran |
| --- | --- | --- |
| Naskah | `.docx` | 10 MiB |
| Surat lampiran | `.jpg`, `.jpeg`, `.png` | 600 KiB; diperkecil oleh peramban |
| Surat lampiran | `.pdf` | 5 MiB; tidak diperkecil |
| PDF hasil | `.pdf` | 10 MiB |

Batas dalam kode berkelipatan 1024, jadi satuannya MiB dan KiB. Pesan galat kepada pengguna menuliskannya sebagai "MB" dan "KB".

Aturan berkas:

- **Nama warisan `bukti…` dipertahankan** supaya data lama tetap terbaca: `buktiBayar`, `fileBuktiBayarId`, `Bukti_Bayar`, `fileType: "bukti"`, dan folder `03_Bukti_Pembayaran`. Kepada pengguna, berkas ini disebut "surat lampiran".
- **Ukuran dihitung dari panjang base64**, `ceil(len × 3 / 4)`, dengan toleransi 1 KiB. `sizeBytes` dari klien diabaikan. Awalan `data:…;base64,` dibuang bila ada.
- **`mimeType` dari klien diabaikan.** Jenis MIME ditetapkan dari ekstensi yang sudah tervalidasi: `docx`, `pdf`, `png`, `jpg` atau `jpeg`; ekstensi lain menjadi `application/octet-stream`. Tanpa aturan ini, `mimeType` bisa dipalsukan (misalnya `text/html`) dan peramban merender unggahan sebagai halaman web.
- **Lokasi penyimpanan** `DATA_DIR/files/<jenis>/<yyyy-MM>/<nama>`. Folder `<jenis>` bernama `01_Naskah_Masuk`, `02_Hasil_Turnitin`, atau `03_Bukti_Pembayaran`. Subfolder bulan dihitung menurut Asia/Jakarta, dan ikut terhapus bila berkas terakhir di dalamnya terhapus.
- **ID berkas** yang dikirim ke aplikasi web adalah UUID dari tabel `files`. Aplikasi web tidak mengirimnya kembali: berkas diambil lewat `ticketId`, `fileType`, dan `putaran`.

**Nama berkas** disusun dari ID tiket, NIM, dan nama mahasiswa, lalu ditandai menurut jenisnya. `<n>` adalah nomor urut perbaikan, revisi, atau cek.

| Berkas | Pola nama |
| --- | --- |
| Naskah pengajuan | `{ID tiket}_{NIM}_{nama}_{jenis dokumen}.{ekstensi}` |
| Naskah perbaikan | `{ID tiket}_{NIM}_{nama}_{jenis dokumen}_FIX<n>.{ekstensi}` |
| Naskah revisi | `{ID tiket}_{NIM}_{nama}_{jenis dokumen}_REV<n>.{ekstensi}` |
| Surat lampiran | `BUKTI_{ID tiket}_{NIM}_{nama}.{ekstensi}`; penggantinya diberi `_FIX<n>` sebelum ekstensi |
| PDF hasil | `HASIL_{ID tiket}_{NIM}_{nama}_Cek<n>_<skor>%.{ekstensi}` |

Pada NIM dan nama, hanya huruf, angka, `_`, dan `-` yang dipertahankan. Huruf non-Latin seperti `Ş` atau aksara Tionghoa tetap; spasi dan tanda baca dibuang. Bila tidak ada sisa, dipakai `Unknown`. Karakter `/`, `\`, dan karakter kontrol pada NIM diganti `_` hanya di nama berkas; di basis data dan JSON nilainya tetap utuh. Nama yang panjangnya melebihi 200 byte dipotong di bagian tengah dan ditandai `~`, dengan ID tiket di awal dan akhiran tetap utuh.

## 5. Tiket, Status, Riwayat Cek

```text
Menunggu → (Diproses) → Lulus | Revisi | Perlu Perbaikan | Ditolak
```

**Aturan tiket:**

- **Satu tiket = satu pembayaran.** `submitFix` dan `submitRevision` tidak membuat tiket baru.
- **Tiap `submitResult` menambah satu putaran** di `riwayatCek` dan menaikkan `jumlahCek`. Tiket selesai bila berstatus `Lulus` atau `Ditolak`, atau `Revisi` dengan `jumlahCek ≥ maksCekPerTiket`.
- **Skor dibulatkan ke bilangan bulat** sebelum dibandingkan. Skor ≤ `batasLulusSimilarity` berarti `Lulus`; selain itu `Revisi`.
- **`submitRevision` mengosongkan hasil sebelumnya.** Naskah diganti; skor, PDF hasil, dan catatan dikosongkan; status kembali ke `Menunggu`. Riwayat cek tetap.
- **Nomor dan waktu.** ID tiket berbentuk `TRN-yyyyMMdd-NNN` dengan tanggal Jakarta. Nomor naik dari nomor tertinggi yang pernah ada pada hari yang sama, **termasuk nomor tiket yang terhapus** (dicatat di tabel `deleted_tickets`), karena surel dan surat keterangan yang sudah terbit menyebut nomor itu. Waktu di JSON ditulis ISO-8601 UTC dengan milidetik.

**Mengambil berkas per putaran.** `getFileBlob` dengan `putaran ≥ 1` mengambil naskah atau hasil dari putaran itu di `riwayatCek`; bila belum ada, jawabannya `NOT_FOUND` "Berkas belum tersedia.". Tanpa `putaran` (dan selalu untuk `bukti`), yang dikirim adalah berkas saat ini.

***Field* JSON tiket** berjumlah 22: `idTiket`, `timestamp`, `waktuUpdate`, `email`, `nim`, `nama`, `prodi`, `jenisDokumen`, `judulSingkat`, `fileNaskahId`, `fileBuktiBayarId`, `status`, `targetPerbaikan`, `jumlahPerbaikan`, `jumlahCek`, `riwayatCek`, `skorSimilarity`, `fileHasilId`, `catatanStaff`, `diprosesOleh`, `waktuSelesai`, `noWhatsapp`. `skorSimilarity` bernilai `null` sampai cek pertama.

**Menghapus tiket.** `deleteTicket` bersifat permanen. Berkas yang ikut terhapus: naskah, surat, dan PDF hasil sekarang, serta berkas tiap putaran di `riwayatCek`; semuanya hanya bila tidak dirujuk tiket lain (bagian 9). Baris tiket dan berkas dihapus dalam satu transaksi; berkas di disk dihapus setelah *commit*. `deletedFiles` adalah jumlah berkas yang terhapus, dan `deletedBytes` adalah total ukurannya dalam byte (sama dengan `bytes` pada `deleteHistory`). Setelah itu tiket hilang dari antrean, riwayat, dan daftar mahasiswa; `getFileBlob` menjawab `NOT_FOUND`. Tidak ada surel: tiket aktif yang terhapus hilang tanpa pemberitahuan bagi mahasiswa.

**Umur berkas.** Berkas lama dihapus begitu tidak dirujuk tiket mana pun:

- `submitFix` selalu menghapus surat lama. Naskah lama tetap disimpan bila ada putaran cek yang memakainya, karena masih bisa diunduh per `putaran`.
- `submitRevision` tidak pernah menghapus naskah lama, karena putaran sebelumnya selalu memakainya.

## 6. Riwayat Admin (getHistory)

`getHistory` hanya memuat tiket yang sudah selesai, terbaru lebih dulu. Urutannya: waktu selesai, lalu waktu perubahan, lalu waktu pengajuan.

**Saringan:**

- `search` dicocokkan tanpa membedakan huruf besar dan kecil pada ID tiket, NIM, nama, surel, dan judul singkat. Kata kunci lebih dari 200 karakter dipotong.
- `status` dan `prodi`: kosong atau `ALL` berarti semua.
- `page` dijepit ke jumlah halaman yang ada.
- `tanggalDari` dan `tanggalSampai` membatasi menurut **tanggal selesai** pada kalender Jakarta (selesai pukul 01.00 WIB masuk ke tanggal itu, bukan UTC). Keduanya inklusif, boleh salah satu saja (kosong berarti terbuka), dan digabung dengan `AND`.

| `tanggalDari` | `tanggalSampai` | Maksud |
| --- | --- | --- |
| kosong | kosong | semua waktu (nilai bawaan) |
| `2026-12-01` | kosong | sejak 1 Desember 2026 |
| kosong | `2026-12-05` | sampai 5 Desember 2026 |
| `2026-12-01` | `2026-12-05` | 1 sampai 5 Desember 2026 |

Aturan format tanggal:

- Nilai harus `yyyy-MM-dd` yang sah dan tepat 10 karakter. `2026-2-5`, `05/12/2026`, dan `2026-02-30` ditolak dengan `VALIDATION_ERROR` "Format `tanggalDari` tidak valid (gunakan YYYY-MM-DD)." (atau `tanggalSampai`).
- `tanggalDari` lebih besar dari `tanggalSampai` → `VALIDATION_ERROR` "Tanggal awal tidak boleh melebihi tanggal akhir." Aplikasi web membaca tanggal yang lebih kecil lebih dulu, jadi tidak pernah mengirim rentang yang terbalik.
- Basis data menyimpan waktu dalam ISO-8601 UTC. Satu hari Jakarta sama dengan 17.00 UTC kemarin sampai 16.59.59.999 UTC hari itu.

Saringan dilakukan di SQL, sehingga halaman dan `totalItems` mengikuti periode. Keduanya dibaca dalam satu transaksi baca (*snapshot* yang sama). Kata kunci dicocokkan ke kolom `search_text` (bagian 9); hasilnya sama. Kata kunci yang mengandung U+001F tidak mungkin ada di dalam satu kolom, sehingga hasilnya kosong.

**Hapus banyak riwayat.** `previewDeleteHistory` dan `deleteHistory` memakai saringan `getHistory` yang sama (`search`, `status`, `prodi`, `tanggalDari`, `tanggalSampai`; halaman diabaikan). Akibatnya yang terhapus tepat yang lolos saringan Riwayat, dan hanya tiket selesai; antrean aman.

> **Perhatian.** Saringan tanpa syarat (misalnya payload `{}`) mencocokkan **seluruh** riwayat yang sudah selesai, dan `deleteHistory` menghapus semuanya. API tidak mencegahnya. Aplikasi web mencegahnya dengan mensyaratkan satu periode sebelum aksi ini aktif.

Pratinjau tidak mengubah apa pun; ia mengembalikan `tickets`, `files`, dan `bytes`. Penghapusan berjalan dalam satu transaksi (aturan bagian 5 dan 9) dan mengembalikan `{deletedTickets, deletedFiles, bytes}`. Saringan yang tidak cocok dengan tiket mana pun menghasilkan nol, bukan galat (nol juga untuk kata kunci U+001F).

- Lebih dari **10.000 tiket** → `VALIDATION_ERROR` "Terlalu banyak tiket untuk dihapus sekaligus (maksimal 10000 tiket). Persempit periodenya." (pratinjau dan hapus). Selama transaksi berjalan, kunci tulis dipegang (bagian 9).
- `expectedTickets` opsional (boleh absen atau `null`) adalah jumlah `tickets` pada pratinjau. Bila jumlahnya sekarang berbeda → `VALIDATION_ERROR` "Jumlah tiket berubah sejak dihitung (pratinjau N, sekarang M). Hitung ulang, lalu hapus lagi.", tanpa menghapus apa pun. Nilainya dibaca seperti `parseInt`: `2.9` menjadi `2`, dan `"5abc"` menjadi `5`. Nilai negatif, teks tanpa angka, boolean, larik, atau objek → `VALIDATION_ERROR` "`expectedTickets` harus berupa bilangan bulat yang tidak negatif." Aplikasi web selalu mengirimkannya, jadi jumlah yang dikonfirmasi sama dengan jumlah yang terhapus.

Di aplikasi web, aksi `Hapus semua yang tampil` baru aktif setelah satu periode terbatas dipilih. Sebelum itu, butir menunya di desktop dinonaktifkan dengan petunjuk "Pilih dulu sebuah periode untuk menghapus", dan tombol `Hapus semua` di ponsel membuka lembar `Filter`. `Semua waktu` atau periode kustom tanpa tanggal bukan maksud tombol itu. Dialog konfirmasi menampilkan saringan dan hasil pratinjau, dengan tombol `Hapus N tiket`.

## 7. Pengaturan

Pengaturan disimpan di tabel `settings` dan dibaca ulang pada setiap permintaan, sehingga perubahan lewat perintah langsung berlaku. Pengaturan dikirim ke aplikasi web sebagai `settings`. Nama kunci di perintah, di tabel, dan di JSON adalah sama.

```bash
sudo -u lppm lppm-turnitin setting set KUNCI NILAI
```

Nilai yang berlaku dapat dilihat dengan `setting list` ([README.md, bagian Perintah](README.md#perintah)).

| Kunci | Nilai bawaan | Arti |
| --- | --- | --- |
| `batasLulusSimilarity` | `25` | Skor maksimum untuk `Lulus` |
| `maksAntreanAktif` | `3` | Jumlah tiket aktif maksimal per mahasiswa |
| `maksCekPerTiket` | `3` | Total cek per tiket (minimal 1) |
| `whatsappLppm` | kosong | Nomor WhatsApp admin; kosong berarti tombol disembunyikan |
| `domainDiizinkan` | kosong | Domain surel yang boleh masuk, dipisah koma; kosong berarti semua |
| `daftarProdi` | 15 program studi | Pilihan |
| `daftarJenisDokumen` | 5 jenis | Pilihan |
| `daftarAlasanPerbaikanNaskah` | 3 alasan | Pilihan |
| `daftarAlasanPerbaikanBayar` | 3 alasan | Pilihan |
| `daftarAlasanTolakPermanen` | 3 alasan | Pilihan |

Nilai bawaan ditulis ke basis data saat API pertama kali berjalan (`INSERT OR IGNORE`). Mengubah nilai bawaan di kode tidak mengubah nilai yang sudah tersimpan; perbarui lewat `setting set`.

Kunci daftar menerima *JSON array*, atau teks yang dipisah baris, koma, atau titik koma.

Saat dibaca, angka yang tidak terbaca atau `0` diabaikan dan diganti nilai bawaan; `maksCekPerTiket` tidak pernah kurang dari 1. Nomor WhatsApp yang tidak sah (tidak cocok `^08\d{7,13}$` setelah normalisasi) diabaikan aplikasi web, sehingga tombolnya disembunyikan. Karena itu `setting set` menolak nilai yang tidak akan berlaku:

- `batasLulusSimilarity`: angka 1–100; pecahan boleh.
- `maksAntreanAktif` dan `maksCekPerTiket`: bilangan bulat 1 atau lebih.
- Ketiga kunci angka: teks yang bukan angka, nilai tak hingga, dan `0` ditolak.
- Kunci apa pun: nilai yang diawali `[` tetapi bukan *JSON array* yang sah ditolak.

Pemeriksaan itu berlangsung sebelum basis data dibuka.

## 8. Perilaku yang Perlu Diketahui

Perilaku di bawah ini disengaja; aplikasi web dan tes mengandalkannya, walaupun sebagian tampak aneh.

### Masukan dan validasi

| Perilaku | Tes |
| --- | --- |
| `skorSimilarity` kosong (`null` atau `''`) dibaca `0`, sehingga sah dan berarti `Lulus` | `submit_result_validates_score_file_state_and_quota` |
| Skor dibulatkan sebelum dibandingkan dengan batas lulus | `submit_result_rounds_score_and_applies_threshold` |
| `submitTicket` memeriksa berkas sebelum kuota antrean | `completes_onboarding_once_and_enforces_active_queue_limit` |
| *Body* lebih dari 24 MiB ditolak transport dengan 413; unggahan sah terbesar lolos; ukuran yang melewati batas sedikit tetap `VALIDATION_ERROR` | `body_over_limit_is_rejected`, `largest_legit_upload_fits_the_body_limit`, `largest_legit_naskah_fits_the_body_limit`, `largest_legit_pengajuan_fits_the_body_limit` |
| *Body* lebih dari 1.000 nilai JSON ditolak sebelum token | `body_with_too_many_json_values_is_rejected` |
| `mimeType` klien diabaikan; jenis MIME berasal dari ekstensi | `mime_type_comes_from_the_extension_not_the_client` |
| Teks yang melewati batas panjang atau memuat karakter kontrol ditolak API (Mode Demo tidak memeriksa) | `text_fields_are_limited_in_length_and_reject_control_characters` |
| Nama non-Latin tetap dipakai di nama berkas; tanpa huruf atau angka sama sekali dipakai `Unknown` | `non_latin_names_are_kept_in_file_names`, `sanitize_file_part_keeps_letters_digits_and_non_latin_names` |

### Status, klaim, dan domain

| Perilaku | Tes |
| --- | --- |
| Klaim pada tiket `Diproses` dikembalikan apa adanya; kunci tetap pada admin pertama | `claim_ticket_requires_staff_and_an_active_ticket` |
| `jumlahPerbaikan` hanya dihitung, tidak dibatasi | `fix_count_increases_without_a_limit` |
| `cancelTicket` dan `getFileBlob` dengan `ticketId` kosong → `NOT_FOUND` "Tiket tidak ditemukan." | `cancel_ticket_rules`, `get_file_blob_authorization_and_errors` |
| `domainDiizinkan` yang hanya berisi pemisah berarti tanpa pembatasan | `allowed_domains_are_trimmed_and_lowercased` |

### Riwayat

| Perilaku | Tes |
| --- | --- |
| `search` lebih dari 200 karakter dipotong | `history_search_is_cut_at_200_characters` |
| Saringan tanggal memakai tanggal Jakarta dari waktu selesai, inklusif (17.00 UTC = tengah malam WIB); rentang terbalik atau format bukan `yyyy-MM-dd` ditolak | `filters_closed_history_by_completion_date_range`, `history_date_filter_follows_jakarta_midnight`, `date_range_*` di `actions/history.rs`, `jakarta_day_*` di `time.rs` |
| Waktu selesai yang sama tetap urut masuk; halaman tidak tumpang tindih | `history_pages_do_not_overlap_and_ties_keep_insertion_order` |
| `search` yang mengandung U+001F menghasilkan riwayat kosong | `history_search_with_the_column_separator_matches_nothing` |
| Antrean staf memuat semua tiket yang belum selesai (termasuk `Perlu Perbaikan` dan `Revisi` bersisa kuota); `storageBytes` menjumlahkan juga berkas tiket selesai dan turun tepat sebesar `deletedBytes` atau `bytes` setelah penghapusan | `staff_queue_is_oldest_first_and_student_list_newest_first`, `staff_bootstrap_lists_only_open_tickets_and_sums_every_file`, `deletes_a_ticket_with_its_files_and_never_reuses_its_number`, `previews_and_bulk_deletes_history_by_period_filter` |

### Penghapusan

| Perilaku | Tes |
| --- | --- |
| `deleteTicket` menghapus tiket dan semua berkasnya (semua putaran) pada status apa pun, tanpa surel; nomor tidak dipakai ulang | `deletes_a_ticket_with_its_files_and_never_reuses_its_number`, `delete_ticket_works_for_every_status`, `deleting_a_ticket_spares_files_still_used_by_another_ticket` |
| `previewDeleteHistory` dan `deleteHistory` mengikuti semua saringan `getHistory`, hanya tiket selesai; nomor tidak dipakai ulang; U+001F → nol | `previews_and_bulk_deletes_history_by_period_filter`, `bulk_delete_only_takes_tickets_matching_every_filter`, `bulk_delete_search_with_the_column_separator_matches_nothing` |
| Hapus massal tidak menghapus berkas yang masih dipakai tiket lain (lewat kolom atau putaran, baik di antrean maupun di riwayat di luar saringan); berkas yang dipakai bersama dua tiket yang terhapus ikut terhapus | `bulk_delete_spares_files_still_used_by_other_tickets`, `bulk_delete_queries_follow_the_filter_and_spare_files_of_other_tickets` |
| Hapus massal lebih dari 10.000 tiket ditolak (pratinjau dan hapus); tepat 10.000 boleh | `bulk_delete_history_refuses_more_than_ten_thousand_tickets_at_once` |
| `submitFix` menghapus surat lama, tetapi menyimpan naskah lama yang masih dipakai suatu putaran | `submit_fix_keeps_the_naskah_that_a_check_round_still_points_to`, `submit_fix_for_both_files_uses_fix_suffix_and_replaces_files` |

### Konfigurasi dan pengaturan

| Perilaku | Tes |
| --- | --- |
| Pengaturan `0` jatuh ke nilai bawaan | `zero_and_invalid_numbers_fall_back_to_default_but_valid_values_override` |
| Tanpa `DATA_DIR` yang diketahui, perintah menolak jalan (tidak membuat basis data) | `without_a_known_data_dir_nothing_is_created_silently` |
| Basis data `data` di folder kerja tidak dipakai tanpa `DATA_DIR` | `a_database_in_the_working_directory_is_not_used_without_data_dir` |
| Berkas layanan tanpa `DATA_DIR` tidak digantikan oleh `.env` folder kerja | `a_service_env_file_without_data_dir_is_not_replaced_by_a_dotenv`, `a_malformed_env_file_is_reported_without_printing_its_lines` |
| `setting set` menolak angka di luar rentang dan tidak menyimpannya | `setting_commands_reject_numbers_outside_their_range` |

### Lain-lain

| Perilaku | Tes |
| --- | --- |
| Nama aksi yang tak dikenal diulang maksimal 64 karakter + `…` | `app_errors_are_http_200_with_code_and_message` |
| Google tidak terjangkau: JWKS terakhir dipakai maksimal 24 jam; percobaan gagal tidak diulang selama 60 detik | `unreachable_jwks_falls_back_to_the_last_fetched_keys`, `keys_older_than_the_stale_limit_are_not_used`, `failed_refetches_are_not_repeated_within_the_cooldown` |

Masukan di luar kontrak dibaca lebih ketat. Teks yang berisi larik atau objek dibaca sebagai kosong. Unggahan yang `fileName` atau `base64`-nya bukan string dibaca sebagai tidak ada. *Field* unggahan lain (`mimeType`, `sizeBytes`) diabaikan. Hasil akhirnya bergantung pada *field*: masukan wajib → `VALIDATION_ERROR`; `ticketId` kosong pada `submitFix` dan `submitRevision` → `VALIDATION_ERROR`, pada aksi lain → `NOT_FOUND`; *field* opsional dibaca kosong dan diterima.

## 9. Keputusan Desain

**Autentikasi.** Token diverifikasi secara lokal: RS256 dengan JWKS Google (tembolok maksimal 6 jam), lalu klaim `iss`, `aud`, `email_verified`, dan `exp` diperiksa berurutan. `GOOGLE_CLIENT_ID` wajib; token untuk klien lain → `UNAUTHORIZED`. `kid` yang tak dikenal memicu pengambilan ulang JWKS maksimal sekali per menit; jeda ini berlaku juga untuk percobaan yang gagal, agar Google tidak dibanjiri. Bila Google tidak terjangkau saat kunci perlu diperbarui, kunci terakhir dipakai sampai 24 jam sejak diambil, sehingga masuk tetap berhasil saat gangguan singkat. Lebih lama dari itu, atau bila `kid`-nya baru → `INTERNAL_ERROR`, bukan menolak token, karena pengguna tidak dapat memperbaikinya dengan masuk ulang. Surel selalu diubah menjadi huruf kecil.

**Memori per permintaan.** *Body* disimpan di memori sebelum token diperiksa, karena siapa pun dapat meminta tanpa masuk. Tiga batas berlaku berurutan:

1. *Body* 24 MiB (Caddy dan API).
2. 1.000 nilai JSON. Tanpa batas ini, *body* berisi jutaan angka kecil menjadi pohon ± 32 kali ukuran *body* (terukur 32 MiB → 1,07 GiB).
3. `MemoryMax=512M` systemd sebagai batas terakhir.

*Buffer* dilepas setelah dibaca, dan unggahan diambil kepemilikannya tanpa disalin: unggahan sah terbesar ± 27 MiB, permintaan sampah maksimal ± 32 MiB (terukur pada biner *release*).

**Konsistensi tulis.** Aksi baca-ubah berjalan dalam transaksi `BEGIN IMMEDIATE`, sehingga dua aksi tidak saling menimpa (klaim ganda, nomor tiket ganda). Kunci tulis yang terpegang lebih dari 10 detik → `BUSY` "Server sedang sibuk memproses antrean. Silakan coba beberapa detik lagi." Pesan ini muncul hanya sebelum data ditulis, jadi percobaan ulang dari aplikasi web aman.

**Berkas dan basis data selaras.** Berkas ditulis dengan nama sementara, disamakan ke disk dengan `fsync`, lalu diganti namanya (*rename*), sehingga nama akhir tidak muncul sebelum isinya lengkap. Folder juga disamakan dengan `fsync` agar bertahan dari mati listrik. Seluruh langkah berjalan di satu *task* pemblokiran dengan `std::fs`, sehingga `bytes` cukup dipindahkan ke sana. Sebagai pembanding, `tokio::fs::File::write` menyalin *buffer* yang ditulis ke potongan maksimal 2 MiB per panggilan (tokio 1.54.1). Bila transaksi gagal setelah berkas ditulis, berkas itu dihapus dan tidak menjadi yatim.

**Hapus tiket.** Hanya staf, status apa pun, permanen, tanpa surel. `Ditolak` sudah menutup tiket bermasalah, jadi `deleteTicket` dipakai untuk mengosongkan penyimpanan (mahasiswa sudah lulus) dan untuk kesalahan unggah. Tiga penjaga:

1. Baris tiket dan berkas dihapus dalam satu transaksi `BEGIN IMMEDIATE`; berkas di disk dihapus **setelah** *commit*. Urutan sebaliknya meninggalkan tiket tanpa berkas bila transaksi gagal. Kegagalan menghapus di disk hanya dicatat; baris registri sudah hilang.
2. Berkas dihapus hanya bila tidak dirujuk tiket mana pun, yaitu lewat tiga kolom berkas tiket atau ID di `check_history`; bukan menurut klaim "milik" tiket yang terhapus. Lewat API berkas tidak pernah dibagi, dan aturan ini tidak bergantung pada itu. Aturan yang sama berlaku untuk `submitFix` (bagian 5).
3. Nomor yang terpakai dicatat di `deleted_tickets`, ikut menentukan nomor berikutnya, dan tidak muncul lagi.

Pemeriksaan "masih dirujuk?" memindai tabel tiket satu kali per kandidat (beberapa ms per ribuan tiket), dan hanya saat ada berkas yang terhapus, bukan pada jalur baca. Catatan yang ditulis: ID tiket, status, serta jumlah dan ukuran berkas saja.

**Hapus massal.** `deleteHistory` bukan perintah "hapus semua". Ia memakai saringan `getHistory` yang sama, yang dibaca oleh satu fungsi yang sama, sehingga yang terhapus tepat yang lolos saringan Riwayat. Di aplikasi web, aksi ini tersedia hanya setelah periode dipilih, dengan pola pratinjau lalu konfirmasi (`expectedTickets`, ditolak bila jumlah berubah, karena periode terbuka seperti "Hari ini" dapat bertambah tiket di antara keduanya). Tiga hal yang dijaga:

1. Transaksi mengpegang kunci tulis lebih lama daripada `deleteTicket` (menghitung, mencatat nomor, menghapus berkas, menghapus tiket), sehingga ada batas 10.000. Penulis lain tetap menunggu maksimal 10 detik.
2. Berkas terhapus hanya bila tidak dirujuk **tiket tersisa mana pun**, baik yang lolos saringan maupun yang tidak. Berkas yang dipakai bersama dua tiket yang terhapus ikut terhapus. ID dibaca baris demi baris; `check_history` semua tiket tidak pernah ada di memori sekaligus.
3. `DELETE` memakai saringan yang sama. `instr(search_text, ?)` dapat mencocokkan dua kolom yang tersambung, jadi kata kunci U+001F menghasilkan nol saringan; setiap jalur menjawab nol tanpa menyentuh basis data.

**Surel setelah respons.** Notifikasi (konfirmasi, perbaikan, hasil, revisi masuk, pembatalan) dikirim di latar belakang setelah transaksi berhasil. Kegagalan hanya dicatat; aksi tetap berhasil. Surel tiba sesaat setelah respons, dan dapat hilang bila layanan mati saat pengiriman.

**Galat internal tidak bocor.** Klien hanya menerima `INTERNAL_ERROR` generik; penyebabnya hanya tercatat di catatan layanan. Catatan tidak memuat token, isi permintaan, surel, atau nama mahasiswa; galat berkas menyebut ID, bukan nama.

**Staf dan pengaturan lewat perintah, bukan API.** Hanya staf boleh membuka dasbor, dan akun pertama harus dibuat di mesin tempat API berjalan. Perintah memeriksa sebelum menyimpan, termasuk menolak surel staf yang bukan alamat surel (surel yang tidak cocok dengan surel Google baru ketahuan saat orangnya gagal masuk) dan angka di luar rentang (bagian 7).

**Perintah memakai konfigurasi layanan.** Urutan sumbernya: variabel lingkungan proses, `/etc/lppm-turnitin/env`, lalu `.env` di folder kerja (folder induk tidak dicari); `--env-file` menggantikan dua yang terakhir. `DATA_DIR` tidak punya nilai bawaan: bila tidak terbaca dari mana pun, perintah menolak jalan (termasuk bila berkas layanan tidak terbaca atau tidak memuatnya). Dengan demikian `.env` di folder kerja tidak dapat mengalihkan ke basis data lain, dan basis data `data` di folder kerja tidak disentuh. Baris env yang salah format dikeluhkan tanpa mencetak isinya, karena isinya dapat berisi rahasia.

**SQLite menyaring riwayat dan antrean.** API tidak memuat semua tiket ke Rust; memuat semuanya berarti O(jumlah tiket), ± 2–3 KB dan 5–10 µs per tiket (taksiran kode). Indeksnya ada di `migrations/0001_init.sql`: `tickets_history_idx` pada kolom hasil hitung (*generated*) `history_key`, `tickets_status_idx`, dan `tickets_email_idx`.

| Aspek | Caranya |
| --- | --- |
| Urutan riwayat | Diurutkan menurut `history_key` (waktu selesai → waktu ubah → waktu ajukan) dengan indeks `tickets_history_idx`; kueri memakai `INDEXED BY`, jadi tanpa pengurutan sementara. `rowid` menjadi pemecah seri, sehingga halaman tidak tumpang tindih. |
| Saringan tanggal | Rentang `history_key` dicocokkan langsung. Bentuk `? IS NULL OR kolom >= ?` tidak dapat melompat lewat indeks, sehingga batas yang kosong diisi `''` dan `X''` (BLOB selalu lebih besar daripada TEXT). |
| Pencarian | `search_text` adalah kolom biasa, bukan indeks. Isinya lima kolom dalam huruf kecil Unicode penuh (`to_lowercase()`), dipisah U+001F, dan ditulis sekali di `Ticket::insert`; `Ticket::save` tidak mengubahnya. Pemisah menyambung dua kolom, sehingga kata kunci U+001F tidak dicari dan hasilnya pasti kosong. |
| Antrean staf dan total riwayat | Memakai indeks status. Total riwayat tetap memindai baris selesai di C tanpa alokasi (± 2 µs per tiket selesai; satu percobaan SQLite 3.54 saat merancang, ± 60 ms pada 50.000 tiket), karena aturan "selesai" untuk `Revisi` bergantung pada `maksCekPerTiket` yang dapat berubah. |
| `storageBytes` | Dijumlahkan dari `size_bytes` semua baris `files` (`StoredFile::total_bytes`) pada setiap *bootstrap* staf, yaitu saat masuk, memuat ulang, atau masuk kembali, bukan pada setiap aksi. Kolom itu tidak berindeks: memindai tabel memakan ± 300 byte per baris (taksiran kode), yaitu ± 3 MiB per 10.000 berkas dan ± 31 MiB per 100.000 berkas, dibaca dari tembolok halaman dalam beberapa ms. |
| Nomor tiket berikutnya | Prefiks dicari sebagai rentang pada indeks ID. Bentuk berparameter `LIKE 'prefiks%'` justru memindai seluruh indeks. |

Aturan "selesai" ditulis dua kali, dalam SQL (`ticket_closed!`) dan dalam Rust (`Ticket::is_closed`), tetapi bermakna satu aturan; tes membandingkan keduanya pada tiap status dan jumlah cek.

## 10. Tes

```bash
cargo test --all-features
```

1. **Unit (95), per modul.** Semantik nilai JavaScript, *body* JSON dengan anggaran nilai, waktu Jakarta dan batas tanggal riwayat, validasi unggahan dan MIME per ekstensi, nama berkas, total ukuran registri, batas teks, pengaturan (kunci perintah = *field* JSON), surel staf, verifikasi token (RSA sekali pakai dari `tests/fixtures/` dan JWKS palsu untuk rotasi serta gangguan), serta pemetaan galat. Di `models.rs`, dengan basis data sementara hasil migrasi: aturan "selesai" versi SQL dibandingkan dengan `is_closed` pada tiap status dan jumlah cek, urutan riwayat dan pemecah seri, pencarian `search_text`, prefiks ID (termasuk nomor terhapus), penghapusan baris tiket, berkas yang dirujuk tiket, hapus massal per saringan, serta `EXPLAIN QUERY PLAN` (indeks terpakai tanpa pengurutan sementara).
2. **Integrasi (58), `tests/api.rs`.** HTTP sungguhan pada API uji (port acak, basis data dan folder sementara), tanpa Google dan SMTP: pemverifikasi palsu, dan surel direkam di memori. Sepuluh di antaranya mengikuti `src/lib/api/mockBackend.test.ts` agar Mode Demo dan API asli berperilaku sama (tabel di bawah). Isi `TEST_LOG=debug` untuk melihat catatan API uji. Saringan bersama `getHistory` diuji oleh `history_request_reads_the_filters_shared_by_view_preview_and_delete` di `actions/history.rs`.
3. **CLI (17), `tests/cli.rs`.** Biner sungguhan di folder sementara: sumber konfigurasi (berkas layanan, `.env`, `--env-file`, variabel lingkungan), basis data tidak dibuat atau dipakai di tempat tak terduga, baris env tidak tercetak, nilai yang ditolak perintah (termasuk angka di luar rentang), serta perintah `staff`, `setting`, dan `backup`.

Aplikasi web: `npm test` menjalankan 58 tes di 7 berkas: klien HTTP 14, format 8, keadaan portal 10, Mode Demo 11 (yang kesebelas hanya penyimpanan lokal: data demo dari kunci versi lama dibuang), pratinjau PDF 3, sertifikat PDF 4, dan periode riwayat 8.

| `mockBackend.test.ts` | `tests/api.rs` |
| --- | --- |
| routes staff, existing student, and onboarding student properly | `routes_staff_existing_student_and_onboarding_properly` |
| completes onboarding 1x and enforces active queue limit | `completes_onboarding_once_and_enforces_active_queue_limit` |
| preserves 1 ticket = 1 payment during Perlu Perbaikan -> submitFix -> Menunggu | `perlu_perbaikan_submit_fix_keeps_one_ticket_one_payment` |
| allows up to 3 total Turnitin checks (1 initial + 2 revisions) per paid ticket and preserves history | `allows_three_total_checks_and_preserves_history` |
| handles requestFix, Revisi threshold (>25%), cancelTicket, and getFileBlob | `handles_request_fix_revisi_threshold_cancel_and_get_file_blob` |
| paginates and filters closed staff history via getHistory | `paginates_and_filters_closed_staff_history` |
| filters closed history by completion date range | `filters_closed_history_by_completion_date_range` |
| searches history case-insensitively across non-ASCII letters | `searches_history_case_insensitively_across_non_ascii_letters` |
| deletes a ticket with its files and never reuses its number | `deletes_a_ticket_with_its_files_and_never_reuses_its_number` |
| previews and bulk-deletes history by period filter | `previews_and_bulk_deletes_history_by_period_filter` |

Integrasi (API dan CLI) hanya berjalan dengan fitur `test-util`; `cargo test` tanpa fitur itu hanya menjalankan tes unit. Fitur itu juga membuat biner menghormati `LPPM_ENV_FILE`, sehingga tes mengarahkan berkas layanan ke folder sementara dan tidak pernah menyentuh `/etc/lppm-turnitin/env` di mesin ini.

**Verifikasi otomatis terakhir (2026-12-13), bersih:** `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test` + `cargo test --all-features` (95 + 58 + 17 lolos), dan `cargo doc --no-deps`.

**Pemeriksaan manual di luar tes otomatis (2026-12-06).** `cargo build --release` menghasilkan biner ± 12 MB (x86_64 Linux, glibc). Selain itu:

- **Biner *release* lewat `curl`:** health, `UNAUTHORIZED` tanpa token, `TOKEN_EXPIRED` untuk token palsu, *body* 24 MiB − 10 byte diterima dan lebihnya 413, terlalu banyak nilai JSON → `BAD_REQUEST`, SIGTERM, serta perintah (`--env-file`, format env).
- **Memori** (biner *release*): ± 13 MiB saat senggang, ± 32 MiB per permintaan sampah maksimal yang bersamaan (sebelum perbaikan: 1,07 GiB untuk 16 juta angka). Unggahan sah terbesar ± 27 MiB (pembangunan profil *release* untuk tes; biner *release* hanya menerima ID token Google asli). RSS kembali ke ± 45 MiB setelah 8 permintaan besar bersamaan berkat `MALLOC_ARENA_MAX=1` di unit; tanpa itu ± 194 MiB, dan berurutan pun merambat dari 14 menjadi 84 MiB setelah tiga permintaan (bukan kembali ke 14 MiB). Catatan di unit layanan mencatat hasil pengukuran lain yang sedikit berbeda: ± 14 MiB saat senggang dan ± 38 MiB per permintaan sampah maksimal.
- **`deploy/Caddyfile`** pada Caddy resmi v2.11.9: `caddy validate` bersih. Sebagai proksi localhost, *body* lebih dari `max_size` (16 MiB saat diukur) dijawab 413 oleh Caddy tanpa sampai ke API, dan unggahan lambat diputus menurut `read_body`.
- **`deploy/lppm-turnitin.service`:** `systemd-analyze verify` hanya mengeluh bahwa biner belum terpasang di mesin uji. `MemoryMax` ditegakkan systemd dan dapat dipadukan dengan sandbox unit.

**Belum teruji** (butuh layanan sungguhan): masuk Google *end-to-end* di aplikasi web dengan Client ID asli, mengirim ke SMTP asli, pembangunan statis musl, serta memasang unit systemd dan Caddyfile di VPS (TLS, DNS, `sudo -u lppm lppm-turnitin …` sebagai root).
