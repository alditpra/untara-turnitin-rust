//! Menjalankan aplikasi: menyiapkan state dari konfigurasi, lalu melayani HTTP sampai dihentikan.

use std::sync::Arc;

use anyhow::Context;
use tokio::net::TcpListener;
use tracing::{info, warn};

use crate::auth::GoogleVerifier;
use crate::config::Config;
use crate::db;
use crate::http::{AppState, build_router};
use crate::mail::{Mailer, SmtpMailer};
use crate::settings;

/// Membuka database, menjalankan migrasi, mengisi pengaturan default, dan membangun state.
pub async fn open_state(
    config: Config,
    mailer: Option<Arc<dyn Mailer>>,
) -> anyhow::Result<Arc<AppState>> {
    let pool = db::open(&config.data_dir).await?;
    db::migrate(&pool).await?;
    settings::seed_defaults(&pool).await?;
    Ok(Arc::new(AppState::new(config, pool, mailer)))
}

/// Pengirim email dari konfigurasi SMTP; tanpa `SMTP_HOST` email tidak dikirim.
fn build_mailer(config: &Config) -> anyhow::Result<Option<Arc<dyn Mailer>>> {
    let Some(smtp) = &config.smtp else {
        warn!("SMTP_HOST kosong: email notifikasi tidak akan dikirim");
        return Ok(None);
    };
    let mailer = SmtpMailer::new(smtp).context("konfigurasi SMTP tidak valid")?;
    Ok(Some(Arc::new(mailer)))
}

/// Menjalankan server HTTP sampai SIGTERM/SIGINT (misalnya `systemctl stop`).
pub async fn serve(config: Config) -> anyhow::Result<()> {
    let bind_addr = config.bind_addr;
    let mailer = build_mailer(&config)?;
    let verifier = GoogleVerifier::new(&config.google_client_id)?;
    let data_dir = config.data_dir.display().to_string();
    let origins = config.cors_origin_strings();
    let state = open_state(config, mailer).await?;
    // Pegangan koneksi untuk menutupnya setelah server berhenti.
    let db = state.db.clone();
    info!(origins = ?origins, "origin CORS yang diizinkan");

    // Kunci Google diambil lebih awal supaya masalah jaringan terlihat saat start; kegagalan
    // di sini tidak fatal karena dicoba lagi saat permintaan pertama.
    if let Err(e) = verifier.warm_up().await {
        warn!(
            error = format!("{e:#}"),
            "JWKS Google belum terjangkau; dicoba lagi saat permintaan pertama"
        );
    }

    let router = build_router(state, verifier);
    let listener = TcpListener::bind(bind_addr)
        .await
        .with_context(|| format!("tidak bisa mendengarkan di {bind_addr}"))?;
    info!(%bind_addr, %data_dir, "server HTTP siap");

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("server HTTP berhenti karena error")?;

    // Koneksi ditutup rapi: SQLite menggabungkan WAL ke berkas utama dan menghapus berkas bantu
    // `-wal`/`-shm`, sehingga folder data hanya berisi berkas database setelah `systemctl stop`.
    db.close().await;
    Ok(())
}

/// Selesai saat Ctrl-C atau SIGTERM diterima.
async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("pemasang sinyal Ctrl-C terpasang");
    };
    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("pemasang sinyal SIGTERM terpasang")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => info!("menerima Ctrl-C; menghentikan server dengan anggun"),
        () = terminate => info!("menerima SIGTERM; menghentikan server dengan anggun"),
    }
}
