# API — Portal Cek Turnitin LPPM

**Coba sekarang (terminal 1):**

```bash
cd server && cp .env.example .env   # isi GOOGLE_CLIENT_ID di server/.env
cargo run -- serve                  # siap setelah tercetak: server HTTP siap
```

**Coba sekarang (terminal 2):** `curl http://127.0.0.1:8080/api` → jawaban benar `{"ok":true,...}`

`lppm-turnitin` adalah satu biner Rust: API HTTP, SQLite, dan berkas di disk. Aplikasi web memanggil `POST /api` dengan `{action, idToken, payload}`; masuk memakai Akun Google. Biner yang sama menjalankan perintah admin `staff`, `setting`, `backup`.

Pilih jalurmu:

1. **Lokal:** Bagian 1 (± 2 menit + compile pertama)
2. **Produksi, container (dipakai sekarang):** Bagian 4A — push kode, GitHub Actions build, VPS pull
3. **Produksi, systemd + Caddy:** Bagian 4B — cara alternatif dengan domain sendiri

Kontrak lengkap: [API.md](API.md)

## 1 — Jalankan di lokal

Estimasi: ± 2 menit, plus compile pertama ± 35 detik pada 12 core (lebih lama di mesin lambat). Butuh Rust 1.94+: `cargo --version`.

1. Salin konfigurasi: `cd server && cp .env.example .env`
2. Isi `GOOGLE_CLIENT_ID` di `server/.env` — tanpa nilai ini `serve` menolak jalan
3. Jalankan: `cargo run -- serve` (versi cepat: `cargo run --release -- serve`)
4. Terminal lain: `curl -s http://127.0.0.1:8080/api`
5. Uji tanpa token: `curl -s -X POST http://127.0.0.1:8080/api -H 'Content-Type: text/plain;charset=utf-8' -d '{"action":"getBootstrap","payload":{}}'`

Berhasil bila: langkah 4 menjawab `{"ok":true,...}` dan langkah 5 memuat `"code":"UNAUTHORIZED"`.

Bersama aplikasi web (dari folder akar):

```bash
VITE_API_URL=http://localhost:8080/api VITE_GOOGLE_CLIENT_ID=CLIENT_ID_SAMA npm run dev
```

Masuk Google di lokal hanya berhasil bila `http://localhost:5173` terdaftar di *Authorized JavaScript origins*.

Basis data, migrasi, dan pengaturan bawaan dibuat otomatis saat pertama jalan. API mendengarkan di `BIND_ADDR` (bawaan `127.0.0.1:8080`), konfigurasi dibaca dari `server/.env`.

## 2 — Perintah admin

Jalankan satu perintah per langkah. Perubahan langsung berlaku tanpa restart.

**Di VPS produksi (container):**

1. `podman exec lppm-turnitin lppm-turnitin staff add email@untara.ac.id --name "Admin LPPM"`
2. `podman exec lppm-turnitin lppm-turnitin staff list`
3. `podman exec lppm-turnitin lppm-turnitin setting list`
4. `podman exec lppm-turnitin lppm-turnitin backup --out /home/lppm-turnitin/backup/lppm_turnitin-$(date +%F).db`

**Di VPS systemd:** bentuknya `sudo -u lppm lppm-turnitin staff add …` (sebagai `lppm`, dari folder mana pun, boleh saat layanan jalan).

**Di lokal (folder `server/`):** `cargo run -- staff add …`, `cargo run -- setting list`.

| Perintah | Fungsi |
|---|---|
| `staff add EMAIL` | Tambah/aktifkan admin. `--name` nama tampil (bawaan: surel); `--role` label peran (bawaan `Admin`) — semua staf aktif setara |
| `staff list` / `staff deactivate EMAIL` | Lihat / nonaktifkan admin |
| `setting list` / `setting set KUNCI NILAI` | Lihat / ubah pengaturan. Nilai daftar: JSON array atau teks koma |
| `backup --out BERKAS` | Salinan DB konsisten saat layanan jalan (`VACUUM INTO`) |

Ditolak sebelum disimpan: angka tidak terbaca/`0`, skor di luar 1–100, kuota bukan bilangan bulat ≥1, WhatsApp bukan format `08…`/`+62…`, surel staf tidak sah. Kunci & nilai setting: [API.md §7](API.md#7-pengaturan). Tambahkan `--help` pada tiap perintah.

## 3 — Konfigurasi

Sumber nilai, urutan menangnya:

1. Variabel lingkungan proses (mis. systemd `EnvironmentFile`)
2. `/etc/lppm-turnitin/env` bila ada & terbaca (VPS)
3. `.env` di folder kerja (lokal; folder induk tidak dicari)

`--env-file BERKAS` menggantikan sumber 2–3. Di VPS perintah admin selalu memakai konfigurasi layanan.

Salin [`.env.example`](.env.example) untuk memulai. Satu `KUNCI=nilai` per baris; nilai berspasi/`$`/`#` dibungkus kutip satu (kutip dua menolak `$`); `KUNCI=` kosong = tidak diisi.

| Variabel | Arti | Nilai VPS |
|---|---|---|
| `DATA_DIR` | Folder DB `lppm_turnitin.db` + `files/`. **Wajib, tanpa bawaan** | `/home/lppm-turnitin` |
| `GOOGLE_CLIENT_ID` | Client ID Google OAuth web. Wajib untuk `serve` | Sama persis dengan `VITE_GOOGLE_CLIENT_ID` |
| `PORTAL_URL` | URL web, untuk tautan email | `https://turnitin.untara.ac.id` |
| `CORS_ORIGINS` | Origin web pemanggil API, pisah koma, persis seperti terlihat browser, tanpa `/` akhir. Tambahkan `*.pages.dev` bila dipakai | `https://turnitin.untara.ac.id,https://nama.pages.dev` |
| `BIND_ADDR` | Alamat dengar | `127.0.0.1:8080` (container: `0.0.0.0:8080`, publish host tetap loopback) |
| `SMTP_HOST` | Host email; kosong = email mati, portal tetap jalan | Akun SMTP kampus / kosongkan |
| `SMTP_PORT` | `465` = TLS implisit; lain (mis. `587`) = STARTTLS | `465` |
| `SMTP_USERNAME`, `SMTP_PASSWORD` | Kredensial SMTP | Akun SMTP kampus |
| `SMTP_FROM` | Pengirim; kosong = `SMTP_USERNAME`. Boleh `Nama <surel>` (kutip satu) | Disesuaikan |
| `RUST_LOG` | `info` (bawaan) / `debug` = cetak SQL, untuk cari masalah | `info` |

Di VPS berkas dipasang `/etc/lppm-turnitin/env`, pemilik `root:lppm`, mode `0640` — terbaca user layanan dan perintah admin. Perubahan berlaku setelah restart layanan. `DATA_DIR` harus sama di berkas env, `WorkingDirectory=`, dan `BindPaths=` unit systemd (atau jalur mount volume container).

## 4A — Produksi: container GHCR (dipakai sekarang)

Alur: push kode → GitHub Actions build (± 2–5 menit) → VPS `podman pull` → restart. Tanpa compile di VPS, tanpa domain `api` (jalur Worker + tunnel, lihat diagram di `debian2c4g/README.md`).

1. Push perubahan menyentuh `server/**` ke `main`
2. Pantau workflow `Container` di tab Actions sampai hijau — image terbit sebagai `ghcr.io/alditpra/untara-turnitin-rust:latest` dan `sha-<commit>`
3. Di VPS: `podman pull ghcr.io/alditpra/untara-turnitin-rust:latest`
4. Restart: `systemctl --user restart lppm-turnitin.service` (Quadlet) — atau biarkan timer `podman-auto-update` (harian) yang menarik & restart otomatis (`AutoUpdate=registry` pada unit container)
5. Verifikasi: `curl -s http://127.0.0.1:8080/api` → `"ok":true`

Build-nya multi-stage di [`Containerfile`](Containerfile): tahap Rust membangun biner, tahap akhir `debian:trixie-slim` hanya berisi biner + symlink `/usr/local/bin/lppm-turnitin`. Uji image baru selalu di port tes sebelum mengalihkan Quadlet produksi.

Tanpa Actions (manual):

```bash
podman build -t localhost/lppm-turnitin:latest server/
```

## 4B — Produksi alternatif: biner + systemd + Caddy

Dipakai bila domain API sendiri tersedia. Estimasi pertama kali ± 20 menit.

0. **DNS:** arahkan subdomain `api` ke IP VPS. Bila domain di-proxy Cloudflare, SSL/TLS = **Full (strict)**. Ganti `api.turnitin.untara.ac.id`/`turnitin.untara.ac.id` dengan domainmu di semua berkas deploy.
1. **User + biner:** `sudo useradd --system --home-dir /home/lppm-turnitin --shell /usr/sbin/nologin lppm`
2. `sudo install -d -o lppm -g lppm -m 0700 /home/lppm-turnitin`
3. `sudo install -Dm755 lppm-turnitin /usr/local/bin/lppm-turnitin`
4. **Env:** isi dari `.env.example` per tabel §3, lalu `sudo install -D -o root -g lppm -m 0640 env /etc/lppm-turnitin/env`
5. **Service:** pasang [`deploy/lppm-turnitin.service`](deploy/lppm-turnitin.service), lalu `sudo systemctl daemon-reload && sudo systemctl enable --now lppm-turnitin`
6. **Caddy:** sesuaikan [`deploy/Caddyfile`](deploy/Caddyfile), pasang ke `/etc/caddy/Caddyfile`, `sudo systemctl reload caddy` (lolos `caddy validate` v2.11.9 per 6 Des 2026)
7. **Cek:** `curl -s http://127.0.0.1:8080/api` lokal, lalu `curl -s https://<domain-api>/api` → `{"ok":true,...}`
8. **Admin pertama:** `sudo -u lppm lppm-turnitin staff add email@untara.ac.id --name "Admin LPPM"` → tercetak `Staf … aktif (peran: Admin).`

Build biner bila tidak memakai GHCR:

1. Di VPS: pasang `rustup`, `git clone`, `cargo build --release` di `server/` → `±12 MB`, `target/` ±1 GB (boleh dihapus sesudahnya)
2. Atau statis di mesin lain: `rustup target add x86_64-unknown-linux-musl` (+ `musl-tools`/`musl-gcc`), `cargo build --release --target x86_64-unknown-linux-musl`

Update biner systemd: pasang ke `/usr/local/bin/lppm-turnitin.new`, `mv` menimpa, `sudo systemctl restart lppm-turnitin`. Migrasi DB otomatis saat mulai — restart layanan **sebelum** menjalankan `staff`/`setting` versi baru.

Frontend sesudah API naik: di Cloudflare Pages isi Production `VITE_API_URL=https://<domain-api>/api`, `VITE_GOOGLE_CLIENT_ID` tetap, deploy ulang. Panduan: [README akar, Tahap 3 di Bagian 4](../README.md).

## 5 — Data & operasional

Semua data di satu folder `DATA_DIR`:

```text
/home/lppm-turnitin/
├── lppm_turnitin.db          # SQLite: tiket, profil, staf, pengaturan
├── lppm_turnitin.db-wal/.db-shm   # ada selagi jalan; jangan hapus manual
├── backup/                   # hasil perintah backup
└── files/
    ├── 01_Naskah_Masuk/2026-12/TRN-…_312…_Nama.docx
    ├── 02_Hasil_Turnitin/2026-12/HASIL_TRN-…_28%.pdf
    └── 03_Bukti_Pembayaran/2026-12/…png   # nama folder internal lama; isinya surat lampiran
```

1. Folder data mode `0700` milik user layanan — hanya user layanan & root yang bisa membaca
2. Cadangkan **DB dan `files/` bersamaan** (tabel merujuk berkas): backup perintah §2, lalu `tar` folder `files/`. Jangan menyalin `.db` sendirian selagi `-wal` aktif
3. Jadwalkan lewat cron root bila perlu — tulis path biner penuh (`/usr/local/bin/…` atau `podman exec …`), `PATH` cron tidak memuat `/usr/local/bin`. Salin `backup/` ke luar server (rsync/restic)
4. Log: `journalctl -u lppm-turnitin -f` (API) / `journalctl -u caddy -f` (proksi, bila ada) / `podman logs -f lppm-turnitin` (container). Log tidak memuat token, body, surel, nama mahasiswa
5. Kosongkan data uji: stop layanan → hapus `.db` (+`-wal`/`-shm`) dan `files/` → start lagi; DB kosong dibuat otomatis

Memulihkan: stop layanan → ganti `.db` dari cadangan (hapus `-wal`/`-shm` lama) → ekstrak arsip `files/` → pastikan pemilik `lppm` (systemd) / user container → start lagi.

## 6 — Error: penyebab → perbaikan

| Pesan | Penyebab | Perbaikan |
|---|---|---|
| `GOOGLE_CLIENT_ID wajib diisi untuk perintah serve` | `serve` tanpa Client ID | Isi `GOOGLE_CLIENT_ID` (§3) |
| `DATA_DIR belum diisi` | `DATA_DIR` tidak terbaca dari env proses, berkas layanan, `.env` | Lokal: jalan dari `server/` / `--env-file`. VPS container: `podman exec …`; systemd: `sudo -u lppm …` |
| `tidak terbaca oleh user ini` | `/etc/lppm-turnitin/env` tidak terbaca user saat ini | Jalankan sebagai user layanan; periksa mode `0640 root:lppm` |
| `tidak bisa mendengarkan di …` | `BIND_ADDR` sudah dipakai proses lain | Stop proses itu, atau ubah `BIND_ADDR` + tujuan proksi/publish port |
| `berkas backup sudah ada` | Berkas tujuan backup sudah ada | Pakai nama berkas lain |

Peringatan yang tidak menghentikan layanan:

1. `JWKS Google belum terjangkau` → periksa internet VPS; kunci diambil ulang saat request pertama
2. `SMTP_HOST kosong` → email mati; isi `SMTP_*` bila perlu
3. `baris bukan KUNCI=nilai sah` → perbaiki baris di berkas env (format di `.env.example`); dengan `--env-file` kesalahan ini menghentikan perintah

Admin menolak bila: surel tidak sah, staf tidak ditemukan (`staff list` dulu), angka/skor/WhatsApp tidak valid — lihat batas di §2.

## 7 — Pengembangan

Jalankan dari `server/`, masing-masing ± 1 menit:

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features        # 95 unit + 58 API + 17 CLI lolos per 13 Des 2026
cargo doc --no-deps
```

1. `cargo test` tanpa fitur hanya menjalankan unit — tes integrasi butuh fitur `test-util` agar tidak menyentuh env sungguhan
2. Tes integrasi berjalan offline: verifier Google palsu, mailer perekam di memori; `TEST_LOG=debug` untuk log uji

```text
server/
├── src/main.rs, cli.rs, app.rs        # titik masuk & penyusunan aplikasi
├── src/http.rs                        # POST /api, GET /api, CORS
├── src/auth.rs                        # verifikasi token Google (JWKS)
├── src/actions/                       # satu modul per kelompok aksi
├── src/{models,settings,db,files,mail,error,time,util,config}.rs
├── migrations/                        # skema SQLite, tertanam di biner
├── tests/{api,cli}.rs                 # tes integrasi (fitur test-util)
├── API.md                             # kontrak & keputusan desain
├── Containerfile                      # image container (Actions -> GHCR)
└── deploy/                            # unit systemd + Caddyfile (alternatif)
```

Next: jalankan Bagian 1 langkah 1–2 di terminal pertama.
