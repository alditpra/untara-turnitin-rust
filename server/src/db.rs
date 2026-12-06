//! Koneksi SQLite: pool, pragma, migrasi ter-embed, transaksi tulis, dan backup.

use std::path::Path;
use std::time::Duration;

use anyhow::Context;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Sqlite, SqlitePool, Transaction};

/// Nama file database di dalam `DATA_DIR`.
pub const DB_FILE_NAME: &str = "lppm_turnitin.db";

/// Lama menunggu kunci tulis yang sedang dipegang permintaan lain sebelum dilaporkan sibuk.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// Jumlah koneksi pool. Penulis tetap satu per satu lewat [`begin_immediate`].
const MAX_CONNECTIONS: u32 = 5;

/// Membuka (atau membuat) `DATA_DIR/lppm_turnitin.db` dengan WAL dan foreign key.
pub async fn open(data_dir: &Path) -> anyhow::Result<SqlitePool> {
    tokio::fs::create_dir_all(data_dir)
        .await
        .with_context(|| format!("membuat folder data {}", data_dir.display()))?;
    let options = SqliteConnectOptions::new()
        .filename(data_dir.join(DB_FILE_NAME))
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true)
        .busy_timeout(BUSY_TIMEOUT);
    let pool = SqlitePoolOptions::new()
        .max_connections(MAX_CONNECTIONS)
        .connect_with(options)
        .await
        .context("membuka database SQLite")?;
    Ok(pool)
}

/// Menjalankan migrasi yang ter-embed di binary.
pub async fn migrate(pool: &SqlitePool) -> anyhow::Result<()> {
    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .context("menjalankan migrasi database")?;
    Ok(())
}

/// Transaksi yang langsung mengambil kunci tulis: semua aksi yang
/// membaca lalu mengubah data memakai ini, sehingga dua aksi tidak bisa saling menimpa.
pub async fn begin_immediate(pool: &SqlitePool) -> anyhow::Result<Transaction<'static, Sqlite>> {
    pool.begin_with("BEGIN IMMEDIATE")
        .await
        .context("memulai transaksi tulis")
}

/// Salinan database yang konsisten meski sedang dipakai (`VACUUM INTO`), untuk cron backup.
/// Berkas `out` tidak boleh sudah ada.
pub async fn backup(pool: &SqlitePool, out: &Path) -> anyhow::Result<()> {
    let path = out
        .to_str()
        .context("path backup harus berupa teks UTF-8 yang valid")?;
    if tokio::fs::try_exists(out)
        .await
        .with_context(|| format!("memeriksa {}", out.display()))?
    {
        anyhow::bail!("berkas backup sudah ada: {}", out.display());
    }
    if let Some(parent) = out.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .with_context(|| format!("membuat folder {}", parent.display()))?;
    }
    sqlx::query("VACUUM INTO ?")
        .bind(path)
        .execute(pool)
        .await
        .with_context(|| format!("menulis backup ke {}", out.display()))?;
    Ok(())
}
