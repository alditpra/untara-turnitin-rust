//! Aksi dari sisi admin LPPM: mengklaim/melepas tiket, meminta perbaikan berkas, mengunggah
//! hasil cek, membatalkan tiket, dan menghapus tiket beserta berkasnya.

use serde_json::{Value, json};
use tracing::info;

use super::{
    TicketWrite, UploadTarget, check_text, commit, discard_files, file_blob, limits, load_ticket,
    remove_files, require_staff, required_file, staff_name, str_field, take_unreferenced_files,
    validated_upload,
};
use crate::db;
use crate::error::{AppError, ErrorCode};
use crate::files::FileKind;
use crate::http::AppState;
use crate::mail::Mail;
use crate::models::{AuthUser, CheckRecord, FixTarget, Ticket, TicketStatus};
use crate::settings::Settings;
use crate::time;
use crate::util::{self, HASIL_RULES};

pub async fn claim_ticket(
    state: &AppState,
    user: &AuthUser,
    payload: &mut Value,
) -> anyhow::Result<Value> {
    let staff = require_staff(state, user).await?;
    let ticket_id = str_field(payload, "ticketId");
    let mut tx = db::begin_immediate(&state.db).await?;
    let mut ticket = load_ticket(&mut *tx, &ticket_id).await?;
    if !ticket.status.is_active() {
        return Err(AppError::new(
            ErrorCode::InvalidState,
            "Tiket tidak berada dalam antrean aktif.",
        )
        .into());
    }

    // Kunci lunak: tiket Menunggu menjadi Diproses atas nama staf ini; tiket yang sudah
    // Diproses dikembalikan apa adanya (tidak ada pemeriksaan siapa yang mengklaim dahulu).
    if ticket.status == TicketStatus::Menunggu {
        ticket.waktu_update = time::to_iso(time::now());
        ticket.status = TicketStatus::Diproses;
        ticket.diproses_oleh = staff_name(&staff).to_string();
        ticket.save(&mut *tx).await?;
    }
    tx.commit().await?;

    let file = file_blob(state, &ticket.file_naskah_id).await?;
    Ok(json!({ "ticket": ticket, "file": file }))
}

pub async fn release_ticket(
    state: &AppState,
    user: &AuthUser,
    payload: &mut Value,
) -> anyhow::Result<Value> {
    require_staff(state, user).await?;
    let ticket_id = str_field(payload, "ticketId");
    let mut tx = db::begin_immediate(&state.db).await?;
    let mut ticket = load_ticket(&mut *tx, &ticket_id).await?;
    if ticket.status != TicketStatus::Diproses {
        return Err(AppError::new(
            ErrorCode::InvalidState,
            "Hanya tiket berstatus Diproses yang dapat dilepas kuncinya.",
        )
        .into());
    }

    ticket.waktu_update = time::to_iso(time::now());
    ticket.status = TicketStatus::Menunggu;
    ticket.diproses_oleh = String::new();
    ticket.save(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!({ "ticket": ticket }))
}

pub async fn request_fix(
    state: &AppState,
    user: &AuthUser,
    payload: &mut Value,
) -> anyhow::Result<Value> {
    require_staff(state, user).await?;
    let ticket_id = str_field(payload, "ticketId");
    let target = str_field(payload, "targetPerbaikan");
    let alasan = str_field(payload, "alasan");
    let catatan_tambahan = str_field(payload, "catatanTambahan");

    let target: FixTarget = target
        .parse()
        .map_err(|_| AppError::validation("Target perbaikan tidak valid."))?;
    if alasan.is_empty() && catatan_tambahan.is_empty() {
        return Err(AppError::validation("Alasan atau catatan perbaikan wajib diisi.").into());
    }
    check_text(&alasan, limits::ALASAN_PERBAIKAN)?;
    check_text(&catatan_tambahan, limits::CATATAN_TAMBAHAN)?;

    let mut tx = db::begin_immediate(&state.db).await?;
    let mut ticket = load_ticket(&mut *tx, &ticket_id).await?;
    if !ticket.status.is_active() {
        return Err(AppError::new(
            ErrorCode::InvalidState,
            "Permintaan perbaikan hanya berlaku untuk tiket berstatus Menunggu atau Diproses.",
        )
        .into());
    }

    // Alasan dan catatan digabung dengan tanda pisah em.
    let combined_note = if catatan_tambahan.is_empty() {
        alasan
    } else if alasan.is_empty() {
        catatan_tambahan
    } else {
        format!("{alasan} — {catatan_tambahan}")
    };

    ticket.waktu_update = time::to_iso(time::now());
    ticket.status = TicketStatus::PerluPerbaikan;
    ticket.target_perbaikan = Some(target);
    ticket.catatan_staff = combined_note.clone();
    ticket.diproses_oleh = String::new();
    ticket.save(&mut *tx).await?;
    tx.commit().await?;

    state.send_mail(Mail {
        to: ticket.email.clone(),
        subject: format!("[LPPM Turnitin] Perlu Perbaikan Berkas — {ticket_id}"),
        body: format!(
            "Halo {},\n\nBerkas pada pengajuan {ticket_id} memerlukan perbaikan sebelum diproses ke Turnitin:\n\
             - Berkas yang perlu diperbaiki: {}\n- Catatan Admin: {combined_note}\n\n\
             PENTING: Anda TIDAK PERLU membayar ulang. Silakan buka portal dan klik tombol \"Perbaiki Berkas\" pada tiket ini:\n\
             {}\n\nSalam,\nLPPM",
            ticket.nama,
            target.label(),
            state.portal_url()
        ),
    });

    Ok(json!({ "ticket": ticket }))
}

pub async fn submit_result(
    state: &AppState,
    user: &AuthUser,
    payload: &mut Value,
    settings: &Settings,
) -> anyhow::Result<Value> {
    let staff = require_staff(state, user).await?;
    let ticket_id = str_field(payload, "ticketId");
    // `Number(payload.skorSimilarity)`: null/'' menjadi 0, tidak ada menjadi NaN.
    let skor = util::number(payload.get("skorSimilarity"));
    let catatan = str_field(payload, "catatanStaff");
    if !skor.is_finite() || !(0.0..=100.0).contains(&skor) {
        return Err(AppError::validation("Nilai similarity harus antara 0 hingga 100.").into());
    }
    check_text(&catatan, limits::CATATAN_STAFF)?;
    let file_hasil = required_file(
        payload,
        "fileHasil",
        "File PDF hasil Turnitin wajib diunggah.",
    )?;
    // Format, ukuran, dan decode diperiksa sebelum tiket dibaca; urutan ini menentukan error
    // mana yang dikirim.
    let hasil_upload = validated_upload(file_hasil, &HASIL_RULES, "PDF Hasil Turnitin").await?;

    let mut tx = db::begin_immediate(&state.db).await?;
    let mut ticket = load_ticket(&mut *tx, &ticket_id).await?;
    if !ticket.status.is_active() {
        return Err(AppError::new(
            ErrorCode::InvalidState,
            "Tiket sudah tidak berada dalam status aktif.",
        )
        .into());
    }

    let current_check_count = ticket.check_count();
    if current_check_count as f64 >= settings.maks_cek_per_tiket {
        return Err(AppError::new(
            ErrorCode::InvalidState,
            "Kuota pengecekan untuk tiket ini sudah habis.",
        )
        .into());
    }

    let now = time::now();
    let now_iso = time::to_iso(now);
    let month = time::jakarta_month(now);
    let next_check_count = current_check_count + 1;
    // `Math.round(skor)`: .5 ke atas, sama seperti pembulatan Rust untuk bilangan positif.
    // `skor` sudah dipastikan 0..=100, jadi cast ke i64 tanpa kehilangan.
    let rounded_skor = skor.round() as i64;
    let status_hasil = if rounded_skor as f64 <= settings.batas_lulus_similarity {
        TicketStatus::Lulus
    } else {
        TicketStatus::Revisi
    };
    let clean_name = util::sanitize_file_part(&ticket.nama);
    let nim = util::file_safe_nim(&ticket.nim);

    let hasil_file = hasil_upload
        .save_to(
            state,
            UploadTarget {
                kind: FileKind::Hasil,
                month: &month,
                now_iso: &now_iso,
            },
            |ext| {
                format!("HASIL_{ticket_id}_{nim}_{clean_name}_Cek{next_check_count}_{rounded_skor}%.{ext}")
            },
        )
        .await?;

    ticket.riwayat_cek.push(CheckRecord {
        putaran: next_check_count,
        waktu_cek: now_iso.clone(),
        skor_similarity: rounded_skor,
        status: status_hasil,
        file_naskah_id: ticket.file_naskah_id.clone(),
        file_hasil_id: hasil_file.id.clone(),
        catatan_staff: catatan.clone(),
        diproses_oleh: staff_name(&staff).to_string(),
    });

    let maks_cek = settings.maks_cek_per_tiket;
    let is_closed = status_hasil == TicketStatus::Lulus || next_check_count as f64 >= maks_cek;
    let sisa_revisi = (maks_cek - next_check_count as f64).max(0.0);
    let arahan = result_guidance(status_hasil, next_check_count, sisa_revisi, settings);

    ticket.waktu_update = now_iso.clone();
    ticket.status = status_hasil;
    ticket.target_perbaikan = None;
    ticket.skor_similarity = Some(rounded_skor);
    ticket.file_hasil_id = hasil_file.id.clone();
    ticket.catatan_staff = catatan.clone();
    ticket.diproses_oleh = staff_name(&staff).to_string();
    ticket.waktu_selesai = if is_closed { now_iso } else { String::new() };
    ticket.jumlah_cek = next_check_count;

    if let Err(err) = commit(tx, &[&hasil_file], &ticket, TicketWrite::Update).await {
        discard_files(state, &[&hasil_file]).await;
        return Err(err);
    }

    let catatan_line = if catatan.is_empty() {
        String::new()
    } else {
        format!("- Catatan Admin: {catatan}\n")
    };

    state.send_mail(Mail {
        to: ticket.email.clone(),
        subject: format!(
            "[LPPM Turnitin] Hasil Cek #{next_check_count} ({} - {rounded_skor}%) — {ticket_id}",
            status_hasil.as_str()
        ),
        body: format!(
            "Halo {},\n\nHasil cek Turnitin ke-{next_check_count} untuk tiket {ticket_id} ({}) telah tersedia:\n\
             - Skor Similarity: {rounded_skor}%\n- Status: {}\n\
             {catatan_line}\n{arahan}\n\nPortal LPPM: {}\n\nSalam,\nLPPM",
            ticket.nama,
            ticket.judul_singkat,
            status_hasil.as_str(),
            state.portal_url()
        ),
    });

    Ok(json!({ "ticket": ticket }))
}

/// Kalimat arahan di email hasil (`arahan`): lulus, masih ada kesempatan revisi, atau kuota habis.
fn result_guidance(
    status_hasil: TicketStatus,
    next_check_count: i64,
    sisa_revisi: f64,
    settings: &Settings,
) -> String {
    let batas = util::number_text(settings.batas_lulus_similarity);
    let maks = util::number_text(settings.maks_cek_per_tiket);
    if status_hasil == TicketStatus::Lulus {
        format!(
            "Selamat, skor similarity memenuhi syarat kelulusan (<= {batas}%). Silakan unduh PDF hasil melalui portal."
        )
    } else if sisa_revisi > 0.0 {
        format!(
            "Skor similarity melebihi batas kelulusan ({batas}%). Anda masih memiliki {}x kesempatan revisi \
             (putaran {next_check_count}/{maks}) TANPA membayar ulang. Silakan unduh PDF hasil untuk meninjau \
             bagian yang perlu direvisi, lalu klik \"Kirim revisi\" pada tiket yang sama di portal.",
            util::number_text(sisa_revisi)
        )
    } else {
        format!(
            "Skor similarity melebihi batas kelulusan ({batas}%) dan kuota pengecekan untuk tiket ini \
             ({maks}x cek) telah habis. Silakan unduh PDF hasil melalui portal, lalu gunakan menu \
             \"Ajukan Baru\" apabila ingin melakukan pengecekan ulang."
        )
    }
}

pub async fn cancel_ticket(
    state: &AppState,
    user: &AuthUser,
    payload: &mut Value,
    settings: &Settings,
) -> anyhow::Result<Value> {
    let staff = require_staff(state, user).await?;
    let ticket_id = str_field(payload, "ticketId");
    let alasan = str_field(payload, "alasan");
    if alasan.is_empty() {
        return Err(AppError::validation("Alasan pembatalan wajib diisi.").into());
    }
    check_text(&alasan, limits::ALASAN_PEMBATALAN)?;

    let mut tx = db::begin_immediate(&state.db).await?;
    let mut ticket = load_ticket(&mut *tx, &ticket_id).await?;
    // Revisi yang masih punya sisa kuota dianggap belum selesai, jadi boleh dibatalkan.
    let can_cancel_revisi = ticket.status == TicketStatus::Revisi
        && (ticket.check_count() as f64) < settings.maks_cek_per_tiket;
    if !matches!(
        ticket.status,
        TicketStatus::Menunggu | TicketStatus::Diproses | TicketStatus::PerluPerbaikan
    ) && !can_cancel_revisi
    {
        return Err(AppError::new(
            ErrorCode::InvalidState,
            "Tiket yang sudah selesai tidak dapat dibatalkan.",
        )
        .into());
    }

    let now_iso = time::to_iso(time::now());
    ticket.waktu_update = now_iso.clone();
    ticket.status = TicketStatus::Ditolak;
    ticket.target_perbaikan = None;
    ticket.catatan_staff = alasan.clone();
    ticket.diproses_oleh = staff_name(&staff).to_string();
    ticket.waktu_selesai = now_iso;
    ticket.save(&mut *tx).await?;
    tx.commit().await?;

    state.send_mail(Mail {
        to: ticket.email.clone(),
        subject: format!("[LPPM Turnitin] Tiket Dibatalkan — {ticket_id}"),
        body: format!(
            "Halo {},\n\nPengajuan cek Turnitin {ticket_id} ({}) dibatalkan secara permanen.\n\
             Alasan: {alasan}\n\n\
             Jika Anda ingin melakukan pengajuan baru yang sah, silakan akses portal:\n\
             {}\n\nSalam,\nLPPM",
            ticket.nama,
            ticket.judul_singkat,
            state.portal_url()
        ),
    });

    Ok(json!({ "ticket": ticket }))
}

/// Menghapus tiket beserta seluruh berkasnya secara permanen; boleh untuk status apa pun.
/// Nomor tiketnya tidak pernah dipakai lagi (lihat [`Ticket::record_deletion`]).
///
/// Baris tiket dan berkasnya dihapus dalam satu transaksi; berkasnya baru dihapus dari disk
/// setelah commit, supaya kegagalan transaksi tidak meninggalkan tiket yang berkasnya hilang.
pub async fn delete_ticket(
    state: &AppState,
    user: &AuthUser,
    payload: &mut Value,
) -> anyhow::Result<Value> {
    let staff = require_staff(state, user).await?;
    let ticket_id = str_field(payload, "ticketId");

    let mut tx = db::begin_immediate(&state.db).await?;
    let ticket = load_ticket(&mut *tx, &ticket_id).await?;
    let file_ids = ticket.file_ids();
    Ticket::delete(&mut *tx, &ticket_id).await?;
    Ticket::record_deletion(
        &mut *tx,
        &ticket_id,
        &staff.email,
        &time::to_iso(time::now()),
    )
    .await?;
    // Baris tiketnya sudah hilang, jadi tinggal tiket lain yang mungkin masih memakai berkas itu.
    let files = take_unreferenced_files(&mut tx, &file_ids).await?;
    tx.commit().await?;

    remove_files(state, &files).await;
    let bytes: i64 = files.iter().map(|file| file.size_bytes).sum();
    // Hanya ID tiket dan angka: tanpa nama, NIM, atau email mahasiswa.
    info!(
        ticket_id = %ticket_id,
        status = %ticket.status,
        files = files.len(),
        bytes,
        "tiket dihapus beserta berkasnya"
    );
    Ok(json!({
        "ticketId": ticket_id,
        "deletedFiles": files.len(),
        "deletedBytes": bytes,
    }))
}
