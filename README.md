# Portal Layanan Cek Turnitin — LPPM UNTARA

**Coba sekarang:** `npm install` → `npm run dev` → buka <http://localhost:5173> → klik salah satu tombol demo. Belum perlu konfigurasi apa pun.

Portal bagi mahasiswa untuk mengajukan pengecekan naskah ke Turnitin melalui LPPM dan mengunduh hasilnya. Masuk (*login*) memakai Akun Google.

| Bagian | Dibangun dengan | Berjalan di |
| --- | --- | --- |
| Aplikasi web (*frontend*) | SvelteKit + `adapter-static` (situs statis) | Cloudflare Pages, atau layanan situs statis lain |
| API | Rust (axum), satu biner `lppm-turnitin` | VPS: container Podman dari image GHCR (produksi), atau biner systemd di belakang Caddy |
| Data | SQLite (`lppm_turnitin.db`) + folder `files/` | VPS, `/home/lppm-turnitin/` (volume host untuk container) |

**Pilih tujuan Anda:**

1. Mencoba dulu: [Jalankan di komputer sendiri](#1-jalankan-di-komputer-sendiri)
2. Akan naik ke produksi: [Menyebarkan ke produksi](#4-menyebarkan-ke-produksi)
3. Mengelola yang sudah berjalan: [Pemeliharaan](#5-pemeliharaan)
4. Ada yang gagal: [Jika terjadi kesalahan](#6-jika-terjadi-kesalahan)
5. Memahami perilaku portal: [Fitur](#2-fitur) dan [Aturan tiket](#3-aturan-tiket)

## 1. Jalankan di komputer sendiri

Butuh Node.js 22 (mulai 22.17) atau 24. `npm install` gagal di versi yang lebih lama.

### Mode Demo

Butuh waktu ± 2 menit setelah `npm install` selesai.

1. Pasang dependensi: `npm install`
2. Jalankan: `npm run dev`
3. Buka <http://localhost:5173>, lalu klik salah satu tombol di bawah tulisan "atau coba demo".

Berhasil bila: halaman masuk memperlihatkan tiga tombol demo.

| Tombol | Yang terlihat |
| --- | --- |
| **Mahasiswa** | Portal mahasiswa dengan contoh tiket |
| **Baru** | Formulir pengisian profil |
| **Admin** | Dasbor (*dashboard*) admin: antrean dan hasil |

Data demo tersimpan di `localStorage` peramban (*browser*). Tautan `Reset data demo` mengembalikannya ke kondisi awal.

Mode Demo tersedia otomatis selama `VITE_API_URL` dan `VITE_GOOGLE_CLIENT_ID` belum keduanya terisi. `VITE_DEMO_MODE=true` memaksa Mode Demo walau keduanya sudah terisi, dan tombol Google disembunyikan.

Perintah lain:

```bash
npm test       # tes unit (Vitest)
npm run check  # pemeriksaan tipe Svelte dan TypeScript
npm run build  # situs statis ke folder build/
npm run preview
```

### Dengan API asli

Butuh Rust 1.94 ke atas dan Client ID Google dari [Tahap 1](#tahap-1-dari-3-client-id-google).

1. Siapkan konfigurasi API. Dari folder akar:
   ```bash
   cd server && cp .env.example .env
   ```
   Buka `server/.env`, lalu isi `GOOGLE_CLIENT_ID`.
2. Jalankan API:
   ```bash
   cargo run -- serve
   ```
   Kompilasi pertama memakan waktu ± 35 detik pada prosesor 12 inti, lebih lama di mesin yang lebih lambat. API siap setelah terminal mencetak `server HTTP siap`.
3. Di terminal lain, dari folder akar, jalankan aplikasi web. Ganti `CLIENT_ID` dengan nilai `GOOGLE_CLIENT_ID`:
   ```bash
   VITE_API_URL=http://localhost:8080/api VITE_GOOGLE_CLIENT_ID=CLIENT_ID npm run dev
   ```
4. Tambahkan admin pertama. Dari folder `server/`:
   ```bash
   cargo run -- staff add email@untara.ac.id
   ```

Berhasil bila: masuk dengan Akun Google berhasil, dan surel (*email*) pada langkah 4 membuka dasbor admin.

Masuk dengan Akun Google di lokal hanya berhasil bila `http://localhost:5173` terdaftar di *Authorized JavaScript origins* dan `GOOGLE_CLIENT_ID` sama persis dengan `VITE_GOOGLE_CLIENT_ID`.

## 2. Fitur

### Portal mahasiswa

- **Masuk dan profil.** Mahasiswa masuk dengan Akun Google, lalu mengisi profil satu kali: NIM, nama lengkap, program studi, dan nomor WhatsApp. Profil dapat diubah kapan saja.
- **Mengajukan cek.** Satu pengajuan berisi naskah `.docx`, surat lampiran berupa gambar atau PDF, jenis dokumen, dan judul singkat.
- **Satu tiket, satu pembayaran.** Berkas yang diminta admin dapat diunggah ulang, dan naskah revisi dapat dikirim pada tiket yang sama. Keduanya tidak membuat tiket baru dan tidak memungut pembayaran ulang.
- **Memeriksa status.** Tombol `Cek status` membuka tahapan pemrosesan, tombol `Refresh`, riwayat skor similaritas (*similarity*) beserta unduhan PDF tiap putaran cek, dan templat (*template*) pesan WhatsApp untuk Admin LPPM.
- **Mengunduh surat keterangan.** Tiket berstatus `Lulus` memiliki tombol `Unduh surat` pada kartunya. PDF surat disusun di peramban dari data tiket, sehingga mahasiswa tidak perlu meminta admin.

### Unggah dan unduh di koneksi lambat

- **Unggah.** Tombol kirim menampilkan persentase dan dapat dibatalkan. Berkas tetap terpilih setelah pembatalan.
- **Batas waktu unggah mengikuti ukuran berkas.** Berkas kecil memperoleh 45 detik. Pengajuan terbesar (naskah 10 MB + surat PDF 5 MB) memperoleh sekitar 10 menit.
- **Jawaban yang hilang tetap diperiksa.** Bila jawaban API tidak sampai karena waktu habis, koneksi terputus, atau unggahan dibatalkan, portal memuat ulang datanya dan mencari tanda bahwa permintaan ternyata sudah diterima. Mencoba lagi karena itu tidak membuat tiket ganda.
- **Unduh.** Batas waktu 28 detik dihitung ulang setiap kali data datang, sehingga berkas besar tetap terunduh selama datanya masih mengalir.

### Dasbor admin LPPM

- **Antrean.** Tiket diurutkan dari yang tertua. Mengunduh naskah mengunci tiket sebagai `Diproses` atas nama admin itu, dan tiket memperlihatkan keterangan "Dikunci oleh" diikuti nama admin. Tombol `Lepas kunci` melepasnya.
- **Memeriksa dan memproses tiket.** Surat lampiran berupa gambar atau PDF dipratinjau langsung; PDF ditampilkan halaman demi halaman. Admin dapat meminta perbaikan (`Naskah`, `Lampiran`, atau `Keduanya`), mengisi skor 0–100% sambil mengunggah PDF hasil (maksimal 10 MB), menolak tiket secara permanen, atau menghapus tiket beserta seluruh berkasnya.
- **Riwayat.** Tiket yang sudah selesai dapat dicari menurut NIM, nama, surel, atau ID tiket, serta disaring menurut status, program studi, dan periode. Kartu `Ukuran berkas` menampilkan total ukuran berkas yang tersimpan.
- **Hapus massal.** Dialog `Hapus semua yang tampil` menghapus seluruh riwayat yang lolos saringan beserta berkasnya. Tombolnya baru aktif setelah satu periode dipilih. Jumlah tiket, jumlah berkas, dan ukurannya ditampilkan lebih dulu; satu kali penghapusan dibatasi 10.000 tiket; tiket di antrean tidak terpengaruh.
- **Pesan WhatsApp.** Templat pesan mengikuti status tiket dan siap dikirim ke mahasiswa, termasuk pengingat surel yang dipakai mahasiswa untuk masuk.

## 3. Aturan tiket

Setiap pengajuan menjadi satu tiket dengan nomor `TRN-yyyyMMdd-NNN`.

| Status | Arti | Setelah itu |
| --- | --- | --- |
| `Menunggu` | Tiket masuk antrean admin. | Admin mengambil tiket. |
| `Diproses` | Seorang admin mengambil tiket dan tercatat sebagai pemrosesnya. | Admin memberi hasil. |
| `Perlu Perbaikan` | Admin meminta naskah, surat lampiran, atau keduanya diperbaiki. | Mahasiswa mengunggah ulang. Tiket kembali ke `Menunggu`. |
| `Revisi` | Skor melewati batas lulus, dan kuota cek masih tersisa. | Mahasiswa mengirim naskah revisi. Tiket kembali ke `Menunggu`. |
| `Lulus` | Skor tidak melewati batas lulus. Selesai. | Mahasiswa mengunduh PDF hasil dan surat keterangan. |
| `Ditolak` | Admin membatalkan tiket secara permanen, disertai alasan. Selesai. | — |

- **Satu tiket, satu pembayaran.** Perbaikan dan revisi tidak membuat tiket baru.
- **Batas lulus.** Skor dibulatkan ke bilangan bulat. Skor ≤ 25% berarti `Lulus`; lebih dari itu berarti `Revisi`.
- **Kuota cek.** Satu tiket memperoleh 3 cek: 1 pemeriksaan awal dan 2 revisi.
- **Antrean aktif.** Seorang mahasiswa memegang maksimal 3 tiket berstatus `Menunggu` atau `Diproses`.
- **Nomor tiket tidak dipakai ulang.** Tiket yang dihapus tetap memegang nomornya.

Batas lulus, kuota cek, dan antrean aktif adalah nilai bawaan (*default*). Tabel [pengaturan](#pengaturan) di bagian 5 memuat cara mengubahnya.

### Batas berkas

| Berkas | Format | Batas ukuran |
| --- | --- | --- |
| Naskah (pengajuan, perbaikan, revisi) | `.docx` | 10 MB |
| Surat lampiran | `.jpg`, `.jpeg`, `.png` | 10 MB. Peramban memperkecil gambar ini otomatis menjadi maksimal 600 KB sebelum dikirim |
| Surat lampiran | `.pdf` | 5 MB |
| PDF hasil (diunggah admin) | `.pdf` | 10 MB |

Saat mengajukan, mahasiswa mencentang pernyataan bahwa naskah bebas sampul dan daftar pustaka, serta surat lampiran sah dan belum pernah dipakai.

## 4. Menyebarkan ke produksi

Penyebaran (*deploy*) pertama kali butuh ± 20 menit. Ganti `turnitin.untara.ac.id` dengan domain Anda.

Urutannya tiga tahap: Google OAuth → API di VPS → aplikasi web. API membutuhkan Client ID dari Tahap 1, dan aplikasi web membutuhkan alamat API dari Tahap 2.

### Tahap 1 dari 3: Client ID Google

1. Buka [Google Cloud Console](https://console.cloud.google.com/), lalu buat atau pilih proyek.
2. Buka **Menu > Google Auth Platform**. Bila muncul **Get Started**, isi nama aplikasi dan *User support email*, lalu pilih tipe pengguna **External** (atau **Internal** bila proyek terikat dengan Google Cloud Organization). Isi *Email address*, klik **Continue**, lalu **Create**.
3. Buka halaman **Audience**, lalu klik **Publish App** sampai statusnya **In production**.
4. Buka halaman **Clients**, klik **Create client**, lalu pilih *Application type* **Web application**.
5. Isi *Authorized JavaScript origins* dengan alamat aplikasi web tanpa garis miring di akhir (misalnya `https://turnitin.untara.ac.id`) dan `http://localhost:5173` untuk uji lokal. Klik **Create**, lalu salin Client ID.

Berhasil bila: Anda memegang Client ID yang berakhiran `.apps.googleusercontent.com`.

Selama statusnya masih **Testing**, hanya surel yang terdaftar di **Test users** yang dapat masuk.

### Tahap 2 dari 3: API di VPS

Butuh VPS dengan akses root dan Caddy, serta biner `lppm-turnitin` hasil pembangunan (*build*). Cara membangunnya: [server/README.md, bagian Membangun biner untuk VPS](server/README.md#membangun-biner-untuk-vps).

**Cara yang dipakai produksi saat ini — container dari GHCR:** GitHub Actions membangun image dari [`server/Containerfile`](server/Containerfile) pada setiap push ke `main` dan menerbitkannya sebagai `ghcr.io/alditpra/untara-turnitin-rust:latest`. Di VPS image itu dijalankan sebagai container Podman (rootless + Quadlet), lalu diteruskan lewat Worker + Cloudflare Tunnel — tanpa domain `api` dan tanpa compile di VPS. Rinciannya: [server/README.md, Opsi C](server/README.md#membangun-biner-untuk-vps). Langkah systemd + Caddy di bawah tetap merupakan cara alternatif.

Perintah di bawah dijalankan di VPS, dari folder yang berisi biner `lppm-turnitin` dan folder `deploy/`.

1. **DNS.** Arahkan subdomain `api` ke alamat IP VPS (misalnya `api.turnitin.untara.ac.id`).
2. **Pengguna dan biner.** Buat pengguna layanan `lppm`, folder data, lalu pasang biner:
   ```bash
   sudo useradd --system --home-dir /home/lppm-turnitin --shell /usr/sbin/nologin lppm
   sudo install -d -o lppm -g lppm -m 0700 /home/lppm-turnitin
   sudo install -Dm755 lppm-turnitin /usr/local/bin/lppm-turnitin
   ```
3. **Konfigurasi.** Salin [`server/.env.example`](server/.env.example) ke VPS sebagai berkas `env`, isi variabelnya menurut tabel di bawah, lalu pasang sebagai `/etc/lppm-turnitin/env`:
   ```bash
   sudo install -D -o root -g lppm -m 0640 env /etc/lppm-turnitin/env
   ```
4. **Layanan.** Pasang [`deploy/lppm-turnitin.service`](server/deploy/lppm-turnitin.service) sebagai unit systemd. Ganti nama domain di [`deploy/Caddyfile`](server/deploy/Caddyfile), lalu pasang sebagai `/etc/caddy/Caddyfile`:
   ```bash
   sudo install -Dm644 deploy/lppm-turnitin.service /etc/systemd/system/
   sudo systemctl daemon-reload && sudo systemctl enable --now lppm-turnitin
   sudo install -Dm644 deploy/Caddyfile /etc/caddy/Caddyfile
   sudo systemctl reload caddy
   ```
5. **Pemeriksaan.** Periksa API, lalu tambahkan admin pertama:
   ```bash
   curl https://api.turnitin.untara.ac.id/api     # jawaban yang benar: {"ok":true,...}
   sudo -u lppm lppm-turnitin staff add email@untara.ac.id --name "Admin LPPM"
   ```

Nilai variabel untuk langkah 3:

| Variabel | Nilai |
| --- | --- |
| `DATA_DIR` | `/home/lppm-turnitin` |
| `GOOGLE_CLIENT_ID` | Client ID dari Tahap 1, sama dengan `VITE_GOOGLE_CLIENT_ID` |
| `PORTAL_URL` | `https://turnitin.untara.ac.id` |
| `CORS_ORIGINS` | Asal (*origin*) aplikasi web yang boleh memanggil API, dipisah koma. Misalnya `https://turnitin.untara.ac.id,https://nama-proyek.pages.dev` |
| `SMTP_*` | Akun SMTP kampus. Kosongkan `SMTP_HOST` bila surel belum siap |

Berhasil bila: `curl` menjawab `{"ok":true,...}`.

Basis data, folder `files/`, dan pengaturan bawaan dibuat otomatis saat layanan pertama kali berjalan. Rincian tiap langkah: [server/README.md, bagian Menyebarkan ke VPS](server/README.md#menyebarkan-ke-vps).

### Tahap 3 dari 3: Aplikasi web

**Opsi A, lewat Git (Cloudflare Pages, Vercel, atau Netlify):**

1. Hubungkan repositori ke layanan situs statis.
2. Atur perintah pembangunan ke `npm run build` dan folder keluaran ke `build`.
3. Tambahkan variabel lingkungan `VITE_API_URL` (misalnya `https://api.turnitin.untara.ac.id/api`) dan `VITE_GOOGLE_CLIENT_ID` (Client ID dari Tahap 1).
4. Setelah penyebaran selesai, daftarkan alamat situs ke *Authorized JavaScript origins*. Tambahkan juga alamat itu ke `CORS_ORIGINS` di `/etc/lppm-turnitin/env` (ubah sebagai root), lalu jalankan `sudo systemctl restart lppm-turnitin`.

**Opsi B, manual:**

1. Salin `.env.example` menjadi `.env`, lalu isi `VITE_API_URL` dan `VITE_GOOGLE_CLIENT_ID`.
2. Bangun situs: `npm run build`
3. Unggah isi `build/` ke layanan situs statis: Direct Upload di Cloudflare Pages, GitHub Pages, atau Nginx dengan *fallback* ke `404.html`.

Berhasil bila: halaman masuk memperlihatkan tombol Google, dan masuk dengan surel admin membuka dasbor admin.

## 5. Pemeliharaan

Setiap perintah butuh ± 1 menit, dijalankan lewat SSH ke VPS.

Akun admin, nomor WhatsApp LPPM, dan pengaturan portal dikelola dengan perintah; tidak ada halaman web untuk itu. Jalankan sebagai `lppm`, dari folder mana pun, boleh selagi layanan berjalan:

```bash
sudo -u lppm lppm-turnitin staff add email@untara.ac.id --name "Nama Admin"
sudo -u lppm lppm-turnitin staff list
sudo -u lppm lppm-turnitin staff deactivate email@untara.ac.id
sudo -u lppm lppm-turnitin setting list
sudo -u lppm lppm-turnitin setting set whatsappLppm 081234567890
```

Perubahan berlaku segera, tanpa memulai ulang layanan. Rincian: [server/README.md, bagian Perintah](server/README.md#perintah).

### Pengaturan

`setting list` menampilkan nilai yang berlaku. `setting set KUNCI NILAI` mengubahnya.

| Kunci | Nilai bawaan | Kegunaan |
| --- | --- | --- |
| `batasLulusSimilarity` | `25` | Skor maksimum (persen) untuk `Lulus`; diisi 1–100 |
| `maksAntreanAktif` | `3` | Jumlah tiket `Menunggu` dan `Diproses` maksimal per mahasiswa |
| `maksCekPerTiket` | `3` | Total cek per tiket; bilangan bulat 1 atau lebih |
| `whatsappLppm` | kosong | Nomor WhatsApp resmi LPPM. Kosong berarti tombol WhatsApp di portal mahasiswa disembunyikan |
| `domainDiizinkan` | kosong | Domain surel yang boleh masuk, dipisah koma. Kosong berarti semua domain |
| `daftarProdi`, `daftarJenisDokumen`, dan tiga kunci `daftarAlasan…` | daftar bawaan | Pilihan pada formulir. Nilai berupa *JSON array* atau teks yang dipisah koma |

Nilai yang tidak akan berlaku langsung ditolak: angka yang tidak terbaca atau `0`, skor di luar 1–100, jumlah yang tidak bulat, nomor WhatsApp yang tidak sah, dan surel staf yang salah bentuk. Nomor WhatsApp diisi `08` diikuti 7–13 digit; boleh ditulis dengan awalan `+62`.

### Tugas rutin

1. **Memperbarui biner.** Ganti `/usr/local/bin/lppm-turnitin` dengan hasil pembangunan baru, lalu jalankan `sudo systemctl restart lppm-turnitin`. Migrasi basis data berjalan otomatis saat mulai. Tunggu sampai layanan aktif lagi sebelum menjalankan perintah `staff` atau `setting`.
2. **Mencadangkan (*backup*) data.** Basis data dan folder `files/` harus dicadangkan bersama:
   ```bash
   sudo -u lppm lppm-turnitin backup --out /home/lppm-turnitin/backup/lppm_turnitin-$(date +%F).db
   sudo tar -C /home/lppm-turnitin -czf /home/lppm-turnitin/backup/lppm_turnitin-$(date +%F)-files.tgz files
   ```
3. **Menghapus data uji.** Hentikan layanan, hapus `lppm_turnitin.db` beserta `lppm_turnitin.db-wal` dan `lppm_turnitin.db-shm` bila ada, dan hapus folder `files/` di `/home/lppm-turnitin`. Jalankan layanan lagi; basis data kosong dibuat saat mulai.
4. **Surel notifikasi.** Surel dikirim lewat SMTP. Bila `SMTP_HOST` kosong atau pengiriman gagal, portal tetap berjalan; kegagalannya hanya tercatat pada catatan layanan (`journalctl -u lppm-turnitin`).

## 6. Jika terjadi kesalahan

| Gejala | Penyebab | Perbaikan |
| --- | --- | --- |
| `npm install` gagal di awal | Node.js lebih lama dari 22.17 | Pasang Node.js 22.17 atau 24 ke atas, lalu jalankan lagi |
| Tombol Google tidak muncul, yang ada tulisan "Login Google belum dikonfigurasi" | `VITE_API_URL` atau `VITE_GOOGLE_CLIENT_ID` belum terisi, atau `VITE_DEMO_MODE=true` | Isi kedua variabel itu, kosongkan `VITE_DEMO_MODE`, lalu jalankan ulang `npm run dev` atau `npm run build` |
| Tombol Google muncul, tetapi masuk gagal | `http://localhost:5173` atau alamat situs belum terdaftar di *Authorized JavaScript origins*, atau Client ID di API berbeda dari yang dipakai aplikasi web | Daftarkan alamatnya di *Authorized JavaScript origins*, dan samakan `GOOGLE_CLIENT_ID` dengan `VITE_GOOGLE_CLIENT_ID` |
| Masuk berhasil, tetapi yang terbuka adalah formulir profil mahasiswa, bukan dasbor admin | Surel belum terdaftar sebagai admin | Jalankan `sudo -u lppm lppm-turnitin staff add surel@untara.ac.id` |
| Perintah berhenti dengan pesan `DATA_DIR belum diisi` | Perintah tidak menemukan `DATA_DIR`; di lokal, `.env` hanya dibaca dari folder kerja | Jalankan dari folder `server/`, atau tambahkan `--env-file BERKAS`. Di VPS, jalankan sebagai `sudo -u lppm lppm-turnitin …` |

## 7. Struktur proyek

```text
├── server/                  # API Rust + SQLite
│   ├── src/                 # endpoint /api, autentikasi Google, aksi, penyimpanan
│   │   └── actions/         # satu modul per kelompok aksi
│   ├── migrations/          # skema SQLite (tertanam di biner)
│   ├── tests/               # tes integrasi lewat HTTP dan tes biner
│   ├── deploy/              # unit systemd dan Caddyfile
│   ├── API.md               # kontrak API dan keputusan desain
│   └── README.md            # menjalankan, membangun, menyebarkan, mengoperasikan API
├── src/
│   ├── lib/
│   │   ├── api/             # klien HTTP dan Mode Demo (mockBackend)
│   │   ├── components/      # StudentPortal, StaffDashboard, dan komponen kecil
│   │   ├── stores/          # keadaan Svelte 5: portal, toast, tema
│   │   ├── utils/           # pemformat, aturan unggah, templat WhatsApp, gambar, PDF, periode
│   │   └── types.ts
│   └── routes/              # halaman utama aplikasi
├── scripts/                 # menyalin aset pdf.js ke static/pdfjs sebelum `npm run dev` dan `npm run build`
├── static/                  # aset statis (static/pdfjs/ diabaikan git)
├── .env.example             # contoh variabel lingkungan aplikasi web
└── vite.config.ts           # Vite + adapter-static
```

## 8. Bacaan lanjutan

| Dokumen | Isi |
| --- | --- |
| [`server/README.md`](server/README.md) | Menjalankan API di lokal, membangun biner, lokasi data, serta operasional: catatan layanan, cadangan, pemulihan, dan tes |
| [`server/API.md`](server/API.md) | Kontrak HTTP, daftar aksi, aturan validasi, dan keputusan desain |

Proyek ini dilisensikan di bawah [Lisensi MIT](LICENSE).
