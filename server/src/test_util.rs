//! Utilitas untuk tes integrasi: verifier token palsu, mailer perekam, dan server uji.
//!
//! Hanya tersedia dengan feature `test-util`; jangan diaktifkan di build produksi.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use axum::http::HeaderValue;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use crate::auth::{self, TokenVerifier};
use crate::config::Config;
use crate::db;
use crate::error::AppError;
use crate::http::{API_PATH, AppState, build_router};
use crate::mail::{Mail, Mailer};
use crate::models::{AuthUser, Staff};
use crate::settings;

/// Token untuk akun staf.
pub const TOKEN_STAFF: &str = "fake-token:staff";
/// Token untuk mahasiswa yang sudah terdaftar (profil diisi lewat API).
pub const TOKEN_STUDENT: &str = "fake-token:student";
/// Token untuk mahasiswa kedua.
pub const TOKEN_STUDENT_2: &str = "fake-token:student-2";
/// Token untuk pengguna yang belum mengisi profil.
pub const TOKEN_ONBOARDING: &str = "fake-token:onboarding";
/// Token yang tidak terdaftar; ditolak seperti token Google yang sudah tidak valid.
pub const TOKEN_UNKNOWN: &str = "fake-token:unknown";

/// Email staf (akun admin), sama seperti demo di frontend.
pub const STAFF_EMAIL: &str = "staff.lppm@kampus.ac.id";
/// Nama tampilan staf.
pub const STAFF_NAME: &str = "Siti Rahmawati";
/// Email mahasiswa pertama.
pub const STUDENT_EMAIL: &str = "rina.mahisiswi@kampus.ac.id";
/// Email mahasiswa kedua.
pub const STUDENT_2_EMAIL: &str = "dimas.pratama@kampus.ac.id";
/// Email pengguna yang belum mengisi profil.
pub const ONBOARDING_EMAIL: &str = "budi.baru@kampus.ac.id";

/// Origin frontend yang diizinkan di server uji.
pub const ALLOWED_ORIGIN: &str = "https://turnitin.untara.ac.id";
/// Origin yang tidak diizinkan.
pub const FOREIGN_ORIGIN: &str = "https://portal-lain.example";
/// `PORTAL_URL` server uji.
pub const PORTAL_URL: &str = "https://turnitin.untara.ac.id";

/// Verifier yang memetakan token palsu ke identitas, tanpa Google sama sekali.
pub struct FakeVerifier {
    users: HashMap<String, AuthUser>,
}

impl FakeVerifier {
    /// Token-token standar di atas (`TOKEN_STAFF`, `TOKEN_STUDENT`, dan seterusnya).
    pub fn portal() -> Self {
        let mut users = HashMap::new();
        let mut insert = |token: &str, email: &str, name: &str| {
            users.insert(
                token.to_string(),
                AuthUser {
                    email: email.to_string(),
                    name: name.to_string(),
                    picture: String::new(),
                },
            );
        };
        insert(TOKEN_STAFF, STAFF_EMAIL, "Siti Rahmawati");
        insert(TOKEN_STUDENT, STUDENT_EMAIL, "Rina Mahasiswi");
        insert(TOKEN_STUDENT_2, STUDENT_2_EMAIL, "Dimas Pratama");
        insert(TOKEN_ONBOARDING, ONBOARDING_EMAIL, "Budi Baru");
        Self { users }
    }
}

impl TokenVerifier for FakeVerifier {
    async fn verify(&self, id_token: &str) -> anyhow::Result<AuthUser> {
        self.users
            .get(id_token)
            .cloned()
            .ok_or_else(|| AppError::token_expired(auth::TOKEN_INVALID).into())
    }
}

/// Mailer yang menyimpan email di memori agar bisa diperiksa tes.
#[derive(Default)]
pub struct RecordingMailer {
    sent: Mutex<Vec<Mail>>,
}

impl RecordingMailer {
    /// Mailer kosong.
    pub fn new() -> Self {
        Self::default()
    }

    /// Semua email yang sudah "dikirim", berurutan.
    pub fn sent(&self) -> Vec<Mail> {
        self.sent
            .lock()
            .expect("daftar email tes tidak teracuni")
            .clone()
    }
}

impl Mailer for RecordingMailer {
    fn send(&self, mail: &Mail) -> anyhow::Result<()> {
        self.sent
            .lock()
            .expect("daftar email tes tidak teracuni")
            .push(mail.clone());
        Ok(())
    }
}

/// Server uji: API asli di port acak dengan database sementara dan [`FakeVerifier`].
pub struct TestServer {
    /// Basis URL, mis. `http://127.0.0.1:54321`.
    pub url: String,
    /// State aplikasi (database, folder berkas) untuk pemeriksaan langsung.
    pub state: Arc<AppState>,
    /// Email yang sudah dikirim.
    pub mailer: Arc<RecordingMailer>,
    data_dir: tempfile::TempDir,
    task: JoinHandle<()>,
}

impl TestServer {
    /// Menjalankan server uji dengan database kosong dan satu akun staf (`STAFF_EMAIL`).
    pub async fn start() -> Self {
        init_test_logging();
        let data_dir = tempfile::tempdir().expect("folder data sementara");
        let config = Config {
            data_dir: data_dir.path().to_path_buf(),
            google_client_id: String::new(),
            portal_url: PORTAL_URL.to_string(),
            cors_origins: vec![HeaderValue::from_static(ALLOWED_ORIGIN)],
            bind_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            smtp: None,
        };
        let db = db::open(data_dir.path())
            .await
            .expect("membuka database uji");
        db::migrate(&db).await.expect("migrasi database uji");
        settings::seed_defaults(&db)
            .await
            .expect("pengaturan default uji");

        let mailer = Arc::new(RecordingMailer::new());
        let state = Arc::new(AppState::new(
            config,
            db,
            Some(mailer.clone() as Arc<dyn Mailer>),
        ));
        Staff::upsert(&state.db, STAFF_EMAIL, STAFF_NAME, "Admin")
            .await
            .expect("menambahkan staf uji");

        let router = build_router(state.clone(), FakeVerifier::portal());
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind port acak");
        let addr = listener.local_addr().expect("alamat lokal");
        let task = tokio::spawn(async move {
            axum::serve(listener, router)
                .await
                .expect("server uji berjalan sampai dihentikan");
        });

        Self {
            url: format!("http://{addr}"),
            state,
            mailer,
            data_dir,
            task,
        }
    }

    /// Folder data sementara (berisi `lppm_turnitin.db` dan `files/`).
    pub fn data_dir(&self) -> &std::path::Path {
        self.data_dir.path()
    }

    /// HTTP client yang mengirim `Content-Type: text/plain` seperti frontend.
    pub fn client() -> reqwest::Client {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .expect("client HTTP uji")
    }

    /// Memanggil API persis seperti `postApi` di client.ts: `Content-Type: text/plain`.
    pub async fn call(&self, token: &str, action: &str, payload: Value) -> reqwest::Response {
        let body = serde_json::to_vec(&json!({
            "action": action,
            "idToken": token,
            "payload": payload,
        }))
        .expect("body uji bisa diserialisasi");
        Self::client()
            .post(format!("{}{API_PATH}", self.url))
            .header(reqwest::header::CONTENT_TYPE, "text/plain;charset=utf-8")
            .body(body)
            .send()
            .await
            .with_context(|| format!("permintaan {action} gagal terkirim"))
            .expect("permintaan uji terkirim")
    }
}

/// Menampilkan log server uji ke stdout tes bila variabel `TEST_LOG` diisi (mis.
/// `TEST_LOG=debug`); tanpa itu log sama sekali tidak dipasang, seperti produksi tanpa `RUST_LOG`.
fn init_test_logging() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let Some(filter) = std::env::var("TEST_LOG").ok() else {
            return;
        };
        let filter = tracing_subscriber::EnvFilter::new(filter);
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_test_writer()
            .with_target(false)
            .try_init();
    });
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
        // TempDir dihapus saat field-nya jatuh setelah server dihentikan.
    }
}
