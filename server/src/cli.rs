//! Antarmuka baris perintah: `serve`, `staff`, `setting`, `backup`.
//!
//! `staff` dan `setting` mengelola tabel `staff` dan `settings`; keduanya hanya bisa diubah
//! lewat CLI, tidak lewat API.

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use sqlx::SqlitePool;

use crate::app;
use crate::config::Config;
use crate::db;
use crate::http::AppState;
use crate::models::Staff;
use crate::settings::{self, SettingKey};

/// Backend API Portal Layanan Cek Turnitin LPPM.
#[derive(Debug, Parser)]
#[command(name = "lppm-turnitin", version, about)]
pub struct Cli {
    /// Berkas environment yang dibaca sebelum perintah dijalankan, menggantikan pencarian
    /// `.env` dan /etc/lppm-turnitin/env. Nilai yang sudah ada di environment tidak ditimpa.
    #[arg(long, value_name = "BERKAS", global = true)]
    pub env_file: Option<PathBuf>,
    /// Perintah yang dijalankan.
    #[command(subcommand)]
    pub command: Command,
}

/// Perintah tingkat atas.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Jalankan server HTTP (perintah utama di produksi).
    Serve,
    /// Kelola akun admin/staf LPPM.
    Staff {
        /// Operasi pada staf.
        #[command(subcommand)]
        action: StaffCommand,
    },
    /// Lihat atau ubah pengaturan portal.
    Setting {
        /// Operasi pada pengaturan.
        #[command(subcommand)]
        action: SettingCommand,
    },
    /// Tulis salinan database yang konsisten walau server sedang jalan (`VACUUM INTO`).
    Backup {
        /// Berkas tujuan; tidak boleh sudah ada.
        #[arg(long)]
        out: PathBuf,
    },
}

/// Operasi pada staf.
#[derive(Debug, Subcommand)]
pub enum StaffCommand {
    /// Menambahkan atau mengaktifkan kembali seorang staf.
    Add {
        /// Email Google staf (huruf kecil/besar diabaikan).
        #[arg(value_name = "EMAIL")]
        email: String,
        /// Nama yang tampil di dashboard; default alamat email.
        #[arg(long)]
        name: Option<String>,
        /// Label peran, mis. `Admin`. Hanya catatan: semua staf aktif mempunyai akses yang sama.
        #[arg(long, default_value = "Admin")]
        role: String,
    },
    /// Menampilkan semua staf.
    List,
    /// Menonaktifkan staf (akses admin dicabut pada permintaan berikutnya).
    Deactivate {
        /// Email staf.
        #[arg(value_name = "EMAIL")]
        email: String,
    },
}

/// Email staf setelah dibersihkan: di-trim dan di-lowercase, seperti email Akun Google yang
/// dicocokkan server. Bentuknya diperiksa longgar, karena akun yang tak akan pernah cocok
/// hanya ketahuan saat orangnya tidak bisa masuk dashboard.
fn parse_staff_email(raw: &str) -> Result<String, String> {
    let email = raw.trim().to_lowercase();
    let shaped = match email.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        }
        None => false,
    };
    if !shaped || email.contains(char::is_whitespace) {
        return Err(format!("bukan alamat email yang sah: {raw:?}"));
    }
    Ok(email)
}

/// Operasi pada pengaturan.
#[derive(Debug, Subcommand)]
pub enum SettingCommand {
    /// Menampilkan pengaturan yang berlaku (sudah dibaca, dalam bentuk JSON).
    List,
    /// Mengubah satu pengaturan.
    Set {
        /// Nama kunci, mis. `batasLulusSimilarity`.
        #[arg(value_name = "KUNCI")]
        key: SettingKey,
        /// Nilai baru. Daftar diisi JSON array (`["A","B"]`) atau teks dipisah koma.
        #[arg(value_name = "NILAI")]
        value: String,
    },
}

/// Menjalankan perintah.
pub async fn run(command: Command) -> anyhow::Result<()> {
    let config = Config::from_env()?;
    match command {
        Command::Serve => app::serve(config).await,
        Command::Staff { mut action } => {
            // Email diperiksa sebelum database disentuh, seperti nilai pada `setting set`.
            match &mut action {
                StaffCommand::Add { email, .. } | StaffCommand::Deactivate { email } => {
                    *email = parse_staff_email(email).map_err(anyhow::Error::msg)?;
                }
                StaffCommand::List => {}
            }
            let state = app::open_state(config, None).await?;
            let result = run_staff(&state, action).await;
            finish(&state.db, result).await
        }
        Command::Setting { action } => {
            // Nilai diperiksa sebelum database disentuh, supaya salah ketik langsung ketahuan.
            if let SettingCommand::Set { key, value } = &action {
                key.validate_value(value).map_err(anyhow::Error::msg)?;
            }
            let state = app::open_state(config, None).await?;
            let result = run_setting(&state, action).await;
            finish(&state.db, result).await
        }
        Command::Backup { out } => {
            let pool = db::open(&config.data_dir).await?;
            let result = async {
                db::backup(&pool, &out).await?;
                println!("Backup database ditulis ke {}.", out.display());
                println!(
                    "Jangan lupa folder berkas: {}",
                    config.data_dir.join("files").display()
                );
                Ok(())
            }
            .await;
            finish(&pool, result).await
        }
    }
}

/// Operasi pada staf; koneksi database ditutup oleh pemanggil.
async fn run_staff(state: &AppState, action: StaffCommand) -> anyhow::Result<()> {
    match action {
        StaffCommand::Add { email, name, role } => {
            let display_name = name.unwrap_or_else(|| email.clone());
            Staff::upsert(&state.db, &email, &display_name, &role).await?;
            println!("Staf {email} aktif (peran: {role}).");
        }
        StaffCommand::List => {
            let staff = Staff::load_all(&state.db).await?;
            if staff.is_empty() {
                println!("Belum ada staf. Tambahkan: lppm-turnitin staff add email@untara.ac.id");
            }
            for staff in staff {
                let status = if staff.is_active { "aktif" } else { "nonaktif" };
                println!(
                    "{status}\t{}\t{}\t{}",
                    staff.email, staff.display_name, staff.role
                );
            }
        }
        StaffCommand::Deactivate { email } => {
            let changed = Staff::deactivate(&state.db, &email).await?;
            // Email yang tidak ada adalah kesalahan, bukan hasil: keluar dengan kode bukan 0
            // supaya skrip tidak menganggap akses sudah dicabut.
            if changed == 0 {
                anyhow::bail!("tidak ada staf dengan email {email}");
            }
            println!("Staf {email} dinonaktifkan.");
        }
    }
    Ok(())
}

/// Operasi pada pengaturan; koneksi database ditutup oleh pemanggil.
async fn run_setting(state: &AppState, action: SettingCommand) -> anyhow::Result<()> {
    match action {
        SettingCommand::List => {
            let parsed = settings::parse(&settings::load_raw(&state.db).await?);
            println!("{}", serde_json::to_string_pretty(&parsed)?);
        }
        SettingCommand::Set { key, value } => {
            settings::set(&state.db, key, value.trim()).await?;
            println!("{} disimpan (berlaku segera, tanpa restart).", key.as_str());
        }
    }
    Ok(())
}

/// Mengembalikan hasil perintah setelah koneksi database ditutup rapi. Saat koneksi terakhir
/// ditutup, SQLite menggabungkan WAL ke berkas utama dan menghapus berkas bantu `-wal`/`-shm`,
/// sehingga folder data hanya berisi berkas database setelah perintah selesai.
async fn finish(pool: &SqlitePool, result: anyhow::Result<()>) -> anyhow::Result<()> {
    pool.close().await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staff_email_is_trimmed_and_lowercased() {
        assert_eq!(
            parse_staff_email("  Admin@Untara.ac.id ").as_deref(),
            Ok("admin@untara.ac.id")
        );
    }

    #[test]
    fn staff_email_rejects_addresses_that_no_google_account_can_have() {
        for bad in [
            "admin",
            "Admin LPPM",
            "spasi@ untara.ac.id",
            "@untara.ac.id",
            "a@untara",
            "a@untara.",
            "a@.untara.ac.id",
            "",
        ] {
            assert!(parse_staff_email(bad).is_err(), "{bad:?} harus ditolak");
        }
    }
}
