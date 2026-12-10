//! Lapisan HTTP: satu endpoint `POST /api` yang menerima `{action, idToken, payload}`, dan
//! `GET /api` untuk health.
//!
//! Kontrak yang diandalkan client.ts:
//! - error aplikasi selalu HTTP 200 dengan `{ok: false, error: {code, message}}`;
//! - body dikirim sebagai `Content-Type: text/plain`, jadi tidak dipakai extractor `Json` axum
//!   (menolak content-type itu);
//! - frontend di Cloudflare Pages berada di origin lain, sehingga CORS wajib.

use std::sync::Arc;
use std::time::Instant;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{Method, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tower_http::cors::CorsLayer;
use tower_http::trace::{DefaultMakeSpan, DefaultOnResponse, TraceLayer};
use tracing::{debug, error, warn};

use crate::actions;
use crate::auth::{self, TokenVerifier};
use crate::config::Config;
use crate::error::{AppError, ErrorCode, INTERNAL_ERROR_MESSAGE};
use crate::files::FileStore;
use crate::mail::{Mail, Mailer};
use crate::settings::Settings;
use crate::util;

/// Path endpoint API.
pub const API_PATH: &str = "/api";

/// Batas body permintaan. Unggahan sah terbesar adalah pengajuan baru: naskah 10 MiB ditambah
/// surat lampiran PDF 5 MiB (±20 MiB sebagai base64); batas bawaan axum (2 MiB) akan menolaknya,
/// dan sisa ruang menjaga error "melebihi batas" dari unggahan yang sedikit over tetap datang
/// dari validasi aplikasi yang pesannya lebih ramah. Jangan melonggarkan batas ini tanpa alasan:
/// body dibaca dan disimpan di memori sebelum token diperiksa, jadi siapa pun bisa memintanya
/// tanpa login. Harus sama dengan `max_size` pada Caddyfile.
pub const MAX_BODY_BYTES: usize = 24 * 1024 * 1024;

/// Nama layanan pada respons health.
const SERVICE_NAME: &str = "Portal Layanan Cek Turnitin LPPM API";

const JSON_CONTENT_TYPE: &str = "application/json; charset=utf-8";

/// Status bersama semua handler: database, konfigurasi, folder berkas, dan pengirim email.
pub struct AppState {
    /// Koneksi SQLite.
    pub db: SqlitePool,
    /// Konfigurasi dari environment.
    pub config: Config,
    /// Penyimpanan berkas di `DATA_DIR/files`.
    pub files: FileStore,
    /// Pengirim email; `None` bila `SMTP_HOST` tidak diisi (email tidak dikirim).
    pub mailer: Option<Arc<dyn Mailer>>,
}

impl AppState {
    /// Membangun state dari konfigurasi dan koneksi database yang sudah termigrasi.
    pub fn new(config: Config, db: SqlitePool, mailer: Option<Arc<dyn Mailer>>) -> Self {
        let files = FileStore::new(config.data_dir.join("files"));
        Self {
            db,
            config,
            files,
            mailer,
        }
    }

    /// Tautan portal untuk email notifikasi.
    pub fn portal_url(&self) -> &str {
        &self.config.portal_url
    }

    /// Mengirim email di background setelah aksi berhasil. Kegagalan hanya dicatat: aksi portal
    /// tetap sukses (fail-soft).
    pub fn send_mail(&self, mail: Mail) {
        let Some(mailer) = self.mailer.clone() else {
            debug!(subject = %mail.subject, "SMTP tidak dikonfigurasi; email tidak dikirim");
            return;
        };
        tokio::spawn(async move {
            // Subject hanya berisi ID tiket, aman untuk log; alamat tujuan tidak dicatat.
            let subject = mail.subject.clone();
            let result = util::run_blocking(move || mailer.send(&mail)).await;
            if let Err(e) = result {
                warn!(subject, error = %format!("{e:#}"), "gagal mengirim email notifikasi");
            }
        });
    }
}

/// Router HTTP: `GET/POST /api` dengan CORS, batas body, dan pelacakan permintaan.
pub fn build_router<V: TokenVerifier + 'static>(state: Arc<AppState>, verifier: V) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(state.config.cors_origins.clone())
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([header::CONTENT_TYPE]);
    let trace = TraceLayer::new_for_http()
        .make_span_with(DefaultMakeSpan::new().include_headers(false))
        .on_response(DefaultOnResponse::new());

    Router::new()
        .route(API_PATH, get(health).post(api::<V>))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(cors)
        .layer(trace)
        .with_state((state, Arc::new(verifier)))
}

/// Isi permintaan apa adanya. Field dibaca satu per satu seperti akses properti JavaScript:
/// field yang absen adalah `undefined`, dan body JSON yang bukan objek (mis. `"abc"` atau `[]`)
/// juga berarti semua field kosong, bukan error deserialisasi.
struct ApiRequest {
    action: Value,
    id_token: Value,
    payload: Value,
}

impl ApiRequest {
    /// Body `null` tidak punya field yang bisa dibaca → `INTERNAL_ERROR`.
    ///
    /// Field diambil kepemilikannya dan sisanya dibuang, supaya body yang besar tidak ikut
    /// tertahan di memori selama permintaan diproses.
    fn from_json(body: Value) -> anyhow::Result<Self> {
        if body.is_null() {
            return Err(anyhow::anyhow!("body permintaan adalah null"));
        }
        let mut fields = match body {
            Value::Object(fields) => fields,
            // Bukan objek: tidak punya field sama sekali, seperti akses properti JS.
            _ => serde_json::Map::new(),
        };
        // Field yang absen adalah `undefined`.
        Ok(Self {
            action: fields.remove("action").unwrap_or(Value::Null),
            id_token: fields.remove("idToken").unwrap_or(Value::Null),
            payload: fields.remove("payload").unwrap_or(Value::Null),
        })
    }
}

async fn health() -> Response {
    json_response(json!({
        "ok": true,
        "service": SERVICE_NAME,
        "timestamp": crate::time::to_iso(crate::time::now()),
    }))
}

async fn api<V: TokenVerifier>(
    State((state, verifier)): State<(Arc<AppState>, Arc<V>)>,
    body: Bytes,
) -> Response {
    let started = Instant::now();
    // Body diserahkan utuh kepada `process_request`, yang melepas buffer-nya begitu selesai
    // dibaca. Pegangan `Bytes` lain di sini akan menahan buffer itu (bisa 16 MiB) sampai
    // respons selesai, padahal aksi unggahan sedang memakai memori untuk isinya.
    let bytes = body.len();
    let outcome = process_request(&state, verifier.as_ref(), body).await;
    match outcome {
        Ok(data) => {
            debug!(
                elapsed_ms = elapsed_ms(started),
                bytes, "permintaan API sukses"
            );
            json_response(json!({ "ok": true, "data": data }))
        }
        Err(err) => {
            let (code, message) = app_error(&err);
            if code == ErrorCode::Internal {
                error!(
                    error = format!("{err:#}"),
                    elapsed_ms = elapsed_ms(started),
                    "error internal saat memproses permintaan"
                );
            } else {
                debug!(
                    code = code.as_str(),
                    elapsed_ms = elapsed_ms(started),
                    "permintaan API ditolak"
                );
            }
            json_response(
                json!({ "ok": false, "error": { "code": code.as_str(), "message": message } }),
            )
        }
    }
}

fn elapsed_ms(started: Instant) -> u128 {
    started.elapsed().as_millis()
}

/// Urutan pemeriksaan: body → action → token → pengaturan → domain → aksi.
///
/// Isi body tidak dipercaya sampai token terverifikasi: sebelum itu body hanya dibaca (dengan
/// jumlah nilai JSON dibatasi, lihat [`util::MAX_JSON_VALUES`]) dan tidak ada teksnya yang
/// disalin atau diteruskan. Buffer body sendiri sudah dilepas begitu selesai dibaca.
async fn process_request<V: TokenVerifier>(
    state: &AppState,
    verifier: &V,
    body: Bytes,
) -> anyhow::Result<Value> {
    if body.is_empty() {
        return Err(AppError::bad_request("Payload kosong.").into());
    }
    let request = ApiRequest::from_json(util::parse_json(body).await?)?;

    // `if (!action)` → BAD_REQUEST; nilai non-string yang truthy tetap diteruskan ke aksi.
    if !util::is_truthy(&request.action) {
        return Err(AppError::bad_request("Parameter action wajib diisi.").into());
    }
    let ApiRequest {
        action,
        id_token: id_token_value,
        mut payload,
    } = request;

    // `if (!idToken || typeof idToken !== 'string')`
    let id_token = match id_token_value {
        Value::String(token) if !token.is_empty() => token,
        _ => return Err(AppError::unauthorized(auth::TOKEN_MISSING).into()),
    };
    let user = verifier.verify(&id_token).await?;

    let settings = Settings::load(&state.db).await?;
    if !settings.domain_diizinkan.is_empty() {
        let allowed = settings.allowed_domains();
        let domain = user.email.split('@').nth(1).unwrap_or_default();
        if !allowed.is_empty() && !allowed.contains(&domain.to_lowercase()) {
            return Err(AppError::new(
                ErrorCode::DomainRestricted,
                format!(
                    "Akses dibatasi hanya untuk akun Google domain: {}",
                    allowed.join(", ")
                ),
            )
            .into());
        }
    }

    let action = util::text(Some(&action));
    // `payload || {}`: nilai falsy menjadi objek kosong.
    if !util::is_truthy(&payload) {
        payload = json!({});
    }
    actions::dispatch(state, &user, &action, &mut payload, &settings).await
}

/// Kunci tulis database masih dipegang permintaan lain setelah waktu tunggu habis.
pub const BUSY_MESSAGE: &str =
    "Server sedang sibuk memproses antrean. Silakan coba beberapa detik lagi.";

/// Error yang dikirim ke klien: [`AppError`] pertama di rantai penyebab, `BUSY` bila SQLite
/// masih memegang kunci tulis setelah waktu tunggu habis, atau `INTERNAL_ERROR` generik.
/// Detail error internal tidak dikirim, hanya dicatat di log.
pub fn app_error(err: &anyhow::Error) -> (ErrorCode, String) {
    for cause in err.chain() {
        if let Some(app) = cause.downcast_ref::<AppError>() {
            return (app.code, app.message.clone());
        }
        if let Some(sqlx::Error::Database(db)) = cause.downcast_ref::<sqlx::Error>()
            && is_database_busy(db.as_ref())
        {
            return (ErrorCode::Busy, BUSY_MESSAGE.to_string());
        }
    }
    (ErrorCode::Internal, INTERNAL_ERROR_MESSAGE.to_string())
}

/// `SQLITE_BUSY` (5) atau `SQLITE_LOCKED` (6). sqlx melaporkan kode extended-nya (mis. 773 =
/// waktu tunggu kunci habis), jadi hanya 8 bit terendah yang dibandingkan.
fn is_database_busy(db: &(dyn sqlx::error::DatabaseError + 'static)) -> bool {
    let primary = db
        .code()
        .and_then(|code| code.parse::<i32>().ok())
        .map(|code| code & 0xff);
    matches!(primary, Some(5 | 6))
}

fn json_response(body: Value) -> Response {
    let bytes = serde_json::to_vec(&body).expect("serde_json::Value selalu bisa diserialisasi");
    ([(header::CONTENT_TYPE, JSON_CONTENT_TYPE)], bytes).into_response()
}

#[cfg(test)]
mod tests {
    use sqlx::Connection;
    use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};

    use super::*;

    #[test]
    fn request_fields_are_read_like_javascript_property_access() {
        let request = ApiRequest::from_json(json!({
            "action": "getBootstrap", "idToken": "t", "payload": { "a": 1 }, "lain": true
        }))
        .expect("objek JSON diterima");
        assert_eq!(request.action, json!("getBootstrap"));
        assert_eq!(request.id_token, json!("t"));
        assert_eq!(request.payload, json!({ "a": 1 }));

        // Field absen = `undefined`; body non-objek tidak punya field sama sekali.
        for body in [json!({}), json!([]), json!("abc"), json!(7)] {
            let request = ApiRequest::from_json(body.clone()).expect("bukan null");
            assert_eq!(request.action, Value::Null, "{body}");
            assert_eq!(request.id_token, Value::Null, "{body}");
            assert_eq!(request.payload, Value::Null, "{body}");
        }

        // `null` tidak punya field yang bisa dibaca.
        assert!(ApiRequest::from_json(json!(null)).is_err());

        // Field dibaca apa adanya, termasuk nilai yang bukan string.
        let request = ApiRequest::from_json(json!({ "action": 12, "payload": 0 }))
            .expect("objek JSON diterima");
        assert_eq!(request.action, json!(12));
        assert_eq!(request.payload, json!(0));
    }

    #[test]
    fn app_error_returns_first_app_error_in_the_chain() {
        let err = AppError::new(ErrorCode::NotFound, "Tiket tidak ditemukan.").into();
        assert_eq!(
            app_error(&err),
            (ErrorCode::NotFound, "Tiket tidak ditemukan.".to_string())
        );
    }

    #[test]
    fn errors_without_app_error_become_generic_internal_error() {
        let err = anyhow::anyhow!("disk penuh di /var/lib/lppm").context("menyimpan tiket");
        let (code, message) = app_error(&err);
        assert_eq!(code, ErrorCode::Internal);
        assert_eq!(message, INTERNAL_ERROR_MESSAGE);
        assert!(!message.contains("/var/lib"), "path internal tidak bocor");
    }

    /// Error SQLite sungguhan: satu koneksi menahan kunci tulis, koneksi lain langsung gagal
    /// mengambil kunci yang sama.
    async fn lock_error_from_second_connection(lock_statement: &'static str) -> anyhow::Error {
        use std::time::Duration;

        let dir = tempfile::tempdir().expect("folder sementara");
        let path = dir.path().join("busy.db");
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true);
        let mut holder = SqliteConnection::connect_with(&options)
            .await
            .expect("membuka koneksi pemegang kunci");
        sqlx::query(lock_statement)
            .execute(&mut holder)
            .await
            .expect("mengambil kunci tulis");
        // Tanpa waktu tunggu: kunci yang dipegang koneksi lain langsung dilaporkan sibuk.
        let impatient = SqliteConnectOptions::new()
            .filename(&path)
            .busy_timeout(Duration::ZERO);
        let mut second = SqliteConnection::connect_with(&impatient)
            .await
            .expect("membuka koneksi kedua");
        sqlx::query("BEGIN IMMEDIATE")
            .execute(&mut second)
            .await
            .expect_err("kunci tulis sedang dipegang koneksi lain")
            .into()
    }

    #[tokio::test]
    async fn locked_database_is_reported_as_busy() {
        for lock_statement in ["BEGIN IMMEDIATE", "BEGIN EXCLUSIVE"] {
            let err = lock_error_from_second_connection(lock_statement).await;
            assert_eq!(
                app_error(&err),
                (ErrorCode::Busy, BUSY_MESSAGE.to_string()),
                "kunci: {lock_statement}; error: {err:#}"
            );
        }

        // Kesalahan database lain tetap INTERNAL_ERROR generik.
        let mut connection = SqliteConnection::connect_with(&SqliteConnectOptions::new())
            .await
            .expect("database di memori");
        let err = anyhow::Error::from(
            sqlx::query("SELECT * FROM tabel_yang_tidak_ada")
                .execute(&mut connection)
                .await
                .expect_err("tabel tidak ada"),
        );
        let (code, message) = app_error(&err);
        assert_eq!(code, ErrorCode::Internal);
        assert_eq!(message, INTERNAL_ERROR_MESSAGE);
    }
}
