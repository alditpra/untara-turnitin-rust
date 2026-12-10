# Portal Layanan Cek Turnitin — LPPM UNTARA

Aplikasi web layanan pengecekan similarity **Turnitin**: frontend **SvelteKit (SPA statis)** yang dihosting sebagai situs statis (Cloudflare Pages), dan API **Rust + SQLite** yang berjalan sebagai satu biner di VPS. Login memakai **Akun Google**.

| Bagian | Teknologi | Tempat |
| --- | --- | --- |
| Frontend | SvelteKit + `adapter-static` | Cloudflare Pages (atau hosting statis lain) |
| API | Rust (axum), satu biner `lppm-turnitin` | VPS, di belakang Caddy — lihat [server/README.md](server/README.md) |
| Database & berkas | SQLite (`lppm_turnitin.db`) + folder `files/` di disk | VPS, `/home/lppm-turnitin/` |

---

## Fitur Utama

### Portal Mahasiswa
- **Login Akun Google** (Google Identity Services) dan pengisian profil 1 kali (NIM, Nama Lengkap, Program Studi, No. WhatsApp) — mendukung edit profil & WhatsApp kapan saja.
- **Pengajuan Cek Baru:** Unggah naskah (`.docx`, maks 10 MB) dan surat lampiran berupa gambar (`.jpg` / `.jpeg` / `.png`, maks 10 MB; dikompres otomatis di browser sebelum dikirim) atau `.pdf` (maks 5 MB).
- **Unggah & Unduh di Koneksi Lambat:** Tombol kirim menampilkan persentase unggah dan bisa dibatalkan (berkas tetap terpilih). Bila jawaban server tidak terdengar, portal memeriksa dulu apakah datanya sudah masuk sebelum melaporkan gagal, sehingga mencoba lagi tidak membuat tiket ganda. Tombol unduh menampilkan jumlah data yang sudah diterima; unduhan boleh berapa lama pun selama datanya masih mengalir.
- **1 Tiket = 1 Pembayaran:**
  - Jika berkas salah/buram (`Perlu Perbaikan`), mahasiswa mengganti file yang diminta saja tanpa membayar ulang.
  - Jika skor melebihi batas kelulusan (`Revisi`), mahasiswa dapat mengirim naskah revisi pada tiket yang sama hingga **3x total pengecekan** (`1x` awal + `2x` revisi, dapat diatur lewat `maksCekPerTiket`) tanpa membayar ulang.
- **Unduh Surat Keterangan Lulus:** Untuk tiket berstatus `Lulus`, mahasiswa bisa mengunduh surat keterangan hasil cek Turnitin (PDF) langsung dari kartu tiketnya, tanpa perlu meminta admin. Surat disusun di browser dari data tiket, sama seperti yang diunduh admin.
- **Cek Status & Riwayat PDF:** Modal `Cek status` dengan timeline progres langsung, tombol `Refresh`, riwayat skor & unduh PDF per putaran cek, serta opsi siapkan pesan WhatsApp konfirmasi ke Admin LPPM resmi.

### Dashboard Admin LPPM
- **Antrean FIFO & Soft Lock Multi-Admin:** Saat admin mengunduh naskah, tiket otomatis terkunci (`Diproses` oleh nama admin) agar tidak dicek ganda oleh admin lain, dengan opsi `Lepas kunci`.
- **Verifikasi Surat Lampiran:** Pratinjau langsung gambar maupun PDF (halaman demi halaman) tanpa keluar halaman.
- **Aksi Lengkap:** Minta perbaikan berkas (`Naskah`, `Surat Lampiran`, atau `Keduanya`), input nilai similarity (`0–100%`) + unggah PDF hasil Turnitin (maks 10 MB), tolak permanen, atau hapus tiket beserta seluruh berkasnya dari server (untuk tiket salah unggah atau mahasiswa yang sudah lulus; nomor tiket yang sudah dipakai tidak pernah dipakai ulang).
- **Riwayat Arsip & Pesan WhatsApp Otomatis:** Pencarian riwayat berhalaman berdasarkan NIM/nama/email/ID tiket/status/prodi, dengan filter periode tanggal selesai (Hari ini, 7/30 hari terakhir, Bulan ini, Bulan lalu, atau rentang kustom). Di ponsel kotak cari menempati satu baris, di bawahnya tombol "Filter" (lembar berisi status, prodi, periode, dan "Hapus filter"; berlaku setelah "Terapkan") dan "Hapus semua"; di desktop kontrolnya terbaris dan kedua aksi "Hapus…" ada di satu menu "⋮". Kartu ringkasan "Ukuran berkas" menampilkan total ukuran seluruh berkas yang tersimpan di server (naskah, surat lampiran, dan PDF hasil). Setelah sebuah periode dipilih, "Hapus semua" menghapus seluruh riwayat yang cocok dengan filter itu sekaligus beserta berkasnya — jumlah tiket dan ukuran berkasnya ditampilkan lebih dulu, dan tiket yang masih di antrean tidak terpengaruh — misalnya untuk mengosongkan data angkatan yang sudah lulus. Template pesan WhatsApp dua arah siap kirim lengkap dengan pengingat email login mahasiswa.

---

## Aturan Upload & Alur Status

### Batas Berkas
| Jenis Berkas | Format | Batas Maksimal | Keterangan |
| --- | --- | --- | --- |
| File Naskah (awal, perbaikan, revisi) | `.docx` | **10 MB** | Disarankan tanpa cover & daftar pustaka |
| Surat Lampiran | `.jpg`, `.jpeg`, `.png`, `.pdf` | Gambar **10 MB** (berkas asli), PDF **5 MB** | Gambar otomatis diperkecil di browser hingga ≤ 600 KB agar cepat diunggah |
| PDF Hasil Turnitin (Admin) | `.pdf` | **10 MB** | Diunggah admin setelah pengecekan selesai |

### Status Tiket
- `Menunggu` — Masuk antrean verifikasi Admin LPPM.
- `Diproses` — Naskah sudah diunduh/dikunci oleh admin dan sedang dicek di Turnitin.
- `Perlu Perbaikan` — Berkas kurang sesuai; mahasiswa unggah ulang berkas tanpa bayar ulang.
- `Revisi` — Skor melebihi batas kelulusan (default `> 25%`); bisa kirim naskah revisi selama kuota cek masih tersisa.
- `Lulus` — Memenuhi batas similarity (default `<= 25%`); PDF hasil siap diunduh.
- `Ditolak` — Dibatalkan permanen oleh admin beserta alasannya.

---

## Menjalankan Secara Lokal

### Frontend saja (Mode Demo)

Jika `VITE_API_URL` dan `VITE_GOOGLE_CLIENT_ID` belum diisi, aplikasi otomatis menyediakan **Mode Demo** lokal (`localStorage` browser) dengan akun simulasi **Mahasiswa**, **Mahasiswa Baru**, dan **Admin**.

```bash
# 1. Install dependensi
npm install

# 2. Jalankan server development
npm run dev
```

Perintah lain yang tersedia:

```bash
npm test       # Menjalankan unit test (Vitest)
npm run check  # Type-checking Svelte & TypeScript
npm run build  # Build static SPA ke folder build/
npm run preview
```

### Bersama server API asli

Jalankan server Rust di terminal lain, lalu arahkan frontend ke sana (panduan lengkap, termasuk
isi `.env` server: [server/README.md](server/README.md)):

```bash
cd server && cp .env.example .env       # isi GOOGLE_CLIENT_ID, lalu:
cargo run -- serve                      # mendengarkan di http://127.0.0.1:8080

VITE_API_URL=http://localhost:8080/api npm run dev
```

Login Google di lokal hanya bekerja bila `http://localhost:5173` terdaftar di *Authorized
JavaScript origins* OAuth client, dan `GOOGLE_CLIENT_ID` server sama dengan
`VITE_GOOGLE_CLIENT_ID` frontend. Tambahkan admin pertama supaya bisa membuka dashboard:

`cargo run -- staff add email@untara.ac.id` (dari folder `server/`).

---

## Deploy Produksi

Tiga bagian: **Google OAuth**, **server API di VPS**, dan **hosting statis frontend**.

### Langkah 1 — Buat Google OAuth 2.0 Client ID

1. Buka [Google Cloud Console](https://console.cloud.google.com/), buat project baru (atau pilih project yang sudah ada).
2. Masuk ke **APIs & Services > OAuth consent screen**:
   - Pilih user type **External** (atau **Internal** jika khusus akun Google Workspace kampus yang sama).
   - Isi nama aplikasi (mis. `Portal Cek Turnitin LPPM UNTARA`), email dukungan, dan email developer.
   - **Penting:** Jika status publishing masih **Testing**, hanya email yang didaftarkan di **Test users** yang bisa login. Untuk dibuka ke seluruh mahasiswa, klik **Publish App** agar berstatus **In production**.
3. Masuk ke **APIs & Services > Credentials > Create Credentials > OAuth client ID**:
   - Application type: **Web application**.
   - **Authorized JavaScript origins**: masukkan domain produksi frontend Anda (mis. `https://turnitin.kampus.ac.id` atau `https://nama-project.pages.dev`) serta `http://localhost:5173` bila masih ingin uji coba lokal. *(Jangan sertakan garis miring `/` di akhir URL origin.)*
   - Klik **Create**, lalu salin **Client ID** (`xxxx.apps.googleusercontent.com`).

Client ID ini dipakai dua kali: sebagai `VITE_GOOGLE_CLIENT_ID` frontend dan `GOOGLE_CLIENT_ID`
server (harus sama persis — server menolak token yang diterbitkan untuk client lain).

### Langkah 2 — Deploy Server API di VPS

Ringkasan langkahnya (perintah lengkap ada di [server/README.md](server/README.md#deploy)):

1. Arahkan subdomain `api` ke IP VPS (mis. `api.turnitin.untara.ac.id`).
2. Salin biner `lppm-turnitin` ke `/usr/local/bin`, buat user layanan `lppm` beserta folder data `/home/lppm-turnitin`, dan isi `/etc/lppm-turnitin/env` (`DATA_DIR`, `GOOGLE_CLIENT_ID`, `PORTAL_URL`, `CORS_ORIGINS`, `SMTP_*`) — pemilik `root:lppm`, mode `0640`.
3. Pasang unit systemd [`server/deploy/lppm-turnitin.service`](server/deploy/lppm-turnitin.service) dan [`server/deploy/Caddyfile`](server/deploy/Caddyfile), lalu jalankan.
4. Cek: `curl https://api.turnitin.untara.ac.id/api` harus menjawab `{"ok":true,...}`.
5. Tambahkan admin pertama: `sudo -u lppm lppm-turnitin staff add email@untara.ac.id --name "Admin LPPM"`.

Database, struktur folder `files/`, dan pengaturan default dibuat otomatis saat server pertama
kali dijalankan; yang disiapkan manual hanya folder datanya (langkah 2). Susunan foldernya
dijelaskan di [server/README.md](server/README.md#lokasi-data).

### Langkah 3 — Build & Deploy Frontend

Frontend dibangun sebagai situs statis di folder `build/` menggunakan `@sveltejs/adapter-static`.

#### Opsi A: Cloudflare Pages / Vercel / Netlify (via Git)
1. Hubungkan repository ke layanan hosting pilihan Anda.
2. Atur konfigurasi build:
   - **Build command:** `npm run build`
   - **Output directory:** `build`
3. Tambahkan **Environment Variables**:
   - `VITE_API_URL` = `https://api.turnitin.untara.ac.id/api`
   - `VITE_GOOGLE_CLIENT_ID` = Client ID dari Langkah 1
   - *(Opsional)* `VITE_DEMO_MODE` = `false` (saat kedua variable di atas terisi, Mode Demo otomatis nonaktif).
4. Trigger deploy. Pastikan domain hasil deploy sudah terdaftar di **Authorized JavaScript origins** (Langkah 1) **dan** di `CORS_ORIGINS` server.

#### Opsi B: Build Manual & Upload Folder `build/`
1. Salin `.env.example` menjadi `.env`, lalu isi `VITE_API_URL` dan `VITE_GOOGLE_CLIENT_ID`.
2. Jalankan `npm run build`.
3. Unggah isi folder `build/` ke hosting statis (Cloudflare Pages Direct Upload, GitHub Pages, atau web server kampus/Nginx dengan fallback ke `404.html` / `index.html`).

---

## Pemeliharaan & Tips Operasional

Siapa saja admin, nomor WhatsApp LPPM, dan seluruh pengaturan portal dikelola lewat **SSH ke
VPS**, dengan biner yang sama dengan server — tidak ada halaman web untuk itu. Perintahnya
dijalankan sebagai user layanan (`sudo -u lppm lppm-turnitin …`), bisa dari folder mana pun,
berlaku segera tanpa restart, dan boleh saat layanan sedang berjalan. Perintah dan aturan
konfigurasinya: [server/README.md — Perintah](server/README.md#perintah); pencadangan (backup):
[server/README.md — Operasional](server/README.md#operasional).

### Mengelola Admin LPPM
- Menambah admin: `sudo -u lppm lppm-turnitin staff add email@untara.ac.id --name "Nama Admin"`. Begitu login ke portal, akun tersebut otomatis masuk ke **Dashboard Admin LPPM**. Email diperiksa bentuknya; salah ketik ditolak, karena akun yang tidak cocok dengan email Google tidak akan pernah bisa masuk.
- Melihat daftar: `sudo -u lppm lppm-turnitin staff list`.
- Mencabut akses: `sudo -u lppm lppm-turnitin staff deactivate email@untara.ac.id`.

### Mengatur Pengaturan Portal
`sudo -u lppm lppm-turnitin setting list` menampilkan nilai yang berlaku;
`sudo -u lppm lppm-turnitin setting set <Kunci> <Nilai>` mengubahnya dan langsung berlaku tanpa
restart. Nilai yang tidak akan pernah berlaku atau tidak masuk akal (angka yang bukan angka,
skor di luar 1–100, nomor WhatsApp yang tidak sah) ditolak.
Contoh nomor WhatsApp LPPM: `sudo -u lppm lppm-turnitin setting set whatsappLppm 081234567890`.

| Kunci | Default | Fungsi |
| --- | --- | --- |
| `batasLulusSimilarity` | `25` | Batas maksimum skor similarity (%) untuk status `Lulus` |
| `maksAntreanAktif` | `3` | Maksimal tiket berstatus `Menunggu`/`Diproses` per mahasiswa |
| `maksCekPerTiket` | `3` | Total kesempatan cek per 1 tiket (`1` awal + `2` revisi) |
| `whatsappLppm` | *(kosong)* | Nomor WhatsApp resmi LPPM (mis. `081234567890`) untuk mengaktifkan fitur WhatsApp ke LPPM di portal mahasiswa |
| `domainDiizinkan` | *(kosong)* | Isi domain (mis. `untara.ac.id`, pisahkan koma) jika ingin membatasi login hanya untuk email kampus |
| `daftarProdi`, `daftarJenisDokumen`, `daftarAlasan*` | JSON array | Daftar pilihan dropdown/alasan di UI |

### Memperbarui Server
Ganti biner `/usr/local/bin/lppm-turnitin` dengan hasil build baru, lalu `systemctl restart lppm-turnitin`. Migrasi database berjalan otomatis saat start.

### Backup & Data Uji Coba
- **Backup** harus mencakup database **dan** folder `files/` (tabel `files` merujuk berkas di disk): `sudo -u lppm lppm-turnitin backup --out …` untuk database, lalu arsipkan `files/`.
- **Membersihkan data uji coba:** hentikan layanan, hapus `lppm_turnitin.db` (beserta `lppm_turnitin.db-wal`/`lppm_turnitin.db-shm`) dan folder `files/` di folder data (`/home/lppm-turnitin`), lalu jalankan lagi. Database kosong dibuat ulang saat start.
- **Email notifikasi** dikirim lewat SMTP. Bila `SMTP_HOST` kosong atau pengiriman gagal, portal tetap berjalan normal — hanya notifikasinya yang tidak terkirim (tercatat di log).

---

## Struktur Proyek

```text
├── server/                  # API Rust + SQLite (satu biner untuk VPS) — lihat server/README.md
│   ├── src/                 # endpoint /api, auth Google, aksi, penyimpanan
│   ├── migrations/          # Skema SQLite (ter-embed di biner)
│   ├── tests/               # Tes integrasi: lewat HTTP, dan lewat biner sungguhan
│   ├── deploy/              # Unit systemd dan Caddyfile
│   └── API.md               # Kontrak API, perilaku, dan keputusan desain
├── src/
│   ├── lib/
│   │   ├── api/             # HTTP client API + mockBackend untuk Mode Demo
│   │   ├── components/      # Komponen UI (StudentPortal, StaffDashboard, sheets, toaster)
│   │   ├── stores/          # State reaktif Svelte 5 (portal, toast, theme)
│   │   ├── utils/           # Formatter, aturan upload, template WA, kompresi gambar, pratinjau PDF, periode riwayat
│   │   └── types.ts         # Definisi tipe TypeScript
│   └── routes/              # Halaman utama SPA
├── scripts/                 # Skrip bantu build (aset pendukung pdf.js ke static/pdfjs)
├── static/                  # Aset statis (termasuk static/pdfjs/ hasil skrip; diabaikan git)
├── .env.example             # Template environment variable frontend
└── vite.config.ts           # Konfigurasi Vite + SvelteKit adapter-static
```
