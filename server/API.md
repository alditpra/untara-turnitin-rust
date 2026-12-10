# API — kontrak, perilaku, dan keputusan desain

Dokumen ini menjelaskan perilaku server secara berdiri sendiri: bentuk permintaan/respons,
setiap aksi dan aturannya, perilaku yang perlu diketahui admin dan pengembang, serta alasan di
balik keputusan desain. Panduan menjalankan dan deploy ada di [README.md](README.md).

## 1. Kontrak HTTP

Satu endpoint: `POST /api` (dan `GET /api` untuk health).

**Permintaan** — body JSON `{action, idToken, payload}`, dikirim frontend sebagai
`Content-Type: text/plain` (tanpa preflight CORS):

| Field | Isi |
| --- | --- |
| `action` | nama aksi (lihat §2); kosong → `BAD_REQUEST` "Parameter action wajib diisi." |
| `idToken` | ID token Google Sign-In; kosong/bukan string → `UNAUTHORIZED` "Token autentikasi Google tidak ditemukan." |
| `payload` | objek argumen aksi; kosong atau falsy diganti `{}` |

**Respons** — selalu HTTP 200:

```json
{ "ok": true,  "data": { } }
{ "ok": false, "error": { "code": "NOT_FOUND", "message": "Tiket tidak ditemukan." } }
```

Frontend menampilkan `message` apa adanya dan bercabang pada `code`. Kode yang dipakai:
`BAD_REQUEST`, `UNKNOWN_ACTION`, `UNAUTHORIZED`, `TOKEN_EXPIRED`, `FORBIDDEN`, `NOT_FOUND`,
`VALIDATION_ERROR`, `INVALID_STATE`, `PROFILE_REQUIRED`, `QUEUE_LIMIT_REACHED`,
`REVISION_LIMIT_REACHED`, `DOMAIN_RESTRICTED`, `BUSY`, `INTERNAL_ERROR`, `CONFIG_ERROR`.

**Urutan pemeriksaan** (kesalahan pertama yang ditemukan yang dikirim):
body → `action` → token → pembatasan domain → aksi.

**Nilai JSON dibaca seperti JavaScript.** Field yang absen = `undefined`; `x || y`; `String(0 || '')`
= `''`; `Number(null)` = `0`; `parseInt('20abc')` = `20`. Body yang bukan objek (`"abc"`, `[]`)
berarti semua field kosong → `BAD_REQUEST`; body `null` → `INTERNAL_ERROR`.

**Batas body** 24 MiB (naskah 10 MiB + surat lampiran PDF 5 MiB menjadi ±20 MiB sebagai
base64). Lebih dari itu
ditolak di batas transport — HTTP 413 dari Caddy atau server, di luar kontrak `ok/error` —
sedangkan unggahan yang sedikit melebihi batas ukurannya masih mendapat pesan `VALIDATION_ERROR`
yang jelas. Jumlah nilai JSON di dalam body juga dibatasi 1.000 (`MAX_JSON_VALUES`; frontend
mengirim paling banyak ±20): lebih dari itu → `BAD_REQUEST` "Permintaan terlalu rumit untuk
dibaca." Keduanya diperiksa sebelum token, karena body selalu dibaca lebih dulu.

## 2. Aksi

"Staf" = akun aktif di tabel `staff` (dikelola lewat CLI). "Pemilik" = email pada tiket sama
dengan email akun yang login.

| `action` | Siapa | Aturan (urutan pemeriksaan) | `data` |
| --- | --- | --- | --- |
| `getBootstrap` | semua pengguna yang login | — | lihat §3 |
| `saveProfile` | mahasiswa | staf → `FORBIDDEN`; `namaLengkap`, `nim`, `prodi`, `noWhatsapp` wajib; No. WhatsApp harus `^08\d{7,13}$` setelah normalisasi (`+62`/`62` → `0`) | sama seperti `getBootstrap` |
| `submitTicket` | mahasiswa | profil belum ada → `PROFILE_REQUIRED`; `jenisDokumen` & `judulSingkat` wajib; `naskah` & `buktiBayar` wajib, format dan ukuran diperiksa (§4); lalu jumlah tiket aktif < `maksAntreanAktif`, kalau tidak `QUEUE_LIMIT_REACHED` | `{ticket}` + email konfirmasi |
| `submitFix` | pemilik tiket | `ticketId` wajib; tiket harus ada; status harus `Perlu Perbaikan`; berkas yang diminta `targetPerbaikan` wajib diganti | `{ticket}` |
| `submitRevision` | pemilik tiket | `ticketId` wajib; tiket ada; status `Revisi`; kuota cek tersisa (`REVISION_LIMIT_REACHED`); `naskah` wajib | `{ticket}` + email |
| `claimTicket` | staf | tiket ada; status `Menunggu`/`Diproses` | `{ticket, file}` (`file` = naskah saat ini) |
| `releaseTicket` | staf | tiket ada; status `Diproses` | `{ticket}` |
| `requestFix` | staf | `targetPerbaikan` ∈ `Naskah`/`Bukti_Bayar`/`Keduanya`; `alasan` atau `catatanTambahan` wajib; tiket ada; status `Menunggu`/`Diproses` | `{ticket}` + email |
| `submitResult` | staf | `skorSimilarity` 0–100; `fileHasil` wajib (PDF); tiket ada; status `Menunggu`/`Diproses`; kuota cek tersisa | `{ticket}` + email hasil |
| `cancelTicket` | staf | `alasan` wajib; tiket ada; status `Menunggu`/`Diproses`/`Perlu Perbaikan`, atau `Revisi` yang masih punya sisa kuota | `{ticket}` + email pembatalan |
| `deleteTicket` | staf | tiket ada; status apa pun | `{ticketId, deletedFiles, deletedBytes}` (§5), tanpa email |
| `getFileBlob` | pemilik tiket atau staf | tiket ada; `fileType` ∈ `naskah`/`bukti`/`hasil`; `putaran` opsional (§5) | `{base64, mimeType, fileName}` |
| `getHistory` | staf | `pageSize` 1–100 (default 20), `page`, `search`, `status`, `prodi`, `tanggalDari`, `tanggalSampai` (§6) | `{items, page, pageSize, totalItems, totalPages}` |
| `previewDeleteHistory` | staf | saringan sama dengan `getHistory` (§6); lebih dari 10.000 tiket yang cocok → `VALIDATION_ERROR` | `{tickets, files, bytes}` (§6) |
| `deleteHistory` | staf | saringan sama; batas 10.000 tiket; `expectedTickets` opsional — bila jumlahnya sudah berbeda → `VALIDATION_ERROR` tanpa menghapus apa pun | `{deletedTickets, deletedFiles, bytes}` (§6), tanpa email |

Tiket "aktif" = berstatus `Menunggu` atau `Diproses`.

**Batas panjang teks** (karakter, setelah di-trim): `namaLengkap` 150, `nim` 32, `prodi` 100,
`jenisDokumen` 100, `judulSingkat` 200, dan catatan staf (`alasan`, `catatanTambahan`,
`catatanStaff`, `alasan` pembatalan) 2.000. Melebihi batas → `VALIDATION_ERROR`
"`<field>` terlalu panjang (maksimal N karakter)."; karakter kontrol selain tab dan baris baru
→ "`<field>` mengandung karakter kontrol yang tidak diizinkan." Nilai yang wajar dari formulir
jauh di bawah batas ini. Mode Demo frontend tidak memeriksa batas tersebut — ini aturan
server.

## 3. `getBootstrap`

Bentuknya bergantung peran:

| Peran | Syarat | Isi |
| --- | --- | --- |
| `staff` | email ada di tabel `staff` dan aktif | `user` (+`staffRole`), `profile: null`, `settings`, `tickets` = semua tiket aktif **tertua lebih dulu**, `storageBytes` |
| `student` | profil sudah diisi | `user`, `profile` (`nim`, `namaLengkap`, `prodi`, `noWhatsapp`), `settings`, `tickets` = tiket miliknya **terbaru lebih dulu** |
| `onboarding` | belum punya profil | `user`, `profile: null`, `settings`, `tickets: []` |

`storageBytes` = total ukuran semua berkas di registri (tabel `files`), dalam byte: naskah,
surat lampiran, dan PDF hasil milik tiket yang masih di antrean maupun yang sudah selesai.
Kartu ringkasan "Ukuran berkas" frontend memakai angka ini. Ini menurut registri, bukan ukuran
folder di disk — berkas yang gagal dihapus dari disk (§9) tidak terhitung. Setelah `deleteTicket`
dan `deleteHistory` frontend hanya mengurangi `deletedBytes`/`bytes` dari angka ini, dan setelah
`submitResult` menambah ukuran PDF hasil yang baru diunggah; total yang tepat diambil ulang saat
bootstrap berikutnya.

## 4. Berkas

- Naskah: `.docx`, maks 10 MB. Surat lampiran: gambar `.jpg`/`.jpeg`/`.png` maks 600 KB
  (diperkecil di browser), atau `.pdf` maks 5 MB (tidak diperkecil di browser). PDF hasil:
  `.pdf`, maks 10 MB.
- Nama field dan nilainya tetap memakai `bukti…` (`buktiBayar`, `fileBuktiBayarId`,
  `Bukti_Bayar`, `fileType: "bukti"`, folder `03_Bukti_Pembayaran`) agar data yang sudah
  tersimpan tetap terbaca; di pesan kepada pengguna berkas ini disebut "surat lampiran".
- Ukuran dihitung dari panjang base64 (`ceil(len × 3 / 4)`) dengan toleransi 1 KiB; `sizeBytes`
  dari klien diabaikan. Awalan `data:…;base64,` boleh ada dan dibuang.
- `mimeType` dari klien **diabaikan**. Yang disimpan dan dikirim balik ditetapkan dari ekstensi
  yang sudah divalidasi: `docx`, `pdf`, `png`, `jpg`/`jpeg`; ekstensi lain
  `application/octet-stream`. Kalau tidak, `mimeType` bisa dipalsukan (mis. `text/html`) dan
  browser akan merender isi unggahan sebagai halaman web.
- Penyimpanan: `DATA_DIR/files/<jenis>/<yyyy-MM>/<nama berkas>` dengan folder
  `01_Naskah_Masuk`, `02_Hasil_Turnitin`, `03_Bukti_Pembayaran`, bulan mengikuti Asia/Jakarta.
  Folder bulan itu ikut terhapus bila berkas terakhir di dalamnya dihapus, supaya folder lama
  tidak menumpuk.
- ID berkas yang dikirim ke frontend adalah UUID dari tabel `files`; frontend hanya
  meneruskannya kembali.
- **Nama berkas** disusun dari ID tiket, NIM, nama mahasiswa (hanya huruf, angka, `_`, dan `-`;
  huruf non-Latin seperti `Ş` atau aksara Tionghoa ikut, whitespace dan tanda baca terbuang,
  tanpa sisa → `Unknown`), dan jenis dokumen, ditambah penanda `_FIX<n>`, `_REV<n>`, atau
  `_Cek<n>_<skor>%`:
  - NIM yang memuat `/`, `\`, atau karakter kontrol diganti `_` **hanya pada nama berkas**
    (NIM di database dan JSON tidak berubah).
  - Nama yang melebihi 200 byte dipotong di bagian tengah dengan penanda `~`; ID tiket di
    awal dan akhiran tetap utuh supaya berkas tetap bisa dibedakan.
  - NIM dan nama biasa menghasilkan nama yang utuh tanpa potongan.

## 5. Tiket, status, dan riwayat cek

Status: `Menunggu` → (`Diproses`) → `Lulus` | `Revisi` | `Perlu Perbaikan` | `Ditolak`.

- Satu tiket = satu pembayaran. `submitFix` dan `submitRevision` tidak membuat tiket baru.
- Setiap `submitResult` menambah satu putaran ke `riwayatCek` dan menaikkan `jumlahCek`.
  Tiket selesai bila status `Lulus`/`Ditolak`, atau `Revisi` dengan `jumlahCek ≥ maksCekPerTiket`.
- Skor dibulatkan ke bilangan bulat; `<= batasLulusSimilarity` → `Lulus`, selain itu `Revisi`.
- `submitRevision` mengganti naskah, mengosongkan skor/PDF hasil/catatan, dan mengembalikan
  status ke `Menunggu`; riwayat cek tetap.
- `getFileBlob` dengan `putaran ≥ 1` mengambil naskah/hasil dari putaran itu di `riwayatCek`;
  bila putarannya tidak ada → `NOT_FOUND` "Berkas belum tersedia.". Tanpa `putaran`, dan
  selalu untuk `bukti`, yang diambil adalah berkas saat ini.
- ID tiket `TRN-yyyyMMdd-NNN` (tanggal Asia/Jakarta); nomor urut naik dari yang sudah ada
  pada tanggal yang sama, **termasuk nomor tiket yang sudah dihapus** — nomor yang pernah
  dipakai tidak dikeluarkan lagi (dicatat di tabel `deleted_tickets`), karena email dan surat
  keterangan yang sudah terbit menyebut nomor itu. Semua waktu di JSON ISO-8601 UTC dengan
  milidetik.
- Bentuk JSON tiket: `idTiket, timestamp, waktuUpdate, email, nim, nama, prodi, jenisDokumen,
  judulSingkat, fileNaskahId, fileBuktiBayarId, status, targetPerbaikan, jumlahPerbaikan,
  jumlahCek, riwayatCek, skorSimilarity, fileHasilId, catatanStaff, diprosesOleh,
  waktuSelesai, noWhatsapp`. `skorSimilarity` = `null` sampai ada cek pertama.

**Menghapus tiket.** `deleteTicket` menghapus tiket beserta seluruh berkasnya secara permanen:
naskah, surat lampiran, dan PDF hasil yang sekarang, ditambah berkas tiap putaran cek di `riwayatCek`.
Baris tiket dan baris berkasnya dihapus dalam satu transaksi; berkasnya dihapus dari disk
setelah commit (§9). `deletedFiles` = jumlah berkas yang dihapus dan `deletedBytes` = ukuran
totalnya dalam byte (pengertian yang sama dengan `bytes` pada `deleteHistory`). Tiket hilang dari
antrean, riwayat, dan daftar mahasiswa; `getFileBlob` untuk tiket itu → `NOT_FOUND`. Tidak ada
email notifikasi, jadi tiket aktif yang dihapus hilang diam-diam dari sisi mahasiswa.

**Umur berkas.** Berkas yang diganti lewat `submitFix` dihapus begitu tidak dirujuk tiket mana
pun: surat lampiran lama selalu, sedangkan naskah lama tetap disimpan bila ada putaran cek yang memakainya
(karena masih bisa diunduh per `putaran`). `submitRevision` tidak pernah menghapus naskah lama:
putaran sebelumnya selalu memakainya.

## 6. Riwayat admin (`getHistory`)

Hanya tiket yang sudah selesai, terbaru lebih dulu (waktu selesai → waktu ubah → waktu ajukan).
`search` dicari tanpa membedakan huruf besar/kecil pada ID tiket, NIM, nama, email, dan judul
singkat; lebih dari 200 karakter dipotong, seperti `pageSize` yang dibatasi, karena kata kunci
dibandingkan dengan lima field setiap tiket. `status` dan `prodi` kosong atau `ALL` berarti
semua. `page` dijepit ke jumlah halaman.

`tanggalDari` dan `tanggalSampai` membatasi menurut **tanggal selesai** tiket — tanggal kalender
Asia/Jakarta dari waktu yang sama dengan urutan di atas, sehingga tiket yang selesai pukul 01.00
WIB jatuh ke tanggal hari itu, bukan tanggal UTC. Keduanya inklusif dan boleh dikirim salah satu
saja (kosong = terbuka di sisi itu), dan digabung dengan `AND` terhadap filter lain:

| `tanggalDari` | `tanggalSampai` | Yang dimaksud |
| --- | --- | --- |
| kosong | kosong | semua waktu (bawaan) |
| `2026-12-01` | kosong | sejak 1 Des 2026 |
| kosong | `2026-12-05` | sampai 5 Des 2026 |
| `2026-12-01` | `2026-12-05` | 1–5 Des 2026 |

Aturannya, sama dengan Mode Demo frontend:

- Nilai harus `yyyy-MM-dd` yang benar-benar tanggal (10 karakter, tepat bentuk itu): `2026-2-5`,
  `05/12/2026`, dan `2026-02-30` ditolak → `VALIDATION_ERROR` "Format `tanggalDari` tidak valid
  (gunakan YYYY-MM-DD)." (atau `tanggalSampai`).
- `tanggalDari` lebih besar dari `tanggalSampai` → `VALIDATION_ERROR` "Tanggal awal tidak boleh
  melebihi tanggal akhir." Frontend tidak pernah mengirim rentang terbalik — yang diisi terbalik
  di formulir dibaca dari tanggal yang lebih kecil sebelum dikirim.
- Waktu di database selalu ditulis server sebagai ISO-8601 UTC, jadi satu hari Jakarta
  dibandingkan sebagai rentang waktunya: 17.00 UTC kemarin s.d. 16.59.59.999 UTC hari itu.

Penyaringan tetap di sisi server, jadi jumlah halaman dan `totalItems` mengikuti periode yang
dipilih. Jumlah total dan isi halaman dibaca dalam satu transaksi baca, jadi keduanya berasal
dari snapshot database yang sama. Kata kunci dicocokkan dengan kolom `search_text` (§9), bukan
dengan tiap tiket yang dimuat; hasilnya sama. Kata kunci yang memuat karakter U+001F tidak
mungkin ada di dalam satu kolom mana pun, jadi hasilnya kosong.

**Menghapus banyak riwayat sekaligus.** `previewDeleteHistory` dan `deleteHistory` memakai
saringan yang sama dengan `getHistory` (`search`, `status`, `prodi`, `tanggalDari`,
`tanggalSampai`; field halaman diabaikan), jadi yang dihapus tepat yang lolos filter yang
sedang dipakai di Riwayat. Hanya tiket yang sudah selesai: tiket yang masih di antrean tidak
terpengaruh. `previewDeleteHistory` tidak mengubah apa pun dan mengembalikan `tickets` (jumlah
tiket yang cocok), `files`, dan `bytes` (banyaknya serta ukuran total berkas yang ikut
terhapus). `deleteHistory` menghapus semuanya dalam satu transaksi dengan aturan yang sama
seperti `deleteTicket` (§5, §9) dan mengembalikan `{deletedTickets, deletedFiles, bytes}`.
Saringan yang tidak cocok dengan apa pun bukan error — hasilnya nol.

- Lebih dari **10.000 tiket** sekali hapus → `VALIDATION_ERROR` "Terlalu banyak tiket untuk
  dihapus sekaligus (maksimal 10000 tiket). Persempit periodenya." (pada pratinjau maupun
  penghapusan), karena transaksinya memegang kunci tulis selama berjalan (§9).
- `expectedTickets` (opsional, bilangan bulat ≥ 0) adalah `tickets` dari pratinjau yang baru
  saja dilihat admin. Bila jumlah yang cocok sekarang berbeda → `VALIDATION_ERROR` "Jumlah
  tiket berubah sejak dihitung (pratinjau N, sekarang M). Hitung ulang, lalu hapus lagi." dan
  tidak ada yang dihapus. Nilai yang bukan bilangan bulat ≥ 0 → `VALIDATION_ERROR`
  "`expectedTickets` harus berupa bilangan bulat yang tidak negatif." Frontend selalu
  mengirimnya, jadi jumlah yang dikonfirmasi admin memang jumlah yang terhapus.
- Kata kunci dengan U+001F (di atas) di sini pun menghasilkan nol.

Di frontend, tombol "Hapus semua yang tampil" di tab Riwayat muncul setelah sebuah periode
dipilih. "Semua waktu", atau periode kustom tanpa tanggal, berarti seluruh riwayat — itu
memang bukan yang dimaksud tombol ini. Dialognya menampilkan filter yang dipakai dan hasil
pratinjau, lalu tombol "Hapus N tiket".

## 7. Pengaturan

Disimpan di tabel `settings`, dibaca ulang tiap permintaan (perubahan CLI langsung berlaku),
dikirim ke frontend sebagai `settings`. Satu nama per pengaturan: kunci di CLI dan di tabel sama
dengan nama field di JSON itu. Mengubahnya dari VPS:
`sudo -u lppm lppm-turnitin setting set <Kunci> <Nilai>`; nilai yang berlaku:
`sudo -u lppm lppm-turnitin setting list` (lihat [README](README.md#perintah)).

| Kunci | Default | Arti |
| --- | --- | --- |
| `batasLulusSimilarity` | `25` | skor maksimum untuk `Lulus` |
| `maksAntreanAktif` | `3` | tiket aktif maksimum per mahasiswa |
| `maksCekPerTiket` | `3` | total cek per tiket (minimal 1) |
| `whatsappLppm` | kosong | nomor WhatsApp admin; kosong = tombol disembunyikan |
| `domainDiizinkan` | kosong | domain email yang boleh login, dipisah koma; kosong = semua |
| `daftarProdi` | 15 prodi | daftar pilihan |
| `daftarJenisDokumen` | 5 jenis | daftar pilihan |
| `daftarAlasanPerbaikanNaskah` | 3 alasan | daftar pilihan |
| `daftarAlasanPerbaikanBayar` | 3 alasan | daftar pilihan |
| `daftarAlasanTolakPermanen` | 3 alasan | daftar pilihan |

Nilai default ditulis ke database saat pertama kali layanan dijalankan (`INSERT OR IGNORE`), jadi
mengubah default di kode tidak mengubah nilai yang sudah tersimpan: database yang sudah ada
diperbarui lewat `setting set`.

Kunci daftar berisi JSON array, atau teks yang dipisah baris/koma/titik koma. Nilai angka yang
tidak terbaca atau `0` diabaikan dan diganti defaultnya saat dibaca, dan nomor WhatsApp yang
tidak sah (`^08\d{7,13}$` setelah normalisasi) diabaikan portal — karena itu CLI `setting set`
menolak nilai seperti itu. CLI juga menolak nilai yang tidak masuk akal:
`batasLulusSimilarity` harus 1–100 (pecahan boleh), dan `maksAntreanAktif` serta
`maksCekPerTiket` harus bilangan bulat ≥ 1.

## 8. Perilaku yang perlu diketahui

Perilaku berikut disengaja (frontend dan tes mengandalkannya) meski beberapa terlihat aneh:

| Perilaku | Tes |
| --- | --- |
| `skorSimilarity` kosong (`null`/`''`) dibaca `0`, sehingga sah dan menghasilkan `Lulus` | `submit_result_validates_score_file_state_and_quota` |
| Skor dibulatkan sebelum dibandingkan dengan batas kelulusan | `submit_result_rounds_score_and_applies_threshold` |
| Klaim tiket yang sudah `Diproses` dikembalikan apa adanya; kunci tetap di admin pertama | `claim_ticket_requires_staff_and_an_active_ticket` |
| `Jumlah_Perbaikan` hanya dihitung, tidak dibatasi | `fix_count_increases_without_a_limit` |
| Berkas diperiksa sebelum kuota antrean di `submitTicket` | `completes_onboarding_once_and_enforces_active_queue_limit` |
| `cancelTicket`/`getFileBlob` dengan `ticketId` kosong → `NOT_FOUND` "Tiket tidak ditemukan." | `cancel_ticket_rules`, `get_file_blob_authorization_and_errors` |
| `domainDiizinkan` yang hanya berisi pemisah = tanpa pembatasan | `allowed_domains_are_trimmed_and_lowercased` |
| Nilai pengaturan `0` jatuh ke default | `zero_and_invalid_numbers_fall_back_to_default_but_valid_values_override` |
| Perintah tanpa `DATA_DIR` yang diketahui menolak jalan, tidak membuat database | `without_a_known_data_dir_nothing_is_created_silently` |
| Database di folder `data` pada folder kerja tidak dipakai tanpa `DATA_DIR` (bisa milik aplikasi lain) | `a_database_in_the_working_directory_is_not_used_without_data_dir` |
| Berkas layanan yang ada tetapi tidak memuat `DATA_DIR` tidak digantikan `.env` di folder kerja | `a_service_env_file_without_data_dir_is_not_replaced_by_a_dotenv`, `a_malformed_env_file_is_reported_without_printing_its_lines` |
| Body di atas 24 MiB ditolak di batas transport (HTTP 413, di luar kontrak `ok/error`); unggahan sah terbesar masih lolos, dan unggahan yang sedikit kelewat ukuran tetap mendapat pesan `VALIDATION_ERROR` | `body_over_limit_is_rejected`, `largest_legit_upload_fits_the_body_limit`, `largest_legit_naskah_fits_the_body_limit`, `largest_legit_pengajuan_fits_the_body_limit` |
| Body dengan lebih dari 1.000 nilai JSON ditolak sebelum token diperiksa | `body_with_too_many_json_values_is_rejected` |
| `mimeType` dari klien diabaikan; yang dicatat berasal dari ekstensi | `mime_type_comes_from_the_extension_not_the_client` |
| Teks lebih panjang dari batasnya atau memuat karakter kontrol ditolak server (Mode Demo tidak memeriksanya) | `text_fields_are_limited_in_length_and_reject_control_characters` |
| Nama non-Latin tetap ada di nama berkas; tanpa huruf/angka sama sekali → `Unknown` | `non_latin_names_are_kept_in_file_names` |
| Kata kunci `search` lebih dari 200 karakter dipotong | `history_search_is_cut_at_200_characters` |
| Filter tanggal riwayat memakai tanggal kalender Jakarta dari waktu selesai, inklusif di kedua batas (17.00 UTC = tengah malam WIB); rentang terbalik atau bukan `yyyy-MM-dd` ditolak | `filters_closed_history_by_completion_date_range`, `history_date_filter_follows_jakarta_midnight`, `date_range_*` di `actions/history.rs`, `jakarta_day_*` di `time.rs` |
| Tiket yang sama waktu selesainya tetap urut masuk di riwayat, dan halaman-halaman tidak tumpang tindih | `history_pages_do_not_overlap_and_ties_keep_insertion_order` |
| Kata kunci `search` yang memuat U+001F menghasilkan riwayat kosong, bukan semua tiket | `history_search_with_the_column_separator_matches_nothing` |
| Antrean staf berisi semua tiket yang belum selesai (termasuk `Perlu Perbaikan` dan `Revisi` yang masih punya kuota); `storageBytes` juga menjumlah berkas tiket yang sudah selesai, dan turun tepat sebesar `deletedBytes`/`bytes` setelah penghapusan | `staff_queue_is_oldest_first_and_student_list_newest_first`, `staff_bootstrap_lists_only_open_tickets_and_sums_every_file`, `deletes_a_ticket_with_its_files_and_never_reuses_its_number`, `previews_and_bulk_deletes_history_by_period_filter` |
| `deleteTicket` menghapus tiket beserta seluruh berkasnya (naskah, surat lampiran, PDF hasil, dan berkas tiap putaran) untuk status apa pun, tanpa email; nomor tiket yang sudah pernah dipakai tidak dikeluarkan lagi | `deletes_a_ticket_with_its_files_and_never_reuses_its_number`, `delete_ticket_works_for_every_status`, `deleting_a_ticket_spares_files_still_used_by_another_ticket` |
| `previewDeleteHistory`/`deleteHistory` mengikuti semua saringan `getHistory` (periode, status, prodi, kata kunci) dan hanya menyentuh tiket yang sudah selesai; nomor tiketnya tidak dipakai ulang; kata kunci dengan U+001F menghasilkan nol | `previews_and_bulk_deletes_history_by_period_filter`, `bulk_delete_only_takes_tickets_matching_every_filter`, `bulk_delete_search_with_the_column_separator_matches_nothing` |
| Hapus massal tidak menghapus berkas yang masih dipakai tiket lain — lewat kolomnya maupun lewat putaran ceknya, baik tiket antrean maupun riwayat di luar saringan — dan tetap menghapus berkas bersama dua tiket yang dihapus bersama | `bulk_delete_spares_files_still_used_by_other_tickets`, `bulk_delete_queries_follow_the_filter_and_spare_files_of_other_tickets` |
| Hapus massal lebih dari 10.000 tiket ditolak, pada pratinjau maupun penghapusan; tepat 10.000 masih boleh | `bulk_delete_history_refuses_more_than_ten_thousand_tickets_at_once` |
| `submitFix` menghapus surat lampiran lama, tetapi menyimpan naskah lama yang masih dipakai suatu putaran cek | `submit_fix_keeps_the_naskah_that_a_check_round_still_points_to`, `submit_fix_for_both_files_uses_fix_suffix_and_replaces_files` |
| Nama aksi yang tidak dikenal diulang maksimal 64 karakter + `…` | `app_errors_are_http_200_with_code_and_message` |
| Saat Google tidak terjangkau, kunci JWKS terakhir yang berhasil diambil masih dipakai (maks. 24 jam); percobaan yang gagal tidak diulang dalam 60 detik | `unreachable_jwks_falls_back_to_the_last_fetched_keys`, `keys_older_than_the_stale_limit_are_not_used`, `failed_refetches_are_not_repeated_within_the_cooldown` |
| `setting set` menolak angka di luar rentangnya dan tidak menyimpannya | `setting_commands_reject_numbers_outside_their_range` |

Input di luar kontrak dibaca lebih ketat, bukan lebih longgar: field teks yang berisi
array/objek dibaca kosong, dan unggahan yang `fileName`/`base64`-nya bukan string dianggap
tidak ada. Field unggahan lain (`mimeType`, `sizeBytes`) diabaikan. Hasil akhirnya tetap
`VALIDATION_ERROR`.

## 9. Keputusan desain

**Autentikasi.** Token Google diverifikasi lokal: signature RS256 dengan kunci publik Google
(JWKS, di-cache maksimal 6 jam), lalu klaim `iss`, `aud`, `email_verified`, `exp` diperiksa
berurutan. `GOOGLE_CLIENT_ID` wajib; token untuk client lain → `UNAUTHORIZED`. Token rusak
(`kid` tidak dikenal) memicu pengambilan JWKS ulang maksimal sekali per menit agar tidak bisa
dipakai untuk membanjiri Google — jeda itu berlaku juga untuk percobaan yang gagal. Bila Google
tidak terjangkau tepat saat kunci perlu diperbarui, kunci terakhir yang berhasil diambil masih
dipakai sampai 24 jam sejak pengambilan itu (login tetap jalan selama gangguan singkat);
lebih lama dari itu, atau untuk `kid` yang belum pernah terlihat, permintaan gagal sebagai
`INTERNAL_ERROR` — bukan token ditolak, karena pengguna tidak bisa memperbaikinya dengan masuk
ulang. Email pengguna selalu di-lowercase.

**Memori per permintaan.** Body dibaca dan disimpan di memori sebelum token diperiksa, jadi
siapa pun bisa memintanya tanpa login. Karena itu ada tiga batas yang bekerja berurutan:
ukuran body 24 MiB (Caddy dan server); jumlah nilai JSON 1.000 — tanpa itu, body berisi jutaan
angka kecil menjadi pohon JSON ±32 kali lebih besar dari body-nya (diukur: 32 MiB → 1,07 GiB);
dan `MemoryMax=512M` pada unit systemd sebagai pembatas terakhir. Buffer body dilepas begitu
selesai dibaca dan unggahan diambil kepemilikannya tanpa disalin, sehingga unggahan terbesar
yang sah memakai ±27 MiB dan permintaan sampah berukuran maksimal ±32 MiB (diukur dengan biner
release).

**Konsistensi tulis.** Setiap aksi yang membaca lalu mengubah data berjalan dalam transaksi
`BEGIN IMMEDIATE`, sehingga dua aksi tidak bisa saling menimpa (mis. dua klaim bersamaan, atau
nomor tiket ganda). Bila kunci tulis masih dipegang pihak lain setelah 10 detik → `BUSY`
"Server sedang sibuk memproses antrean…". `BUSY` hanya muncul sebelum ada data yang ditulis,
jadi percobaan ulang frontend aman.

**Berkas dan database tetap selaras.** Berkas ditulis ke nama sementara, disamakan ke disk
(`fsync`), lalu di-rename — namanya tidak pernah muncul sebelum isinya lengkap — dan foldernya
disamakan ke disk juga, supaya nama itu bertahan setelah mati listrik. Semua langkah itu
berjalan di satu task blocking dengan `std::fs`: `tokio::fs::File::write` menyalin buffer yang
ditulis, yang untuk PDF 10 MiB berarti satu salinan ekstra per unggahan. Bila transaksi gagal
setelah berkas ditulis, berkasnya dihapus agar tidak jadi yatim.

**Menghapus tiket.** Hanya staf, boleh untuk status apa pun, permanen, dan tanpa email. Alasan
pembatasannya ringan: `Ditolak` sudah menutup tiket yang bermasalah, jadi `deleteTicket` dipakai
untuk mengosongkan storage (tiket mahasiswa yang sudah lulus) dan untuk tiket yang salah unggah.
Konsekuensinya dijaga tiga aturan. (1) Baris tiket dan baris berkas dihapus dalam satu
transaksi `BEGIN IMMEDIATE`, berkas di disk baru dihapus **setelah** commit — urutan sebaliknya
bisa meninggalkan tiket yang berkasnya hilang bila transaksinya gagal; bila penghapusan di disk
gagal, kegagalan hanya dicatat di log (baris registri sudah tidak ada). (2) Sebuah berkas hanya
dihapus bila tidak dirujuk tiket mana pun lagi — tiga kolom berkas tiket, atau ID-nya di dalam
`check_history` — bukan karena "milik" tiket yang dihapus. Lewat API berkas tidak pernah
dipakai bersama, tetapi aturan ini tidak bergantung pada itu. Aturan yang sama dipakai `submitFix`
untuk berkas yang diganti (§5). (3) Nomor tiket yang sudah dipakai dicatat di `deleted_tickets`
dan ikut dibaca saat menentukan nomor berikutnya, jadi nomor itu tidak pernah muncul lagi.
Pengecekan "masih dirujuk?" memindai tabel tiket (teks `check_history` tiap baris) sekali per
berkas kandidat — beberapa milidetik pada ribuan tiket — dan hanya berjalan saat ada berkas
yang dihapus, bukan di jalur baca. Log pencatatan hanya memuat ID tiket, status, jumlah berkas,
dan ukurannya.

**Menghapus banyak riwayat sekaligus.** `deleteHistory` bukan aksi "hapus semua": ia memakai
saringan `getHistory` yang sama, dibaca oleh satu fungsi yang sama, jadi yang dihapus tepat
yang lolos filter Riwayat. Frontend membuka aksinya hanya setelah periode dipilih dan memakai
pola pratinjau → konfirmasi: `previewDeleteHistory` menghitung tiket dan berkasnya lebih dulu,
lalu `deleteHistory` menerima jumlah itu sebagai `expectedTickets` dan menolak bila daftarnya
sudah berbeda — pada periode terbuka seperti "Hari ini", tiket lain bisa saja selesai di
antara pratinjau dan konfirmasi. Tiga konsekuensi dijaga. (1) Transaksinya memegang kunci
tulis lebih lama daripada `deleteTicket` (menghitung, mencatat nomor, menghapus berkas, lalu
tiket), jadi jumlahnya dibatasi 10.000 sekali panggil; penulis lain tetap menunggu maksimal 10
detik seperti biasa. (2) Sebuah berkas dihapus hanya bila tidak dirujuk **tiket mana pun yang
tersisa**: dirujuk tiket yang lolos saringan, tetapi tidak dirujuk tiket yang tidak lolos
(tiket antrean dan riwayat di luar saringan). Konsekuensinya, berkas bersama dua tiket yang
dihapus bersama ikut terhapus. ID berkas dibaca baris demi baris, jadi `check_history` seluruh
tiket tidak pernah ditahan sekaligus di memori. (3) Saringan itu dipakai kueri `DELETE` juga,
bukan hanya dibaca; karena `instr(search_text, ?)` bisa mencocokkan dua kolom yang tersambung,
kata kunci yang memuat U+001F tidak menghasilkan saringan sama sekali — jalur mana pun lalu
menjawab nol tanpa menyentuh database.

**Email dikirim setelah respons.** Email notifikasi (konfirmasi, perlu perbaikan, hasil, revisi
masuk, pembatalan) dikirim di latar belakang setelah transaksi berhasil. Kegagalan hanya
dicatat di log; aksi portal tetap sukses. Konsekuensinya email tiba sesaat setelah respons, dan
email yang sedang dikirim bisa hilang bila server dimatikan saat itu.

**Error internal tidak membocorkan detail.** Klien hanya menerima `INTERNAL_ERROR` dengan pesan
generik; penyebab aslinya hanya ada di log. Log tidak memuat token, isi permintaan, email, atau
nama mahasiswa — error tentang berkas menyebut ID berkas, bukan namanya.

**Staf dan pengaturan lewat CLI**, bukan lewat API: hanya akun staf yang boleh masuk dashboard,
sehingga akun pertama harus dibuat dari server. CLI memeriksa nilai sebelum menyimpan, dan
menolak nilai yang tidak akan pernah berlaku atau tidak masuk akal — termasuk email staf yang
bukan alamat email, karena akun yang tak cocok dengan email Google hanya akan ketahuan saat
orangnya tidak bisa masuk dashboard, serta angka pengaturan di luar rentangnya (§7).

**CLI memakai konfigurasi layanan.** Sumber konfigurasi menurut urutan: environment proses,
`/etc/lppm-turnitin/env`, lalu `.env` di folder kerja (folder induk tidak dicari); `--env-file`
menggantikan kedua berkas. `DATA_DIR` tidak punya nilai bawaan. Bila tidak terbaca dari mana pun
— termasuk bila berkas layanan ada tetapi tidak terbaca user ini atau tidak memuatnya — perintah
menolak jalan, jadi `.env` di folder kerja tidak bisa mengalihkannya ke database lain dan
database di folder `data` pada folder kerja tidak pernah disentuh. Baris berkas environment yang salah format
dikeluhkan tanpa mencetak isinya, karena bisa memuat nilai rahasia.

**Riwayat dan antrean disaring oleh SQLite, bukan dengan memuat semua tiket.** Memuat setiap
tiket ke memori lalu menyaring, mengurutkan, dan membagi halaman di Rust berarti O(jumlah tiket)
per permintaan, sekitar 2–3 KB dan 5–10 µs per tiket (taksiran dari kode). Karena itu daftar
riwayat admin dan bootstrap staf memakai indeks di SQLite (kolom `search_text`, kolom generated
`history_key`, dan indeksnya ada di `migrations/0001_init.sql`):

- **Urutan riwayat** memakai kolom generated `history_key` (waktu selesai → waktu ubah → waktu
  ajukan) dengan indeks `tickets_history_idx`. Kueri halamannya dipaksa memakai indeks itu
  (`INDEXED BY`), jadi satu halaman dibaca dalam urutan indeks tanpa pengurutan sementara, dan
  `rowid` (urutan masuk) menjadi pemecah seri, jadi halaman-halaman tidak tumpang tindah.
- **Filter tanggal** menjadi rentang `history_key` yang selalu dibandingkan langsung. Bentuk
  `? IS NULL OR kolom >= ?` tidak bisa dipakai untuk melompat lewat indeks, jadi batas kosong
  diisi `''` dan `X''` (BLOB selalu lebih besar daripada TEXT).
- **Pencarian** memakai kolom `search_text`: kelima kolom yang dicari dalam huruf kecil
  (`to_lowercase()`, Unicode penuh), dipisah U+001F. Ditulis sekali di `Ticket::insert`, karena
  `Ticket::save` tidak pernah mengubah kolom-kolom itu. Pemisahnya bisa menyambung dua kolom,
  jadi kata kunci yang memuat U+001F tidak dicari sama sekali (hasil pasti kosong).
- **Antrean staf** (`load_open`) dan **jumlah total** riwayat memakai indeks status, jadi tiket
  yang belum selesai (atau yang sudah) dilewati. Jumlah total tetap memindai baris yang lolos
  aturan selesai — di C tanpa alokasi; ±2 µs per tiket selesai (satu percobaan di SQLite 3.54
  saat merancang kueri, bukan tolok ukur), jadi ±60 ms pada 50.000 tiket — karena aturan
  "selesai" untuk `Revisi` bergantung pada `maksCekPerTiket` yang bisa berubah.
- **`storageBytes`** menjumlah `size_bytes` seluruh baris `files` dalam satu kueri agregat
  (`StoredFile::total_bytes`) setiap bootstrap staf — saat login, muat ulang, dan masuk ulang,
  bukan per aksi. Tidak ada indeks yang mencakup kolom itu, jadi SQLite memindai tabelnya:
  ±300 byte per baris (taksiran dari kode, bukan tolok ukur), yaitu ±3 MiB pada 10.000 berkas
  dan ±31 MiB pada 100.000 berkas, dibaca dari cache halaman selama beberapa milidetik.
- **Nomor tiket berikutnya** mencari ID berawalan prefiks sebagai rentang di indeks ID; `LIKE
  'prefiks%'` dengan parameter terikat memindai seluruh indeks.

Aturan "selesai" di SQL (`ticket_closed!`) dan di Rust (`Ticket::is_closed`) adalah dua tulisan
dari satu aturan; tes membandingkan keduanya untuk setiap status dan jumlah cek.

## 10. Tes

```bash
cargo test --all-features
```

- **Tes unit (95)** di setiap modul: semantika nilai JavaScript, pembacaan body JSON dengan
  anggaran jumlah nilai, waktu Jakarta dan batas tanggal riwayat, validasi unggahan dan MIME
  per ekstensi, nama berkas, total ukuran berkas di registri, batas panjang teks, pengaturan
  (termasuk nama kunci yang sama dengan nama field JSON-nya),
  email staf, verifikasi token (kunci
  RSA sekali-pakai di `tests/fixtures/`, dengan server JWKS palsu untuk rotasi kunci dan
  gangguan), dan pemetaan error. Di `models.rs`, dengan database sementara hasil migrasi:
  aturan "selesai" di SQL dibandingkan dengan `is_closed` untuk setiap status dan jumlah cek,
  urutan riwayat dan pemecah serinya, pencarian di `search_text`, prefiks ID (termasuk nomor
  tiket yang sudah dihapus), penghapusan baris tiket, berkas-berkas yang dirujuk tiket, hapus
  massal menurut saringan riwayat, pembacaan saringan yang dipakai bersama `getHistory`, dan
  rencana query (`EXPLAIN QUERY PLAN`) yang memastikan indeks dipakai tanpa pengurutan
  sementara.
- **Tes integrasi (56)** di `tests/api.rs`: HTTP sungguhan ke server uji (port acak, database
  dan folder sementara), tanpa Google dan tanpa SMTP — login digantikan verifier palsu dan
  email direkam di memori. Sepuluh di antaranya mengikuti sepuluh tes
  `src/lib/api/mockBackend.test.ts` di frontend supaya Mode Demo dan server asli berperilaku
  sama:

  | mockBackend.test.ts | tests/api.rs |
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

  Set `TEST_LOG=debug` untuk melihat log server uji saat mendiagnosis kegagalan. Tes frontend
  sendiri dijalankan dengan `npm test` (31): format 8, sertifikat PDF 4, Mode Demo 11 (yang
  kesebelas hanya urusan penyimpanan lokal: data demo dari kunci versi lama dibuang), dan
  periode riwayat 8.
- **Tes CLI (17)** di `tests/cli.rs`: biner sungguhan di folder sementara — dari mana konfigurasi
  dibaca (berkas layanan, `.env`, `--env-file`, environment proses), database tidak dibuat atau
  dipakai di tempat tak terduga, isi baris berkas environment tidak tercetak, nilai yang
  ditolak CLI (termasuk angka pengaturan di luar rentang), dan perintah `staff`, `setting`,
  `backup` yang didokumentasikan.

Tes integrasi (API dan CLI) hanya dibangun dengan fitur `test-util` — `cargo test` polos hanya
menjalankan tes unit. Fitur itu juga yang membuat biner menghormati `LPPM_ENV_FILE`, sehingga
tes mengarahkan berkas layanan ke folder sementara dan tidak pernah menyentuh
`/etc/lppm-turnitin/env` milik mesin ini.

Verifikasi terakhir (2026-12-06), semuanya bersih: `cargo fmt --check`,
`cargo clippy --all-targets --all-features -- -D warnings`, `cargo test` dan
`cargo test --all-features` (94 + 56 + 17 lolos), `cargo doc --no-deps`, dan
`cargo build --release` (biner ±12 MB, x86_64 Linux, glibc). Di luar tes otomatis, biner release
dan berkas deploy juga dicoba langsung:

- **Biner release lewat `curl`:** health, `UNAUTHORIZED` tanpa token, `TOKEN_EXPIRED` token
  palsu, body 24 MiB − 10 byte diterima dan yang lebih dari itu 413, body dengan terlalu banyak
  nilai JSON → `BAD_REQUEST`, SIGTERM, dan CLI (`--env-file`, format berkas environment).
- **Memori:** diukur dengan biner release — ±13 MiB saat senggang dan ±32 MiB per permintaan
  sampah berukuran maksimal yang diproses bersamaan (sebelum perbaikan: 1,07 GiB untuk satu
  permintaan berisi 16 juta angka). Unggahan terbesar yang sah ±27 MiB, diukur dengan build tes
  profil release — biner release saja hanya menerima unggahan dengan ID token Google asli.
  RSS kembali ke ±45 MiB setelah 8 permintaan besar bersamaan berkat `MALLOC_ARENA_MAX=1` di unit;
  tanpa itu tetap ±194 MiB, dan untuk permintaan besar yang datang berurutan pun RSS merambat
  naik (14 → 84 MiB setelah tiga permintaan) ketimbang kembali ke 14 MiB.
- **`deploy/Caddyfile`** dengan biner resmi Caddy v2.11.9: `caddy validate` bersih, dan saat
  dipakai sebagai proxy di localhost — body di atas `max_size` (16 MiB saat diukur) dijawab 413 oleh Caddy tanpa
  mencapai server, unggahan yang dibuat lambat diputus sesuai `read_body`.
- **`deploy/lppm-turnitin.service`:** `systemd-analyze verify` hanya mengeluhkan biner yang
  belum terpasang di mesin uji; `MemoryMax` ditegakkan oleh systemd dan bisa dipadukan dengan
  opsi sandbox unit.

**Belum teruji** (butuh layanan sungguhan): login Google end-to-end dari frontend dengan
Client ID asli, pengiriman ke server SMTP asli, build statis musl, dan pemasangan unit systemd
serta Caddyfile di VPS (TLS, DNS, `sudo -u lppm lppm-turnitin …` sebagai root).
