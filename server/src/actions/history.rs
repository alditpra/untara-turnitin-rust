//! Riwayat tiket yang sudah selesai, untuk admin (dengan halaman), termasuk menghapus banyak
//! riwayat sekaligus menurut saringan yang sama.
//!
//! Menyaring, mengurutkan, dan membagi halaman dilakukan SQLite lewat indeks, jadi aplikasi
//! tidak pernah memuat semua tiket ke memori.

use chrono::NaiveDate;
use serde_json::{Value, json};
use tracing::info;

use super::{remove_files, require_staff};
use crate::db;
use crate::error::AppError;
use crate::files::StoredFile;
use crate::http::AppState;
use crate::models::{AuthUser, HistoryFilter, SEARCH_SEPARATOR, Ticket};
use crate::settings::Settings;
use crate::time;
use crate::util;

/// `parseInt(value, 10) || fallback`: NaN, 0, dan nilai yang tidak ada menjadi `fallback`.
fn int_or(value: Option<&Value>, fallback: i64) -> i64 {
    match util::parse_int(value) {
        Some(parsed) if parsed != 0 => parsed,
        _ => fallback,
    }
}

/// Panjang maksimum kata kunci pencarian (karakter); sisanya dipotong, seperti `pageSize` yang
/// dibatasi. Kata kunci dicari di kolom `search_text` setiap tiket, jadi panjangnya tidak boleh
/// ditentukan klien.
const MAX_SEARCH_CHARS: usize = 200;

/// Rentang tanggal selesai tiket (tanggal kalender Jakarta), inklusif. Batas yang kosong
/// berarti terbuka: hanya `from` = sejak tanggal itu, hanya `to` = sampai tanggal itu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DateRange {
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
}

impl DateRange {
    /// Membaca `tanggalDari` dan `tanggalSampai` dari payload (`yyyy-MM-dd`; kosong = terbuka).
    fn from_payload(payload: &Value) -> Result<Self, AppError> {
        let from = parse_bound(payload.get("tanggalDari"), "tanggalDari")?;
        let to = parse_bound(payload.get("tanggalSampai"), "tanggalSampai")?;
        if from.zip(to).is_some_and(|(from, to)| from > to) {
            return Err(AppError::validation(
                "Tanggal awal tidak boleh melebihi tanggal akhir.",
            ));
        }
        Ok(Self { from, to })
    }

    /// Batas waktu selesai (ISO UTC) yang tanggal Jakarta-nya jatuh di dalam rentang ini,
    /// keduanya inklusif; `None` berarti sisi itu terbuka.
    fn key_bounds(&self) -> (Option<String>, Option<String>) {
        (
            self.from
                .map(|date| time::to_iso(time::jakarta_midnight(date))),
            self.to
                .map(|date| time::to_iso(time::jakarta_day_end(date))),
        )
    }
}

/// Satu batas rentang dari payload: kosong berarti terbuka, selain itu harus `yyyy-MM-DD`
/// yang benar (`field` hanya untuk pesan error).
fn parse_bound(value: Option<&Value>, field: &str) -> Result<Option<NaiveDate>, AppError> {
    let text = util::text(value);
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    time::parse_ymd(text).map(Some).ok_or_else(|| {
        AppError::validation(format!(
            "Format `{field}` tidak valid (gunakan YYYY-MM-DD)."
        ))
    })
}

/// Saringan riwayat dari payload `getHistory`, `previewDeleteHistory`, dan `deleteHistory`.
/// Ketiganya memakai field yang sama, jadi yang dihapus pasti yang tampil di Riwayat.
/// [`HistoryRequest::filter`] meminjam teks-teksnya.
#[derive(Debug, PartialEq)]
struct HistoryRequest {
    /// Kata kunci dalam huruf kecil, sudah dipotong ke [`MAX_SEARCH_CHARS`].
    search: String,
    /// Filter status (persis); `ALL` = semua.
    status: String,
    /// Filter prodi (persis); `ALL` = semua.
    prodi: String,
    /// Batas waktu selesai (ISO UTC), inklusif; `None` = terbuka.
    key_from: Option<String>,
    /// Lihat [`HistoryRequest::key_from`].
    key_to: Option<String>,
}

impl HistoryRequest {
    /// Membaca saringan dari payload. Field halaman (`page`, `pageSize`) tidak dibaca di sini.
    fn from_payload(payload: &Value) -> anyhow::Result<Self> {
        let search = util::text(payload.get("search"))
            .trim()
            .chars()
            .take(MAX_SEARCH_CHARS)
            .collect::<String>()
            .to_lowercase();
        // `String(payload.status || 'ALL').trim()`: filter yang tidak dikirim berarti semua.
        let status = util::text_or(payload.get("status"), "ALL")
            .trim()
            .to_string();
        let prodi = util::text_or(payload.get("prodi"), "ALL")
            .trim()
            .to_string();
        let (key_from, key_to) = DateRange::from_payload(payload)?.key_bounds();
        Ok(Self {
            search,
            status,
            prodi,
            key_from,
            key_to,
        })
    }

    /// Saringan untuk kueri riwayat; tiket `Revisi` dianggap selesai menurut `settings`.
    ///
    /// `None` bila kata kuncinya memuat pemisah antarkolom. Teks itu tidak mungkin ada di dalam
    /// satu kolom mana pun (teks masukan menolak karakter kontrol), jadi hasilnya pasti kosong,
    /// dan memang tak boleh dicari: di `search_text` pemisah itu justru bisa menyambung dua
    /// kolom, sehingga kueri mana pun yang memakainya mencocokkan tiket yang salah. Nilai `None`
    /// memaksa setiap pemanggil menangani kasus ini tanpa menyentuh database.
    fn filter(&self, settings: &Settings) -> Option<HistoryFilter<'_>> {
        if self.search.contains(SEARCH_SEPARATOR) {
            return None;
        }
        Some(HistoryFilter {
            maks_cek_per_tiket: settings.maks_cek_per_tiket,
            status: (self.status != "ALL").then_some(self.status.as_str()),
            prodi: (self.prodi != "ALL").then_some(self.prodi.as_str()),
            key_from: self.key_from.as_deref(),
            key_to: self.key_to.as_deref(),
            search: (!self.search.is_empty()).then_some(self.search.as_str()),
        })
    }
}

/// Batas jumlah tiket yang boleh dihapus sekali panggil `deleteHistory`. Transaksinya memegang
/// kunci tulis selama berjalan (penulis lain menunggu maksimal 10 detik, lalu `BUSY`), jadi
/// jumlahnya dibatasi; yang lebih banyak dihapus dengan periode yang lebih sempit.
const MAX_BULK_DELETE_TICKETS: i64 = 10_000;

/// Apa yang akan terhapus menurut satu saringan: hasil [`deletion_preview`].
#[derive(Default)]
struct DeletionPreview {
    /// Jumlah tiket riwayat yang cocok dengan saringan.
    tickets: i64,
    /// Berkas yang ikut terhapus — hanya yang tidak lagi dipakai tiket lain.
    files: Vec<StoredFile>,
    /// Ukuran total `files`, dalam byte.
    bytes: i64,
}

impl DeletionPreview {
    /// Respons `previewDeleteHistory`.
    fn preview_json(&self) -> Value {
        json!({
            "tickets": self.tickets,
            "files": self.files.len(),
            "bytes": self.bytes,
        })
    }

    /// Respons `deleteHistory`.
    fn deleted_json(&self) -> Value {
        json!({
            "deletedTickets": self.tickets,
            "deletedFiles": self.files.len(),
            "bytes": self.bytes,
        })
    }
}

/// Dalam satu transaksi atau snapshot: tiket riwayat yang lolos `filter`, dan berkas yang ikut
/// terhapus bila tiket-tiket itu dihapus. Saringan yang tidak cocok dengan apa pun bukan error
/// — hasilnya nol.
async fn deletion_preview(
    connection: &mut sqlx::SqliteConnection,
    filter: &HistoryFilter<'_>,
) -> anyhow::Result<DeletionPreview> {
    let tickets = Ticket::history_count(&mut *connection, filter).await?;
    if tickets > MAX_BULK_DELETE_TICKETS {
        return Err(AppError::validation(format!(
            "Terlalu banyak tiket untuk dihapus sekaligus (maksimal {MAX_BULK_DELETE_TICKETS} tiket). Persempit periodenya."
        ))
        .into());
    }
    if tickets == 0 {
        return Ok(DeletionPreview::default());
    }
    let files = Ticket::files_only_used_by_history(connection, filter).await?;
    let bytes = files.iter().map(|file| file.size_bytes).sum();
    Ok(DeletionPreview {
        tickets,
        files,
        bytes,
    })
}

pub async fn get_history(
    state: &AppState,
    user: &AuthUser,
    payload: &mut Value,
    settings: &Settings,
) -> anyhow::Result<Value> {
    require_staff(state, user).await?;

    let page_size = int_or(payload.get("pageSize"), 20).clamp(1, 100) as usize;
    let requested_page = int_or(payload.get("page"), 1).max(1);
    let request = HistoryRequest::from_payload(payload)?;
    let Some(filter) = request.filter(settings) else {
        // Kata kunci yang mustahil cocok: satu halaman kosong, tanpa membaca database.
        return Ok(json!({
            "items": [],
            "page": 1,
            "pageSize": page_size,
            "totalItems": 0,
            "totalPages": 1,
        }));
    };

    // Jumlah dan isi halaman dibaca dalam satu transaksi baca, jadi keduanya berasal dari
    // snapshot yang sama — seperti saat keduanya dihitung dari satu daftar di memori — dan
    // memakai satu koneksi, bukan dua.
    let mut snapshot = state.db.begin().await?;

    // `count(*)` tidak mungkin negatif; `div_ceil` untuk `i64` belum stabil, jadi pakai `usize`.
    let total_items = Ticket::history_count(&mut *snapshot, &filter).await?.max(0) as usize;
    let total_pages = total_items.div_ceil(page_size).max(1);
    let page = requested_page.min(total_pages as i64);
    let items = if total_items == 0 {
        Vec::new()
    } else {
        let offset = (page - 1) * page_size as i64;
        Ticket::history_page(&mut *snapshot, &filter, page_size as i64, offset).await?
    };
    snapshot.commit().await?;

    Ok(json!({
        "items": items,
        "page": page,
        "pageSize": page_size,
        "totalItems": total_items,
        "totalPages": total_pages,
    }))
}

/// Pratinjau `delete_history`: berapa tiket yang akan terhapus dengan saringan payload yang
/// sama, dan berapa banyak serta seberapa besar berkasnya. Tidak mengubah apa pun.
///
/// `expectedTickets` opsional di [`delete_history`] memastikan yang dihapus tepat yang sudah
/// dikonfirmasi dari pratinjau ini.
pub async fn preview_delete_history(
    state: &AppState,
    user: &AuthUser,
    payload: &Value,
    settings: &Settings,
) -> anyhow::Result<Value> {
    require_staff(state, user).await?;
    let request = HistoryRequest::from_payload(payload)?;
    let Some(filter) = request.filter(settings) else {
        return Ok(DeletionPreview::default().preview_json());
    };

    // Jumlah tiket dan berkasnya dibaca dari snapshot yang sama.
    let mut snapshot = state.db.begin().await?;
    let preview = deletion_preview(&mut snapshot, &filter).await?;
    snapshot.commit().await?;
    Ok(preview.preview_json())
}

/// Menghapus sekaligus semua tiket riwayat yang cocok dengan saringan payload — saringan yang
/// sama dengan `get_history` — beserta berkasnya. Aturannya sama dengan `deleteTicket`; berkas
/// yang masih dipakai tiket lain tidak ikut terhapus.
///
/// `expectedTickets` (pilihan) adalah jumlah pada pratinjau yang baru saja dilihat admin: bila
/// daftarnya sudah berubah sejak itu, tidak ada yang dihapus dan permintaan ditolak.
pub async fn delete_history(
    state: &AppState,
    user: &AuthUser,
    payload: &Value,
    settings: &Settings,
) -> anyhow::Result<Value> {
    let staff = require_staff(state, user).await?;
    let request = HistoryRequest::from_payload(payload)?;
    let expected_tickets = match payload.get("expectedTickets") {
        None | Some(Value::Null) => None,
        Some(value) => match util::parse_int(Some(value)) {
            Some(count) if count >= 0 => Some(count),
            _ => {
                return Err(AppError::validation(
                    "`expectedTickets` harus berupa bilangan bulat yang tidak negatif.",
                )
                .into());
            }
        },
    };
    let Some(filter) = request.filter(settings) else {
        return Ok(DeletionPreview::default().deleted_json());
    };

    let preview = {
        let mut tx = db::begin_immediate(&state.db).await?;
        let preview = deletion_preview(&mut tx, &filter).await?;
        if let Some(expected) = expected_tickets
            && expected != preview.tickets
        {
            return Err(AppError::validation(format!(
                "Jumlah tiket berubah sejak dihitung (pratinjau {expected}, sekarang {}). Hitung ulang, lalu hapus lagi.",
                preview.tickets
            ))
            .into());
        }
        // Nomor tiket dicatat lebih dulu, selama barisnya masih ada.
        Ticket::record_history_deletion(
            &mut *tx,
            &filter,
            &staff.email,
            &time::to_iso(time::now()),
        )
        .await?;
        StoredFile::delete_all(&mut *tx, &preview.files).await?;
        let deleted = Ticket::delete_history(&mut *tx, &filter).await?;
        tx.commit().await?;
        debug_assert_eq!(
            i64::try_from(deleted),
            Ok(preview.tickets),
            "jumlah tiket dihitung dan dihapus dalam transaksi yang sama"
        );
        preview
    };

    remove_files(state, &preview.files).await;
    // Hanya angka: kata kunci pencarian bisa memuat nama mahasiswa.
    info!(
        tickets = preview.tickets,
        files = preview.files.len(),
        bytes = preview.bytes,
        "riwayat dihapus menurut filter"
    );
    Ok(preview.deleted_json())
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use serde_json::json;

    use super::*;
    use crate::error::ErrorCode;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("tanggal tes valid")
    }

    fn range(from: Option<NaiveDate>, to: Option<NaiveDate>) -> DateRange {
        DateRange { from, to }
    }

    #[test]
    fn date_range_is_open_without_bounds() {
        let expected = range(None, None);
        assert_eq!(DateRange::from_payload(&json!({})).unwrap(), expected);
        assert_eq!(
            DateRange::from_payload(&json!({ "tanggalDari": "", "tanggalSampai": "  " })).unwrap(),
            expected,
            "kosong atau spasi = terbuka"
        );
        assert_eq!(
            DateRange::from_payload(&json!({ "tanggalDari": null, "tanggalSampai": [] })).unwrap(),
            expected,
            "nilai bukan teks dibaca kosong, seperti filter lain"
        );
        assert_eq!(
            expected.key_bounds(),
            (None, None),
            "tanpa batas tidak ada saringan waktu"
        );
    }

    #[test]
    fn date_range_reads_both_bounds() {
        let parsed = DateRange::from_payload(
            &json!({ "tanggalDari": " 2026-12-01 ", "tanggalSampai": "2026-12-05" }),
        )
        .unwrap();
        assert_eq!(
            parsed,
            range(Some(date(2026, 12, 1)), Some(date(2026, 12, 5))),
            "spasi di pinggir dibuang"
        );
        assert_eq!(
            DateRange::from_payload(&json!({ "tanggalSampai": "2026-12-05" })).unwrap(),
            range(None, Some(date(2026, 12, 5))),
            "hanya batas akhir: dari kapan pun"
        );
    }

    #[test]
    fn date_range_rejects_bounds_that_are_not_ymd() {
        for malformed in [
            "2026-13-01",
            "2026-02-30",
            "2026-2-5",
            "05/12/2026",
            "2026-12-05T00:00:00Z",
            "kemarin",
        ] {
            let err = DateRange::from_payload(&json!({ "tanggalDari": malformed }))
                .expect_err("format salah ditolak");
            assert_eq!(err.code, ErrorCode::Validation, "{malformed:?}");
            assert_eq!(
                err.message, "Format `tanggalDari` tidak valid (gunakan YYYY-MM-DD).",
                "{malformed:?}"
            );
        }
        let err = DateRange::from_payload(&json!({ "tanggalSampai": "besok" }))
            .expect_err("format salah ditolak");
        assert_eq!(
            err.message, "Format `tanggalSampai` tidak valid (gunakan YYYY-MM-DD).",
            "pesan menyebut field yang salah"
        );
    }

    /// `getHistory`, `previewDeleteHistory`, dan `deleteHistory` membaca saringan yang sama,
    /// jadi pratinjau dan penghapusan pasti mengikuti apa yang tampil di Riwayat.
    #[test]
    fn history_request_reads_the_filters_shared_by_view_preview_and_delete() {
        let settings = Settings::default();
        let everything = HistoryRequest::from_payload(&json!({})).expect("payload kosong");
        assert_eq!(
            everything.filter(&settings),
            Some(HistoryFilter {
                maks_cek_per_tiket: settings.maks_cek_per_tiket,
                status: None,
                prodi: None,
                key_from: None,
                key_to: None,
                search: None,
            })
        );

        // Field halaman tidak ikut dibaca: saringan tidak bergantung padanya.
        let request = HistoryRequest::from_payload(&json!({
            "search": "  Rina MAHASISWI  ",
            "status": "Lulus",
            "prodi": "ALL",
            "tanggalDari": "2025-08-01",
            "tanggalSampai": "2025-08-31",
            "page": 3,
            "pageSize": 50,
        }))
        .expect("payload valid");
        assert_eq!(
            request.search, "rina mahasiswi",
            "dipangkas dan dihurufkecilkan"
        );
        let filter = request.filter(&settings).expect("kata kunci biasa");
        assert_eq!(filter.status, Some("Lulus"));
        assert_eq!(filter.prodi, None, "ALL berarti semua");
        assert_eq!(filter.search, Some("rina mahasiswi"));
        let from = time::to_iso(time::jakarta_midnight(date(2025, 8, 1)));
        let to = time::to_iso(time::jakarta_day_end(date(2025, 8, 31)));
        assert_eq!(filter.key_from, Some(from.as_str()));
        assert_eq!(filter.key_to, Some(to.as_str()));

        // Kata kunci dipotong seperti di `getHistory`…
        let long = "x".repeat(MAX_SEARCH_CHARS + 50);
        let request =
            HistoryRequest::from_payload(&json!({ "search": long })).expect("payload valid");
        assert_eq!(request.search.chars().count(), MAX_SEARCH_CHARS);
        // …dan pemisah kolom tidak menghasilkan saringan sama sekali, jadi tidak ada kueri yang
        // bisa mencocokkan tiket lintas kolom.
        let impossible = HistoryRequest::from_payload(&json!({
            "search": format!("rina{SEARCH_SEPARATOR}mhs"),
        }))
        .expect("payload valid");
        assert_eq!(impossible.filter(&settings), None);

        // Tanggal yang salah ditolak sama seperti di `getHistory`.
        let error = HistoryRequest::from_payload(&json!({ "tanggalSampai": "besok" }))
            .expect_err("format salah ditolak");
        let err = error.downcast_ref::<AppError>().expect("AppError");
        assert_eq!(err.code, ErrorCode::Validation);
        assert_eq!(
            err.message,
            "Format `tanggalSampai` tidak valid (gunakan YYYY-MM-DD)."
        );
    }

    #[test]
    fn date_range_rejects_an_inverted_range() {
        let err = DateRange::from_payload(&json!({
            "tanggalDari": "2026-12-05",
            "tanggalSampai": "2026-12-04",
        }))
        .expect_err("rentang terbalik ditolak");
        assert_eq!(err.code, ErrorCode::Validation);
        assert_eq!(
            err.message,
            "Tanggal awal tidak boleh melebihi tanggal akhir."
        );

        // Satu hari saja, atau hanya satu batas yang diisi, bukan rentang terbalik.
        assert_eq!(
            DateRange::from_payload(&json!({
                "tanggalDari": "2026-12-04",
                "tanggalSampai": "2026-12-04",
            }))
            .unwrap(),
            range(Some(date(2026, 12, 4)), Some(date(2026, 12, 4)))
        );
        assert_eq!(
            DateRange::from_payload(&json!({ "tanggalDari": "2026-12-05" })).unwrap(),
            range(Some(date(2026, 12, 5)), None)
        );
    }

    /// Satu hari di Jakarta = 07.00 UTC kemarin s.d. 06.59.59.999 UTC hari itu; dibandingkan
    /// sebagai teks ISO, yang urutannya sama dengan urutan waktunya.
    #[test]
    fn date_range_key_bounds_are_the_jakarta_days_in_utc() {
        let dec_4 = range(Some(date(2026, 12, 4)), Some(date(2026, 12, 4)));
        assert_eq!(
            dec_4.key_bounds(),
            (
                Some("2026-12-03T17:00:00.000Z".to_string()),
                Some("2026-12-04T16:59:59.999Z".to_string())
            )
        );

        // Lintas tahun: 1 Januari 2027 dimulai 31 Desember 2026 17.00 UTC.
        assert_eq!(
            range(Some(date(2027, 1, 1)), Some(date(2027, 1, 1))).key_bounds(),
            (
                Some("2026-12-31T17:00:00.000Z".to_string()),
                Some("2027-01-01T16:59:59.999Z".to_string())
            )
        );

        // Hanya satu batas: sisi lainnya terbuka.
        assert_eq!(
            range(Some(date(2026, 12, 4)), None).key_bounds().1,
            None,
            "sejak 4 Des"
        );
        assert_eq!(
            range(None, Some(date(2026, 12, 4))).key_bounds().0,
            None,
            "sampai 4 Des"
        );
    }
}
