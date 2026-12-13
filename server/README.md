# API — Portal Cek Turnitin LPPM

**Coba sekarang** (butuh Client ID Google; kompilasi pertama ± 35 detik pada prosesor 12 inti):

```bash
cd server && cp .env.example .env   # lalu isi GOOGLE_CLIENT_ID di server/.env
cargo run -- serve                  # siap setelah terminal mencetak: server HTTP siap
curl http://127.0.0.1:8080/api      # jawaban yang benar: {"ok":true,...}
```

`lppm-turnitin` adalah satu biner Rust: API HTTP, SQLite, dan berkas di disk, di VPS di belakang Caddy. Aplikasi web memanggil `POST /api` dengan `{action, idToken, payload}`; masuk (*login*) memakai Akun Google. Biner yang sama menjalankan perintah admin `staff`, `setting`, dan `backup`.

Butuh Rust 1.94 atau yang lebih baru (pasang lewat `rustup`; periksa dengan `cargo --version`). Di VPS tambahan: Caddy atau nginx sebagai *reverse proxy*, serta akses root — atau Podman untuk menjalankan image container dari GHCR (Opsi C di bawah), tanpa Rust di VPS.

**Pilih tujuan Anda:**

1. Mencoba di komputer sendiri: [Menjalankan di lokal](#menjalankan-di-lokal)
2. Akan naik ke VPS: [Membangun biner untuk VPS](#membangun-biner-untuk-vps), lalu [Menyebarkan ke VPS](#menyebarkan-ke-vps)
3. Mengelola admin dan pengaturan: [Perintah](#perintah)
4. Mengelola data yang sudah berjalan: [Operasional](#operasional) dan [Jika terjadi kesalahan](#jika-terjadi-kesalahan)
5. Ikut mengembangkan: [Pengembangan](#pengembangan). Kontrak API lengkap: [API.md](API.md)

## Menjalankan di lokal

1. Salin konfigurasi. Dari folder akar:
   ```bash
   cd server && cp .env.example .env
   ```
2. Isi `GOOGLE_CLIENT_ID` di `server/.env`. Tanpa nilai itu, `serve` menolak jalan dengan pesan `GOOGLE_CLIENT_ID wajib diisi untuk perintah serve`. `DATA_DIR` sudah terisi `./data` oleh `.env.example`.
3. Jalankan API:
   ```bash
   cargo run -- serve
   ```
   Untuk versi yang lebih cepat, ganti perintahnya dengan `cargo run --release -- serve`.
4. Di terminal lain, periksa:
   ```bash
   curl -s http://127.0.0.1:8080/api
   curl -s -X POST http://127.0.0.1:8080/api \
     -H 'Content-Type: text/plain;charset=utf-8' \
     -d '{"action":"getBootstrap","payload":{}}'
   ```

Berhasil bila: perintah `curl` pertama menjawab `{"ok":true,...}`, dan perintah kedua memuat `"code":"UNAUTHORIZED"` karena dikirim tanpa token.

API mendengarkan di `BIND_ADDR` (nilai bawaan (*default*) `127.0.0.1:8080`). Konfigurasi dibaca dari `.env` di folder ini. Basis data, migrasi, dan pengaturan bawaan dibuat otomatis saat pertama kali dijalankan.

**Bersama aplikasi web.** Dari folder akar, jalankan `VITE_API_URL=http://localhost:8080/api npm run dev`. Isi juga `VITE_GOOGLE_CLIENT_ID` dengan nilai yang sama. Masuk dengan Akun Google di lokal hanya berhasil bila `http://localhost:5173` terdaftar di *Authorized JavaScript origins* dan `GOOGLE_CLIENT_ID` sama dengan `VITE_GOOGLE_CLIENT_ID`.

## Perintah

Biner yang sama berfungsi sebagai layanan dan alat admin. Tambahkan `--help` pada setiap perintah untuk keterangan rinci.

| Perintah | Kegunaan |
| --- | --- |
| `serve` | Menjalankan layanan HTTP; dipakai di produksi |
| `staff add EMAIL`, `staff list`, `staff deactivate EMAIL` | Menambah, melihat, dan menonaktifkan admin. `add` juga mengaktifkan kembali. `--name` mengatur nama yang tampil (nilai bawaan: alamat surel); `--role` mengisi label peran (nilai bawaan `Admin`). Label peran hanya catatan: semua staf aktif mempunyai akses yang sama |
| `setting list`, `setting set KUNCI NILAI` | Melihat dan mengubah pengaturan. Nilai daftar diisi *JSON array* (`["A","B"]`) atau teks yang dipisah koma |
| `backup --out BERKAS` | Menulis salinan basis data yang konsisten walau layanan sedang jalan (`VACUUM INTO`) |

**Di VPS** (lewat SSH): jalankan sebagai `lppm`, bukan root, dari folder mana pun. Boleh saat layanan sedang jalan.

```bash
sudo -u lppm lppm-turnitin staff add admin@untara.ac.id --name "Admin LPPM"
sudo -u lppm lppm-turnitin staff list
sudo -u lppm lppm-turnitin staff deactivate admin@untara.ac.id

sudo -u lppm lppm-turnitin setting list
sudo -u lppm lppm-turnitin setting set whatsappLppm 081234567890
sudo -u lppm lppm-turnitin setting set domainDiizinkan "untara.ac.id,student.untara.ac.id"
sudo -u lppm lppm-turnitin setting set maksCekPerTiket 3
sudo -u lppm lppm-turnitin setting set daftarProdi '["Teknologi Informasi","Manajemen"]'

sudo -u lppm lppm-turnitin backup --out /home/lppm-turnitin/backup/lppm_turnitin-2026-12-05.db
```

**Di lokal** (folder `server/`): bentuknya sama melalui `cargo run -- staff add …`, `cargo run -- setting list`, dan seterusnya.

Perubahan staf dan pengaturan langsung berlaku, tanpa memulai ulang layanan. Kunci dan nilainya: [API.md, bagian 7](API.md#7-pengaturan).

Nilai yang tidak akan berlaku atau tidak masuk akal ditolak sebelum disimpan:

- angka yang tidak terbaca atau `0`;
- skor di luar 1–100;
- jumlah tiket atau cek yang bukan bilangan bulat 1 atau lebih;
- nomor WhatsApp tidak sah (`08` diikuti 7–13 digit, boleh ditulis dengan awalan `+62`);
- surel (*email*) staf yang bukan alamat surel yang sah.

## Konfigurasi

### Dari mana konfigurasi dibaca

Nilai dari sumber yang lebih dulu menang:

1. Variabel lingkungan proses (misalnya dari systemd: `DATA_DIR=/x lppm-turnitin …`).
2. `/etc/lppm-turnitin/env`, bila ada dan terbaca.
3. `.env` di folder kerja (lokal; folder induk tidak dicari).

Opsi `--env-file BERKAS` menggantikan sumber 2 dan 3. Dengan demikian di VPS perintah admin selalu memakai konfigurasi layanan.

Jalankan sebagai `lppm` karena dua hal: berkas `env` milik `root:lppm` dengan mode `0640`, dan keluaran perintah (misalnya cadangan) harus tetap milik pengguna layanan.

`DATA_DIR` tidak punya nilai bawaan. Bila nilainya tidak terbaca dari mana pun, termasuk bila `/etc/lppm-turnitin/env` ada tetapi tidak terbaca atau tidak memuatnya, perintah menolak jalan. Basis data di tempat lain (`./data`, atau `.env` di folder kerja) tidak dibuat atau disentuh.

### Variabel konfigurasi

Salin [`.env.example`](.env.example) untuk memulai. Satu `KUNCI=nilai` per baris; komentar di baris sendiri diawali `#` (bukan `;`). Nilai yang mengandung spasi, `$`, atau `#` dibungkus kutip satu; di dalam kutip dua, `$` ditolak. `KUNCI=` kosong berarti nilai tidak diisi. Format yang sama dibaca systemd (`EnvironmentFile`) dan biner.

| Variabel | Arti | Nilai untuk VPS |
| --- | --- | --- |
| `DATA_DIR` | Folder `lppm_turnitin.db` dan subfolder `files/`. Wajib | `/home/lppm-turnitin` |
| `GOOGLE_CLIENT_ID` | Client ID Google OAuth aplikasi web. Wajib untuk `serve`; harus sama persis dengan `VITE_GOOGLE_CLIENT_ID` | Sama dengan `VITE_GOOGLE_CLIENT_ID` |
| `PORTAL_URL` | Alamat aplikasi web, untuk tautan di dalam surel notifikasi | `https://turnitin.untara.ac.id` |
| `CORS_ORIGINS` | Asal aplikasi web yang boleh memanggil API, dipisah koma. Harus persis seperti yang terlihat peramban (*browser*): skema, domain, dan port bila ada, tanpa garis miring di akhir. Masukkan juga domain `*.pages.dev` bila portal diakses lewat sana | `https://turnitin.untara.ac.id,https://nama-proyek.pages.dev` |
| `BIND_ADDR` | Alamat yang didengangkan. Nilai bawaan hanya lokal, karena Caddy yang menghadap internet | `127.0.0.1:8080` |
| `SMTP_HOST` | Host SMTP untuk surel notifikasi. Kosongkan untuk mematikan surel | Akun SMTP kampus; kosongkan bila surel belum siap |
| `SMTP_PORT` | `465` berarti TLS implisit (SMTPS); port lain (misalnya `587`) memakai STARTTLS. Nilai bawaan `465` | `465` |
| `SMTP_USERNAME`, `SMTP_PASSWORD` | Akun untuk masuk ke SMTP | Akun SMTP kampus |
| `SMTP_FROM` | Alamat pengirim. Kosong berarti sama dengan `SMTP_USERNAME`. Boleh disertai nama; bungkus kutip satu karena ada spasi, misalnya `SMTP_FROM='LPPM UNTARA <lppm@untara.ac.id>'` | Disesuaikan |
| `RUST_LOG` | Tingkat catatan: `info` (nilai bawaan) atau `debug` saat mencari masalah. `debug` mencetak tiap pernyataan SQL tanpa nilai argumennya. `trace` sangat bertele-tele dan tidak diperlukan | `info` |

Di lokal berkas ini bernama `server/.env`. Di VPS berkas ini dipasang sebagai `/etc/lppm-turnitin/env` dengan pemilik `root:lppm` dan mode `0640`: dibaca oleh layanan dan juga oleh perintah admin, jadi `lppm` harus bisa membacanya.

Perubahan berkas `/etc/lppm-turnitin/env` baru berlaku setelah `sudo systemctl restart lppm-turnitin`.

## Membangun biner untuk VPS

**Opsi A, di VPS (paling sederhana):** pasang `rustup`, `git clone`, lalu jalankan `cargo build --release` di `server/`. Hasilnya `server/target/release/lppm-turnitin` (± 12 MB). Kompilasi memakai ± 1 GB di `target/`; folder itu boleh dihapus setelah selesai.

**Opsi B, statis (musl) di komputer lain, lalu disalin ke VPS:** biner tidak bergantung pada glibc di VPS.

```bash
rustup target add x86_64-unknown-linux-musl
# Debian/Ubuntu: apt install musl-tools
# Fedora: dnf install musl-gcc musl-libc-static
cargo build --release --target x86_64-unknown-linux-musl
# hasil: target/x86_64-unknown-linux-musl/release/lppm-turnitin
```

Untuk arsitektur lain (misalnya `aarch64-unknown-linux-musl`), ganti targetnya.

**Opsi C, container dari GHCR (yang dipakai produksi):** [`Containerfile`](Containerfile) adalah build multi-stage (Rust → runtime ramping berisi biner saja). GitHub Actions ([`.github/workflows/container.yml`](../.github/workflows/container.yml)) membangunnya pada setiap push yang menyentuh `server/**` ke `main` dan menerbitkan `ghcr.io/alditpra/untara-turnitin-rust:latest` (publik) plus tag `sha-<commit penuh>`. Di VPS tidak ada kompilasi — cukup tarik dan jalankan image-nya:

```bash
podman pull ghcr.io/alditpra/untara-turnitin-rust:latest
podman run -d --name lppm-turnitin \
  --env-file /etc/lppm-turnitin/env \
  -e BIND_ADDR=0.0.0.0:8080 \
  -v /home/lppm-turnitin:/home/lppm-turnitin \
  -p 127.0.0.1:8080:8080 \
  ghcr.io/alditpra/untara-turnitin-rust:latest
```

Catatan container: volume dipasang persis di jalur `DATA_DIR` agar berkas `env` yang sama dapat dipakai; `BIND_ADDR` di dalam container harus `0.0.0.0:8080` karena port-forward rootless menuju IP container, sedangkan publish di host tetap hanya `127.0.0.1:8080`. Perintah admin dijalankan dengan `podman exec lppm-turnitin lppm-turnitin …`; systemd dengan `podman-auto-update` (timer) dapat menarik image `latest` baru secara berkala. Cara systemd + Caddy di bawah tetap valid sebagai alternatif.

## Menyebarkan ke VPS

Sebelum mulai, ganti `api.turnitin.untara.ac.id` dan `turnitin.untara.ac.id` dengan domain Anda, lalu arahkan subdomain `api` ke IP VPS. Bila domain di-proxy Cloudflare (awan oranye), pakai mode SSL/TLS **Full (strict)**.

Penyebaran (*deploy*) terdiri atas lima langkah. Langkah 2 sampai 5 bergantung pada langkah sebelumnya. Perintah dijalankan di VPS, dari folder yang berisi biner `lppm-turnitin` dan folder `deploy/`.

1. **Pengguna, folder data, dan biner.** Layanan berjalan tanpa hak istimewa, dan semua data terkumpul di satu folder:
   ```bash
   sudo useradd --system --home-dir /home/lppm-turnitin --shell /usr/sbin/nologin lppm
   sudo install -d -o lppm -g lppm -m 0700 /home/lppm-turnitin
   sudo install -Dm755 lppm-turnitin /usr/local/bin/lppm-turnitin
   ```
2. **Konfigurasi.** Salin [`.env.example`](.env.example) menjadi berkas `env`, isi nilainya menurut tabel [Variabel konfigurasi](#variabel-konfigurasi), lalu pasang sebagai `/etc/lppm-turnitin/env`:
   ```bash
   sudo install -D -o root -g lppm -m 0640 env /etc/lppm-turnitin/env
   ```
3. **Layanan systemd.** Pasang unit [`deploy/lppm-turnitin.service`](deploy/lppm-turnitin.service):
   ```bash
   sudo install -Dm644 deploy/lppm-turnitin.service /etc/systemd/system/
   sudo systemctl daemon-reload && sudo systemctl enable --now lppm-turnitin
   curl -s http://127.0.0.1:8080/api        # harus {"ok":true,...}
   ```
   Layanan hanya menulis di `/home/lppm-turnitin`. Bila folder itu tidak ada, layanan gagal mulai dan basis data tidak dibuat di tempat lain. `MemoryMax=512M` membatasi memori (alasannya di komentar unit); nilai itu boleh dinaikkan di VPS ber-RAM besar.
4. **Proksi Caddy.** Sesuaikan domain di [`deploy/Caddyfile`](deploy/Caddyfile), lalu pasang dan muat ulang:
   ```bash
   sudo install -Dm644 deploy/Caddyfile /etc/caddy/Caddyfile
   sudo systemctl reload caddy
   curl -s https://api.turnitin.untara.ac.id/api
   ```
   Berkas ini lolos `caddy validate` pada Caddy resmi v2.11.9 (2026-12-06). Bila konfigurasi baru ditolak, pemuatan ulang gagal dan Caddy tetap memakai konfigurasi lama; penyebabnya ada di `journalctl -u caddy`.
5. **Admin pertama.** Tanpa akun staf, dasbor (*dashboard*) admin tidak dapat dibuka:
   ```bash
   sudo -u lppm lppm-turnitin staff add email@untara.ac.id --name "Admin LPPM"
   ```

Berhasil bila: `curl` pada langkah 4 menjawab `{"ok":true,...}`, dan langkah 5 mencetak `Staf email@untara.ac.id aktif (peran: Admin).`

**Aplikasi web.** Di Cloudflare Pages, isi variabel Production `VITE_API_URL=https://api.turnitin.untara.ac.id/api`, lalu sebarkan ulang. `VITE_GOOGLE_CLIENT_ID` tetap. Panduan lengkapnya: [README akar, Tahap 3](../README.md#tahap-3-dari-3-aplikasi-web).

### Memperbarui biner

```bash
sudo install -Dm755 lppm-turnitin /usr/local/bin/lppm-turnitin.new
sudo mv /usr/local/bin/lppm-turnitin.new /usr/local/bin/lppm-turnitin
sudo systemctl restart lppm-turnitin
```

Migrasi basis data berjalan otomatis saat mulai. Mulai ulang layanan **sebelum** menjalankan `staff` atau `setting`: perintah itu ikut menjalankan migrasi, dan migrasi versi baru tidak boleh berjalan selama layanan versi lama masih aktif.

## Lokasi data

Semua data ada di satu folder `DATA_DIR`: di VPS `/home/lppm-turnitin`, di lokal `server/data/` (`DATA_DIR=./data`). Susunannya sama:

```text
/home/lppm-turnitin/
├── lppm_turnitin.db            # SQLite: tiket, profil, staf, pengaturan
├── lppm_turnitin.db-wal        # berkas bantu SQLite: ada selagi layanan jalan,
├── lppm_turnitin.db-shm        #   hilang saat berhenti wajar. Jangan hapus sendiri
├── backup/                     # hasil perintah backup
└── files/
    ├── 01_Naskah_Masuk/2026-12/TRN-20261204-001_2104010012_Rina_ProposalSkripsi.docx
    ├── 02_Hasil_Turnitin/2026-12/HASIL_TRN-20261204-001_2104010012_Rina_Cek1_28%.pdf
    └── 03_Bukti_Pembayaran/2026-12/BUKTI_TRN-20261204-001_2104010012_Rina.png
```

- Nama berkas tersusun dari ID tiket, NIM, nama mahasiswa, dan jenis dokumen. Perbaikan ditandai `_FIX<n>`; revisi ditandai `_REV<n>`.
- Subfolder bulan mengikuti waktu unggah di zona Jakarta. Folder data `/home/lppm-turnitin` dibuat dengan mode `0700` saat pemasangan (langkah 1), sehingga hanya `lppm` dan root yang dapat membaca isinya: naskah dan data mahasiswa.
- `DATA_DIR` ditetapkan di dua tempat yang harus sama: `/etc/lppm-turnitin/env`, serta `BindPaths=` dan `WorkingDirectory=` di [`deploy/lppm-turnitin.service`](deploy/lppm-turnitin.service). Di VPS foldernya dibuat saat pemasangan, bukan otomatis.
- Cadangkan data lewat perintah `backup`, bukan dengan menyalin `lppm_turnitin.db` sendirian. Selagi layanan jalan, data baru bisa masih berada di `-wal`.

## Operasional

### Catatan layanan (*log*)

```bash
journalctl -u lppm-turnitin -f    # layanan API
journalctl -u caddy -f            # proksi
```

Catatan layanan API tidak memuat token, isi permintaan, serta surel dan nama mahasiswa. Galat internal hanya tercatat di sana; klien menerima pesan generik. Catatan akses Caddy memuat metode, URL, status, IP, dan header permintaan, tetapi tidak pernah *body*; header `Authorization` dan `Cookie` disensor otomatis.

### Mencadangkan (*backup*)

Basis data **dan** folder `files/` harus dicadangkan bersama, karena tabel `files` merujuk berkas di `files/`:

```bash
sudo -u lppm lppm-turnitin backup --out /home/lppm-turnitin/backup/lppm_turnitin-$(date +%F).db
sudo tar -C /home/lppm-turnitin -czf /home/lppm-turnitin/backup/lppm_turnitin-$(date +%F)-files.tgz files
```

`backup` memakai `VACUUM INTO`, jadi aman saat layanan melayani dan boleh dijadwalkan lewat cron root (`sudo crontab -e`). Tulis jalur biner penuh karena `PATH` cron tidak memuat `/usr/local/bin`:

```cron
15 3 * * * sudo -u lppm /usr/local/bin/lppm-turnitin backup --out /home/lppm-turnitin/backup/lppm_turnitin-$(date +\%F).db && tar -C /home/lppm-turnitin -czf /home/lppm-turnitin/backup/lppm_turnitin-$(date +\%F)-files.tgz files
```

Berkas tujuan tidak boleh sudah ada. Salin folder `backup/` ke tempat lain (rsync atau restic), karena systemd hanya memperbolehkan layanan menulis di foldernya sendiri.

### Memulihkan

1. Hentikan layanan: `sudo systemctl stop lppm-turnitin`
2. Ganti `lppm_turnitin.db` dengan berkas cadangan. Hapus `lppm_turnitin.db-wal` dan `lppm_turnitin.db-shm` bila ada.
3. Ekstrak arsip `files/` ke `/home/lppm-turnitin`.
4. Pastikan seluruh berkas dimiliki `lppm`: `sudo chown -R lppm:lppm /home/lppm-turnitin`
5. Jalankan lagi: `sudo systemctl start lppm-turnitin`

### Menghapus data uji

Tindakan ini menghapus seluruh data tiket secara permanen:

```bash
sudo systemctl stop lppm-turnitin
sudo rm -f /home/lppm-turnitin/lppm_turnitin.db /home/lppm-turnitin/lppm_turnitin.db-wal /home/lppm-turnitin/lppm_turnitin.db-shm
sudo rm -rf /home/lppm-turnitin/files
sudo systemctl start lppm-turnitin
```

Basis data kosong dibuat saat layanan mulai.

## Jika terjadi kesalahan

**Pesan yang menghentikan layanan atau perintah:**

| Pesan | Penyebab | Perbaikan |
| --- | --- | --- |
| `GOOGLE_CLIENT_ID wajib diisi untuk perintah serve` | `serve` dijalankan tanpa Client ID | Isi `GOOGLE_CLIENT_ID` |
| `DATA_DIR belum diisi` | `DATA_DIR` tidak terbaca dari variabel lingkungan proses, berkas layanan, maupun `.env` folder kerja | Lokal: jalankan dari folder `server/`, atau tambahkan `--env-file BERKAS`. VPS: jalankan sebagai `sudo -u lppm lppm-turnitin …` |
| `tidak terbaca oleh user ini` atau `DATA_DIR tidak terbaca dari berkas itu` | `/etc/lppm-turnitin/env` ada, tetapi tidak dapat dibaca pengguna saat ini atau tidak memuat `DATA_DIR` | Jalankan sebagai `lppm`, lalu periksa isi berkas itu |
| `tidak bisa mendengarkan di …` | Alamat di `BIND_ADDR` sudah dipakai proses lain | Hentikan proses itu, atau ubah `BIND_ADDR` beserta tujuan `reverse_proxy` di Caddyfile |
| `berkas backup sudah ada: …` | Berkas tujuan `backup` sudah ada | Pakai nama berkas lain |

**Peringatan; layanan tetap berjalan:**

| Pesan | Arti | Tindakan |
| --- | --- | --- |
| `JWKS Google belum terjangkau; dicoba lagi saat permintaan pertama` | Google tidak dapat dihubungi saat layanan mulai. Kunci diambil lagi saat permintaan pertama | Periksa koneksi VPS ke internet |
| `SMTP_HOST kosong: email notifikasi tidak akan dikirim` | Surel notifikasi mati | Isi `SMTP_*` bila surel diperlukan |
| `ada baris yang bukan KUNCI=nilai yang sah` | Ada baris yang salah format di berkas konfigurasi | Perbaiki baris itu (panduan format di `.env.example`). Dengan `--env-file`, kesalahan ini menghentikan perintah |

**Perintah admin menolak:**

| Pesan | Penyebab | Perbaikan |
| --- | --- | --- |
| `bukan alamat email yang sah: "…"` | `staff add` atau `staff deactivate` menerima teks yang bukan alamat surel | Periksa ejaan surel |
| `tidak ada staf dengan email …` | `staff deactivate` pada surel yang tidak terdaftar | Lihat daftar lewat `staff list` |
| `harus berupa angka`, `harus antara 1 dan 100`, atau `bukan nomor WhatsApp Indonesia yang sah` | Nilai `setting set` tidak akan berlaku | Periksa rentangnya di [API.md, bagian 7](API.md#7-pengaturan) |

## Pengembangan

Jalankan dari folder `server/`:

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features        # unit + integrasi (server uji dan biner sungguhan)
```

Status pada 2026-12-13: `fmt` bersih, `clippy` bersih, tes lolos semuanya (95 unit, 58 integrasi API, 17 CLI), dan `cargo doc --no-deps` berhasil.

- `cargo test` tanpa fitur hanya menjalankan tes unit. Tes integrasi hanya dibangun dengan fitur `test-util`, agar tidak menyentuh `/etc/lppm-turnitin/env` di mesin ini.
- Tes integrasi berjalan tanpa jaringan: masuk Google diganti pemverifikasi palsu, dan surel direkam di memori. Isi `TEST_LOG=debug` untuk melihat catatan API uji.

```text
server/
├── src/
│   ├── main.rs, cli.rs, app.rs     # titik masuk, perintah, penyusunan aplikasi
│   ├── http.rs                     # POST /api, GET /api, CORS, amplop respons
│   ├── auth.rs                     # verifikasi ID token Google (JWKS)
│   ├── actions/                    # satu modul per kelompok aksi
│   ├── models.rs, settings.rs      # tiket, profil, staf, pengaturan
│   ├── db.rs, files.rs, mail.rs    # SQLite, berkas disk, SMTP
│   └── error.rs, time.rs, util.rs, config.rs, test_util.rs
├── migrations/                     # skema SQLite (tertanam di biner)
├── tests/api.rs                    # tes integrasi lewat HTTP
├── tests/cli.rs                    # tes CLI: biner sungguhan, sumber konfigurasi
├── API.md                          # kontrak API, perilaku, keputusan desain
├── Containerfile                   # image container (build di GitHub Actions -> GHCR)
└── deploy/                         # unit systemd dan Caddyfile (alternatif non-container)
```
