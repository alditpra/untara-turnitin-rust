//! Profil mahasiswa (onboarding dan edit).

use serde_json::Value;

use super::{bootstrap, limits, text_field};
use crate::error::{AppError, ErrorCode};
use crate::http::AppState;
use crate::models::{AuthUser, Staff};
use crate::settings::Settings;
use crate::time;
use crate::util;

/// Semua field wajib.
const REQUIRED_MESSAGE: &str = "Nama Lengkap, NIM, Program Studi, dan No. WhatsApp wajib diisi.";
/// Nomor WhatsApp tidak sah.
const INVALID_WHATSAPP_MESSAGE: &str =
    "Format No. WhatsApp tidak valid. Gunakan nomor aktif Indonesia (contoh: 081234567890).";

pub async fn save_profile(
    state: &AppState,
    user: &AuthUser,
    payload: &mut Value,
    settings: &Settings,
) -> anyhow::Result<Value> {
    if Staff::load_active(&state.db, &user.email).await?.is_some() {
        return Err(AppError::new(
            ErrorCode::Forbidden,
            "Akun Admin LPPM tidak menggunakan profil mahasiswa.",
        )
        .into());
    }

    let nama_lengkap = text_field(payload, "namaLengkap", limits::NAMA)?;
    let nim = text_field(payload, "nim", limits::NIM)?;
    let prodi = text_field(payload, "prodi", limits::PRODI)?;
    let no_whatsapp = util::normalize_whatsapp(&util::text(payload.get("noWhatsapp")));

    if nama_lengkap.is_empty() || nim.is_empty() || prodi.is_empty() || no_whatsapp.is_empty() {
        return Err(AppError::validation(REQUIRED_MESSAGE).into());
    }
    if !util::is_valid_whatsapp(&no_whatsapp) {
        return Err(AppError::validation(INVALID_WHATSAPP_MESSAGE).into());
    }

    let now = time::to_iso(time::now());
    sqlx::query(
        "INSERT INTO profiles (email, nim, full_name, prodi, whatsapp, created_at, last_login_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(email) DO UPDATE SET nim = excluded.nim, full_name = excluded.full_name, \
         prodi = excluded.prodi, whatsapp = excluded.whatsapp, last_login_at = excluded.last_login_at",
    )
    .bind(&user.email)
    .bind(nim)
    .bind(nama_lengkap)
    .bind(prodi)
    .bind(no_whatsapp)
    .bind(&now)
    .bind(&now)
    .execute(&state.db)
    .await?;

    bootstrap::get_bootstrap(state, user, settings).await
}
