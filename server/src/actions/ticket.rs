//! Aksi dari sisi mahasiswa: pengajuan, perbaikan berkas, dan revisi. Satu tiket = satu
//! pembayaran; perbaikan dan revisi tidak membuat tiket baru.

use serde_json::{Value, json};

use super::{
    TicketWrite, UploadTarget, commit, discard_files, limits, load_ticket, remove_files,
    required_field, required_file, save_optional_upload, save_upload, take_unreferenced_files,
    text_field, validated_upload,
};
use crate::db;
use crate::error::{AppError, ErrorCode};
use crate::files::{FileKind, StoredFile};
use crate::http::AppState;
use crate::mail::Mail;
use crate::models::{AuthUser, FixTarget, Profile, Ticket, TicketStatus};
use crate::settings::Settings;
use crate::time;
use crate::util::{self, BUKTI_RULES, NASKAH_RULES};

pub async fn submit_ticket(
    state: &AppState,
    user: &AuthUser,
    payload: &mut Value,
    settings: &Settings,
) -> anyhow::Result<Value> {
    let profile = Profile::load(&state.db, &user.email)
        .await?
        .ok_or_else(|| {
            AppError::new(
                ErrorCode::ProfileRequired,
                "Silakan lengkapi profil mahasiswa terlebih dahulu.",
            )
        })?;

    let jenis_dokumen = text_field(payload, "jenisDokumen", limits::JENIS_DOKUMEN)?;
    let judul_singkat = text_field(payload, "judulSingkat", limits::JUDUL_SINGKAT)?;
    if jenis_dokumen.is_empty() || judul_singkat.is_empty() {
        return Err(AppError::validation("Jenis dokumen dan judul singkat wajib diisi.").into());
    }
    let naskah = required_file(payload, "naskah", "File naskah wajib diunggah.")?;
    let bukti = required_file(payload, "buktiBayar", "Bukti pembayaran wajib diunggah.")?;
    // Format, ukuran, dan decode diperiksa sebelum kuota antrean dan sebelum kunci tulis
    // diambil; urutan ini menentukan error mana yang dikirim.
    let naskah_upload = validated_upload(naskah, &NASKAH_RULES, "File Naskah").await?;
    let bukti_upload = validated_upload(bukti, &BUKTI_RULES, "Bukti Pembayaran").await?;

    let now = time::now();
    let now_iso = time::to_iso(now);
    let month = time::jakarta_month(now);
    let mut tx = db::begin_immediate(&state.db).await?;

    let active = Ticket::count_active_for_email(&mut *tx, &user.email).await?;
    if active as f64 >= settings.maks_antrean_aktif {
        return Err(AppError::new(
            ErrorCode::QueueLimitReached,
            format!(
                "Batas maksimal pengajuan aktif ({} tiket) tercapai. Tunggu hingga salah satu selesai diproses.",
                util::number_text(settings.maks_antrean_aktif)
            ),
        )
        .into());
    }

    let prefix = format!("TRN-{}-", time::jakarta_yyyy_mm_dd(now));
    let existing = Ticket::ids_with_prefix(&mut *tx, &prefix).await?;
    let ticket_id = util::generate_ticket_id(now, existing);

    let owner_name = if profile.full_name.is_empty() {
        &user.name
    } else {
        &profile.full_name
    };
    let clean_name = util::sanitize_file_part(owner_name);
    let clean_jenis = util::sanitize_file_part(&jenis_dokumen);
    let nim = util::file_safe_nim(&profile.nim);
    let target = |kind| UploadTarget {
        kind,
        month: &month,
        now_iso: &now_iso,
    };

    let naskah_file = naskah_upload
        .save_to(state, target(FileKind::Naskah), |ext| {
            format!("{ticket_id}_{nim}_{clean_name}_{clean_jenis}.{ext}")
        })
        .await?;
    let bukti_file = match bukti_upload
        .save_to(state, target(FileKind::Bukti), |ext| {
            format!("BUKTI_{ticket_id}_{nim}_{clean_name}.{ext}")
        })
        .await
    {
        Ok(file) => file,
        Err(err) => {
            discard_files(state, &[&naskah_file]).await;
            return Err(err);
        }
    };

    let ticket = Ticket {
        id_tiket: ticket_id.clone(),
        timestamp: now_iso.clone(),
        waktu_update: now_iso,
        email: user.email.clone(),
        nim: profile.nim,
        nama: profile.full_name,
        prodi: profile.prodi,
        jenis_dokumen,
        judul_singkat,
        file_naskah_id: naskah_file.id.clone(),
        file_bukti_bayar_id: bukti_file.id.clone(),
        status: TicketStatus::Menunggu,
        target_perbaikan: None,
        jumlah_perbaikan: 0,
        jumlah_cek: 0,
        riwayat_cek: Vec::new(),
        skor_similarity: None,
        file_hasil_id: String::new(),
        catatan_staff: String::new(),
        diproses_oleh: String::new(),
        waktu_selesai: String::new(),
        no_whatsapp: profile.whatsapp,
    };
    if let Err(err) = commit(
        tx,
        &[&naskah_file, &bukti_file],
        &ticket,
        TicketWrite::Insert,
    )
    .await
    {
        discard_files(state, &[&naskah_file, &bukti_file]).await;
        return Err(err);
    }

    state.send_mail(Mail {
        to: user.email.clone(),
        subject: format!("[LPPM Turnitin] Konfirmasi Pengajuan {ticket_id}"),
        body: format!(
            "Halo {},\n\nPengajuan cek Turnitin Anda telah masuk ke antrean.\n\
             ID Tiket: {ticket_id}\nDokumen: {} - {}\nStatus: Menunggu\n\n\
             Pantau status melalui portal: {}\n\nSalam,\nLPPM",
            ticket.nama,
            ticket.jenis_dokumen,
            ticket.judul_singkat,
            state.portal_url()
        ),
    });

    Ok(json!({ "ticket": ticket }))
}

pub async fn submit_fix(
    state: &AppState,
    user: &AuthUser,
    payload: &mut Value,
) -> anyhow::Result<Value> {
    let ticket_id = required_field(payload, "ticketId", "ID Tiket wajib disertakan.")?;
    let mut tx = db::begin_immediate(&state.db).await?;
    let mut ticket = load_ticket(&mut *tx, &ticket_id).await?;
    if !ticket.is_owned_by(&user.email) {
        return Err(AppError::new(
            ErrorCode::Forbidden,
            "Anda tidak memiliki akses ke tiket ini.",
        )
        .into());
    }
    if ticket.status != TicketStatus::PerluPerbaikan {
        return Err(AppError::new(
            ErrorCode::InvalidState,
            "Perbaikan berkas hanya dapat dilakukan saat status tiket Perlu Perbaikan.",
        )
        .into());
    }

    // Hanya berkas yang disebut target yang wajib diganti.
    let naskah = if ticket.target_perbaikan.is_some_and(FixTarget::needs_naskah) {
        Some(required_file(
            payload,
            "naskah",
            "File naskah pengganti wajib diunggah.",
        )?)
    } else {
        None
    };
    let bukti = if ticket.target_perbaikan.is_some_and(FixTarget::needs_bukti) {
        Some(required_file(
            payload,
            "buktiBayar",
            "Bukti pembayaran pengganti wajib diunggah.",
        )?)
    } else {
        None
    };

    let now = time::now();
    let now_iso = time::to_iso(now);
    let month = time::jakarta_month(now);
    let next_fix_count = ticket.jumlah_perbaikan + 1;
    let clean_name = util::sanitize_file_part(&ticket.nama);
    let clean_jenis = util::sanitize_file_part(&ticket.jenis_dokumen);
    let nim = util::file_safe_nim(&ticket.nim);

    let saved_naskah = save_optional_upload(
        state,
        naskah,
        &NASKAH_RULES,
        "File Naskah",
        UploadTarget {
            kind: FileKind::Naskah,
            month: &month,
            now_iso: &now_iso,
        },
        |ext| format!("{ticket_id}_{nim}_{clean_name}_{clean_jenis}_FIX{next_fix_count}.{ext}"),
    )
    .await?;
    let saved_bukti = match save_optional_upload(
        state,
        bukti,
        &BUKTI_RULES,
        "Bukti Pembayaran",
        UploadTarget {
            kind: FileKind::Bukti,
            month: &month,
            now_iso: &now_iso,
        },
        |ext| format!("BUKTI_{ticket_id}_{nim}_{clean_name}_FIX{next_fix_count}.{ext}"),
    )
    .await
    {
        Ok(saved) => saved,
        Err(err) => {
            let written: Vec<&StoredFile> = saved_naskah.iter().collect();
            discard_files(state, &written).await;
            return Err(err);
        }
    };

    // ID berkas lama yang diganti, diambil sebelum tiket menunjuk berkas baru.
    let old_naskah = saved_naskah
        .is_some()
        .then(|| ticket.file_naskah_id.clone());
    let old_bukti = saved_bukti
        .is_some()
        .then(|| ticket.file_bukti_bayar_id.clone());
    if let Some(file) = &saved_naskah {
        ticket.file_naskah_id = file.id.clone();
    }
    if let Some(file) = &saved_bukti {
        ticket.file_bukti_bayar_id = file.id.clone();
    }
    ticket.waktu_update = now_iso;
    ticket.status = TicketStatus::Menunggu;
    ticket.target_perbaikan = None;
    ticket.jumlah_perbaikan = next_fix_count;
    ticket.catatan_staff = String::new();
    ticket.diproses_oleh = String::new();

    let new_files: Vec<&StoredFile> = saved_naskah.iter().chain(saved_bukti.iter()).collect();
    // Tiket harus sudah menunjuk berkas barunya di database sebelum berkas lamanya diperiksa:
    // berkas yang masih dipakai putaran cek (naskah yang sudah pernah dicek) tetap disimpan.
    let replaced: Vec<&str> = [old_naskah.as_deref(), old_bukti.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    let written = async {
        for file in &new_files {
            file.insert(&mut *tx).await?;
        }
        ticket.save(&mut *tx).await?;
        take_unreferenced_files(&mut tx, &replaced).await
    }
    .await;
    let obsolete = match written {
        Ok(obsolete) => obsolete,
        Err(err) => {
            discard_files(state, &new_files).await;
            return Err(err);
        }
    };
    if let Err(err) = tx.commit().await {
        discard_files(state, &new_files).await;
        return Err(err.into());
    }
    remove_files(state, &obsolete).await;

    Ok(json!({ "ticket": ticket }))
}

pub async fn submit_revision(
    state: &AppState,
    user: &AuthUser,
    payload: &mut Value,
    settings: &Settings,
) -> anyhow::Result<Value> {
    let ticket_id = required_field(payload, "ticketId", "ID Tiket wajib disertakan.")?;
    let mut tx = db::begin_immediate(&state.db).await?;
    let mut ticket = load_ticket(&mut *tx, &ticket_id).await?;
    if !ticket.is_owned_by(&user.email) {
        return Err(AppError::new(
            ErrorCode::Forbidden,
            "Anda tidak memiliki akses ke tiket ini.",
        )
        .into());
    }
    if ticket.status != TicketStatus::Revisi {
        return Err(AppError::new(
            ErrorCode::InvalidState,
            "Pengiriman revisi hanya dapat dilakukan saat status tiket Revisi.",
        )
        .into());
    }

    let current_check_count = ticket.check_count();
    if current_check_count as f64 >= settings.maks_cek_per_tiket {
        return Err(AppError::new(
            ErrorCode::RevisionLimitReached,
            format!(
                "Kuota pengecekan untuk tiket ini ({}x cek) sudah habis. Silakan buat pengajuan baru.",
                util::number_text(settings.maks_cek_per_tiket)
            ),
        )
        .into());
    }
    let naskah = required_file(payload, "naskah", "File naskah revisi wajib diunggah.")?;

    let now = time::now();
    let now_iso = time::to_iso(now);
    let month = time::jakarta_month(now);
    let clean_name = util::sanitize_file_part(&ticket.nama);
    let clean_jenis = util::sanitize_file_part(&ticket.jenis_dokumen);
    let nim = util::file_safe_nim(&ticket.nim);
    // revNum = jumlah cek yang sudah dipakai: revisi pertama (menuju cek ke-2) bernomor 1.
    let naskah_file = save_upload(
        state,
        naskah,
        &NASKAH_RULES,
        "File Naskah Revisi",
        UploadTarget {
            kind: FileKind::Naskah,
            month: &month,
            now_iso: &now_iso,
        },
        |ext| {
            format!("{ticket_id}_{nim}_{clean_name}_{clean_jenis}_REV{current_check_count}.{ext}")
        },
    )
    .await?;

    // Skor dan PDF hasil sebelumnya direset; riwayat cek tetap.
    ticket.waktu_update = now_iso;
    ticket.file_naskah_id = naskah_file.id.clone();
    ticket.status = TicketStatus::Menunggu;
    ticket.target_perbaikan = None;
    ticket.skor_similarity = None;
    ticket.file_hasil_id = String::new();
    ticket.catatan_staff = String::new();
    ticket.diproses_oleh = String::new();
    ticket.waktu_selesai = String::new();

    if let Err(err) = commit(tx, &[&naskah_file], &ticket, TicketWrite::Update).await {
        discard_files(state, &[&naskah_file]).await;
        return Err(err);
    }

    state.send_mail(Mail {
        to: user.email.clone(),
        subject: format!("[LPPM Turnitin] Naskah Revisi Masuk Antrean — {ticket_id}"),
        body: format!(
            "Halo {},\n\nNaskah revisi Anda untuk tiket {ticket_id} ({}) telah masuk kembali ke antrean tanpa membayar ulang.\n\
             - Putaran Cek: {} dari {}\n- Status: Menunggu\n\n\
             Pantau status melalui portal: {}\n\nSalam,\nLPPM",
            ticket.nama,
            ticket.judul_singkat,
            current_check_count + 1,
            util::number_text(settings.maks_cek_per_tiket),
            state.portal_url()
        ),
    });

    Ok(json!({ "ticket": ticket }))
}
