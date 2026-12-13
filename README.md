# Portal Cek Turnitin — LPPM UNTARA

**Jalankan demo sekarang (± 2 menit):**

```bash
npm install
npm run dev
```

Lalu buka <http://localhost:5173> dan klik satu tombol demo. Belum perlu konfigurasi apa pun.

Portal bagi mahasiswa untuk mengajukan pengecekan naskah ke Turnitin melalui LPPM dan mengunduh hasilnya. Masuk memakai Akun Google.

| Bagian | Dibangun dengan | Berjalan di |
|---|---|---|
| Frontend | SvelteKit + `adapter-static` | Cloudflare Pages / layanan statis lain |
| API | Rust (axum), satu biner `lppm-turnitin` | VPS: container Podman dari GHCR (produksi), atau systemd + Caddy |
| Data | SQLite + folder `files/` | VPS, `/home/lppm-turnitin/` (volume host untuk container) |

Status tiket, batas berkas, dan pengaturan ada di Bagian 3. Kontrak API lengkap: [`server/API.md`](server/API.md).

## 1 — Coba demo / lokal

Butuh Node.js 22 (≥ 22.17) atau 24.

1. `npm install`
2. `npm run dev`
3. Buka <http://localhost:5173>
4. Klik salah satu: **Mahasiswa** (portal + contoh tiket) · **Baru** (form profil) · **Admin** (dasbor antrean & hasil)

Berhasil bila: tiga tombol demo terlihat. Data demo tersimpan di `localStorage`; `Reset data demo` mengembalikannya ke awal.

Mode Demo otomatis aktif selama `VITE_API_URL` dan `VITE_GOOGLE_CLIENT_ID` belum keduanya terisi. `VITE_DEMO_MODE=true` memaksa demo dan menyembunyikan tombol Google.

Perintah lain:

```bash
npm test       # unit Vitest
npm run check  # cek tipe Svelte/TypeScript
npm run build  # situs statis ke build/
```

### Dengan API asli (± 5 menit + compile pertama)

Butuh Rust 1.94+ dan Client ID Google (Bagian 4, Tahap 1).

1. `cd server && cp .env.example .env`, lalu isi `GOOGLE_CLIENT_ID` di `server/.env`
2. `cargo run -- serve` — siap setelah terminal mencetak `server HTTP siap` (compile pertama ± 35 detik di 12 core)
3. Terminal lain: `VITE_API_URL=http://localhost:8080/api VITE_GOOGLE_CLIENT_ID=CLIENT_ID_SAMA npm run dev`
4. Admin pertama (folder `server/`): `cargo run -- staff add email@untara.ac.id`

Berhasil bila: login Google berhasil — syaratnya `http://localhost:5173` terdaftar di *Authorized JavaScript origins* dan kedua Client ID sama persis — dan surel langkah 4 membuka dasbor admin.

## 2 — Fitur

### Portal mahasiswa

1. **Profil sekali isi** — NIM, nama, prodi, WhatsApp; bisa diubah kapan saja setelah login Google
2. **Ajukan cek** — naskah `.docx` + surat lampiran (gambar/PDF) + jenis dokumen + judul singkat
3. **Perbaiki & revisi di tiket yang sama** — unggah ulang berkas diminta admin, atau kirim revisi; tidak membuat tiket/biaya baru
4. **Pantau status** — tahapan, tombol Refresh, riwayat skor + unduh PDF tiap cek, templat pesan WhatsApp
5. **Unduh surat keterangan** — tiket `Lulus` punya tombol `Unduh surat`; PDF disusun di browser dari data tiket

### Unggah/unduh di koneksi lambat

1. Unggah: kirim menampilkan persentase, bisa dibatalkan, berkas tetap terpilih
2. Timeout ikut ukuran berkas: kecil 45 detik, terbesar ± 10 menit di koneksi 35 KB/s
3. Jawaban hilang ≠ gagal: portal memuat ulang data dan mencari tanda request ternyata diterima — tidak ada tiket ganda
4. Unduh: batas 28 detik dihitung ulang tiap data datang; berkas besar selesai selama data masih mengalir

### Dasbor admin LPPM

1. **Antrean** — tertua dulu; unduh naskah mengunci tiket (`Diproses`, tercatat `Dikunci oleh …`), tombol `Lepas kunci` untuk melepas
2. **Proses tiket** — pratinjau lampiran gambar/PDF per halaman; minta perbaikan (`Naskah`/`Lampiran`/`Keduanya`), isi skor 0–100% + unggah PDF hasil (maks 10 MB), tolak permanen, atau hapus tiket + berkas
3. **Riwayat** — cari NIM/nama/surel/ID tiket; saring status, prodi, periode; kartu ukuran berkas tersimpan
4. **Hapus massal** — `Hapus semua yang tampil` (wajib satu periode; maks 10.000 tiket sekali hapus; antrean tidak terpengaruh) dengan jumlah terkonfirmasi di muka
5. **WhatsApp** — templat mengikuti status tiket, termasuk pengingat surel login mahasiswa

## 3 — Aturan tiket

Satu pengajuan = satu tiket `TRN-yyyyMMdd-NNN`. Nomor tiket tidak dipakai ulang meski tiket dihapus.

| Status | Arti | Berikutnya |
|---|---|---|
| `Menunggu` | Masuk antrean admin | Diambil admin |
| `Diproses` | Diambil seorang admin | Admin memberi hasil |
| `Perlu Perbaikan` | Admin minta naskah/lampiran diperbaiki | Mahasiswa unggah ulang → `Menunggu` |
| `Revisi` | Skor melewati batas lulus, kuota cek tersisa | Mahasiswa kirim revisi → `Menunggu` |
| `Lulus` | Skor ≤ batas lulus. Selesai | Mahasiswa unduh PDF hasil + surat keterangan |
| `Ditolak` | Dibatalkan admin permanen + alasan | — |

Angka bawaan (bisa diubah, Bagian 5):

1. Batas lulus: skor dibulatkan; ≤ 25% = `Lulus`, di atasnya `Revisi`
2. Kuota cek per tiket: 3 (awal + 2 revisi)
3. Antrean aktif per mahasiswa: maks 3 tiket `Menunggu`/`Diproses`
4. Satu tiket satu pembayaran: perbaikan & revisi bukan tiket baru

| Berkas | Format | Batas |
|---|---|---|
| Naskah (aju/perbaiki/revisi) | `.docx` | 10 MB |
| Surat lampiran | `.jpg/.jpeg/.png` | 10 MB (browser perkecil otomatis ke maks 600 KB) |
| Surat lampiran | `.pdf` | 5 MB |
| PDF hasil (oleh admin) | `.pdf` | 10 MB |

Saat mengajukan, mahasiswa mencentang pernyataan naskah bebas sampul/daftar pustaka dan surat lampiran sah/belum dipakai.

## 4 — Sebarkan ke produksi (± 20 menit pertama kali)

Urutan wajib: **Tahap 1 Google → Tahap 2 API → Tahap 3 web**. Web butuh alamat API dari Tahap 2; API butuh Client ID dari Tahap 1.

### Tahap 1 — Client ID Google

1. Buka [Google Cloud Console](https://console.cloud.google.com/), buat/pilih proyek
2. **Menu → Google Auth Platform** → *Get Started*: nama aplikasi, *User support email*, tipe **External** (atau **Internal** bila terikat organisasi Google) → *Create*
3. Halaman **Audience** → **Publish App** sampai status *In production* (selama *Testing*, hanya *Test users* yang bisa masuk)
4. **Clients → Create client → Web application**
5. *Authorized JavaScript origins*: alamat portal tanpa `/` akhir (mis. `https://turnitin.untara.ac.id`) + `http://localhost:5173` untuk lokal bila perlu → *Create*, salin Client ID

Berhasil bila: memegang Client ID berakhiran `.apps.googleusercontent.com`.

### Tahap 2 — API di VPS

**Jalur produksi sekarang (container):** push kode menyentuh `server/**` ke `main` → GitHub Actions build (± 2–5 menit) → image `ghcr.io/alditpra/untara-turnitin-rust:latest` → VPS `podman pull` → restart container (Quadrlet/auto-update). Rincian: [server/README.md Opsi C](server/README.md#4a--produksi-container-ghcr-dipakai-sekarang). Tanpa compile di VPS/laptop.

**Jalur alternatif (systemd + Caddy, butuh domain `api` yang diarahkan ke IP VPS):**

1. Buat user & folder data: `useradd --system … lppm`, `install -d -m 0700 /home/lppm-turnitin`
2. Pasang biner: `install -Dm755 lppm-turnitin /usr/local/bin/lppm-turnitin`
3. Pasang env ke `/etc/lppm-turnitin/env` (root:lppm `0640`) — isi `GOOGLE_CLIENT_ID`, `PORTAL_URL`, `CORS_ORIGINS` per tabel [`server/README.md` §3](server/README.md#3--konfigurasi)
4. Pasang [`server/deploy/lppm-turnitin.service`](server/deploy/lppm-turnitin.service) + [`server/deploy/Caddyfile`](server/deploy/Caddyfile) (ganti domain dulu), `daemon-reload`, `enable --now`, reload Caddy
5. Cek: `curl -s https://<domain-api>/api` → `{"ok":true,...}`
6. Admin pertama: `sudo -u lppm lppm-turnitin staff add email@untara.ac.id --name "Admin LPPM"`

Build biner untuk jalur ini: [server/README.md Bagian 4B](server/README.md#4b--produksi-alternatif-biner--systemd--caddy).

### Tahap 3 — Aplikasi web

**Lewat Git (Pages/Vercel/Netlify):**

1. Hubungkan repo; build command `npm run build`, output `build`
2. Set env Production: `VITE_API_URL=https://<api>/api` dan `VITE_GOOGLE_CLIENT_ID=<Client ID Tahap 1>`
3. Deploy, lalu daftarkan alamat situs itu di *Authorized JavaScript origins*

**Manual:**

1. Salin `.env.example` → `.env`, isi kedua variabel di atas
2. `npm run build`
3. Unggah isi `build/` (Direct Upload Pages, GitHub Pages, atau web server dengan fallback `404.html`)

Berhasil bila: tombol Google muncul dan login surel admin membuka dasbor. Bila situs berubah alamat, tambahkan alamatnya ke `CORS_ORIGINS` API lalu restart API.

## 5 — Pemeliharaan

Admin & pengaturan hanya lewat perintah (± 1 menit per perintah, via SSH). Di produksi container:

1. Staff: `podman exec lppm-turnitin lppm-turnitin staff add email@untara.ac.id --name "Nama Admin"` (perintah lain: `staff list`, `staff deactivate EMAIL`)
2. Setting: `podman exec lppm-turnitin lppm-turnitin setting list` / `setting set whatsappLppm 081234567890`
3. Backup: `podman exec lppm-turnitin lppm-turnitin backup --out /home/lppm-turnitin/backup/lppm_turnitin-$(date +%F).db` **dan** tar folder `files/` — bersamaan, jangan DB saja
4. Update: push ke GitHub → tunggu Actions hijau → `podman pull …:latest` → restart container (auto-update timer mengerjakan pull+restart harian)
5. Hapus data uji: stop layanan, hapus DB + `files/`, start lagi — DB kosong dibuat otomatis

Di deployment systemd bentuk perintahnya `sudo -u lppm lppm-turnitin …`; perubahan berlaku langsung tanpa restart. Rincian: [server/README.md §2](server/README.md#2--perintah-admin).

Pengaturan (`setting list` menampilkan yang berlaku):

| Kunci | Bawaan | Fungsi |
|---|---|---|
| `batasLulusSimilarity` | `25` | Skor maks (1–100) untuk `Lulus` |
| `maksAntreanAktif` | `3` | Tiket `Menunggu`+`Diproses` maks per mahasiswa |
| `maksCekPerTiket` | `3` | Total cek per tiket (bulat ≥ 1) |
| `whatsappLppm` | kosong | Nomor resmi LPPM; kosong = tombol WhatsApp disembunyikan |
| `domainDiizinkan` | kosong | Domain surel boleh masuk (pisah koma); kosong = semua |

Nilai tidak masuk akal ditolak langsung: angka `0`/tidak terbaca, skor luar 1–100, kuota tidak bulat, WhatsApp bukan `08`+7–13 digit (boleh `+62`), surel staf salah bentuk. Daftar prodi/jenis/alasan: JSON array atau teks koma.

Surel notifikasi lewat SMTP; kosong/gagal tidak menghentikan portal — penyebab hanya tercatat di log layanan/container.

## 6 — Error: gejala → perbaikan

1. `npm install` gagal → Node.js < 22.17; pasang 22.17+/24 lalu ulang
2. Tertulis `Login Google belum dikonfigurasi` → `VITE_API_URL`/`VITE_GOOGLE_CLIENT_ID` kosong atau `VITE_DEMO_MODE=true`; isi keduanya, kosongkan demo mode, build/dev ulang
3. Tombol Google ada, login gagal → origin situs belum di *Authorized JavaScript origins*, atau Client ID API ≠ web; daftarkan origin dan samakan Client ID
4. Login berhasil tapi masuk form mahasiswa → surel belum staf; `staff add surel@…` (§5)
5. `DATA_DIR belum diisi` → perintah tidak menemukan `DATA_DIR`; lokal jalan dari `server/`/`--env-file`, VPS container `podman exec …`, systemd `sudo -u lppm …`

## 7 — Struktur proyek

```text
├── server/                  # API Rust + SQLite
│   ├── src/                 # endpoint /api, auth Google, actions/, penyimpanan
│   ├── migrations/          # skema SQLite (tertanam di biner)
│   ├── tests/               # tes integrasi HTTP + biner
│   ├── deploy/              # systemd + Caddyfile (alternatif)
│   ├── Containerfile        # image container -> GHCR via Actions
│   ├── API.md, README.md
├── src/lib/{api,components,stores,utils}, types.ts
├── src/routes/              # halaman utama
├── scripts/                 # salin aset pdf.js sebelum build/dev
├── static/                  # aset statis (static/pdfjs/ di-gitignore)
└── .env.example, vite.config.ts
```

Next steps:

1. [`server/README.md`](server/README.md) — menjalankan & mengoperasikan API, backup, pemulihan, error
2. [`server/API.md`](server/API.md) — kontrak HTTP & keputusan desain

Lisensi: [MIT](LICENSE).
