//! Error yang dikembalikan ke frontend sebagai `error.code` dan `error.message`.
//!
//! Kode dan pesannya adalah kontrak dengan frontend:
//! [client.ts](../../../src/lib/api/client.ts) hanya menampilkan `message` apa adanya dan
//! meng-branch pada `code` tertentu (`TOKEN_EXPIRED`, `BUSY`).

use std::fmt;

/// Kode error aplikasi. Nama wire-nya adalah `code` pada envelope respons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorCode {
    BadRequest,
    UnknownAction,
    Unauthorized,
    TokenExpired,
    Forbidden,
    NotFound,
    Validation,
    InvalidState,
    ProfileRequired,
    QueueLimitReached,
    RevisionLimitReached,
    DomainRestricted,
    /// Database sibuk setelah waktu tunggu habis; frontend mencoba ulang sekali.
    Busy,
    Internal,
    Config,
}

impl ErrorCode {
    /// Nama kode yang dikirim ke frontend.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BadRequest => "BAD_REQUEST",
            Self::UnknownAction => "UNKNOWN_ACTION",
            Self::Unauthorized => "UNAUTHORIZED",
            Self::TokenExpired => "TOKEN_EXPIRED",
            Self::Forbidden => "FORBIDDEN",
            Self::NotFound => "NOT_FOUND",
            Self::Validation => "VALIDATION_ERROR",
            Self::InvalidState => "INVALID_STATE",
            Self::ProfileRequired => "PROFILE_REQUIRED",
            Self::QueueLimitReached => "QUEUE_LIMIT_REACHED",
            Self::RevisionLimitReached => "REVISION_LIMIT_REACHED",
            Self::DomainRestricted => "DOMAIN_RESTRICTED",
            Self::Busy => "BUSY",
            Self::Internal => "INTERNAL_ERROR",
            Self::Config => "CONFIG_ERROR",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Pesan `INTERNAL_ERROR`: sengaja generik, karena pesan error mentah membocorkan detail
/// internal di server publik; penyebab aslinya hanya masuk log.
pub const INTERNAL_ERROR_MESSAGE: &str = "Terjadi kesalahan pada server.";

/// Error aplikasi: selalu dikirim ke klien dengan HTTP 200 dan `{ok: false, error: {code, message}}`.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct AppError {
    /// Kode yang dibaca frontend.
    pub code: ErrorCode,
    /// Pesan yang ditampilkan frontend apa adanya.
    pub message: String,
}

impl AppError {
    /// Membuat error dengan kode dan pesan apa adanya.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// `INTERNAL_ERROR` dengan pesan generik.
    pub fn internal() -> Self {
        Self::new(ErrorCode::Internal, INTERNAL_ERROR_MESSAGE)
    }

    /// `BAD_REQUEST` (permintaan tidak bisa dibaca).
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::BadRequest, message)
    }

    /// `VALIDATION_ERROR` (input dari pengguna tidak valid).
    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Validation, message)
    }

    /// `UNAUTHORIZED` (token tidak sah untuk portal ini).
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Unauthorized, message)
    }

    /// `TOKEN_EXPIRED` (pengguna harus masuk ulang Google).
    pub fn token_expired(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::TokenExpired, message)
    }
}
