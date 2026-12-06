//! Mengunduh naskah, bukti pembayaran, atau PDF hasil.
//! Hanya pemilik tiket atau staf yang boleh.

use serde_json::Value;

use super::{file_blob, str_field};
use crate::error::{AppError, ErrorCode};
use crate::http::AppState;
use crate::models::{AuthUser, Staff, Ticket};
use crate::util;

pub async fn get_file_blob(
    state: &AppState,
    user: &AuthUser,
    payload: &mut Value,
) -> anyhow::Result<Value> {
    let ticket_id = str_field(payload, "ticketId");
    let file_type = str_field(payload, "fileType"); // 'naskah' | 'bukti' | 'hasil'
    let putaran = util::number(payload.get("putaran"));

    let ticket = Ticket::load(&state.db, &ticket_id)
        .await?
        .ok_or(AppError::new(ErrorCode::NotFound, "Tiket tidak ditemukan."))?;
    let is_staff = Staff::load_active(&state.db, &user.email).await?.is_some();
    if !is_staff && !ticket.is_owned_by(&user.email) {
        return Err(AppError::new(
            ErrorCode::Forbidden,
            "Anda tidak memiliki izin mengunduh berkas ini.",
        )
        .into());
    }

    // Putaran tertentu: ambil dari riwayat cek. Tanpa putaran: berkas saat ini.
    let file_id: &str = if putaran >= 1.0 && (file_type == "hasil" || file_type == "naskah") {
        ticket
            .riwayat_cek
            .iter()
            .find(|check| check.putaran as f64 == putaran)
            .map(|check| {
                if file_type == "hasil" {
                    check.file_hasil_id.as_str()
                } else {
                    check.file_naskah_id.as_str()
                }
            })
            .unwrap_or_default()
    } else if file_type == "naskah" {
        ticket.file_naskah_id.as_str()
    } else if file_type == "bukti" {
        ticket.file_bukti_bayar_id.as_str()
    } else if file_type == "hasil" {
        ticket.file_hasil_id.as_str()
    } else {
        return Err(AppError::validation("Jenis berkas tidak valid.").into());
    };

    if file_id.is_empty() {
        return Err(AppError::new(ErrorCode::NotFound, "Berkas belum tersedia.").into());
    }
    file_blob(state, file_id).await
}
