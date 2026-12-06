//! Entrypoint biner `lppm-turnitin`.

use clap::Parser;
use lppm_turnitin::cli::{self, Cli};
use lppm_turnitin::config;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    // Environment dibaca sebelum apa pun lain (`.env` lokal, atau berkas layanan di VPS),
    // sehingga perintah admin yang dijalankan manual memakai konfigurasi yang sama dengan
    // layanan. Dilakukan sebelum `RUST_LOG` dari berkas itu dipakai untuk mencetak log.
    config::load_env_files(cli.env_file.as_deref())?;
    init_tracing();
    cli::run(cli.command).await
}

/// Log ke stderr sesuai `RUST_LOG` (default `info`).
fn init_tracing() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}
