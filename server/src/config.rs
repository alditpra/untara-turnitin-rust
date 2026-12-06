//! Konfigurasi dari environment variable (daftar lengkapnya: `.env.example`).

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::Context;
use axum::http::HeaderValue;

use crate::mail::SmtpConfig;

/// Tautan portal bila `PORTAL_URL` tidak diisi.
pub const DEFAULT_PORTAL_URL: &str = "(Tautan Portal LPPM)";

/// Alamat dengar bawaan: hanya lokal, karena Caddy/nginx yang menghadap internet.
pub const DEFAULT_BIND_ADDR: &str = "127.0.0.1:8080";

/// Berkas environment di folder kerja (pengembangan lokal).
const LOCAL_ENV_FILE: &str = ".env";

/// Berkas environment layanan di VPS. systemd membacanya lewat `EnvironmentFile`; biner juga
/// membacanya saat dijalankan manual, supaya perintah `staff`, `setting`, dan `backup`
/// memakai konfigurasi yang sama dengan layanan.
pub const SYSTEM_ENV_FILE: &str = "/etc/lppm-turnitin/env";

/// Seluruh konfigurasi runtime. Diisi dari environment; lihat `.env.example`.
#[derive(Debug, Clone)]
pub struct Config {
    /// `DATA_DIR`: folder `lppm_turnitin.db` dan subfolder `files`.
    pub data_dir: PathBuf,
    /// `GOOGLE_CLIENT_ID`: harus sama dengan Client ID frontend; token Google diverifikasi terhadap ini.
    pub google_client_id: String,
    /// `PORTAL_URL`: tautan di dalam email notifikasi.
    pub portal_url: String,
    /// `CORS_ORIGINS`: origin frontend yang boleh memanggil API (Cloudflare Pages, localhost).
    pub cors_origins: Vec<HeaderValue>,
    /// `BIND_ADDR`: alamat HTTP didengarkan.
    pub bind_addr: SocketAddr,
    /// `SMTP_*`; `None` berarti email notifikasi tidak dikirim.
    pub smtp: Option<SmtpConfig>,
}

impl Config {
    /// Membaca konfigurasi dari environment variable.
    pub fn from_env() -> anyhow::Result<Self> {
        Ok(Self {
            data_dir: data_dir_from_env()?,
            google_client_id: env("GOOGLE_CLIENT_ID").unwrap_or_default(),
            portal_url: env("PORTAL_URL").unwrap_or_else(|| DEFAULT_PORTAL_URL.to_string()),
            cors_origins: parse_cors_origins(env("CORS_ORIGINS").as_deref())?,
            bind_addr: env("BIND_ADDR")
                .unwrap_or_else(|| DEFAULT_BIND_ADDR.to_string())
                .parse()
                .context("BIND_ADDR tidak valid (contoh: 127.0.0.1:8080)")?,
            smtp: SmtpConfig::from_env()?,
        })
    }

    /// Origin yang diizinkan sebagai teks (untuk log dan CLI).
    pub fn cors_origin_strings(&self) -> Vec<String> {
        self.cors_origins
            .iter()
            .map(|origin| String::from_utf8_lossy(origin.as_bytes()).into_owned())
            .collect()
    }
}

/// Nilai environment variable yang sudah di-trim; kosong dianggap tidak diisi.
pub fn env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Folder data: `DATA_DIR` saja, tanpa bawaan. Perintah gagal bila tidak diisi — database tidak
/// pernah dibuat atau dipakai diam-diam di tempat lain, misalnya database milik aplikasi lain
/// di folder `data` pada folder kerja.
fn data_dir_from_env() -> anyhow::Result<PathBuf> {
    env("DATA_DIR").map(PathBuf::from).context(
        "DATA_DIR belum diisi. Isi DATA_DIR atau tunjukkan berkasnya dengan --env-file \
             (lihat .env.example). Di VPS, jalankan perintah admin sebagai user layanan: \
             sudo -u lppm lppm-turnitin ...",
    )
}

/// Membaca berkas environment sebelum konfigurasi dibaca.
///
/// Nilai yang sudah ada di environment tidak ditimpa, jadi urutan sumbernya (yang lebih dulu
/// menang): environment proses, lalu [`SYSTEM_ENV_FILE`] bila ada, lalu `.env` di folder kerja.
/// Berkas layanan didahulukan supaya perintah admin di VPS selalu memakai konfigurasi layanan
/// apa pun folder kerjanya: `.env` lain di folder itu tidak bisa mengalihkannya ke database
/// lain. Karena itu juga `.env` hanya dicari di folder kerja, tidak di folder induknya, dan bila
/// berkas layanan ada tetapi tidak menghasilkan `DATA_DIR`, perintah gagal daripada memakai
/// sumber lain.
///
/// `explicit` (`--env-file`) menggantikan kedua berkas: hanya itulah yang dibaca.
///
/// # Errors
///
/// Bila `explicit` tidak ada, tidak terbaca, atau ada baris yang bukan `KUNCI=nilai` yang sah;
/// atau bila berkas layanan ada tetapi `DATA_DIR` tidak terbaca darinya. Berkas yang dicari
/// sendiri boleh tidak ada; kegagalan membacanya hanya dicetak ke stderr sebagai peringatan.
pub fn load_env_files(explicit: Option<&Path>) -> anyhow::Result<()> {
    if let Some(path) = explicit {
        return read_required_file(path);
    }
    if let Some(path) = load_system_env_file()
        && env("DATA_DIR").is_none()
    {
        anyhow::bail!(
            "ada {}, tetapi DATA_DIR tidak terbaca dari berkas itu (tidak terbaca oleh user ini, \
             atau isinya tidak memuatnya); perintah ini tidak memakai konfigurasi lain. Di VPS \
             jalankan sebagai user layanan: sudo -u lppm lppm-turnitin ...",
            path.display()
        );
    }
    load_local_env_file();
    Ok(())
}

/// Membaca satu berkas environment yang harus ada dan sah seluruhnya (opsi `--env-file`).
fn read_required_file(path: &Path) -> anyhow::Result<()> {
    match dotenvy::from_path(path) {
        Ok(_) => Ok(()),
        // Isi baris yang salah tidak disertakan: bisa memuat nilai rahasia.
        Err(error @ dotenvy::Error::LineParse(..)) => {
            Err(anyhow::anyhow!("{}", describe(path, error)))
        }
        // Rantai error I/O tetap utuh (bisa ditelusuri lewat `downcast_ref`).
        Err(dotenvy::Error::Io(error)) => {
            Err(error).with_context(|| format!("membaca environment dari {}", path.display()))
        }
        Err(error) => Err(anyhow::anyhow!("{}", describe(path, error))),
    }
}

/// Pesan untuk kegagalan membaca berkas environment. Isi baris yang salah tidak disertakan:
/// baris itu bisa memuat nilai rahasia (mis. `SMTP_PASSWORD`).
fn describe(path: &Path, error: dotenvy::Error) -> String {
    match error {
        dotenvy::Error::LineParse(..) => format!(
            "membaca environment dari {}: ada baris yang bukan `KUNCI=nilai` yang sah. Komentar \
             di baris sendiri diawali `#`; nilai yang mengandung spasi, `$`, atau `#` dibungkus \
             kutip satu.",
            path.display()
        ),
        error => format!("membaca environment dari {}: {error}", path.display()),
    }
}

fn system_env_file() -> PathBuf {
    // Tes CLI (fitur `test-util`) mengarahkan berkas ini ke folder sementara.
    #[cfg(feature = "test-util")]
    if let Some(path) = env("LPPM_ENV_FILE") {
        return PathBuf::from(path);
    }
    PathBuf::from(SYSTEM_ENV_FILE)
}

/// Membaca berkas environment layanan; mengembalikan jalurnya bila berkas itu ada di mesin ini.
/// Kegagalan membacanya hanya dicetak sebagai peringatan: layanan di bawah systemd sudah
/// menerimanya lewat `EnvironmentFile`, dan untuk perintah manual [`load_env_files`] yang
/// menjelaskan bila `DATA_DIR` akhirnya tidak diketahui.
fn load_system_env_file() -> Option<PathBuf> {
    let path = system_env_file();
    if let Err(error) = std::fs::metadata(&path) {
        if error.kind() == std::io::ErrorKind::NotFound {
            // Tidak ada berkas layanan di mesin ini (pengembangan lokal): tidak ada yang dibaca.
            return None;
        }
        eprintln!(
            "Peringatan: {} ada, tetapi tidak dapat diperiksa: {error}",
            path.display()
        );
        return Some(path);
    }
    match dotenvy::from_path(&path) {
        Ok(_) => {}
        Err(dotenvy::Error::Io(error)) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!(
                "Peringatan: {} ada, tetapi tidak terbaca oleh user ini; perintah admin sebagai \
                 user ini tidak bisa memakainya (pemilik root:lppm, mode 0640).",
                path.display()
            );
        }
        Err(error) => eprintln!("Peringatan: {}", describe(&path, error)),
    }
    Some(path)
}

fn load_local_env_file() {
    match dotenvy::from_path(Path::new(LOCAL_ENV_FILE)) {
        Ok(_) => {}
        // Sengaja diam: `.env` opsional, dan bila DATA_DIR akhirnya tidak diketahui,
        // `data_dir_from_env` yang menjelaskan.
        Err(dotenvy::Error::Io(error)) if is_absent_or_unreadable(&error) => {}
        Err(error) => eprintln!("Peringatan: {}", describe(Path::new(LOCAL_ENV_FILE), error)),
    }
}

fn is_absent_or_unreadable(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
    )
}

fn parse_cors_origins(raw: Option<&str>) -> anyhow::Result<Vec<HeaderValue>> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    raw.split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .map(|origin| {
            HeaderValue::from_str(origin).with_context(|| {
                format!("CORS_ORIGINS berisi karakter yang tidak valid: {origin:?}")
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cors_origins_are_split_trimmed_and_parsed() {
        let origins = parse_cors_origins(Some(
            "https://turnitin.untara.ac.id, https://a.pages.dev ,,",
        ))
        .expect("origin valid");
        assert_eq!(origins.len(), 2);
        assert_eq!(origins[0], "https://turnitin.untara.ac.id");
        assert_eq!(origins[1], "https://a.pages.dev");
        assert!(parse_cors_origins(None).expect("tanpa variabel").is_empty());
        // Karakter non-ASCII tidak sah di header HTTP.
        assert!(parse_cors_origins(Some("https://pórtal.untara.ac.id")).is_err());
    }
}
