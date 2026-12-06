# Server API — Portal Cek Turnitin LPPM

API backend portal: satu biner **Rust** dengan **SQLite** dan berkas di disk, dijalankan di VPS
di belakang Caddy. Frontend (SvelteKit, dihosting terpisah) memanggil `POST /api` dengan
`{action, idToken, payload}` dan login memakai Akun Google.

Kontrak API, daftar aksi, perilaku, dan keputusan desain ada di [API.md](API.md).

## Prasyarat

- Rust 1.94 atau lebih baru (`rustup`; cek dengan `cargo --version`).
- Di VPS: Caddy (atau nginx) sebagai reverse proxy, dan akses root.

## Menjalankan di lokal

```bash
cd server
cp .env.example .env          # lalu isi GOOGLE_CLIENT_ID dan CORS_ORIGINS
cargo run -- serve            # atau: cargo run --release -- serve
```

Server mendengarkan di `BIND_ADDR` (default `127.0.0.1:8080`) dan mencetak alamatnya saat siap.
Konfigurasi dibaca dari `.env` di folder kerja ini (`DATA_DIR` wajib; di `.env.example` sudah
terisi `./data`); database, migrasi, dan pengaturan default dibuat otomatis saat pertama kali
dijalankan.

Untuk mencoba bersama frontend: `VITE_API_URL=http://localhost:8080/api npm run dev` dari
folder root. Login Google hanya bekerja bila `http://localhost:5173` terdaftar di *Authorized
JavaScript origins* OAuth client, dan `GOOGLE_CLIENT_ID` server sama dengan
`VITE_GOOGLE_CLIENT_ID` frontend.

Cek cepat tanpa login:

```bash
curl -s http://127.0.0.1:8080/api                                   # health (doGet)
curl -s -X POST http://127.0.0.1:8080/api \
  -H 'Content-Type: text/plain;charset=utf-8' \
  -d '{"action":"getBootstrap","payload":{}}'                       # {"ok":false,"error":{"code":"UNAUTHORIZED",...}}
```

## Perintah

Biner yang sama dipakai sebagai server dan sebagai alat administrasi. Tambahkan `--help` untuk
detail setiap perintah.

**Di VPS** (lewat SSH), jalankan sebagai user layanan `lppm`, bukan root, dan dari folder mana
pun — boleh saat layanan sedang berjalan:

```bash
sudo -u lppm lppm-turnitin staff add admin@untara.ac.id --name "Admin LPPM"
sudo -u lppm lppm-turnitin staff list
sudo -u lppm lppm-turnitin staff deactivate admin@untara.ac.id      # cabut akses admin

sudo -u lppm lppm-turnitin setting list                             # pengaturan yang berlaku (JSON)
sudo -u lppm lppm-turnitin setting set whatsappLppm 081234567890
sudo -u lppm lppm-turnitin setting set domainDiizinkan "untara.ac.id,student.untara.ac.id"
sudo -u lppm lppm-turnitin setting set maksCekPerTiket 3
sudo -u lppm lppm-turnitin setting set daftarProdi '["Teknologi Informasi","Manajemen"]'

sudo -u lppm lppm-turnitin backup --out /home/lppm-turnitin/backup/lppm_turnitin-2026-12-05.db
```

**Di lokal** (folder `server/`): `cargo run -- staff add …`, `cargo run -- setting list`, dan
seterusnya dengan bentuk perintah yang sama.

Perubahan staf dan pengaturan berlaku segera tanpa restart. Daftar kunci dan artinya ada di
[API.md](API.md#7-pengaturan). Nilai yang tidak akan pernah berlaku atau tidak masuk akal
ditolak: angka yang bukan angka atau `0`, skor similarity di luar 1–100, jumlah tiket/cek yang
bukan bilangan bulat ≥ 1, nomor WhatsApp LPPM yang tidak sah (aturannya sama dengan portal —
`08` + 7–13 digit, boleh ditulis `+62 …`), dan email staf yang bukan alamat email.

### Dari mana konfigurasi dibaca

Yang lebih dulu menang:

1. Variabel yang sudah ada di environment — mis. dari systemd, atau `DATA_DIR=/x lppm-turnitin …`.
2. `/etc/lppm-turnitin/env`, bila ada dan terbaca (di VPS: user `lppm` atau root).
3. `.env` **di folder kerja** (pengembangan lokal; folder induk tidak dicari).

`--env-file BERKAS` menggantikan (2) dan (3) dengan satu berkas pilihan.

Jadi di VPS perintah admin selalu memakai konfigurasi layanan. Perintah itu dijalankan sebagai
`lppm` karena berkas `env` milik `root:lppm` (mode `0640`), dan berkas yang ditulis perintah
(mis. backup) harus tetap milik user layanan.

`DATA_DIR` tidak punya nilai bawaan. Bila tidak terbaca dari mana pun — termasuk bila
`/etc/lppm-turnitin/env` ada tetapi tidak terbaca user ini atau tidak memuatnya — perintah
menolak jalan dengan penjelasan, dan database di tempat lain (`./data`, `DATA_DIR` dari `.env`
di folder kerja) tidak pernah dibuat atau disentuh.

## Build untuk VPS

### Opsi A — build di VPS (paling sederhana)

Pasang `rustup` di VPS, lalu `git clone` repo ini dan `cargo build --release` di folder
`server/`. Hasilnya `server/target/release/lppm-turnitin` (±12 MB). Kompilasi memakai
sekitar 1 GB di folder `target/`; setelah selesai folder itu boleh dihapus.

### Opsi B — build statis (musl) di kom lain, salin ke VPS

Biner statis tidak tergantung versi glibc di VPS, jadi aman dibangun di mana saja.

```bash
rustup target add x86_64-unknown-linux-musl
# perlu linker musl: Debian/Ubuntu `apt install musl-tools`; Fedora `dnf install musl-gcc musl-libc-static`
cargo build --release --target x86_64-unknown-linux-musl
# hasil: target/x86_64-unknown-linux-musl/release/lppm-turnitin
```

Arsitektur VPS selain x86_64 (mis. `aarch64-unknown-linux-musl`) tinggal mengganti targetnya.

## Deploy

Ganti `api.turnitin.untara.ac.id` dan `turnitin.untara.ac.id` dengan domain Anda.

1. **DNS:** arahkan subdomain `api` ke IP VPS. Bila di-proxy Cloudflare (awan oranye), pakai
   mode SSL/TLS **Full (strict)**.
2. **User dan folder data:** layanan berjalan sebagai user tanpa hak istimewa; database dan
   semua berkas mahasiswa terkumpul di satu folder.
   ```bash
   sudo useradd --system --home-dir /home/lppm-turnitin --shell /usr/sbin/nologin lppm
   sudo install -d -o lppm -g lppm -m 0700 /home/lppm-turnitin
   sudo install -Dm755 lppm-turnitin /usr/local/bin/lppm-turnitin
   ```
3. **Environment:** salin [`.env.example`](.env.example) menjadi `env` di folder kerja lalu isi,
   dan pasang sebagai `/etc/lppm-turnitin/env` (pemilik `root:lppm`, mode `0640` — dibaca
   layanan *dan* perintah admin, jadi user `lppm` harus bisa membacanya):
   ```bash
   sudo install -D -o root -g lppm -m 0640 env /etc/lppm-turnitin/env
   ```
   | Variabel | Nilai di VPS |
   | --- | --- |
   | `DATA_DIR` | `/home/lppm-turnitin` |
   | `GOOGLE_CLIENT_ID` | sama dengan `VITE_GOOGLE_CLIENT_ID` frontend |
   | `PORTAL_URL` | `https://turnitin.untara.ac.id` |
   | `CORS_ORIGINS` | origin frontend, dipisah koma (mis. `https://turnitin.untara.ac.id,https://<proyek>.pages.dev`) |
   | `SMTP_*` | akun SMTP kampus; kosongkan `SMTP_HOST` bila email belum disiapkan |
4. **Layanan:** pasang unit dari [`deploy/lppm-turnitin.service`](deploy/lppm-turnitin.service).
   ```bash
   sudo install -Dm644 deploy/lppm-turnitin.service /etc/systemd/system/
   sudo systemctl daemon-reload && sudo systemctl enable --now lppm-turnitin
   curl -s http://127.0.0.1:8080/api        # harus menjawab {"ok":true,...}
   ```
   Layanan hanya bisa menulis di `/home/lppm-turnitin`. Bila folder itu tidak ada, layanan gagal
   start — database tidak pernah dibuat di tempat lain. Memori layanan dibatasi `MemoryMax=512M`
   (alasannya di komentar berkas unit); di VPS ber-RAM besar nilainya boleh dinaikkan.
5. **Reverse proxy:** pasang [`deploy/Caddyfile`](deploy/Caddyfile) ke `/etc/caddy/Caddyfile`,
   sesuaikan domainnya, lalu `sudo systemctl reload caddy`. Berkas ini sudah divalidasi dengan
   Caddy resmi (v2.11.9). Cek hasilnya dengan `curl -s https://api.turnitin.untara.ac.id/api`:
   bila konfigurasi baru ditolak, `reload` gagal dan Caddy diam-diam tetap memakai yang lama
   (penyebabnya terlihat di `journalctl -u caddy`).
6. **Frontend:** di Cloudflare Pages, set environment variable Production
   `VITE_API_URL=https://api.turnitin.untara.ac.id/api`, lalu deploy ulang. `VITE_GOOGLE_CLIENT_ID`
   tetap.
7. **Admin pertama:** tanpa akun staf tidak ada yang bisa membuka dashboard admin.
   ```bash
   sudo -u lppm lppm-turnitin staff add email@untara.ac.id --name "Admin LPPM"
   ```

### Update biner

```bash
sudo install -Dm755 lppm-turnitin /usr/local/bin/lppm-turnitin.new
sudo mv /usr/local/bin/lppm-turnitin.new /usr/local/bin/lppm-turnitin
sudo systemctl restart lppm-turnitin
```

Migrasi database berjalan otomatis saat start. Setelah biner diganti, restart layanan
*sebelum* menjalankan perintah `staff` atau `setting`: perintah itu ikut menjalankan migrasi,
dan migrasi versi baru tidak boleh dikerjakan selama layanan versi lama masih berjalan.

## Lokasi data

Database dan semua berkas ada dalam satu folder, `DATA_DIR` — di VPS `/home/lppm-turnitin`:

```text
/home/lppm-turnitin/
├── lppm_turnitin.db            # database SQLite: tiket, profil, staf, pengaturan
├── lppm_turnitin.db-wal        # berkas bantu SQLite: ada selagi server berjalan, dihapus
├── lppm_turnitin.db-shm        #   saat berhenti wajar — jangan dihapus sendiri
├── backup/                     # dibuat oleh perintah `backup`
└── files/
    ├── 01_Naskah_Masuk/2026-12/TRN-20261204-001_2104010012_Rina_ProposalSkripsi.docx
    ├── 02_Hasil_Turnitin/2026-12/HASIL_TRN-20261204-001_2104010012_Rina_Cek1_28%.pdf
    └── 03_Bukti_Pembayaran/2026-12/BUKTI_TRN-20261204-001_2104010012_Rina.png
```

- Nama berkas memuat ID tiket, NIM, nama mahasiswa, dan jenis dokumen. Unggahan perbaikan
  diberi `_FIX<n>`, naskah revisi `_REV<n>`.
- Subfolder bulan (`2026-12`) mengikuti waktu unggah dalam waktu Jakarta.
- Folder ini hanya terbaca user `lppm` dan root (mode `0700`), karena isinya naskah dan data
  mahasiswa.
- Di lokal foldernya `server/data/` dengan susunan yang sama (`DATA_DIR=./data` dari
  `.env.example`).
- Cadangkan database lewat perintah `backup`, bukan dengan menyalin `lppm_turnitin.db`
  sendirian: selagi server berjalan, data yang baru ditulis bisa masih berada di `-wal`.

Folder data ditetapkan di dua tempat yang harus sama: `DATA_DIR` di `/etc/lppm-turnitin/env`,
serta `BindPaths=` dan `WorkingDirectory=` di
[`deploy/lppm-turnitin.service`](deploy/lppm-turnitin.service). Foldernya dibuat saat pemasangan
(langkah 2), bukan otomatis.

## Operasional

- **Log:** `journalctl -u lppm-turnitin -f`. Log tidak memuat token, isi permintaan, atau email
  dan nama mahasiswa. Error internal hanya dicatat di log; klien menerima pesan generik.
  Log akses Caddy: `journalctl -u caddy -f` (metode, URL, status, IP klien, dan header
  permintaan — tanpa body, tempat token dan unggahan berada).
- **Backup:** database dan berkas harus dicadangkan bersama (tabel `files` merujuk berkas di
  `files/`).
  ```bash
  sudo -u lppm lppm-turnitin backup --out /home/lppm-turnitin/backup/lppm_turnitin-$(date +%F).db
  sudo tar -C /home/lppm-turnitin -czf /home/lppm-turnitin/backup/lppm_turnitin-$(date +%F)-files.tgz files
  ```
  `backup` memakai `VACUUM INTO`, jadi aman dijalankan saat server sedang melayani dan boleh
  dijadwalkan lewat cron — keduanya sebagai root, mis. di crontab root (`sudo crontab -e`;
  jalur biner ditulis penuh karena `PATH` cron tidak memuat `/usr/local/bin`):
  ```cron
  15 3 * * * sudo -u lppm /usr/local/bin/lppm-turnitin backup --out /home/lppm-turnitin/backup/lppm_turnitin-$(date +\%F).db && tar -C /home/lppm-turnitin -czf /home/lppm-turnitin/backup/lppm_turnitin-$(date +\%F)-files.tgz files
  ```
  Berkas tujuan tidak boleh sudah ada. Salin folder `backup/` ke tempat lain (rsync/restic) —
  layanan systemd hanya bisa menulis di dalam foldernya sendiri.
- **Restore:** hentikan layanan, ganti `lppm_turnitin.db` (hapus juga `lppm_turnitin.db-wal` dan
  `lppm_turnitin.db-shm` bila ada), ekstrak `files/`, lalu jalankan lagi.
- **Data uji:** hapus `lppm_turnitin.db` beserta `lppm_turnitin.db-wal`/`lppm_turnitin.db-shm`
  dan folder `files/` saat server berhenti; database kosong dibuat lagi saat start.

## Pengembangan

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features        # tes unit + tes integrasi (server uji dan biner sungguhan)
```

Tes integrasi tidak memerlukan jaringan: login Google digantikan verifier palsu dan email
dicatat di memori. Set `TEST_LOG=debug` untuk melihat log server uji saat mendiagnosis kegagalan.
`cargo test` polos hanya menjalankan tes unit — tes integrasi hanya dibangun dengan fitur
`test-util`, supaya tidak pernah menyentuh `/etc/lppm-turnitin/env` milik mesin ini.

```text
server/
├── src/
│   ├── main.rs, cli.rs, app.rs     # entrypoint, perintah, penyusunan aplikasi
│   ├── http.rs                     # POST /api, GET /api, CORS, envelope respons
│   ├── auth.rs                     # verifikasi ID token Google (JWKS)
│   ├── actions/                    # satu modul per kelompok aksi
│   ├── models.rs, settings.rs      # tiket, profil, staf, pengaturan
│   ├── db.rs, files.rs, mail.rs    # SQLite, berkas di disk, SMTP
│   └── error.rs, time.rs, util.rs, config.rs, test_util.rs
├── migrations/                     # skema SQLite (ter-embed di biner)
├── tests/api.rs                    # tes integrasi lewat HTTP
├── tests/cli.rs                    # tes CLI: biner sungguhan, sumber konfigurasi
├── API.md                          # kontrak API, perilaku, keputusan desain
└── deploy/                         # unit systemd dan Caddyfile
```
