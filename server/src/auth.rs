//! Autentikasi: verifikasi ID token Google Sign-In.
//!
//! Signature diverifikasi lokal dengan kunci publik Google (JWKS), tanpa memanggil Google di
//! tiap permintaan; lalu klaim diperiksa berurutan, dan tahap yang gagal menentukan kode error.
//! Bila Google tidak terjangkau tepat saat kunci perlu diperbarui, kunci terakhir yang berhasil
//! diambil masih dipakai sampai 24 jam sejak pengambilan itu.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Context;
use jsonwebtoken::jwk::{AlgorithmParameters, JwkSet};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::Deserialize;
use tracing::{debug, warn};

use crate::error::AppError;
use crate::models::AuthUser;

/// URL kunci publik Google (di-rotasi berkala).
pub const GOOGLE_JWKS_URL: &str = "https://www.googleapis.com/oauth2/v3/certs";

/// Nilai `iss` yang sah untuk ID token Google.
const GOOGLE_ISSUERS: [&str; 2] = ["https://accounts.google.com", "accounts.google.com"];

/// Kunci diambil ulang begitu ada `kid` yang tidak dikenal, atau setua ini.
const KEY_MAX_AGE: Duration = Duration::from_hours(6);

/// Setelah pengambilan ulang gagal (Google tidak terjangkau), kunci yang terakhir berhasil
/// diambil masih dipakai selama ini. JWKS Google biasanya memuat kunci yang tumpang tindih
/// saat rotasi, jadi kunci beberapa jam lalu hampir pasti masih sah; lebih lama dari itu
/// login lebih baik gagal daripada menerima kunci yang mungkin sudah dicabut.
const STALE_KEY_MAX_AGE: Duration = Duration::from_hours(24);

/// Jeda minimal antar percobaan pengambilan ulang, baik yang dipicu `kid` tidak dikenal
/// maupun yang gagal, agar token rusak bertanda `kid` acak atau Google yang bermasalah
/// tidak membuat server meminta Google berulang kali.
const REFETCH_COOLDOWN: Duration = Duration::from_secs(60);

/// Timeout permintaan JWKS.
const JWKS_TIMEOUT: Duration = Duration::from_secs(10);

/// `Token autentikasi Google tidak ditemukan.`
pub const TOKEN_MISSING: &str = "Token autentikasi Google tidak ditemukan.";

/// `Sesi login Google kedaluwarsa atau tidak valid. Silakan masuk ulang.`
pub const TOKEN_INVALID: &str =
    "Sesi login Google kedaluwarsa atau tidak valid. Silakan masuk ulang.";

/// `Token tidak sesuai dengan Client ID portal.`
pub const TOKEN_WRONG_CLIENT: &str = "Token tidak sesuai dengan Client ID portal.";

/// `Email Google belum terverifikasi.`
pub const EMAIL_UNVERIFIED: &str = "Email Google belum terverifikasi.";

/// `Sesi login Google sudah berakhir. Silakan masuk ulang.`
pub const TOKEN_FINISHED: &str = "Sesi login Google sudah berakhir. Silakan masuk ulang.";

/// Memverifikasi ID token Google menjadi identitas pengguna.
pub trait TokenVerifier: Send + Sync {
    /// Memverifikasi `id_token`. Error berupa [`AppError`] dengan kode `UNAUTHORIZED` atau
    /// `TOKEN_EXPIRED`; error lain berarti gangguan internal.
    fn verify(&self, id_token: &str) -> impl Future<Output = anyhow::Result<AuthUser>> + Send;
}

/// Verifier produksi: signature RS256 diverifikasi dengan JWKS Google.
pub struct GoogleVerifier {
    client_id: String,
    jwks_url: String,
    http: reqwest::Client,
    // Durasi disimpan sebagai lapangan, bukan dibaca langsung dari konstantanya, supaya tes
    // bisa mempercepat penuaan tanpa mengubah jam.
    /// Umur cache sebelum kunci diambil ulang ([`KEY_MAX_AGE`]).
    key_max_age: Duration,
    /// Berapa lama kunci lama masih dipakai setelah pengambilan ulang gagal
    /// ([`STALE_KEY_MAX_AGE`]).
    stale_key_max_age: Duration,
    /// Jeda minimal antar percobaan pengambilan ulang ([`REFETCH_COOLDOWN`]).
    refetch_cooldown: Duration,
    keys: Mutex<JwksCache>,
    // std::Mutex di sini hanya disentuh tanpa `.await`; yang boleh melintasi `.await` hanya
    // `refresh_lock` dari tokio.
    refresh_lock: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct JwksCache {
    keys: HashMap<String, DecodingKey>,
    /// Percobaan pengambilan terakhir yang berhasil.
    fetched_at: Option<Instant>,
    /// Percobaan terakhir, apa pun hasilnya: dasar jeda antar percobaan.
    attempted_at: Option<Instant>,
}

impl JwksCache {
    /// Apakah `fetched_at` berumur kurang dari `max_age`.
    fn fetched_within(&self, max_age: Duration) -> bool {
        self.fetched_at.is_some_and(|at| at.elapsed() < max_age)
    }
}

impl GoogleVerifier {
    /// `client_id` harus sama dengan Client ID yang dipakai frontend (`aud` pada token).
    pub fn new(client_id: &str) -> anyhow::Result<Self> {
        anyhow::ensure!(
            !client_id.trim().is_empty(),
            "GOOGLE_CLIENT_ID wajib diisi untuk perintah serve"
        );
        // jsonwebtoken 12 gagal saat decode bila backend kriptonya tidak terpasang; periksa di sini.
        jsonwebtoken::crypto::CryptoProvider::try_get_default()
            .context("backend kripto jsonwebtoken tidak terpasang")?;
        let http = reqwest::Client::builder()
            .timeout(JWKS_TIMEOUT)
            .build()
            .context("membuat HTTP client untuk JWKS")?;
        Ok(Self {
            client_id: client_id.to_string(),
            jwks_url: GOOGLE_JWKS_URL.to_string(),
            http,
            key_max_age: KEY_MAX_AGE,
            stale_key_max_age: STALE_KEY_MAX_AGE,
            refetch_cooldown: REFETCH_COOLDOWN,
            keys: Mutex::new(JwksCache::default()),
            refresh_lock: tokio::sync::Mutex::new(()),
        })
    }

    /// Mengambil JWKS sekarang, agar gangguan jaringan ketahuan saat start.
    pub async fn warm_up(&self) -> anyhow::Result<()> {
        let _refresh = self.refresh_lock.lock().await;
        self.refresh_keys().await
    }

    /// Kunci untuk `kid`; bila belum ada (kid baru atau kunci sudah tua) JWKS diambil ulang.
    /// Satu pengambilan ulang pada satu waktu, agar request lain tidak menabrak Google beramai-ramai.
    async fn key_for(&self, kid: &str) -> anyhow::Result<Option<DecodingKey>> {
        if let Some(key) = self.current_key(kid) {
            return Ok(Some(key));
        }
        let _refresh = self.refresh_lock.lock().await;
        // Tugas lain bisa saja baru saja mengambil ulang selagi ini menunggu giliran.
        if let Some(key) = self.current_key(kid) {
            return Ok(Some(key));
        }
        // Baru saja dicoba tanpa hasil yang lebih baik: jangan meminta Google lagi sebelum
        // jeda habis.
        if self.in_cooldown() {
            // Cache segar berarti percobaan itu berhasil dan `kid` memang tidak ada di JWKS.
            if self.cache_is_fresh() {
                return Ok(None);
            }
            // Percobaan itu gagal: kunci lama masih dipakai bila layak.
            return match self.fallback_key(kid) {
                Some(key) => Ok(Some(key)),
                None => Err(anyhow::anyhow!(
                    "JWKS Google belum terjangkau dan tidak ada kunci cadangan untuk token ini"
                )),
            };
        }
        match self.refresh_keys().await {
            Ok(()) => Ok(self.current_key(kid)),
            Err(error) => match self.fallback_key(kid) {
                Some(key) => {
                    warn!(
                        error = %format!("{error:#}"),
                        "JWKS Google tidak terjangkau; memakai kunci terakhir yang berhasil diambil"
                    );
                    Ok(Some(key))
                }
                // Tanpa kunci cadangan (belum pernah berhasil, atau sudah terlalu tua) token
                // tidak bisa diverifikasi: dilaporkan sebagai gangguan, bukan token rusak.
                None => Err(error),
            },
        }
    }

    /// Kunci `kid` dari cache yang masih segar.
    fn current_key(&self, kid: &str) -> Option<DecodingKey> {
        self.key_if(kid, self.key_max_age)
    }

    /// Kunci `kid` dari cache yang sudah tua atau baru gagal diperbarui, selama umurnya masih
    /// di bawah batas kunci cadangan.
    fn fallback_key(&self, kid: &str) -> Option<DecodingKey> {
        self.key_if(kid, self.stale_key_max_age)
    }

    fn key_if(&self, kid: &str, max_age: Duration) -> Option<DecodingKey> {
        let cache = self.keys.lock().expect("cache JWKS tidak teracuni");
        cache
            .fetched_within(max_age)
            .then(|| cache.keys.get(kid).cloned())
            .flatten()
    }

    fn cache_is_fresh(&self) -> bool {
        let cache = self.keys.lock().expect("cache JWKS tidak teracuni");
        cache.fetched_within(self.key_max_age)
    }

    /// Apakah percobaan pengambilan terakhir (berhasil maupun gagal) masih dalam jeda.
    fn in_cooldown(&self) -> bool {
        let cache = self.keys.lock().expect("cache JWKS tidak teracuni");
        cache
            .attempted_at
            .is_some_and(|at| at.elapsed() < self.refetch_cooldown)
    }

    /// Mengambil JWKS dan menggantikan cache. Baik berhasil maupun gagal, percobaan ini
    /// memulai jeda [`Self::refetch_cooldown`]; saat gagal cache lama tidak disentuh.
    async fn refresh_keys(&self) -> anyhow::Result<()> {
        let fetched = async {
            self.http
                .get(&self.jwks_url)
                .send()
                .await
                .context("mengambil JWKS Google")?
                .error_for_status()
                .context("JWKS Google tidak tersedia")?
                .text()
                .await
                .context("membaca respons JWKS Google")
        }
        .await;
        let installed = fetched.and_then(|body| self.install_keys(&body));
        if installed.is_err() {
            self.keys
                .lock()
                .expect("cache JWKS tidak teracuni")
                .attempted_at = Some(Instant::now());
        }
        installed
    }

    fn install_keys(&self, jwks_json: &str) -> anyhow::Result<()> {
        let set: JwkSet =
            serde_json::from_str(jwks_json).context("JWKS Google tidak dapat dibaca")?;
        let mut keys = HashMap::with_capacity(set.keys.len());
        for jwk in set.keys {
            let AlgorithmParameters::RSA(_) = jwk.algorithm else {
                continue;
            };
            let Some(kid) = jwk.common.key_id.as_deref() else {
                continue;
            };
            match DecodingKey::from_jwk(&jwk) {
                Ok(key) => {
                    keys.insert(kid.to_string(), key);
                }
                Err(e) => debug!(kid, error = %e, "kunci JWKS dilewati"),
            }
        }
        anyhow::ensure!(!keys.is_empty(), "JWKS Google tidak berisi kunci RSA");
        let now = Instant::now();
        *self.keys.lock().expect("cache JWKS tidak teracuni") = JwksCache {
            keys,
            fetched_at: Some(now),
            attempted_at: Some(now),
        };
        Ok(())
    }
}

impl TokenVerifier for GoogleVerifier {
    async fn verify(&self, id_token: &str) -> anyhow::Result<AuthUser> {
        // Signature diperiksa lebih dulu tanpa klaim exp/aud, lalu klaim diperiksa manual dengan
        // urutan ini menentukan kode error yang dikirim.
        let header = decode_header(id_token).map_err(|e| invalid_token(e.into()))?;
        if header.alg != Algorithm::RS256 {
            return Err(invalid_token(anyhow::anyhow!("alg bukan RS256")));
        }
        let Some(kid) = header.kid else {
            return Err(invalid_token(anyhow::anyhow!("kid tidak ada")));
        };
        let Some(key) = self.key_for(&kid).await? else {
            return Err(invalid_token(anyhow::anyhow!("kid tidak dikenal")));
        };

        let mut validation = Validation::new(Algorithm::RS256);
        validation.validate_exp = false;
        validation.validate_aud = false;
        validation.validate_nbf = false;
        validation.required_spec_claims.clear();
        let claims = decode::<GoogleClaims>(id_token, &key, &validation)
            .map_err(|e| invalid_token(e.into()))?
            .claims;

        let now = chrono::Utc::now().timestamp();
        claims.into_user(&self.client_id, now).map_err(Into::into)
    }
}

/// Semua kegagalan verifikasi signature/format dipetakan ke `TOKEN_EXPIRED`, sehingga frontend
/// meminta pengguna masuk ulang. Penyebabnya hanya masuk log.
fn invalid_token(cause: anyhow::Error) -> anyhow::Error {
    debug!(error = %cause, "token Google tidak valid");
    AppError::token_expired(TOKEN_INVALID).into()
}

/// Klaim ID token Google yang dipakai.
#[derive(Debug, Deserialize)]
struct GoogleClaims {
    iss: String,
    aud: Audience,
    exp: i64,
    email: Option<String>,
    email_verified: Option<bool>,
    name: Option<String>,
    picture: Option<String>,
}

/// `aud` boleh string atau array.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

impl GoogleClaims {
    /// Pemeriksaan klaim berurutan: issuer, aud, email terverifikasi, exp.
    fn into_user(self, client_id: &str, now_unix: i64) -> Result<AuthUser, AppError> {
        if !GOOGLE_ISSUERS.contains(&self.iss.as_str()) {
            return Err(AppError::token_expired(TOKEN_INVALID));
        }
        let audience = match &self.aud {
            Audience::One(one) => std::slice::from_ref(one),
            Audience::Many(many) => many,
        };
        if !audience.iter().any(|a| a == client_id) {
            return Err(AppError::unauthorized(TOKEN_WRONG_CLIENT));
        }

        let email = self
            .email
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        if self.email_verified != Some(true) || email.is_empty() {
            return Err(AppError::unauthorized(EMAIL_UNVERIFIED));
        }
        if self.exp <= now_unix {
            return Err(AppError::token_expired(TOKEN_FINISHED));
        }

        let name = match self.name {
            // `info.name ? String(info.name).trim() : ...`: dicek sebelum di-trim, seperti JS.
            Some(raw) if !raw.is_empty() => raw.trim().to_string(),
            _ => email.split('@').next().unwrap_or_default().to_string(),
        };
        Ok(AuthUser {
            email,
            name,
            picture: self.picture.unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use jsonwebtoken::{EncodingKey, Header, encode};
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use crate::error::ErrorCode;

    use super::*;

    // Kunci RSA sekali pakai untuk tes saja (dibuat 2026-12-04, tidak dipakai di mana pun).
    const TEST_PRIVATE_KEY: &str = include_str!("../tests/fixtures/rsa_test_key.pem");
    const TEST_JWK: &str = include_str!("../tests/fixtures/rsa_test_jwk.json");
    const CLIENT_ID: &str = "test-client-id.apps.googleusercontent.com";
    const KID: &str = "test-key";

    fn jwks_json() -> String {
        let key: serde_json::Value = serde_json::from_str(TEST_JWK).expect("fixture JWK valid");
        json!({ "keys": [key] }).to_string()
    }

    fn verifier() -> GoogleVerifier {
        let verifier = GoogleVerifier::new(CLIENT_ID).expect("client id terisi");
        verifier
            .install_keys(&jwks_json())
            .expect("JWKS fixture valid");
        verifier
    }

    fn sign(kid: &str, alg: Algorithm, claims: &serde_json::Value) -> String {
        let mut header = Header::new(alg);
        header.kid = Some(kid.to_string());
        let key = EncodingKey::from_rsa_pem(TEST_PRIVATE_KEY.as_bytes()).expect("kunci tes valid");
        encode(&header, claims, &key).expect("signing berhasil")
    }

    fn claims(exp: i64) -> serde_json::Value {
        json!({
            "iss": "https://accounts.google.com",
            "aud": CLIENT_ID,
            "exp": exp,
            "email": "Rina.Mahasiswi@untara.ac.id",
            "email_verified": true,
            "name": " Rina Mahasiswi ",
            "picture": "https://lh3.googleusercontent.com/rina"
        })
    }

    fn valid_token() -> String {
        sign(
            KID,
            Algorithm::RS256,
            &claims(chrono::Utc::now().timestamp() + 3600),
        )
    }

    fn rejection(result: anyhow::Result<AuthUser>) -> AppError {
        let err = result.expect_err("token harus ditolak");
        err.chain()
            .find_map(|cause| cause.downcast_ref::<AppError>().cloned())
            .unwrap_or_else(|| panic!("bukan AppError: {err:#}"))
    }

    /// Server HTTP kecil yang selalu menjawab `body` (sampai tes selesai) dan menghitung
    /// berapa kali diminta.
    struct MockJwks {
        url: String,
        hits: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl MockJwks {
        /// Jumlah permintaan yang sudah dilayani.
        fn hits(&self) -> usize {
            self.hits.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    async fn serve(body: String) -> MockJwks {
        serve_status(200, body).await
    }

    /// Seperti [`serve`], tetapi dengan kode status bebas (mis. 500 untuk gangguan).
    async fn serve_status(status: u16, body: String) -> MockJwks {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind port acak");
        let addr = listener.local_addr().expect("alamat lokal");
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&hits);
        tokio::spawn(async move {
            // Melayani permintaan sampai listener dibuang bersama tes.
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                counter.fetch_add(1, Ordering::SeqCst);
                let mut request = [0_u8; 4096];
                let _size = socket.read(&mut request).await;
                let response = format!(
                    "HTTP/1.1 {status} Status\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _written = socket.write_all(response.as_bytes()).await;
            }
        });
        MockJwks {
            url: format!("http://{addr}/certs"),
            hits,
        }
    }

    #[tokio::test]
    async fn valid_token_yields_user_with_normalized_identity() {
        let user = verifier()
            .verify(&valid_token())
            .await
            .expect("token valid diterima");
        assert_eq!(
            user,
            AuthUser {
                email: "rina.mahasiswi@untara.ac.id".to_string(),
                name: "Rina Mahasiswi".to_string(),
                picture: "https://lh3.googleusercontent.com/rina".to_string(),
            }
        );
    }

    #[tokio::test]
    async fn token_for_another_client_id_is_unauthorized() {
        let mut claims = claims(chrono::Utc::now().timestamp() + 3600);
        claims["aud"] = json!("aplikasi-lain.apps.googleusercontent.com");
        let err = rejection(
            verifier()
                .verify(&sign(KID, Algorithm::RS256, &claims))
                .await,
        );
        assert_eq!(err.code, ErrorCode::Unauthorized);
        assert_eq!(err.message, TOKEN_WRONG_CLIENT);
    }

    #[tokio::test]
    async fn unverified_or_missing_email_is_unauthorized() {
        let now = chrono::Utc::now().timestamp() + 3600;
        let mut unverified = claims(now);
        unverified["email_verified"] = json!(false);
        let err = rejection(
            verifier()
                .verify(&sign(KID, Algorithm::RS256, &unverified))
                .await,
        );
        assert_eq!(err.code, ErrorCode::Unauthorized);
        assert_eq!(err.message, EMAIL_UNVERIFIED);

        let mut no_email = claims(now);
        no_email.as_object_mut().expect("objek").remove("email");
        let err = rejection(
            verifier()
                .verify(&sign(KID, Algorithm::RS256, &no_email))
                .await,
        );
        assert_eq!(err.message, EMAIL_UNVERIFIED);
    }

    #[tokio::test]
    async fn expired_token_is_token_expired() {
        let token = sign(
            KID,
            Algorithm::RS256,
            &claims(chrono::Utc::now().timestamp() - 5),
        );
        let err = rejection(verifier().verify(&token).await);
        assert_eq!(err.code, ErrorCode::TokenExpired);
        assert_eq!(err.message, TOKEN_FINISHED);
    }

    #[tokio::test]
    async fn tampered_unknown_or_wrongly_signed_token_is_invalid() {
        let verifier = verifier();

        let valid = valid_token();
        let tampered = format!("{}AAAA", &valid[..valid.len() - 4]);
        let err = rejection(verifier.verify(&tampered).await);
        assert_eq!(err.code, ErrorCode::TokenExpired);
        assert_eq!(err.message, TOKEN_INVALID);

        let err = rejection(verifier.verify("bukan-jwt").await);
        assert_eq!(err.message, TOKEN_INVALID);

        let err = rejection(
            verifier
                .verify(&sign(
                    "kid-lain",
                    Algorithm::RS256,
                    &claims(chrono::Utc::now().timestamp() + 3600),
                ))
                .await,
        );
        assert_eq!(err.message, TOKEN_INVALID, "kid tidak ada di JWKS");

        let err = rejection(
            verifier
                .verify(&sign(
                    KID,
                    Algorithm::RS384,
                    &claims(chrono::Utc::now().timestamp() + 3600),
                ))
                .await,
        );
        assert_eq!(err.message, TOKEN_INVALID, "hanya RS256");
    }

    #[tokio::test]
    async fn issuer_must_be_google() {
        let mut claims = claims(chrono::Utc::now().timestamp() + 3600);
        claims["iss"] = json!("https://evil.example");
        let err = rejection(
            verifier()
                .verify(&sign(KID, Algorithm::RS256, &claims))
                .await,
        );
        assert_eq!(err.code, ErrorCode::TokenExpired);
        assert_eq!(err.message, TOKEN_INVALID);

        claims["iss"] = json!("accounts.google.com");
        assert!(
            verifier()
                .verify(&sign(KID, Algorithm::RS256, &claims))
                .await
                .is_ok(),
            "bentuk tanpa skema juga sah"
        );
    }

    #[tokio::test]
    async fn missing_name_falls_back_to_email_local_part() {
        let mut claims = claims(chrono::Utc::now().timestamp() + 3600);
        claims.as_object_mut().expect("objek").remove("name");
        claims.as_object_mut().expect("objek").remove("picture");
        let user = verifier()
            .verify(&sign(KID, Algorithm::RS256, &claims))
            .await
            .expect("token valid");
        assert_eq!(user.name, "rina.mahasiswi");
        assert_eq!(user.picture, "");
    }

    #[tokio::test]
    async fn keys_are_fetched_on_demand_and_unknown_kid_stays_invalid() {
        let mut verifier = GoogleVerifier::new(CLIENT_ID).expect("client id terisi");
        verifier.jwks_url = serve(jwks_json()).await.url;

        // Cache masih kosong: verifikasi pertama mengambil JWKS dari server.
        let user = verifier.verify(&valid_token()).await.expect("JWKS diambil");
        assert_eq!(user.email, "rina.mahasiswi@untara.ac.id");

        // Setelah diambil, kunci dipakai dari cache.
        assert!(verifier.verify(&valid_token()).await.is_ok());

        let unknown = sign(
            "kid-yang-tidak-ada",
            Algorithm::RS256,
            &claims(chrono::Utc::now().timestamp() + 3600),
        );
        let err = rejection(verifier.verify(&unknown).await);
        assert_eq!(err.message, TOKEN_INVALID);
    }

    #[tokio::test]
    async fn unknown_kid_causes_at_most_one_refetch_per_cooldown() {
        let mut verifier = GoogleVerifier::new(CLIENT_ID).expect("client id terisi");
        let jwks = serve(jwks_json()).await;
        verifier.jwks_url = jwks.url.clone();
        let exp = chrono::Utc::now().timestamp() + 3600;

        for kid in ["asal-1", "asal-2", "asal-3"] {
            let err = rejection(
                verifier
                    .verify(&sign(kid, Algorithm::RS256, &claims(exp)))
                    .await,
            );
            assert_eq!(err.message, TOKEN_INVALID, "{kid}");
        }
        assert_eq!(
            jwks.hits(),
            1,
            "token rusak tidak boleh memicu pengambilan JWKS berulang kali"
        );

        // Kunci yang sah ikut terambil pada pengambilan pertama dan langsung dipakai.
        assert!(verifier.verify(&valid_token()).await.is_ok());
        assert_eq!(jwks.hits(), 1);
    }

    #[tokio::test]
    async fn rotated_key_is_picked_up_by_refetching_jwks() {
        let mut verifier = GoogleVerifier::new(CLIENT_ID).expect("client id terisi");
        verifier
            .install_keys(&json!({ "keys": [] }).to_string())
            .expect_err("tanpa kunci RSA ditolak");
        verifier.jwks_url = serve(jwks_json()).await.url;

        // Cache tidak punya kunci apa pun; verifikasi memicu pengambilan ulang lalu berhasil.
        let user = verifier
            .verify(&valid_token())
            .await
            .expect("JWKS diambil ulang");
        assert_eq!(user.email, "rina.mahasiswi@untara.ac.id");
    }

    #[tokio::test]
    async fn unreachable_jwks_is_an_internal_error_not_a_token_problem() {
        let mut verifier = GoogleVerifier::new(CLIENT_ID).expect("client id terisi");
        // Port 9 (discard): hampir pasti ditolak, jadi tidak ada jaringan sungguhan yang disentuh.
        verifier.jwks_url = "http://127.0.0.1:9/certs".to_string();
        let err = verifier
            .verify(&valid_token())
            .await
            .expect_err("JWKS tidak terjangkau");
        assert!(
            err.chain()
                .all(|cause| cause.downcast_ref::<AppError>().is_none()),
            "bukan AppError: {err:#}"
        );
    }

    /// Verifier yang kuncinya selalu dianggap tua, jadi setiap verifikasi ingin mengambil
    /// ulang JWKS; jeda antar percobaan dimatikan.
    fn aging_verifier() -> GoogleVerifier {
        let mut verifier = verifier();
        verifier.key_max_age = Duration::ZERO;
        verifier.refetch_cooldown = Duration::ZERO;
        verifier
    }

    fn is_internal_error(result: anyhow::Result<AuthUser>) -> bool {
        match result {
            Ok(_) => false,
            Err(err) => err
                .chain()
                .all(|cause| cause.downcast_ref::<AppError>().is_none()),
        }
    }

    #[tokio::test]
    async fn unreachable_jwks_falls_back_to_the_last_fetched_keys() {
        let mut verifier = aging_verifier();
        verifier.jwks_url = "http://127.0.0.1:9/certs".to_string();

        // Sebelum ada kunci cadangan: ini gagal sebagai gangguan internal (tes di atas).
        let user = verifier
            .verify(&valid_token())
            .await
            .expect("kunci lama dipakai selama Google tidak terjangkau");
        assert_eq!(user.email, "rina.mahasiswi@untara.ac.id");

        // Dengan kunci cadangan pun, klaim tetap diperiksa seperti biasa.
        let err = rejection(
            verifier
                .verify(&sign(
                    KID,
                    Algorithm::RS256,
                    &claims(chrono::Utc::now().timestamp() - 5),
                ))
                .await,
        );
        assert_eq!(err.message, TOKEN_FINISHED);

        // `kid` yang tidak ada di cache tidak diterima, dan dilaporkan sebagai gangguan
        // (bukan token rusak): bisa saja itu kunci baru yang belum terambil.
        let unknown = sign(
            "kid-lain",
            Algorithm::RS256,
            &claims(chrono::Utc::now().timestamp() + 3600),
        );
        assert!(is_internal_error(verifier.verify(&unknown).await));
    }

    #[tokio::test]
    async fn keys_older_than_the_stale_limit_are_not_used() {
        let mut verifier = aging_verifier();
        verifier.stale_key_max_age = Duration::ZERO;
        verifier.jwks_url = "http://127.0.0.1:9/certs".to_string();
        assert!(is_internal_error(verifier.verify(&valid_token()).await));
    }

    #[tokio::test]
    async fn failed_refetches_are_not_repeated_within_the_cooldown() {
        let mut verifier = aging_verifier();
        let jwks = serve_status(500, "sedang gangguan".to_string()).await;
        verifier.jwks_url = jwks.url.clone();

        // Percobaan pertama benar-benar menghubungi Google, gagal, lalu memakai kunci lama.
        let user = verifier
            .verify(&valid_token())
            .await
            .expect("kunci lama dipakai saat Google gagal");
        assert_eq!(user.email, "rina.mahasiswi@untara.ac.id");
        assert_eq!(jwks.hits(), 1);

        // Kegagalan itu memulai jeda: permintaan berikutnya tidak menghubungi Google lagi.
        verifier.refetch_cooldown = REFETCH_COOLDOWN;
        for _ in 0..3 {
            assert!(
                verifier.verify(&valid_token()).await.is_ok(),
                "kunci lama tetap dipakai selama jeda"
            );
        }
        assert_eq!(jwks.hits(), 1, "percobaan yang gagal juga memulai jeda");

        // Setelah jeda habis Google dicoba lagi (masih gagal, kunci lama tetap dipakai).
        verifier.refetch_cooldown = Duration::ZERO;
        assert!(verifier.verify(&valid_token()).await.is_ok());
        assert_eq!(jwks.hits(), 2);
    }

    #[tokio::test]
    async fn a_rotated_key_is_picked_up_once_the_cooldown_passes() {
        let mut verifier = verifier();
        // JWKS "baru": kunci yang sama, `kid` berbeda.
        let mut jwk: serde_json::Value = serde_json::from_str(TEST_JWK).expect("fixture JWK valid");
        jwk["kid"] = json!("kunci-baru");
        let jwks = serve(json!({ "keys": [jwk] }).to_string()).await;
        verifier.jwks_url = jwks.url.clone();
        let exp = chrono::Utc::now().timestamp() + 3600;
        let rotated = sign("kunci-baru", Algorithm::RS256, &claims(exp));

        // Kunci baru saja dipasang: masih dalam jeda, jadi Google belum diminta.
        let err = rejection(verifier.verify(&rotated).await);
        assert_eq!(err.message, TOKEN_INVALID);
        assert_eq!(jwks.hits(), 0);

        // Setelah jeda: JWKS diambil, token bertanda kunci baru diterima.
        verifier.refetch_cooldown = Duration::ZERO;
        let user = verifier.verify(&rotated).await.expect("kunci baru diambil");
        assert_eq!(user.email, "rina.mahasiswi@untara.ac.id");
        assert_eq!(jwks.hits(), 1);

        // Token bertanda kunci lama kini tidak dikenal.
        let err = rejection(verifier.verify(&valid_token()).await);
        assert_eq!(err.message, TOKEN_INVALID);
    }

    #[test]
    fn new_rejects_empty_client_id() {
        assert!(GoogleVerifier::new("  ").is_err());
    }
}
