//! Tes CLI: menjalankan biner sungguhan (`lppm-turnitin`) untuk memeriksa dari mana environment
//! dibaca, bahwa database tidak pernah dibuat atau dipakai di tempat yang tak terduga, dan
//! bahwa perintah admin yang didokumentasikan (`staff`, `setting`, `backup`) bekerja.
//!
//! Memerlukan fitur `test-util`: hanya biner buatan itu yang menghormati `LPPM_ENV_FILE`, jadi
//! tes tidak pernah menyentuh `/etc/lppm-turnitin/env` yang sungguhan.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Biner yang ikut dibangun Cargo untuk tes integrasi.
const BIN: &str = env!("CARGO_BIN_EXE_lppm-turnitin");

/// Variabel yang dibaca biner. Dihapus dari proses anak supaya isi environment mesin
/// pengembang tidak memengaruhi hasil. Harus dihapus, bukan dikosongkan: nilai kosong tetap
/// "sudah ada", sehingga berkas environment tidak akan mengisinya.
const ENV_VARS: [&str; 11] = [
    "DATA_DIR",
    "GOOGLE_CLIENT_ID",
    "PORTAL_URL",
    "CORS_ORIGINS",
    "BIND_ADDR",
    "SMTP_HOST",
    "SMTP_PORT",
    "SMTP_USERNAME",
    "SMTP_PASSWORD",
    "SMTP_FROM",
    "RUST_LOG",
];

/// Nama variabel yang dipakai tes untuk mengarahkan berkas environment layanan (seolah
/// `/etc/lppm-turnitin/env`) ke folder sementara; hanya dihormati oleh biner yang dibangun
/// dengan fitur `test-util`.
const SYSTEM_ENV_OVERRIDE: &str = "LPPM_ENV_FILE";

/// Folder kerja kosong untuk satu tes; semua berkas yang dibuat biner jatuh di sini.
struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("folder sementara"),
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn write(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.path().join(name);
        std::fs::create_dir_all(path.parent().expect("path selalu punya folder induk"))
            .expect("membuat folder tes");
        std::fs::write(&path, contents).expect("menulis berkas tes");
        path
    }

    /// Lokasi berkas environment layanan (seolah `/etc/lppm-turnitin/env`) di dalam sandbox;
    /// belum tentu ada.
    fn system_env(&self) -> PathBuf {
        self.path().join("layanan").join("env")
    }

    /// Berkas environment layanan. Isi `DATA_DIR`-nya folder `layanan` di dalam sandbox.
    fn write_system_env(&self) {
        self.write(
            "layanan/env",
            &format!("DATA_DIR={}\n", self.path().join("layanan").display()),
        );
    }

    /// Menjalankan biner di folder sandbox tanpa `--env-file`, sehingga pencarian biasa
    /// menyala: berkas environment layanan (selalu diarahkan ke folder sandbox, ada atau
    /// tidak), lalu `.env` di folder kerja.
    fn run(&self, vars: &[(&str, &str)], args: &[&str]) -> Output {
        let mut command = command(self.path(), vars);
        command
            .env(SYSTEM_ENV_OVERRIDE, self.system_env())
            .args(args)
            .output()
            .expect("biner bisa dijalankan")
    }

    /// Menjalankan biner dengan `--env-file`: berkas itulah satu-satunya yang dibaca.
    fn run_with_env_file(&self, file: &Path, vars: &[(&str, &str)], args: &[&str]) -> Output {
        command(self.path(), vars)
            .arg("--env-file")
            .arg(file)
            .args(args)
            .output()
            .expect("biner bisa dijalankan")
    }
}

/// Perintah yang menjalankan biner di `dir`, tanpa variabel konfigurasi dari mesin ini,
/// ditambah `vars`.
fn command(dir: &Path, vars: &[(&str, &str)]) -> Command {
    let mut command = Command::new(BIN);
    command.current_dir(dir);
    for name in ENV_VARS {
        command.env_remove(name);
    }
    command.envs(vars.iter().copied());
    command
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Isi sebuah folder (nama dan ukuran berkasnya) untuk memeriksa tidak ada yang berubah.
fn listing(dir: &Path) -> Vec<(String, u64)> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .expect("membaca folder")
        .map(|entry| {
            let entry = entry.expect("entri folder");
            let size = entry.metadata().expect("metadata").len();
            (entry.file_name().to_string_lossy().into_owned(), size)
        })
        .collect();
    entries.sort();
    entries
}

/// Tanpa `DATA_DIR` yang diketahui, biner menolak jalan dan tidak membuat database apa pun —
/// meniru perintah admin di VPS yang dijalankan tanpa konfigurasi layanan.
#[test]
fn without_a_known_data_dir_nothing_is_created_silently() {
    let sandbox = Sandbox::new();

    let output = sandbox.run(&[], &["staff", "add", "admin@untara.ac.id"]);

    assert!(!output.status.success(), "harus gagal: {}", stdout(&output));
    assert!(stdout(&output).is_empty(), "tidak boleh mencetak sukses");
    let reported = stderr(&output);
    assert!(
        reported.contains("DATA_DIR"),
        "pesan harus menjelaskan penyebabnya: {reported}"
    );
    assert!(
        reported.contains("sudo -u lppm"),
        "harus menunjukkan caranya: {reported}"
    );
    assert!(
        !sandbox.path().join("data").exists(),
        "database tidak boleh dibuat di folder kerja"
    );
}

/// Database di folder `data` pada folder kerja tidak pernah dipakai tanpa `DATA_DIR`: bisa saja
/// itu database milik aplikasi lain, dan memigrasinya merusak data orang.
#[test]
fn a_database_in_the_working_directory_is_not_used_without_data_dir() {
    let sandbox = Sandbox::new();
    let file = sandbox.write("env", "DATA_DIR=./data\n");
    let first = sandbox.run_with_env_file(&file, &[], &["staff", "add", "admin@untara.ac.id"]);
    assert!(first.status.success(), "{}", stderr(&first));
    let before = listing(&sandbox.path().join("data"));

    // `DATA_DIR` tidak diketahui dari mana pun, padahal databasenya memang ada di `./data`.
    let output = sandbox.run(&[], &["staff", "list"]);

    assert!(!output.status.success(), "harus gagal: {}", stdout(&output));
    assert!(stdout(&output).is_empty(), "tidak boleh mencetak sukses");
    assert!(stderr(&output).contains("DATA_DIR"), "{}", stderr(&output));
    assert_eq!(
        listing(&sandbox.path().join("data")),
        before,
        "database tidak boleh disentuh"
    );
}

/// Alur di VPS: perintah admin dijalankan tanpa `.env`, konfigurasi dibaca dari berkas
/// environment layanan — database yang sama dengan yang dipakai layanan.
#[test]
fn manual_commands_read_the_service_env_file() {
    let sandbox = Sandbox::new();
    sandbox.write_system_env();

    let added = sandbox.run(
        &[],
        &["staff", "add", "admin@untara.ac.id", "--name", "Admin LPPM"],
    );
    assert!(added.status.success(), "{}", stderr(&added));
    assert!(
        sandbox
            .path()
            .join("layanan")
            .join("lppm_turnitin.db")
            .is_file(),
        "database dibuat di DATA_DIR berkas layanan"
    );

    let listed = sandbox.run(&[], &["staff", "list"]);
    assert_eq!(
        stdout(&listed),
        "aktif\tadmin@untara.ac.id\tAdmin LPPM\tAdmin\n"
    );
}

/// `.env` di folder kerja tidak boleh mengalihkan perintah admin ke database lain: di VPS
/// perintah itu harus mengubah data layanan.
#[test]
fn service_env_file_wins_over_a_dotenv_in_the_working_directory() {
    let sandbox = Sandbox::new();
    let local = sandbox.path().join("lokal");
    sandbox.write_system_env();
    sandbox.write(".env", &format!("DATA_DIR={}\n", local.display()));

    let output = sandbox.run(&[], &["staff", "add", "admin@untara.ac.id"]);

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        sandbox
            .path()
            .join("layanan")
            .join("lppm_turnitin.db")
            .is_file()
    );
    assert!(
        !local.exists(),
        "`.env` di folder kerja tidak boleh menentukan database"
    );
}

/// Berkas layanan yang ada tetapi tidak memuat `DATA_DIR` tidak digantikan oleh `.env` di folder
/// kerja. Ini jalur yang sama dengan berkas layanan yang tidak terbaca, tanpa bergantung pada
/// izin berkas (yang tidak berlaku kalau tes dijalankan sebagai root).
#[test]
fn a_service_env_file_without_data_dir_is_not_replaced_by_a_dotenv() {
    let sandbox = Sandbox::new();
    let local = sandbox.path().join("lokal");
    sandbox.write("layanan/env", "RUST_LOG=info\n");
    sandbox.write(".env", &format!("DATA_DIR={}\n", local.display()));

    let output = sandbox.run(&[], &["staff", "add", "admin@untara.ac.id"]);

    assert!(!output.status.success(), "harus gagal: {}", stdout(&output));
    assert!(stdout(&output).is_empty(), "tidak boleh mencetak sukses");
    let reported = stderr(&output);
    assert!(
        reported.contains("DATA_DIR tidak terbaca"),
        "pesan harus menjelaskan penyebabnya: {reported}"
    );
    assert!(
        reported.contains("sudo -u lppm"),
        "harus menunjukkan caranya: {reported}"
    );
    assert!(
        !local.exists(),
        "`.env` di folder kerja tidak boleh menentukan database"
    );
}

/// Di mesin pengembang tidak ada berkas layanan; `.env` di folder kerja yang dipakai.
#[test]
fn dotenv_in_the_working_directory_is_used_without_a_service_env_file() {
    let sandbox = Sandbox::new();
    let data = sandbox.path().join("data-lokal");
    sandbox.write(".env", &format!("DATA_DIR={}\n", data.display()));

    let output = sandbox.run(&[], &["staff", "add", "admin@untara.ac.id"]);

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(data.join("lppm_turnitin.db").is_file());
}

/// `.env` hanya dicari di folder kerja: `.env` milik proyek lain di folder induk tidak ikut
/// terbaca saat perintah dijalankan dari subfolder.
#[test]
fn dotenv_is_only_looked_up_in_the_working_directory() {
    let sandbox = Sandbox::new();
    let data = sandbox.path().join("data-proyek-lain");
    sandbox.write(".env", &format!("DATA_DIR={}\n", data.display()));
    let subfolder = sandbox.path().join("sub");
    std::fs::create_dir(&subfolder).expect("membuat subfolder");

    let output = command(&subfolder, &[])
        .env(SYSTEM_ENV_OVERRIDE, sandbox.system_env())
        .args(["staff", "add", "admin@untara.ac.id"])
        .output()
        .expect("biner bisa dijalankan");

    assert!(!output.status.success(), "harus gagal: {}", stdout(&output));
    assert!(stderr(&output).contains("DATA_DIR"), "{}", stderr(&output));
    assert!(!data.exists(), "`.env` di folder induk tidak boleh terbaca");
}

/// Berkas layanan ada tetapi tidak terbaca user ini (mis. perintah dijalankan tanpa
/// `sudo -u lppm` di VPS): perintah manual menolak jalan dengan penjelasan, dan tidak memakai
/// konfigurasi lain.
#[test]
fn an_unreadable_service_env_file_is_reported() {
    let sandbox = Sandbox::new();
    sandbox.write_system_env();
    let file = sandbox.system_env();
    std::fs::set_permissions(&file, PermissionsExt::from_mode(0o000)).expect("mengubah izin");
    if std::fs::File::open(&file).is_ok() {
        // Berjalan sebagai root (mis. di container): izin berkas tidak berlaku. Jalur yang
        // sama diperiksa `a_service_env_file_without_data_dir_is_not_replaced_by_a_dotenv`.
        eprintln!("dilewati: tes berjalan sebagai root");
        return;
    }

    let output = sandbox.run(&[], &["staff", "add", "admin@untara.ac.id"]);

    assert!(!output.status.success(), "harus gagal: {}", stdout(&output));
    assert!(stdout(&output).is_empty(), "tidak boleh mencetak sukses");
    let reported = stderr(&output);
    assert!(
        reported.contains("tidak terbaca oleh user ini"),
        "harus ada peringatan: {reported}"
    );
    assert!(
        reported.contains("sudo -u lppm"),
        "harus menunjukkan caranya: {reported}"
    );
    assert!(
        !sandbox
            .path()
            .join("layanan")
            .join("lppm_turnitin.db")
            .exists(),
        "database tidak boleh dibuat dari berkas yang tidak terbaca"
    );
}

/// Layanan di bawah systemd tetap jalan dengan berkas yang tidak terbaca user layanan, karena
/// nilainya sudah dimasukkan systemd ke environment — hanya diberi tahu.
#[test]
fn the_service_still_starts_when_the_env_file_is_unreadable_to_it() {
    let sandbox = Sandbox::new();
    sandbox.write_system_env();
    let file = sandbox.system_env();
    std::fs::set_permissions(&file, PermissionsExt::from_mode(0o000)).expect("mengubah izin");
    if std::fs::File::open(&file).is_ok() {
        eprintln!("dilewati: tes berjalan sebagai root");
        return;
    }
    let from_systemd = sandbox.path().join("dari-systemd");

    let output = sandbox.run(
        &[("DATA_DIR", from_systemd.to_str().expect("path UTF-8"))],
        &["staff", "add", "admin@untara.ac.id"],
    );

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        from_systemd.join("lppm_turnitin.db").is_file(),
        "DATA_DIR dari environment yang dipakai"
    );
    assert!(
        stderr(&output).contains("tidak terbaca oleh user ini"),
        "{}",
        stderr(&output)
    );
}

/// `--env-file` adalah satu-satunya berkas yang dibaca, dan nilai yang sudah ada di environment
/// proses tetap menang.
#[test]
fn env_file_option_supplies_the_configuration() {
    let sandbox = Sandbox::new();
    let data = sandbox.path().join("data-eksplisit");
    // Berkas layanan dan `.env` ada, tetapi tidak boleh ikut terbaca.
    sandbox.write_system_env();
    sandbox.write(".env", "DATA_DIR=./data\n");
    let file = sandbox.write("pilihan.env", &format!("DATA_DIR={}\n", data.display()));

    let output = sandbox.run_with_env_file(
        &file,
        &[],
        &["staff", "add", "admin@untara.ac.id", "--name", "Admin LPPM"],
    );

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        data.join("lppm_turnitin.db").is_file(),
        "hanya --env-file yang dibaca"
    );
    assert!(
        !sandbox
            .path()
            .join("layanan")
            .join("lppm_turnitin.db")
            .exists(),
        "berkas layanan tidak boleh ikut terbaca"
    );
    assert!(!sandbox.path().join("data").exists());
    assert_eq!(
        stdout(&sandbox.run_with_env_file(&file, &[], &["staff", "list"])),
        "aktif\tadmin@untara.ac.id\tAdmin LPPM\tAdmin\n"
    );
}

#[test]
fn environment_of_the_shell_wins_over_the_env_file() {
    let sandbox = Sandbox::new();
    let from_file = sandbox.path().join("dari-berkas");
    let from_shell = sandbox.path().join("dari-shell");
    let file = sandbox.write("env", &format!("DATA_DIR={}\n", from_file.display()));

    let output = sandbox.run_with_env_file(
        &file,
        &[("DATA_DIR", from_shell.to_str().expect("path UTF-8"))],
        &["staff", "add", "x@untara.ac.id"],
    );
    assert!(output.status.success(), "{}", stderr(&output));

    assert!(
        from_shell.join("lppm_turnitin.db").is_file(),
        "environment dipakai"
    );
    assert!(
        !from_file.exists(),
        "nilai yang sudah ada di environment tidak ditimpa berkas"
    );
}

/// Berkas yang ditunjuk `--env-file` harus ada, dan penyebab I/O-nya ikut tercetak.
#[test]
fn a_missing_env_file_is_an_error() {
    let sandbox = Sandbox::new();

    let output = sandbox.run_with_env_file(
        &sandbox.path().join("tidak-ada.env"),
        &[],
        &["staff", "list"],
    );

    assert!(!output.status.success());
    let reported = stderr(&output);
    assert!(reported.contains("tidak-ada.env"), "{reported}");
    assert!(
        reported.contains("No such file or directory"),
        "rantai error I/O tidak boleh terputus: {reported}"
    );
    assert!(!sandbox.path().join("data").exists());
}

/// Baris yang salah format dikeluhkan tanpa mencetak isinya — baris itu bisa memuat password.
#[test]
fn a_malformed_env_file_is_reported_without_printing_its_lines() {
    let sandbox = Sandbox::new();
    let data = sandbox.path().join("d");
    // `;` di tengah baris bukan format yang sah.
    let bad_line = "SMTP_PASSWORD=rahasia-abc ; tanpa kutip\n";

    // Dengan `--env-file`: error, tanpa isi baris.
    let file = sandbox.write(
        "rusak.env",
        &format!("DATA_DIR={}\n{bad_line}", data.display()),
    );
    let output = sandbox.run_with_env_file(&file, &[], &["staff", "list"]);
    assert!(!output.status.success());
    let reported = stderr(&output);
    assert!(reported.contains("KUNCI=nilai"), "{reported}");
    assert!(
        !reported.contains("rahasia-abc"),
        "isinya tidak boleh tercetak: {reported}"
    );

    // Berkas layanan: baris sebelum baris yang salah tetap terbaca, hanya diberi peringatan.
    sandbox.write(
        "layanan/env",
        &format!("DATA_DIR={}\n{bad_line}", data.display()),
    );
    let output = sandbox.run(&[], &["staff", "list"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let reported = stderr(&output);
    assert!(reported.contains("Peringatan"), "{reported}");
    assert!(
        !reported.contains("rahasia-abc"),
        "isinya tidak boleh tercetak: {reported}"
    );

    // Baris yang salah sebelum `DATA_DIR`: nilainya tidak terbaca, jadi perintah menolak jalan
    // dan tidak menggantinya dengan `.env` di folder kerja.
    let local = sandbox.path().join("lokal");
    sandbox.write(".env", &format!("DATA_DIR={}\n", local.display()));
    sandbox.write(
        "layanan/env",
        &format!("{bad_line}DATA_DIR={}\n", data.display()),
    );
    let output = sandbox.run(&[], &["staff", "list"]);
    assert!(!output.status.success(), "harus gagal: {}", stdout(&output));
    let reported = stderr(&output);
    assert!(reported.contains("DATA_DIR tidak terbaca"), "{}", reported);
    assert!(
        !reported.contains("rahasia-abc"),
        "isinya tidak boleh tercetak: {reported}"
    );
    assert!(!local.exists(), "`.env` tidak boleh menentukan database");
}

/// Perintah yang didokumentasikan untuk mengelola admin dan pengaturan.
#[test]
fn documented_admin_commands_round_trip() {
    let sandbox = Sandbox::new();
    sandbox.write_system_env();
    let run = |args: &[&str]| sandbox.run(&[], args);

    let set = run(&["setting", "set", "whatsappLppm", "081234567890"]);
    assert!(set.status.success(), "{}", stderr(&set));
    let set = run(&[
        "setting",
        "set",
        "domainDiizinkan",
        "untara.ac.id, student.untara.ac.id",
    ]);
    assert!(set.status.success(), "{}", stderr(&set));

    let listed = stdout(&run(&["setting", "list"]));
    assert!(
        listed.contains("\"whatsappLppm\": \"081234567890\""),
        "{listed}"
    );
    assert!(
        listed.contains("\"domainDiizinkan\": \"untara.ac.id, student.untara.ac.id\""),
        "{listed}"
    );
    assert!(
        listed.contains("\"maksCekPerTiket\": 3"),
        "nilai yang tidak disentuh tetap default: {listed}"
    );

    // Nilai yang tidak akan pernah berlaku ditolak dan tidak mengubah nilai.
    for (key, bad, complaint) in [
        ("maksCekPerTiket", "5x", "harus berupa angka"),
        ("whatsappLppm", "0812", "bukan nomor WhatsApp"),
        ("batasLulusSimilarity", "101", "antara 1 dan 100"),
    ] {
        let rejected = run(&["setting", "set", key, bad]);
        assert!(!rejected.status.success(), "{key} {bad:?} harus ditolak");
        assert!(
            stderr(&rejected).contains(complaint),
            "{}",
            stderr(&rejected)
        );
    }
    let listed = stdout(&run(&["setting", "list"]));
    assert!(
        listed.contains("\"maksCekPerTiket\": 3"),
        "nilai yang ditolak tidak tersimpan: {listed}"
    );
    assert!(
        listed.contains("\"whatsappLppm\": \"081234567890\""),
        "nilai yang ditolak tidak tersimpan: {listed}"
    );

    // Staf ditambah, dinonaktifkan; mencabut email yang tidak ada adalah kesalahan.
    assert!(run(&["staff", "add", "staf@untara.ac.id"]).status.success());
    assert!(
        run(&["staff", "deactivate", "staf@untara.ac.id"])
            .status
            .success()
    );
    let missing = run(&["staff", "deactivate", "tidak@ada.ac.id"]);
    assert!(!missing.status.success(), "harus gagal");
    assert!(
        stderr(&missing).contains("tidak ada staf"),
        "{}",
        stderr(&missing)
    );
    let listed = stdout(&run(&["staff", "list"]));
    assert!(
        listed.contains("nonaktif\tstaf@untara.ac.id"),
        "staf: {listed}"
    );
    assert!(!listed.contains("tidak@ada.ac.id"), "staf: {listed}");

    let out = sandbox
        .path()
        .join("layanan")
        .join("backup")
        .join("salinan.db");
    let backup = run(&["backup", "--out", out.to_str().expect("path UTF-8")]);
    assert!(backup.status.success(), "{}", stderr(&backup));
    assert!(out.is_file(), "backup ditulis lewat konfigurasi yang sama");
}

/// Setelah setiap perintah — berhasil maupun gagal setelah database dibuka — folder data hanya
/// berisi berkas database: koneksi ditutup rapi, sehingga berkas bantu SQLite (`-wal`, `-shm`)
/// tidak tertinggal.
#[test]
fn commands_close_the_database_so_helper_files_do_not_linger() {
    let sandbox = Sandbox::new();
    sandbox.write_system_env();
    let data = sandbox.path().join("layanan");

    for args in [
        &["staff", "add", "admin@untara.ac.id"][..],
        &["setting", "set", "whatsappLppm", "081234567890"][..],
        // Gagal setelah database dibuka (email tidak ada).
        &["staff", "deactivate", "tidak@ada.ac.id"][..],
        &["staff", "list"][..],
        &["backup", "--out", "salinan.db"][..],
    ] {
        sandbox.run(&[], args);
        let names: Vec<String> = listing(&data)
            .into_iter()
            .map(|(name, _)| name)
            .filter(|name| name != "env" && name != "salinan.db")
            .collect();
        assert_eq!(names, ["lppm_turnitin.db"], "setelah {args:?}");
    }

    // Data dari perintah yang berhasil tetap tersimpan.
    let listed = stdout(&sandbox.run(&[], &["staff", "list"]));
    assert!(listed.contains("admin@untara.ac.id"), "{listed}");
}

/// `staff add` menolak nilai yang tak akan pernah cocok dengan email Akun Google — salah ketik
/// harus ketahuan di sini, bukan saat orangnya tidak bisa masuk dashboard.
#[test]
fn staff_commands_reject_addresses_that_can_never_match() {
    let sandbox = Sandbox::new();
    sandbox.write_system_env();

    for bad in ["admin", "Admin LPPM", "spasi@ untara.ac.id", "a@untara"] {
        let output = sandbox.run(&[], &["staff", "add", bad]);
        assert!(
            !output.status.success(),
            "{bad:?} harus ditolak: {}",
            stdout(&output)
        );
        assert!(
            stderr(&output).contains("bukan alamat email"),
            "{}",
            stderr(&output)
        );
    }
    let output = sandbox.run(&[], &["staff", "deactivate", "admin"]);
    assert!(!output.status.success());
    assert!(stdout(&output).is_empty(), "tidak boleh mencetak sukses");

    // Nilai yang ditolak tidak tersimpan; bentuk yang sah diterima dan dibersihkan.
    let listed = stdout(&sandbox.run(&[], &["staff", "list"]));
    assert!(listed.starts_with("Belum ada staf"), "{listed}");
    let accepted = sandbox.run(&[], &["staff", "add", "  Admin@Untara.ac.id "]);
    assert!(accepted.status.success(), "{}", stderr(&accepted));
    assert_eq!(
        stdout(&sandbox.run(&[], &["staff", "list"])),
        "aktif\tadmin@untara.ac.id\tadmin@untara.ac.id\tAdmin\n"
    );
}

/// Angka pengaturan yang tidak masuk akal — skor di luar 1–100, jumlah tiket/cek yang pecahan
/// atau kurang dari 1 — ditolak sebelum database disentuh; nilai yang sah tersimpan.
#[test]
fn setting_commands_reject_numbers_outside_their_range() {
    let sandbox = Sandbox::new();
    sandbox.write_system_env();
    let run = |args: &[&str]| sandbox.run(&[], args);

    for (key, bad, complaint) in [
        ("batasLulusSimilarity", "150", "antara 1 dan 100"),
        ("batasLulusSimilarity", "0.5", "antara 1 dan 100"),
        ("maksAntreanAktif", "2.5", "bilangan bulat 1 atau lebih"),
        ("maksCekPerTiket", "0.5", "bilangan bulat 1 atau lebih"),
    ] {
        let rejected = run(&["setting", "set", key, bad]);
        assert!(
            !rejected.status.success(),
            "{key} {bad:?} harus ditolak: {}",
            stdout(&rejected)
        );
        assert!(
            stderr(&rejected).contains(complaint),
            "{}",
            stderr(&rejected)
        );
    }

    // Nilai negatif baru sampai ke validasi lewat pemisah `--`; tanpa itu pun clap sudah
    // menolaknya sebagai opsi yang tidak dikenal.
    for (key, bad, complaint) in [
        ("batasLulusSimilarity", "-5", "antara 1 dan 100"),
        ("maksAntreanAktif", "-1", "bilangan bulat 1 atau lebih"),
    ] {
        let rejected = run(&["setting", "set", key, "--", bad]);
        assert!(
            !rejected.status.success(),
            "{key} {bad:?} harus ditolak: {}",
            stdout(&rejected)
        );
        assert!(
            stderr(&rejected).contains(complaint),
            "{}",
            stderr(&rejected)
        );
        let bare = run(&["setting", "set", key, bad]);
        assert!(!bare.status.success(), "{key} {bad:?} tanpa `--`");
    }
    let listed = stdout(&run(&["setting", "list"]));
    assert!(
        listed.contains("\"batasLulusSimilarity\": 25"),
        "nilai yang ditolak tidak tersimpan: {listed}"
    );

    // Ujung rentang dan pecahan pada batas skor diterima.
    for (key, good) in [
        ("batasLulusSimilarity", "1"),
        ("batasLulusSimilarity", "100"),
        ("batasLulusSimilarity", "25.5"),
        ("maksAntreanAktif", "1"),
        ("maksCekPerTiket", "10"),
    ] {
        let set = run(&["setting", "set", key, good]);
        assert!(set.status.success(), "{key} {good}: {}", stderr(&set));
    }
    let listed = stdout(&run(&["setting", "list"]));
    assert!(
        listed.contains("\"batasLulusSimilarity\": 25.5"),
        "{listed}"
    );
    assert!(listed.contains("\"maksAntreanAktif\": 1"), "{listed}");
    assert!(listed.contains("\"maksCekPerTiket\": 10"), "{listed}");
}
