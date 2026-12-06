//! Aksi API (`action` pada permintaan); tiap modul satu kelompok aksi. Daftar aksi, urutan
//! pemeriksaan, dan aturannya ada di `API.md`.

mod bootstrap;
mod file_blob;
mod history;
mod profile;
mod staff;
mod ticket;

use anyhow::Context;
use serde_json::{Value, json};
use sqlx::{Executor, Sqlite, Transaction};
use tracing::warn;

use crate::error::{AppError, ErrorCode};
use crate::files::{FileKind, StoredFile};
use crate::http::AppState;
use crate::models::{AuthUser, Staff, Ticket};
use crate::settings::Settings;
use crate::util::{self, UploadFile};

/// `Tiket tidak ditemukan.`
const NOT_FOUND_MESSAGE: &str = "Tiket tidak ditemukan.";

/// Berapa karakter nama aksi yang tidak dikenal boleh diulang di pesan error. Nama aksi yang
/// sah paling panjang 14 karakter; sisanya hanya teks dari klien.
const MAX_ACTION_ECHO_CHARS: usize = 64;

/// Meneruskan `action` ke fungsinya.
///
/// `payload` boleh diubah isinya: unggahan diambil kepemilikannya dari objek ini (`file_field`),
/// supaya base64 yang besar tidak tersalin. Payload tidak dipakai lagi setelah aksi selesai,
/// jadi perubahan itu tidak terlihat di luar.
pub async fn dispatch(
    state: &AppState,
    user: &AuthUser,
    action: &str,
    payload: &mut Value,
    settings: &Settings,
) -> anyhow::Result<Value> {
    match action {
        "getBootstrap" => bootstrap::get_bootstrap(state, user, settings).await,
        "getHistory" => history::get_history(state, user, payload, settings).await,
        "saveProfile" => profile::save_profile(state, user, payload, settings).await,
        "submitTicket" => ticket::submit_ticket(state, user, payload, settings).await,
        "submitFix" => ticket::submit_fix(state, user, payload).await,
        "submitRevision" => ticket::submit_revision(state, user, payload, settings).await,
        "claimTicket" => staff::claim_ticket(state, user, payload).await,
        "releaseTicket" => staff::release_ticket(state, user, payload).await,
        "requestFix" => staff::request_fix(state, user, payload).await,
        "submitResult" => staff::submit_result(state, user, payload, settings).await,
        "cancelTicket" => staff::cancel_ticket(state, user, payload, settings).await,
        "deleteTicket" => staff::delete_ticket(state, user, payload).await,
        "previewDeleteHistory" => {
            history::preview_delete_history(state, user, payload, settings).await
        }
        "deleteHistory" => history::delete_history(state, user, payload, settings).await,
        "getFileBlob" => file_blob::get_file_blob(state, user, payload).await,
        other => Err(AppError::new(
            ErrorCode::UnknownAction,
            format!(
                "Aksi tidak dikenali: {}",
                util::truncate(other, MAX_ACTION_ECHO_CHARS)
            ),
        )
        .into()),
    }
}

/// `String(payload[key] || '').trim()`.
pub(crate) fn str_field(payload: &Value, key: &str) -> String {
    util::text(payload.get(key)).trim().to_string()
}

/// [`str_field`] yang wajib terisi; kosong → `VALIDATION_ERROR` dengan `message`.
pub(crate) fn required_field(payload: &Value, key: &str, message: &str) -> anyhow::Result<String> {
    let value = str_field(payload, key);
    if value.is_empty() {
        return Err(AppError::validation(message).into());
    }
    Ok(value)
}

// ===================== Batas panjang field teks =====================

/// Batas satu field teks bebas: panjang maksimum (jumlah karakter) dan nama fieldnya di pesan
/// error. Isi yang wajar jauh di bawah batas ini; batas hanya menolak teks yang mustahil berasal
/// dari formulir portal, supaya tidak ikut tersimpan lalu muncul di email dan di respons
/// `getBootstrap`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TextLimit {
    /// Nama field di pesan error, mis. `NIM`.
    label: &'static str,
    /// Panjang maksimum dalam karakter.
    max_chars: usize,
}

pub(crate) mod limits {
    use super::TextLimit;

    /// `namaLengkap`.
    pub(crate) const NAMA: TextLimit = TextLimit {
        label: "Nama Lengkap",
        max_chars: 150,
    };
    /// `nim`.
    pub(crate) const NIM: TextLimit = TextLimit {
        label: "NIM",
        max_chars: 32,
    };
    /// `prodi`.
    pub(crate) const PRODI: TextLimit = TextLimit {
        label: "Program Studi",
        max_chars: 100,
    };
    /// `jenisDokumen`.
    pub(crate) const JENIS_DOKUMEN: TextLimit = TextLimit {
        label: "Jenis dokumen",
        max_chars: 100,
    };
    /// `judulSingkat`.
    pub(crate) const JUDUL_SINGKAT: TextLimit = TextLimit {
        label: "Judul singkat",
        max_chars: 200,
    };
    /// `alasan` pada `requestFix`.
    pub(crate) const ALASAN_PERBAIKAN: TextLimit = TextLimit {
        label: "Alasan perbaikan",
        max_chars: 2000,
    };
    /// `catatanTambahan` pada `requestFix`.
    pub(crate) const CATATAN_TAMBAHAN: TextLimit = TextLimit {
        label: "Catatan tambahan",
        max_chars: 2000,
    };
    /// `catatanStaff` pada `submitResult`.
    pub(crate) const CATATAN_STAFF: TextLimit = TextLimit {
        label: "Catatan admin",
        max_chars: 2000,
    };
    /// `alasan` pada `cancelTicket`.
    pub(crate) const ALASAN_PEMBATALAN: TextLimit = TextLimit {
        label: "Alasan pembatalan",
        max_chars: 2000,
    };
}

/// [`str_field`] untuk teks yang disimpan (nama, judul, catatan): sudah diperiksa terhadap
/// `limit`.
pub(crate) fn text_field(payload: &Value, key: &str, limit: TextLimit) -> anyhow::Result<String> {
    let value = str_field(payload, key);
    check_text(&value, limit)?;
    Ok(value)
}

/// Memeriksa teks yang sudah di-trim terhadap [`TextLimit`]: tanpa karakter kontrol (tab dan
/// baris baru boleh, karena catatan bisa beberapa baris) dan tidak lebih dari batas panjang.
/// Kosong diterima; kebutuhan wajib diperiksa pemanggil agar pesan errornya tidak berubah.
pub(crate) fn check_text(value: &str, limit: TextLimit) -> anyhow::Result<()> {
    let has_control = value
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'));
    if has_control {
        return Err(AppError::validation(format!(
            "{} mengandung karakter kontrol yang tidak diizinkan.",
            limit.label
        ))
        .into());
    }
    if value.chars().count() > limit.max_chars {
        return Err(AppError::validation(format!(
            "{} terlalu panjang (maksimal {} karakter).",
            limit.label, limit.max_chars
        ))
        .into());
    }
    Ok(())
}

/// `payload[key]` sebagai berkas unggahan. `None` bila tidak ada, tidak berbentuk benar, atau
/// `base64`/`fileName`-nya kosong (`!x || !x.base64 || !x.fileName`).
///
/// Nilainya **diambil kepemilikannya** dari `payload` (posisinya menjadi `null`) dan tidak
/// disalin: base64 unggahan adalah data terbesar di dalam permintaan, dan salinannya bertahan
/// sampai selesai didecode.
fn file_field(payload: &mut Value, key: &str) -> Option<UploadFile> {
    match serde_json::from_value::<UploadFile>(payload.get_mut(key)?.take()) {
        Ok(file) if !file.base64.is_empty() && !file.file_name.is_empty() => Some(file),
        _ => None,
    }
}

/// [`file_field`] yang wajib ada; kosong → `VALIDATION_ERROR` dengan `message`.
pub(crate) fn required_file(
    payload: &mut Value,
    key: &str,
    message: &str,
) -> anyhow::Result<UploadFile> {
    file_field(payload, key).ok_or_else(|| AppError::validation(message).into())
}

/// Mengubah isi unggahan menjadi byte; decode base64 dijalankan di thread pool blocking.
pub(crate) async fn decode_upload(file: UploadFile) -> anyhow::Result<Vec<u8>> {
    util::run_blocking(move || util::decode_base64(&file.base64)).await
}

/// Unggahan yang sudah lolos validasi dan sudah didecode, siap ditulis ke disk. MIME type
/// tidak dibawa dari klien: `FileStore` menetapkannya dari ekstensi yang sudah divalidasi.
pub(crate) struct ValidatedUpload {
    /// Ekstensi asli (lowercase).
    pub ext: String,
    /// Isi berkas.
    pub bytes: Vec<u8>,
}

/// Validasi format dan ukuran, lalu decode base64.
pub(crate) async fn validated_upload(
    file: UploadFile,
    rules: &util::UploadRules,
    label: &str,
) -> anyhow::Result<ValidatedUpload> {
    util::validate_upload(&file, rules, label)?;
    let ext = util::extension(&file.file_name);
    let bytes = decode_upload(file).await?;
    Ok(ValidatedUpload { ext, bytes })
}

/// Lokasi penyimpanan satu unggahan: jenis berkas menentukan
/// nama folder, `month` adalah subfolder `yyyy-MM`.
#[derive(Clone, Copy)]
pub(crate) struct UploadTarget<'a> {
    /// Jenis berkas (menentukan nama folder).
    pub kind: FileKind,
    /// Folder bulan `yyyy-MM` (Jakarta).
    pub month: &'a str,
    /// Waktu pencatatan berkas (ISO-8601).
    pub now_iso: &'a str,
}

impl ValidatedUpload {
    /// Menulis berkas ke disk; `file_name` menerima ekstensi asli berkas.
    pub(crate) async fn save_to(
        self,
        state: &AppState,
        target: UploadTarget<'_>,
        file_name: impl FnOnce(&str) -> String,
    ) -> anyhow::Result<StoredFile> {
        let name = file_name(&self.ext);
        state
            .files
            .save(target.kind, target.month, &name, self.bytes, target.now_iso)
            .await
    }
}

/// Menyimpan satu unggahan wajib: validasi → decode → tulis ke disk.
pub(crate) async fn save_upload(
    state: &AppState,
    file: UploadFile,
    rules: &util::UploadRules,
    label: &str,
    target: UploadTarget<'_>,
    file_name: impl FnOnce(&str) -> String,
) -> anyhow::Result<StoredFile> {
    validated_upload(file, rules, label)
        .await?
        .save_to(state, target, file_name)
        .await
}

/// [`save_upload`] untuk berkas yang hanya wajib pada kondisi tertentu; `None` = tidak diunggah.
pub(crate) async fn save_optional_upload(
    state: &AppState,
    file: Option<UploadFile>,
    rules: &util::UploadRules,
    label: &str,
    target: UploadTarget<'_>,
    file_name: impl FnOnce(&str) -> String,
) -> anyhow::Result<Option<StoredFile>> {
    match file {
        Some(file) => save_upload(state, file, rules, label, target, file_name)
            .await
            .map(Some),
        None => Ok(None),
    }
}

/// Staf aktif; selain itu `FORBIDDEN`.
pub(crate) async fn require_staff(state: &AppState, user: &AuthUser) -> anyhow::Result<Staff> {
    Staff::load_active(&state.db, &user.email)
        .await?
        .ok_or_else(|| {
            AppError::new(ErrorCode::Forbidden, "Aksi ini khusus untuk Admin LPPM.").into()
        })
}

/// `Nama_Tampilan || email`.
pub(crate) fn staff_name(staff: &Staff) -> &str {
    if staff.display_name.is_empty() {
        &staff.email
    } else {
        &staff.display_name
    }
}

/// Satu tiket berdasar ID; tidak ada → `NOT_FOUND`.
pub(crate) async fn load_ticket<'e, E>(executor: E, ticket_id: &str) -> anyhow::Result<Ticket>
where
    E: Executor<'e, Database = Sqlite>,
{
    Ticket::load(executor, ticket_id)
        .await?
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, NOT_FOUND_MESSAGE).into())
}

/// Milidetik sejak epoch dari string waktu ISO; 0 bila kosong/tidak terbaca
/// (`new Date(x).getTime()` → NaN → dianggap 0 saat mengurutkan).
pub(crate) fn epoch_millis(iso: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(iso)
        .map(|t| t.timestamp_millis())
        .unwrap_or(0)
}

/// Cara tiket ditulis saat commit.
pub(crate) enum TicketWrite {
    /// Tiket baru (`INSERT`).
    Insert,
    /// Tiket yang berubah (`UPDATE`).
    Update,
}

/// Mencatat berkas baru, menyimpan tiket, lalu commit. Kegaguan apa pun me-rollback semuanya.
pub(crate) async fn commit(
    mut tx: Transaction<'static, Sqlite>,
    files: &[&StoredFile],
    ticket: &Ticket,
    write: TicketWrite,
) -> anyhow::Result<()> {
    for file in files {
        file.insert(&mut *tx).await?;
    }
    match write {
        TicketWrite::Insert => ticket.insert(&mut *tx).await?,
        TicketWrite::Update => ticket.save(&mut *tx).await?,
    }
    tx.commit().await?;
    Ok(())
}

/// Apakah suatu berkas masih dirujuk tiket mana pun. Empat parameter, semuanya ID berkas yang
/// sama: tiga kolom berkas tiket, lalu riwayat cek — di dalam JSON itu ID berkas hanya muncul
/// sebagai `fileNaskahId`/`fileHasilId`, jadi keberadaan ID-nya saja sudah berarti dirujuk.
const FILE_IS_REFERENCED_SQL: &str = "SELECT EXISTS(\
     SELECT 1 FROM tickets \
     WHERE naskah_file_id = ? OR proof_file_id = ? OR result_file_id = ? \
       OR instr(check_history, ?) > 0)";

/// Menghapus dari registri (tabel `files`) berkas-berkas `ids` yang sudah tidak dirujuk tiket
/// mana pun, dan mengembalikannya supaya berkasnya dihapus dari disk **setelah transaksi
/// commit** ([`remove_files`]). Harus dipanggil di dalam transaksi yang sudah memuat perubahan
/// yang membuat berkas itu tidak dipakai lagi (tiket sudah dihapus atau sudah menunjuk berkas
/// baru); bila transaksinya gagal, barisnya kembali dan berkas di disk tidak tersentuh.
///
/// Berkas yang masih dirujuk tiket lain tidak disentuh, dan ID yang tidak ada di registri
/// dilewati.
pub(crate) async fn take_unreferenced_files(
    executor: &mut sqlx::SqliteConnection,
    ids: &[&str],
) -> anyhow::Result<Vec<StoredFile>> {
    let mut taken = Vec::new();
    for id in ids {
        let referenced: bool = sqlx::query_scalar(FILE_IS_REFERENCED_SQL)
            .bind(id)
            .bind(id)
            .bind(id)
            .bind(id)
            .fetch_one(&mut *executor)
            .await?;
        if referenced {
            continue;
        }
        let Some(file) = StoredFile::load(&mut *executor, id).await? else {
            continue;
        };
        taken.push(file);
    }
    StoredFile::delete_all(&mut *executor, &taken).await?;
    Ok(taken)
}

/// Menghapus satu berkas dari disk; kegaguan hanya dicatat, karena barisnya di registri sudah
/// tidak ada dan tidak ada yang bisa dilakukan selain itu.
async fn remove_from_disk(state: &AppState, file: &StoredFile) {
    if let Err(e) = state.files.remove(file).await {
        // Hanya ID dan jenis berkas: nama berkas memuat NIM dan nama mahasiswa.
        warn!(file_id = %file.id, kind = %file.kind, error = %format!("{e:#}"), "gagal menghapus berkas dari disk");
    }
}

/// Menghapus berkas dari disk setelah transaksi yang mencabut barisnya di registri commit.
pub(crate) async fn remove_files(state: &AppState, files: &[StoredFile]) {
    for file in files {
        remove_from_disk(state, file).await;
    }
}

/// Menghapus berkas yang sudah ditulis ke disk ketika transaksinya gagal, agar tidak jadi yatim
/// tanpa baris di tabel `files`.
pub(crate) async fn discard_files(state: &AppState, files: &[&StoredFile]) {
    for file in files {
        remove_from_disk(state, file).await;
    }
}

/// `{base64, mimeType, fileName}` untuk satu berkas di registri.
pub(crate) async fn file_blob(state: &AppState, file_id: &str) -> anyhow::Result<Value> {
    let stored = StoredFile::load(&state.db, file_id)
        .await?
        .with_context(|| format!("berkas {file_id} tidak ada di registri"))?;
    let bytes = state.files.read(&stored).await?;
    let base64 = util::run_blocking(move || Ok(util::encode_base64(&bytes))).await?;
    Ok(json!({
        "base64": base64,
        "mimeType": stored.mime_type,
        "fileName": stored.file_name,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn rejection(value: &str, limit: TextLimit) -> AppError {
        check_text(value, limit)
            .expect_err("teks harus ditolak")
            .downcast_ref::<AppError>()
            .cloned()
            .expect("batas teks dilanggar adalah AppError")
    }

    #[test]
    fn text_limits_accept_exactly_the_maximum_and_count_characters() {
        let exact: String = "é".repeat(limits::NIM.max_chars);
        assert!(check_text(&exact, limits::NIM).is_ok());
        let err = rejection(&format!("{exact}x"), limits::NIM);
        assert_eq!(err.code, ErrorCode::Validation);
        assert_eq!(err.message, "NIM terlalu panjang (maksimal 32 karakter).");

        // Teks biasa formulir jauh di bawah batas; kosong diterima (wajib diperiksa pemanggil).
        assert!(check_text("Rina Mahasiswi", limits::NAMA).is_ok());
        assert!(check_text("", limits::JUDUL_SINGKAT).is_ok());
        assert!(check_text(&"a".repeat(2000), limits::CATATAN_STAFF).is_ok());
        assert!(check_text(&"a".repeat(2001), limits::CATATAN_STAFF).is_err());

        // `text_field` membaca payload seperti `str_field`, lalu memeriksa batasnya.
        let payload = json!({ "judulSingkat": "  Analisis data  " });
        assert_eq!(
            text_field(&payload, "judulSingkat", limits::JUDUL_SINGKAT).expect("diterima"),
            "Analisis data"
        );
        let err = rejection(&"x".repeat(201), limits::JUDUL_SINGKAT);
        assert_eq!(
            err.message,
            "Judul singkat terlalu panjang (maksimal 200 karakter)."
        );
    }

    #[test]
    fn control_characters_are_rejected_except_tab_and_line_breaks() {
        for bad in ["a\u{0}b", "a\u{1f}b", "a\u{7f}b", "a\u{85}b", "a\u{9f}b"] {
            let err = rejection(bad, limits::CATATAN_STAFF);
            assert_eq!(
                err.message, "Catatan admin mengandung karakter kontrol yang tidak diizinkan.",
                "{bad:?}"
            );
        }
        // Karakter kontrol diperiksa lebih dulu, sebelum panjang.
        let err = rejection(&format!("{}\u{0}", "a".repeat(2001)), limits::CATATAN_STAFF);
        assert!(err.message.contains("karakter kontrol"));

        assert!(check_text("baris 1\nbaris 2\r\ntab\there", limits::CATATAN_STAFF).is_ok());
        // Karakter khusus biasa (emoji, tanda baca, teks kanan-ke-kiri) bukan karakter kontrol.
        assert!(check_text("Sudah dicek ✔ — عبد الله", limits::CATATAN_STAFF).is_ok());
    }
}
