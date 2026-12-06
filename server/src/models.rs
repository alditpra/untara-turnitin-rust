//! Model domain: tiket, profil, staf, dan pengguna terautentikasi.
//!
//! Bentuk JSON-nya adalah kontrak dengan frontend:
//! [types.ts](../../../src/lib/types.ts) membacanya apa adanya.

use std::collections::HashSet;
use std::fmt;
use std::str::FromStr;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sqlx::sqlite::SqliteRow;
use sqlx::{Executor, FromRow, Row, Sqlite};

use crate::files::StoredFile;

/// Daftar kolom tiket, dalam urutan [`Ticket::from_row`]. Ditulis dengan `\` di akhir baris
/// supaya spasi dan koma antarkolom tidak berubah.
macro_rules! ticket_columns {
    () => {
        "id, created_at, updated_at, email, nim, name, prodi, doc_type, title, \
         naskah_file_id, proof_file_id, status, fix_target, fix_count, score, result_file_id, \
         staff_note, processed_by, finished_at, whatsapp, check_count, check_history"
    };
}

/// `SELECT` semua kolom tiket sebagai string literal; `$tail` mis. `"WHERE id = ?"`. sqlx 0.9
/// hanya menerima SQL literal (`SqlSafeStr`), dan `concat!` tetap menghasilkan literal. Urutan
/// kolomnya mengikuti [`Ticket::from_row`].
///
/// `$tail` harus berupa literal: argumen `concat!(…)` atau makro lain tidak cocok dengan
/// `literal`. Untuk SQL yang perlu dirangkai dari potongan lain, lihat `HISTORY_PAGE_SQL`.
macro_rules! select_tickets {
    ($tail:literal) => {
        concat!("SELECT ", ticket_columns!(), " FROM tickets ", $tail)
    };
}

/// Jumlah cek yang sudah dipakai menurut database, sama seperti [`Ticket::check_count`]: kolom
/// `check_count`, atau panjang `check_history` bila kolomnya 0.
macro_rules! ticket_checks_used {
    () => {
        "(CASE WHEN check_count > 0 THEN check_count ELSE json_array_length(check_history) END)"
    };
}

/// Predikat SQL "tiket sudah selesai", sama seperti [`Ticket::is_closed`]: `Lulus` atau
/// `Ditolak`, atau `Revisi` yang jumlah ceknya sudah mencapai `?` (`maksCekPerTiket`).
macro_rules! ticket_closed {
    () => {
        concat!(
            "(status IN ('Lulus', 'Ditolak') OR (status = 'Revisi' AND ",
            ticket_checks_used!(),
            " >= ?))"
        )
    };
}

/// Saringan riwayat admin tanpa kata `WHERE`: tiket yang sudah selesai yang lolos saringan.
/// Sembilan parameter, dipasang berurutan oleh `bind_history_filter!`: `maks_cek_per_tiket`,
/// `status` dua kali (`NULL` = semua status), `prodi` dua kali, batas bawah dan atas `history_key`
/// (inklusif; `NULL` = terbuka), lalu `search` dua kali (`NULL` = tanpa kata kunci).
///
/// Batas waktu tidak boleh `? IS NULL OR …`: bentuk itu tidak bisa dipakai untuk melompat lewat
/// indeks. Sebagai gantinya batas kosong menjadi `''` dan `X''` (BLOB, yang selalu lebih besar
/// daripada TEXT), sehingga keduanya tetap dibandingkan langsung. Tidak ada kondisi yang bisa
/// bernilai `NULL`, jadi saringan utuh bisa dibalik dengan `NOT (…)`
/// (`OTHER_FILE_OWNERS_SQL`).
macro_rules! history_predicate {
    () => {
        concat!(
            ticket_closed!(),
            " AND (? IS NULL OR status = ?) AND (? IS NULL OR prodi = ?)",
            " AND history_key >= COALESCE(?, '') AND history_key <= COALESCE(?, X'')",
            " AND (? IS NULL OR instr(search_text, ?) > 0)"
        )
    };
}

/// `WHERE` riwayat admin: tiket yang sudah selesai yang lolos saringan.
macro_rules! history_where {
    () => {
        concat!("WHERE ", history_predicate!())
    };
}

/// Memasang nilai `HistoryFilter` ke parameter `history_where!`, berurutan.
macro_rules! bind_history_filter {
    ($query:expr, $filter:expr) => {{
        $query
            .bind($filter.maks_cek_per_tiket)
            .bind($filter.status)
            .bind($filter.status)
            .bind($filter.prodi)
            .bind($filter.prodi)
            .bind($filter.key_from)
            .bind($filter.key_to)
            .bind($filter.search)
            .bind($filter.search)
    }};
}

/// Jumlah tiket yang lolos `history_where!` (lihat [`Ticket::history_count`]). Tanpa `INDEXED BY`:
/// perencana SQLite memilih indeks status, jadi tiket yang belum selesai dilewati.
const HISTORY_COUNT_SQL: &str = concat!("SELECT count(*) FROM tickets ", history_where!());

/// Satu halaman riwayat admin (lihat [`Ticket::history_page`]). `INDEXED BY` memaksa indeks
/// waktu selesai dipakai, sehingga satu halaman dibaca tanpa memindai atau mengurutkan sisanya;
/// `rowid` (urutan masuk) menjadi pemecah seri. Dua parameter
/// terakhir: `LIMIT ? OFFSET ?`.
const HISTORY_PAGE_SQL: &str = concat!(
    "SELECT ",
    ticket_columns!(),
    " FROM tickets INDEXED BY tickets_history_idx ",
    history_where!(),
    " ORDER BY history_key DESC, rowid LIMIT ? OFFSET ?"
);

/// Tiket yang belum selesai: lengkapnya kebalikan `ticket_closed!`, dengan jumlah cek yang
/// sudah dipakai ditulis ulang sebagai `< ?` supaya indeks status bisa dipakai. Satu parameter:
/// `maksCekPerTiket`.
const OPEN_TICKETS_SQL: &str = concat!(
    "SELECT ",
    ticket_columns!(),
    " FROM tickets WHERE status IN ('Menunggu', 'Diproses', 'Perlu Perbaikan')",
    " OR (status = 'Revisi' AND ",
    ticket_checks_used!(),
    " < ?) ORDER BY rowid"
);

/// Kolom tiket yang menunjuk berkas: tiga berkas yang sekarang, dan `check_history` yang di
/// dalamnya memuat ID berkas tiap putaran. Dipakai untuk mengumpulkan ID berkas yang dirujuk.
macro_rules! ticket_file_owners {
    () => {
        "naskah_file_id, proof_file_id, result_file_id, check_history"
    };
}

/// Berkas-berkas yang dirujuk tiket riwayat yang lolos saringan (parameternya sama dengan
/// `history_where!`), untuk [`Ticket::files_only_used_by_history`].
const HISTORY_FILE_OWNERS_SQL: &str = concat!(
    "SELECT ",
    ticket_file_owners!(),
    " FROM tickets ",
    history_where!()
);

/// Berkas-berkas yang dirujuk tiket yang **tidak** lolos saringan riwayat: yang belum selesai,
/// dan riwayat di luar saringan. Parameternya sama dengan `history_where!`. Tanda kurungnya
/// wajib: tanpa itu `NOT` hanya membalik syarat pertama, bukan seluruh saringan.
const OTHER_FILE_OWNERS_SQL: &str = concat!(
    "SELECT ",
    ticket_file_owners!(),
    " FROM tickets WHERE NOT (",
    history_predicate!(),
    ")"
);

/// ID yang berada di dalam rentang [`from`, `to`) — dipakai untuk ID yang diawali sebuah prefiks.
/// Tiket yang sudah dihapus ikut dihitung (tabel `deleted_tickets`), supaya nomornya tidak
/// dipakai ulang. Satu ID tidak pernah ada di kedua tabel, jadi `UNION ALL` tidak perlu
/// menyaring duplikat. Empat parameter: batas bawah dan atas, masing-masing dua kali.
const IDS_IN_RANGE_SQL: &str = "SELECT id FROM tickets WHERE id >= ? AND id < ? \
     UNION ALL SELECT id FROM deleted_tickets WHERE id >= ? AND id < ? ORDER BY id";

/// ID yang diawali sebuah prefiks, tanpa rentang (jarang terjadi; lihat
/// `Ticket::prefix_upper_bound`). Empat parameter: panjang prefiks (karakter) dan prefiksnya,
/// masing-masing dua kali.
const IDS_STARTING_WITH_SQL: &str = "SELECT id FROM tickets WHERE substr(id, 1, ?) = ? \
     UNION ALL SELECT id FROM deleted_tickets WHERE substr(id, 1, ?) = ? ORDER BY id";

/// Pemisah antarkolom di `search_text` (lihat `Ticket::search_text`): karakter kontrol yang
/// tidak mungkin ada di dalam kolom mana pun, karena teks masukan menolak karakter kontrol.
pub const SEARCH_SEPARATOR: &str = "\u{1f}";

/// Status tiket; nama wire-nya sama dengan nama variannya.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TicketStatus {
    /// Menunggu diverifikasi admin.
    Menunggu,
    /// Sedang dikerjakan admin.
    Diproses,
    /// Menunggu mahasiswa memperbaiki berkas.
    PerluPerbaikan,
    /// Skor memenuhi syarat.
    Lulus,
    /// Skor di atas batas; masih bisa revisi selama kuota tersisa.
    Revisi,
    /// Dibatalkan permanen.
    Ditolak,
}

impl TicketStatus {
    /// Nama status seperti di JSON dan di database.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Menunggu => "Menunggu",
            Self::Diproses => "Diproses",
            Self::PerluPerbaikan => "Perlu Perbaikan",
            Self::Lulus => "Lulus",
            Self::Revisi => "Revisi",
            Self::Ditolak => "Ditolak",
        }
    }

    /// Sedang berada di antrean aktif (bisa diklaim/diproses admin).
    pub fn is_active(self) -> bool {
        matches!(self, Self::Menunggu | Self::Diproses)
    }
}

impl FromStr for TicketStatus {
    type Err = UnknownValue;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "Menunggu" => Ok(Self::Menunggu),
            "Diproses" => Ok(Self::Diproses),
            "Perlu Perbaikan" => Ok(Self::PerluPerbaikan),
            "Lulus" => Ok(Self::Lulus),
            "Revisi" => Ok(Self::Revisi),
            "Ditolak" => Ok(Self::Ditolak),
            other => Err(UnknownValue::new("status tiket", other)),
        }
    }
}

impl fmt::Display for TicketStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for TicketStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for TicketStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        raw.parse().map_err(D::Error::custom)
    }
}

/// Target berkas yang perlu diperbaiki saat status `Perlu Perbaikan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixTarget {
    /// Hanya naskah.
    Naskah,
    /// Hanya bukti pembayaran.
    BuktiBayar,
    /// Naskah dan bukti pembayaran.
    Keduanya,
}

impl FixTarget {
    /// Nama target seperti di JSON dan di database.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Naskah => "Naskah",
            Self::BuktiBayar => "Bukti_Bayar",
            Self::Keduanya => "Keduanya",
        }
    }

    /// Apakah naskah perlu diganti untuk target ini.
    pub fn needs_naskah(self) -> bool {
        matches!(self, Self::Naskah | Self::Keduanya)
    }

    /// Apakah bukti pembayaran perlu diganti untuk target ini.
    pub fn needs_bukti(self) -> bool {
        matches!(self, Self::BuktiBayar | Self::Keduanya)
    }

    /// Label target untuk pesan kepada mahasiswa.
    pub fn label(self) -> &'static str {
        match self {
            Self::Naskah => "File Naskah",
            Self::BuktiBayar => "Bukti Pembayaran",
            Self::Keduanya => "File Naskah dan Bukti Pembayaran",
        }
    }
}

impl FromStr for FixTarget {
    type Err = UnknownValue;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "Naskah" => Ok(Self::Naskah),
            "Bukti_Bayar" => Ok(Self::BuktiBayar),
            "Keduanya" => Ok(Self::Keduanya),
            other => Err(UnknownValue::new("target perbaikan", other)),
        }
    }
}

/// `Option<FixTarget>` diserialisasi sebagai nama target atau string kosong.
fn serialize_fix_target<S: Serializer>(
    target: &Option<FixTarget>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match target {
        Some(target) => serializer.serialize_str(target.as_str()),
        None => serializer.serialize_str(""),
    }
}

/// Nilai dari database atau JSON yang tidak dikenal; berarti data rusak.
#[derive(Debug, thiserror::Error)]
#[error("nilai {kind} tidak dikenal: {value:?}")]
pub struct UnknownValue {
    kind: &'static str,
    value: String,
}

impl UnknownValue {
    pub(crate) fn new(kind: &'static str, value: &str) -> Self {
        Self {
            kind,
            value: value.to_string(),
        }
    }
}

/// Satu putaran cek Turnitin pada sebuah tiket (item `Riwayat_Cek`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckRecord {
    /// Nomor putaran (1 = cek awal).
    pub putaran: i64,
    /// Waktu cek (ISO-8601 UTC).
    pub waktu_cek: String,
    /// Skor similarity yang dibulatkan.
    pub skor_similarity: i64,
    /// Hasil putaran ini.
    pub status: TicketStatus,
    /// ID berkas naskah yang dicek pada putaran ini.
    pub file_naskah_id: String,
    /// ID PDF hasil putaran ini.
    pub file_hasil_id: String,
    /// Catatan admin untuk putaran ini.
    pub catatan_staff: String,
    /// Nama admin yang memproses.
    pub diproses_oleh: String,
}

/// Tiket cek Turnitin. Bentuk JSON-nya dibaca frontend apa adanya (lihat `API.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    /// ID `TRN-yyyyMMdd-NNN`.
    pub id_tiket: String,
    /// Waktu pengajuan (ISO-8601 UTC).
    pub timestamp: String,
    /// Waktu terakhir diubah.
    pub waktu_update: String,
    /// Email pemilik tiket.
    pub email: String,
    /// NIM mahasiswa.
    pub nim: String,
    /// Nama lengkap mahasiswa saat pengajuan.
    pub nama: String,
    /// Program studi saat pengajuan.
    pub prodi: String,
    /// Jenis dokumen.
    pub jenis_dokumen: String,
    /// Judul singkat.
    pub judul_singkat: String,
    /// ID berkas naskah saat ini.
    pub file_naskah_id: String,
    /// ID berkas bukti pembayaran saat ini.
    pub file_bukti_bayar_id: String,
    /// Status saat ini.
    pub status: TicketStatus,
    /// Berkas yang perlu diperbaikan (hanya saat `Perlu Perbaikan`).
    #[serde(serialize_with = "serialize_fix_target")]
    pub target_perbaikan: Option<FixTarget>,
    /// Sudah berapa kali berkas diperbaiki.
    pub jumlah_perbaikan: i64,
    /// Jumlah cek yang sudah dipakai.
    pub jumlah_cek: i64,
    /// Riwayat tiap putaran cek.
    pub riwayat_cek: Vec<CheckRecord>,
    /// Skor similarity terakhir; `null` bila belum ada.
    pub skor_similarity: Option<i64>,
    /// ID PDF hasil terakhir.
    pub file_hasil_id: String,
    /// Catatan admin.
    pub catatan_staff: String,
    /// Nama admin yang terakhir memproses.
    pub diproses_oleh: String,
    /// Waktu selesai; kosong bila tiket belum selesai.
    pub waktu_selesai: String,
    /// Nomor WhatsApp mahasiswa saat pengajuan.
    pub no_whatsapp: String,
}

/// Saringan daftar riwayat admin untuk [`Ticket::history_count`] dan [`Ticket::history_page`].
/// Semua batasnya inklusif, dan `None` berarti sisi itu tidak disaring.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HistoryFilter<'a> {
    /// `maksCekPerTiket`: tiket `Revisi` dianggap selesai bila jumlah ceknya mencapainya.
    pub maks_cek_per_tiket: f64,
    /// Hanya tiket dengan status ini (persis, mis. `"Lulus"`).
    pub status: Option<&'a str>,
    /// Hanya tiket prodi ini (persis).
    pub prodi: Option<&'a str>,
    /// Waktu selesai tiket (ISO-8601 UTC) paling awal dan paling akhir.
    pub key_from: Option<&'a str>,
    /// Lihat [`HistoryFilter::key_from`].
    pub key_to: Option<&'a str>,
    /// Kata kunci dalam huruf kecil, dicari di ID tiket, NIM, nama, email, dan judul. Tidak
    /// boleh memuat [`SEARCH_SEPARATOR`]: di `search_text` pemisah itu ada di antara dua kolom,
    /// jadi kata kunci semacam itu bisa menyambung dua kolom.
    pub search: Option<&'a str>,
}

impl Ticket {
    /// Jumlah cek: nilai eksplisit bila lebih dari 0, kalau tidak panjang riwayat.
    pub fn check_count(&self) -> i64 {
        if self.jumlah_cek > 0 {
            self.jumlah_cek
        } else {
            self.riwayat_cek.len() as i64
        }
    }

    /// Lulus/Ditolak selalu selesai; Revisi selesai bila kuota cek habis.
    pub fn is_closed(&self, maks_cek_per_tiket: f64) -> bool {
        match self.status {
            TicketStatus::Lulus | TicketStatus::Ditolak => true,
            TicketStatus::Revisi => self.check_count() as f64 >= maks_cek_per_tiket,
            _ => false,
        }
    }

    /// Kelima kolom yang dicari riwayat admin dalam huruf kecil (Unicode penuh, seperti
    /// `toLowerCase()` di JavaScript), dipisah [`SEARCH_SEPARATOR`]. Nilai kolom `search_text`;
    /// ditulis sekali di [`Ticket::insert`], karena kelima kolom itu tidak pernah berubah
    /// setelah tiket dibuat ([`Ticket::save`] tidak menyentuhnya).
    fn search_text(&self) -> String {
        [
            self.id_tiket.as_str(),
            self.nim.as_str(),
            self.nama.as_str(),
            self.email.as_str(),
            self.judul_singkat.as_str(),
        ]
        .map(str::to_lowercase)
        .join(SEARCH_SEPARATOR)
    }

    /// ID berkas yang dirujuk tiket ini: naskah, bukti, dan PDF hasil yang sekarang, ditambah
    /// berkas tiap putaran cek. Yang kosong ditiadakan, tanpa duplikat, urut naik.
    pub fn file_ids(&self) -> Vec<&str> {
        let mut ids: Vec<&str> = [
            self.file_naskah_id.as_str(),
            self.file_bukti_bayar_id.as_str(),
            self.file_hasil_id.as_str(),
        ]
        .into_iter()
        .chain(
            self.riwayat_cek
                .iter()
                .flat_map(|check| [check.file_naskah_id.as_str(), check.file_hasil_id.as_str()]),
        )
        .filter(|id| !id.is_empty())
        .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Apakah `email` (sudah lowercase) adalah pemilik tiket.
    pub fn is_owned_by(&self, email: &str) -> bool {
        self.email.trim().to_lowercase() == email
    }

    /// Memuat satu tiket berdasarkan ID.
    pub async fn load<'e, E>(executor: E, id: &str) -> anyhow::Result<Option<Self>>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        Ok(sqlx::query_as::<_, Self>(select_tickets!("WHERE id = ?"))
            .bind(id)
            .fetch_optional(executor)
            .await?)
    }

    /// Tiket yang belum selesai dalam urutan masuk (antrean staf): lengkapnya kebalikan
    /// [`Ticket::is_closed`], disaring oleh database.
    pub async fn load_open<'e, E>(executor: E, maks_cek_per_tiket: f64) -> anyhow::Result<Vec<Self>>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        Ok(sqlx::query_as::<_, Self>(OPEN_TICKETS_SQL)
            .bind(maks_cek_per_tiket)
            .fetch_all(executor)
            .await?)
    }

    /// Jumlah tiket yang sudah selesai dan lolos `filter`.
    pub async fn history_count<'e, E>(
        executor: E,
        filter: &HistoryFilter<'_>,
    ) -> anyhow::Result<i64>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        let count: i64 = bind_history_filter!(sqlx::query_scalar(HISTORY_COUNT_SQL), filter)
            .fetch_one(executor)
            .await?;
        Ok(count)
    }

    /// Satu halaman riwayat admin: tiket yang sudah selesai dan lolos `filter`, terbaru lebih
    /// dulu menurut waktu selesai (waktu ubah, kalau kosong waktu ajukan), lalu urutan masuk
    /// untuk yang sama waktunya. `offset` baris dilewati sebelum `limit` baris diambil.
    pub async fn history_page<'e, E>(
        executor: E,
        filter: &HistoryFilter<'_>,
        limit: i64,
        offset: i64,
    ) -> anyhow::Result<Vec<Self>>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        Ok(
            bind_history_filter!(sqlx::query_as::<_, Self>(HISTORY_PAGE_SQL), filter)
                .bind(limit)
                .bind(offset)
                .fetch_all(executor)
                .await?,
        )
    }

    /// Memuat semua tiket milik satu email dalam urutan masuk.
    pub async fn load_for_email<'e, E>(executor: E, email: &str) -> anyhow::Result<Vec<Self>>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        Ok(sqlx::query_as::<_, Self>(select_tickets!(
            "WHERE lower(trim(email)) = ? ORDER BY rowid"
        ))
        .bind(email)
        .fetch_all(executor)
        .await?)
    }

    /// Jumlah tiket aktif (Menunggu/Diproses) milik satu email, untuk batas antrean.
    pub async fn count_active_for_email<'e, E>(executor: E, email: &str) -> anyhow::Result<i64>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM tickets \
             WHERE lower(trim(email)) = ? AND status IN ('Menunggu', 'Diproses')",
        )
        .bind(email)
        .fetch_one(executor)
        .await?;
        Ok(count)
    }

    /// ID tiket yang diawali `prefix` (untuk menentukan nomor urut berikutnya), urut naik.
    /// ID tiket yang sudah dihapus ikut dikembalikan, jadi nomornya tidak dipakai ulang.
    /// Dicari sebagai rentang di indeks ID, bukan `LIKE 'prefix%'`: dengan parameter terikat,
    /// `LIKE` memindai seluruh indeks.
    pub async fn ids_with_prefix<'e, E>(executor: E, prefix: &str) -> anyhow::Result<Vec<String>>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        let upper = Self::prefix_upper_bound(prefix);
        let query = match upper.as_deref() {
            Some(upper) => sqlx::query_scalar::<_, String>(IDS_IN_RANGE_SQL)
                .bind(prefix)
                .bind(upper)
                .bind(prefix)
                .bind(upper),
            // Jarang terjadi (lihat `prefix_upper_bound`); tetap benar, hanya tidak seek.
            None => {
                let len = i64::try_from(prefix.chars().count()).unwrap_or(i64::MAX);
                sqlx::query_scalar::<_, String>(IDS_STARTING_WITH_SQL)
                    .bind(len)
                    .bind(prefix)
                    .bind(len)
                    .bind(prefix)
            }
        };
        Ok(query.fetch_all(executor).await?)
    }

    /// Mencatat bahwa ID tiket `id` sudah pernah dipakai, sehingga nomornya tidak dikeluarkan
    /// lagi oleh [`Ticket::ids_with_prefix`]. Untuk ID yang sudah tercatat, waktunya dan
    /// pelakunya saja yang diperbarui.
    pub async fn record_deletion<'e, E>(
        executor: E,
        id: &str,
        deleted_by: &str,
        deleted_at: &str,
    ) -> anyhow::Result<()>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        sqlx::query(
            "INSERT INTO deleted_tickets (id, deleted_at, deleted_by) VALUES (?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET deleted_at = excluded.deleted_at, \
             deleted_by = excluded.deleted_by",
        )
        .bind(id)
        .bind(deleted_at)
        .bind(deleted_by)
        .execute(executor)
        .await?;
        Ok(())
    }

    /// Menghapus baris tiket. Berkasnya tidak ikut terhapus di sini: pemanggil mengambil
    /// [`Ticket::file_ids`] lebih dulu, lalu setelahnya membersihkan berkas yang sudah tidak
    /// dirujuk tiket mana pun.
    pub async fn delete<'e, E>(executor: E, id: &str) -> anyhow::Result<()>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        sqlx::query("DELETE FROM tickets WHERE id = ?")
            .bind(id)
            .execute(executor)
            .await?;
        Ok(())
    }

    /// ID berkas yang dirujuk baris-baris hasil `sql` — bentuknya [`HISTORY_FILE_OWNERS_SQL`]
    /// atau [`OTHER_FILE_OWNERS_SQL`] — pada tiket yang lolos `filter`. Baris dibaca satu per
    /// satu, jadi `check_history` (kolom terbesar) tidak pernah ditahan semuanya di memori.
    async fn referenced_file_ids(
        connection: &mut sqlx::SqliteConnection,
        sql: &'static str,
        filter: &HistoryFilter<'_>,
    ) -> anyhow::Result<HashSet<String>> {
        use tokio_stream::StreamExt;

        let mut ids = HashSet::new();
        let mut rows = bind_history_filter!(sqlx::query(sql), filter).fetch(connection);
        while let Some(row) = rows.next().await {
            let row = row?;
            for column in ["naskah_file_id", "proof_file_id", "result_file_id"] {
                let id: String = row.try_get(column)?;
                if !id.is_empty() {
                    ids.insert(id);
                }
            }
            let history: String = row.try_get("check_history")?;
            let checks: Vec<CheckRecord> =
                serde_json::from_str(&history).map_err(|e| decode_error("check_history", e))?;
            ids.extend(
                checks
                    .iter()
                    .flat_map(|check| [check.file_naskah_id.as_str(), check.file_hasil_id.as_str()])
                    .filter(|id| !id.is_empty())
                    .map(String::from),
            );
        }
        Ok(ids)
    }

    /// Berkas yang hanya dipakai tiket-tiket riwayat yang lolos `filter`: bila tiket-tiket itu
    /// dihapus, inilah berkas yang ikut terhapus. Berkas yang masih dipakai tiket lain — yang
    /// belum selesai, atau riwayat di luar saringan — tidak termasuk. Baris registri tidak
    /// diubah; ID yang tidak ada di registri dilewati.
    pub async fn files_only_used_by_history(
        connection: &mut sqlx::SqliteConnection,
        filter: &HistoryFilter<'_>,
    ) -> anyhow::Result<Vec<StoredFile>> {
        let used = Self::referenced_file_ids(connection, HISTORY_FILE_OWNERS_SQL, filter).await?;
        let kept = Self::referenced_file_ids(connection, OTHER_FILE_OWNERS_SQL, filter).await?;
        let mut doomed: Vec<String> = used.difference(&kept).cloned().collect();
        doomed.sort_unstable();
        StoredFile::load_all(connection, &doomed).await
    }

    /// Mencatat setiap tiket yang lolos `filter` sebagai nomor yang sudah pernah dipakai
    /// ([`Ticket::record_deletion`] untuk banyak tiket sekaligus). Harus dipanggil sebelum
    /// tiket-tiket itu dihapus.
    pub async fn record_history_deletion<'e, E>(
        executor: E,
        filter: &HistoryFilter<'_>,
        deleted_by: &str,
        deleted_at: &str,
    ) -> anyhow::Result<()>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        bind_history_filter!(
            sqlx::query(concat!(
                "INSERT INTO deleted_tickets (id, deleted_at, deleted_by) \
                 SELECT id, ?, ? FROM tickets ",
                history_where!(),
                " ON CONFLICT(id) DO UPDATE SET deleted_at = excluded.deleted_at, \
                 deleted_by = excluded.deleted_by"
            ))
            .bind(deleted_at)
            .bind(deleted_by),
            filter
        )
        .execute(executor)
        .await?;
        Ok(())
    }

    /// Menghapus setiap tiket yang lolos `filter`; mengembalikan jumlah baris yang dihapus.
    pub async fn delete_history<'e, E>(
        executor: E,
        filter: &HistoryFilter<'_>,
    ) -> anyhow::Result<u64>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        let result = bind_history_filter!(
            sqlx::query(concat!("DELETE FROM tickets ", history_where!())),
            filter
        )
        .execute(executor)
        .await?;
        Ok(result.rows_affected())
    }

    /// Batas atas (eksklusif) untuk rentang ID yang diawali `prefix`: `prefix` dengan byte
    /// terakhirnya ditambah 1 (mis. `TRN-20261205-` → `TRN-20261205.`). `None` bila tidak ada
    /// batas semacam itu: prefiks kosong, atau byte terakhirnya bukan ASCII di bawah `0x7F`
    /// (menambahnya bisa menghasilkan UTF-8 yang tidak valid).
    fn prefix_upper_bound(prefix: &str) -> Option<String> {
        let mut upper = prefix.as_bytes().to_vec();
        let last = upper.last_mut()?;
        if !last.is_ascii() || *last == 0x7F {
            return None;
        }
        *last += 1;
        String::from_utf8(upper).ok()
    }

    /// Menyimpan tiket baru. Kolom `search_text` diisi dari kolom-kolom yang dicari riwayat
    /// admin, karena kolom itu tidak diubah lagi setelah tiket dibuat.
    pub async fn insert<'e, E>(&self, executor: E) -> anyhow::Result<()>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        let history = serde_json::to_string(&self.riwayat_cek)?;
        let search_text = self.search_text();
        sqlx::query(
            "INSERT INTO tickets (id, created_at, updated_at, email, nim, name, prodi, doc_type, \
             title, naskah_file_id, proof_file_id, status, fix_target, fix_count, score, \
             result_file_id, staff_note, processed_by, finished_at, whatsapp, check_count, \
             check_history, search_text) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&self.id_tiket)
        .bind(&self.timestamp)
        .bind(&self.waktu_update)
        .bind(&self.email)
        .bind(&self.nim)
        .bind(&self.nama)
        .bind(&self.prodi)
        .bind(&self.jenis_dokumen)
        .bind(&self.judul_singkat)
        .bind(&self.file_naskah_id)
        .bind(&self.file_bukti_bayar_id)
        .bind(self.status.as_str())
        .bind(self.target_perbaikan.map(FixTarget::as_str).unwrap_or(""))
        .bind(self.jumlah_perbaikan)
        .bind(self.skor_similarity)
        .bind(&self.file_hasil_id)
        .bind(&self.catatan_staff)
        .bind(&self.diproses_oleh)
        .bind(&self.waktu_selesai)
        .bind(&self.no_whatsapp)
        .bind(self.jumlah_cek)
        .bind(&history)
        .bind(&search_text)
        .execute(executor)
        .await?;
        Ok(())
    }

    /// Menyimpan kembali semua kolom yang bisa berubah setelah tiket dibuat.
    pub async fn save<'e, E>(&self, executor: E) -> anyhow::Result<()>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        let history = serde_json::to_string(&self.riwayat_cek)?;
        sqlx::query(
            "UPDATE tickets SET updated_at = ?, naskah_file_id = ?, proof_file_id = ?, \
             status = ?, fix_target = ?, fix_count = ?, score = ?, result_file_id = ?, \
             staff_note = ?, processed_by = ?, finished_at = ?, check_count = ?, \
             check_history = ? WHERE id = ?",
        )
        .bind(&self.waktu_update)
        .bind(&self.file_naskah_id)
        .bind(&self.file_bukti_bayar_id)
        .bind(self.status.as_str())
        .bind(self.target_perbaikan.map(FixTarget::as_str).unwrap_or(""))
        .bind(self.jumlah_perbaikan)
        .bind(self.skor_similarity)
        .bind(&self.file_hasil_id)
        .bind(&self.catatan_staff)
        .bind(&self.diproses_oleh)
        .bind(&self.waktu_selesai)
        .bind(self.jumlah_cek)
        .bind(&history)
        .bind(&self.id_tiket)
        .execute(executor)
        .await?;
        Ok(())
    }
}

fn decode_error(
    column: &'static str,
    err: impl std::error::Error + Send + Sync + 'static,
) -> sqlx::Error {
    sqlx::Error::ColumnDecode {
        index: column.to_string(),
        source: Box::new(err),
    }
}

impl<'r> FromRow<'r, SqliteRow> for Ticket {
    fn from_row(row: &SqliteRow) -> Result<Self, sqlx::Error> {
        let history_json: String = row.try_get("check_history")?;
        let riwayat_cek: Vec<CheckRecord> =
            serde_json::from_str(&history_json).map_err(|e| decode_error("check_history", e))?;
        let fix_target: String = row.try_get("fix_target")?;
        Ok(Self {
            id_tiket: row.try_get("id")?,
            timestamp: row.try_get("created_at")?,
            waktu_update: row.try_get("updated_at")?,
            email: row.try_get("email")?,
            nim: row.try_get("nim")?,
            nama: row.try_get("name")?,
            prodi: row.try_get("prodi")?,
            jenis_dokumen: row.try_get("doc_type")?,
            judul_singkat: row.try_get("title")?,
            file_naskah_id: row.try_get("naskah_file_id")?,
            file_bukti_bayar_id: row.try_get("proof_file_id")?,
            status: row
                .try_get::<String, _>("status")?
                .parse()
                .map_err(|e| decode_error("status", e))?,
            target_perbaikan: if fix_target.is_empty() {
                None
            } else {
                Some(
                    fix_target
                        .parse()
                        .map_err(|e| decode_error("fix_target", e))?,
                )
            },
            jumlah_perbaikan: row.try_get("fix_count")?,
            jumlah_cek: row.try_get("check_count")?,
            riwayat_cek,
            skor_similarity: row.try_get("score")?,
            file_hasil_id: row.try_get("result_file_id")?,
            catatan_staff: row.try_get("staff_note")?,
            diproses_oleh: row.try_get("processed_by")?,
            waktu_selesai: row.try_get("finished_at")?,
            no_whatsapp: row.try_get("whatsapp")?,
        })
    }
}

/// Profil mahasiswa (tabel `profiles`).
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Profile {
    /// Email (primary key).
    pub email: String,
    /// NIM.
    pub nim: String,
    /// Nama lengkap.
    pub full_name: String,
    /// Program studi.
    pub prodi: String,
    /// Nomor WhatsApp (sudah dinormalisasi).
    pub whatsapp: String,
    /// Waktu mendaftar (ISO-8601 UTC).
    pub created_at: String,
    /// Login terakhir (ISO-8601 UTC).
    pub last_login_at: String,
}

/// Bentuk `profile` di respons `getBootstrap`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileView {
    /// Email.
    pub email: String,
    /// NIM.
    pub nim: String,
    /// Nama lengkap.
    pub nama_lengkap: String,
    /// Program studi.
    pub prodi: String,
    /// Nomor WhatsApp.
    pub no_whatsapp: String,
}

impl Profile {
    /// Bentuk `profile` untuk respons bootstrap.
    pub fn view(&self) -> ProfileView {
        ProfileView {
            email: self.email.clone(),
            nim: self.nim.clone(),
            nama_lengkap: self.full_name.clone(),
            prodi: self.prodi.clone(),
            no_whatsapp: self.whatsapp.clone(),
        }
    }

    /// Mencari profil berdasarkan email.
    pub async fn load<'e, E>(executor: E, email: &str) -> anyhow::Result<Option<Self>>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        Ok(sqlx::query_as::<_, Self>(
            "SELECT email, nim, full_name, prodi, whatsapp, created_at, last_login_at \
             FROM profiles WHERE email = ?",
        )
        .bind(email)
        .fetch_optional(executor)
        .await?)
    }
}

/// Akun admin/staf LPPM (tabel `staff`).
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Staff {
    /// Email.
    pub email: String,
    /// Nama yang ditampilkan.
    pub display_name: String,
    /// Peran (mis. `Admin`).
    pub role: String,
    /// Apakah akun masih aktif.
    pub is_active: bool,
}

impl Staff {
    /// Staf aktif berdasarkan email (tidak membedakan huruf besar/kecil).
    pub async fn load_active<'e, E>(executor: E, email: &str) -> anyhow::Result<Option<Self>>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        Ok(sqlx::query_as::<_, Self>(
            "SELECT email, display_name, role, is_active FROM staff \
             WHERE lower(trim(email)) = ? AND is_active = 1",
        )
        .bind(email)
        .fetch_optional(executor)
        .await?)
    }

    /// Semua staf, aktif maupun tidak.
    pub async fn load_all(pool: &sqlx::SqlitePool) -> anyhow::Result<Vec<Self>> {
        Ok(sqlx::query_as::<_, Self>(
            "SELECT email, display_name, role, is_active FROM staff ORDER BY email",
        )
        .fetch_all(pool)
        .await?)
    }

    /// Menambah atau memperbarui staf, dan mengaktifkannya kembali bila nonaktif.
    pub async fn upsert(
        pool: &sqlx::SqlitePool,
        email: &str,
        display_name: &str,
        role: &str,
    ) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO staff (email, display_name, role, is_active) VALUES (?, ?, ?, 1) \
             ON CONFLICT(email) DO UPDATE SET display_name = excluded.display_name, \
             role = excluded.role, is_active = 1",
        )
        .bind(email.trim().to_lowercase())
        .bind(display_name)
        .bind(role)
        .execute(pool)
        .await?;
        Ok(())
    }

    /// Menonaktifkan staf; akses admin langsung dicabut.
    /// Mengembalikan jumlah baris yang diubah (0 berarti email tidak dikenal).
    pub async fn deactivate(pool: &sqlx::SqlitePool, email: &str) -> anyhow::Result<u64> {
        let result = sqlx::query("UPDATE staff SET is_active = 0 WHERE lower(trim(email)) = ?")
            .bind(email.trim().to_lowercase())
            .execute(pool)
            .await?;
        Ok(result.rows_affected())
    }
}

/// Pengguna yang terautentikasi dari token Google.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthUser {
    /// Email Google (lowercase).
    pub email: String,
    /// Nama dari akun Google, atau bagian sebelum `@` bila tidak ada.
    pub name: String,
    /// URL foto profil Google; kosong bila tidak ada.
    pub picture: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_status_round_trips_through_wire_names() {
        for name in [
            "Menunggu",
            "Diproses",
            "Perlu Perbaikan",
            "Lulus",
            "Revisi",
            "Ditolak",
        ] {
            let status: TicketStatus = name.parse().expect("status dikenal");
            assert_eq!(status.as_str(), name);
            assert_eq!(
                serde_json::to_string(&status).expect("serialisasi"),
                format!("\"{name}\"")
            );
        }
        assert!("Selesai".parse::<TicketStatus>().is_err());
    }

    #[test]
    fn fix_target_maps_to_sheet_names() {
        assert_eq!(FixTarget::Naskah.as_str(), "Naskah");
        assert_eq!(FixTarget::BuktiBayar.as_str(), "Bukti_Bayar");
        assert_eq!(FixTarget::Keduanya.as_str(), "Keduanya");
        assert!(FixTarget::Keduanya.needs_naskah() && FixTarget::Keduanya.needs_bukti());
        assert!(FixTarget::Naskah.needs_naskah() && !FixTarget::Naskah.needs_bukti());
        assert!(!FixTarget::BuktiBayar.needs_naskah() && FixTarget::BuktiBayar.needs_bukti());
        assert_eq!(
            FixTarget::Keduanya.label(),
            "File Naskah dan Bukti Pembayaran"
        );
        assert!("Semua".parse::<FixTarget>().is_err());
    }

    fn ticket(status: TicketStatus, jumlah_cek: i64, history_len: usize) -> Ticket {
        let record = CheckRecord {
            putaran: 1,
            waktu_cek: "2026-12-04T10:00:00.000Z".to_string(),
            skor_similarity: 30,
            status: TicketStatus::Revisi,
            file_naskah_id: String::new(),
            file_hasil_id: String::new(),
            catatan_staff: String::new(),
            diproses_oleh: "Admin".to_string(),
        };
        Ticket {
            id_tiket: "TRN-20261204-001".to_string(),
            timestamp: "2026-12-04T10:00:00.000Z".to_string(),
            waktu_update: "2026-12-04T10:00:00.000Z".to_string(),
            email: "mhs@kampus.ac.id".to_string(),
            nim: "2104010012".to_string(),
            nama: "Rina".to_string(),
            prodi: "Manajemen".to_string(),
            jenis_dokumen: "Skripsi / Tugas Akhir".to_string(),
            judul_singkat: "Analisis Data".to_string(),
            file_naskah_id: "n1".to_string(),
            file_bukti_bayar_id: "b1".to_string(),
            status,
            target_perbaikan: None,
            jumlah_perbaikan: 0,
            jumlah_cek,
            riwayat_cek: vec![record; history_len],
            skor_similarity: None,
            file_hasil_id: String::new(),
            catatan_staff: String::new(),
            diproses_oleh: String::new(),
            waktu_selesai: String::new(),
            no_whatsapp: "081234567890".to_string(),
        }
    }

    #[test]
    fn check_count_prefers_explicit_count_otherwise_history_length() {
        assert_eq!(ticket(TicketStatus::Revisi, 2, 1).check_count(), 2);
        assert_eq!(ticket(TicketStatus::Revisi, 0, 3).check_count(), 3);
        assert_eq!(ticket(TicketStatus::Menunggu, 0, 0).check_count(), 0);
    }

    #[test]
    fn closed_rule_matches_status_and_quota() {
        assert!(ticket(TicketStatus::Lulus, 1, 1).is_closed(3.0));
        assert!(ticket(TicketStatus::Ditolak, 0, 0).is_closed(3.0));
        assert!(
            !ticket(TicketStatus::Revisi, 2, 2).is_closed(3.0),
            "kuota masih sisa"
        );
        assert!(
            ticket(TicketStatus::Revisi, 3, 3).is_closed(3.0),
            "kuota habis"
        );
        assert!(!ticket(TicketStatus::Menunggu, 0, 0).is_closed(3.0));
        assert!(!ticket(TicketStatus::Diproses, 0, 0).is_closed(3.0));
        assert!(!ticket(TicketStatus::PerluPerbaikan, 0, 0).is_closed(3.0));
    }

    #[test]
    fn ticket_json_has_the_documented_shape() {
        let mut t = ticket(TicketStatus::PerluPerbaikan, 0, 0);
        t.target_perbaikan = Some(FixTarget::Keduanya);
        let json = serde_json::to_value(&t).expect("serialisasi");
        let mut keys: Vec<&str> = json
            .as_object()
            .expect("objek")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        let mut expected = [
            "idTiket",
            "timestamp",
            "waktuUpdate",
            "email",
            "nim",
            "nama",
            "prodi",
            "jenisDokumen",
            "judulSingkat",
            "fileNaskahId",
            "fileBuktiBayarId",
            "status",
            "targetPerbaikan",
            "jumlahPerbaikan",
            "jumlahCek",
            "riwayatCek",
            "skorSimilarity",
            "fileHasilId",
            "catatanStaff",
            "diprosesOleh",
            "waktuSelesai",
            "noWhatsapp",
        ];
        expected.sort_unstable();
        assert_eq!(
            keys, expected,
            "kunci JSON sesuai bentuk tiket yang didokumentasikan"
        );
        assert_eq!(json["targetPerbaikan"], "Keduanya");
        assert_eq!(json["status"], "Perlu Perbaikan");
        assert_eq!(
            json["skorSimilarity"],
            serde_json::Value::Null,
            "skor kosong = null"
        );
        assert_eq!(json["waktuSelesai"], "");
        assert_eq!(json["riwayatCek"], serde_json::json!([]));
    }

    #[test]
    fn empty_fix_target_serializes_as_empty_string() {
        let json = serde_json::to_value(ticket(TicketStatus::Menunggu, 0, 0)).expect("serialisasi");
        assert_eq!(json["targetPerbaikan"], "");
    }

    #[test]
    fn search_text_lowercases_every_searched_field() {
        let mut t = ticket(TicketStatus::Lulus, 1, 1);
        t.nama = "Rina Étude".into();
        t.email = "RINA@Kampus.ac.id".into();
        t.judul_singkat = "ANALISIS Sistem".into();
        assert_eq!(
            t.search_text(),
            "trn-20261204-001\u{1f}2104010012\u{1f}rina étude\u{1f}rina@kampus.ac.id\u{1f}analisis sistem"
        );
    }

    #[test]
    fn file_ids_cover_current_files_and_every_check_round_without_duplicates() {
        let mut t = ticket(TicketStatus::Revisi, 2, 2);
        t.file_hasil_id = "hasil-2".into();
        // Putaran pertama memakai naskah lain; putaran kedua naskah yang sekarang.
        t.riwayat_cek[0].file_naskah_id = "naskah-1".into();
        t.riwayat_cek[0].file_hasil_id = "hasil-1".into();
        t.riwayat_cek[1].file_naskah_id = t.file_naskah_id.clone();
        t.riwayat_cek[1].file_hasil_id = "hasil-2".into();
        assert_eq!(
            t.file_ids(),
            ["b1", "hasil-1", "hasil-2", "n1", "naskah-1"],
            "naskah, bukti, hasil sekarang, ditambah berkas tiap putaran"
        );

        let fresh = ticket(TicketStatus::Menunggu, 0, 0);
        assert_eq!(
            fresh.file_ids(),
            ["b1", "n1"],
            "PDF hasil kosong ditiadakan"
        );
    }

    #[test]
    fn prefix_upper_bound_advances_the_last_ascii_byte() {
        assert_eq!(
            Ticket::prefix_upper_bound("TRN-20261205-").as_deref(),
            Some("TRN-20261205.")
        );
        assert_eq!(Ticket::prefix_upper_bound("a9").as_deref(), Some("a:"));
        assert_eq!(Ticket::prefix_upper_bound(""), None, "semua ID cocok");
        assert_eq!(
            Ticket::prefix_upper_bound("café"),
            None,
            "byte terakhir bukan ASCII: menambahnya merusak UTF-8"
        );
        assert_eq!(
            Ticket::prefix_upper_bound("a\u{7f}"),
            None,
            "0x7F ditambah 1 bukan ASCII lagi"
        );
    }

    #[test]
    fn is_owned_by_trims_and_lowercases() {
        let t = ticket(TicketStatus::Menunggu, 0, 0);
        assert!(t.is_owned_by("mhs@kampus.ac.id"));
        assert!(!t.is_owned_by("lain@kampus.ac.id"));
        let spaced = Ticket {
            email: " MHS@kampus.ac.id ".into(),
            ..t
        };
        assert!(spaced.is_owned_by("mhs@kampus.ac.id"));
    }

    // ---- Dengan database sungguhan (migrasi ter-embed, seperti server uji) ----

    /// Database sementara yang sudah dimigrasikan.
    async fn test_db() -> (tempfile::TempDir, sqlx::SqlitePool) {
        let dir = tempfile::tempdir().expect("folder sementara");
        let pool = crate::db::open(dir.path()).await.expect("membuka database");
        crate::db::migrate(&pool).await.expect("migrasi");
        (dir, pool)
    }

    /// `EXPLAIN QUERY PLAN` untuk `sql` dengan argumen terikat, satu baris per langkah.
    macro_rules! plan_of {
        ($pool:expr, $sql:expr $(, $arg:expr)* $(,)?) => {{
            let sql = sqlx::AssertSqlSafe(format!("EXPLAIN QUERY PLAN {}", $sql));
            let mut query = sqlx::query(sql);
            $(
                query = query.bind($arg);
            )*
            query
                .fetch_all(&$pool)
                .await
                .expect("EXPLAIN QUERY PLAN")
                .iter()
                .map(|row| row.try_get::<String, _>("detail").expect("kolom detail"))
                .collect::<Vec<_>>()
                .join(" | ")
        }};
    }

    /// Tanpa saringan apa pun selain aturan selesai.
    fn history_filter(maks_cek_per_tiket: f64) -> HistoryFilter<'static> {
        HistoryFilter {
            maks_cek_per_tiket,
            status: None,
            prodi: None,
            key_from: None,
            key_to: None,
            search: None,
        }
    }

    fn ticket_ids(tickets: Vec<Ticket>) -> Vec<String> {
        tickets.into_iter().map(|ticket| ticket.id_tiket).collect()
    }

    /// Rencana query tidak bergantung pada data, jadi cukup diperiksa pada database kosong.
    /// Kalau ini gagal setelah SQLite di-upgrade, rencananya berubah: periksa dulu, jangan
    /// langsung menyesuaikan assertion-nya.
    #[tokio::test]
    async fn history_and_queue_queries_use_their_indexes() {
        let (_dir, pool) = test_db().await;
        let filter = HistoryFilter {
            maks_cek_per_tiket: 3.0,
            status: Some("Lulus"),
            prodi: Some("Manajemen"),
            key_from: Some("2026-01-01T00:00:00.000Z"),
            key_to: Some("2026-12-31T23:59:59.999Z"),
            search: Some("rina"),
        };

        let page = plan_of!(
            pool,
            HISTORY_PAGE_SQL,
            filter.maks_cek_per_tiket,
            filter.status,
            filter.status,
            filter.prodi,
            filter.prodi,
            filter.key_from,
            filter.key_to,
            filter.search,
            filter.search,
            20,
            0,
        );
        assert!(
            page.contains(
                "SEARCH tickets USING INDEX tickets_history_idx (history_key>? AND history_key<?)"
            ),
            "satu rentang indeks, sekalipun semua filter aktif: {page}"
        );
        assert!(
            !page.contains("TEMP B-TREE"),
            "tanpa pengurutan sementara: {page}"
        );

        let count = plan_of!(
            pool,
            HISTORY_COUNT_SQL,
            filter.maks_cek_per_tiket,
            filter.status,
            filter.status,
            filter.prodi,
            filter.prodi,
            filter.key_from,
            filter.key_to,
            filter.search,
            filter.search,
        );
        assert!(
            count.contains("tickets_status_idx") && !count.contains("SCAN tickets"),
            "tiket yang belum selesai dilewati: {count}"
        );

        let open = plan_of!(pool, OPEN_TICKETS_SQL, 3.0);
        assert!(open.contains("tickets_status_idx"), "{open}");

        let ids = plan_of!(
            pool,
            IDS_IN_RANGE_SQL,
            "TRN-20261205-",
            "TRN-20261205.",
            "TRN-20261205-",
            "TRN-20261205.",
        );
        assert!(
            ids.contains("COVERING INDEX") && ids.contains("(id>? AND id<?)"),
            "{ids}"
        );
        assert!(
            ids.contains("deleted_tickets"),
            "tiket yang sudah dihapus juga dicari lewat indeks: {ids}"
        );
    }

    /// Aturan "selesai" di SQL (`ticket_closed!`) harus sama persis dengan `is_closed`.
    #[tokio::test]
    async fn sql_closed_rule_matches_is_closed_for_every_status_and_quota() {
        let (_dir, pool) = test_db().await;
        let mut inserted = Vec::new();
        for status in [
            TicketStatus::Menunggu,
            TicketStatus::Diproses,
            TicketStatus::PerluPerbaikan,
            TicketStatus::Lulus,
            TicketStatus::Revisi,
            TicketStatus::Ditolak,
        ] {
            // (jumlah_cek, panjang riwayat): jumlah eksplisit menang bila lebih dari 0.
            for (jumlah_cek, history_len) in [(0, 0), (0, 1), (0, 3), (1, 5), (2, 1), (3, 3)] {
                let mut t = ticket(status, jumlah_cek, history_len);
                t.id_tiket = format!("T{:02}", inserted.len());
                t.insert(&pool).await.expect("menyimpan tiket");
                inserted.push(t);
            }
        }

        for maks in [0.0, 1.0, 2.0, 2.5, 3.0, f64::INFINITY] {
            let closed: Vec<String> = inserted
                .iter()
                .filter(|t| t.is_closed(maks))
                .map(|t| t.id_tiket.clone())
                .collect();
            let open: Vec<String> = inserted
                .iter()
                .filter(|t| !t.is_closed(maks))
                .map(|t| t.id_tiket.clone())
                .collect();
            let filter = history_filter(maks);

            assert_eq!(
                Ticket::history_count(&pool, &filter).await.expect("hitung"),
                closed.len() as i64,
                "maks {maks}"
            );
            let mut from_sql = ticket_ids(
                Ticket::history_page(&pool, &filter, 1000, 0)
                    .await
                    .expect("halaman"),
            );
            let mut expected = closed;
            from_sql.sort();
            expected.sort();
            assert_eq!(from_sql, expected, "maks {maks}");

            assert_eq!(
                ticket_ids(Ticket::load_open(&pool, maks).await.expect("antrean")),
                open,
                "maks {maks}: kebalikannya, urut masuk"
            );
        }
    }

    #[tokio::test]
    async fn history_page_orders_by_completion_time_then_insertion() {
        let (_dir, pool) = test_db().await;
        // Urutan riwayat: waktu selesai, kalau kosong waktu ubah, kalau kosong waktu ajukan.
        let mut at_ten = ticket(TicketStatus::Lulus, 1, 1); // 5 Des 10.00
        at_ten.id_tiket = "A".into();
        at_ten.waktu_selesai = "2026-12-05T10:00:00.000Z".into();
        at_ten.waktu_update = "2026-12-05T10:00:00.000Z".into();
        at_ten.timestamp = "2026-12-01T09:00:00.000Z".into();
        let mut newest = ticket(TicketStatus::Lulus, 1, 1); // 6 Des: waktu ubah
        newest.id_tiket = "B".into();
        newest.waktu_update = "2026-12-06T09:00:00.000Z".into();
        newest.timestamp = "2026-12-03T09:00:00.000Z".into();
        let mut tie = at_ten.clone(); // Seri dengan A, tetapi masuk lebih belakangan
        tie.id_tiket = "C".into();
        let mut oldest = ticket(TicketStatus::Lulus, 1, 1); // 2 Des: waktu ajukan
        oldest.id_tiket = "D".into();
        oldest.waktu_update = String::new();
        oldest.timestamp = "2026-12-02T09:00:00.000Z".into();
        let mut still_open = at_ten.clone(); // Belum selesai, walaupun waktu selesainya terisi
        still_open.id_tiket = "E".into();
        still_open.status = TicketStatus::Menunggu;
        for t in [&at_ten, &newest, &tie, &oldest, &still_open] {
            t.insert(&pool).await.expect("menyimpan tiket");
        }

        let all = history_filter(3.0);
        let page = |limit: i64, offset: i64| Ticket::history_page(&pool, &all, limit, offset);
        assert_eq!(
            ticket_ids(page(20, 0).await.expect("halaman")),
            ["B", "A", "C", "D"],
            "terbaru lebih dulu; yang sama waktunya urut masuk"
        );
        assert_eq!(ticket_ids(page(2, 0).await.expect("halaman 1")), ["B", "A"]);
        assert_eq!(ticket_ids(page(2, 2).await.expect("halaman 2")), ["C", "D"]);
        assert!(page(2, 4).await.expect("melewati akhir").is_empty());

        let since = HistoryFilter {
            key_from: Some("2026-12-05T10:00:00.000Z"),
            ..all
        };
        assert_eq!(
            ticket_ids(
                Ticket::history_page(&pool, &since, 20, 0)
                    .await
                    .expect("halaman")
            ),
            ["B", "A", "C"],
            "batas bawah inklusif"
        );
        let until = HistoryFilter {
            key_to: Some("2026-12-05T10:00:00.000Z"),
            ..all
        };
        assert_eq!(
            ticket_ids(
                Ticket::history_page(&pool, &until, 20, 0)
                    .await
                    .expect("halaman")
            ),
            ["A", "C", "D"],
            "batas atas inklusif"
        );
    }

    async fn matches(pool: &sqlx::SqlitePool, search: &str) -> i64 {
        let filter = HistoryFilter {
            search: Some(search),
            ..history_filter(3.0)
        };
        Ticket::history_count(pool, &filter).await.expect("hitung")
    }

    #[tokio::test]
    async fn history_search_matches_inside_one_searched_column() {
        let (_dir, pool) = test_db().await;
        let mut t = ticket(TicketStatus::Lulus, 1, 1);
        t.nama = "Rina Étude".into();
        t.judul_singkat = "ANALISIS Sistem".into();
        t.insert(&pool).await.expect("menyimpan tiket");

        assert_eq!(matches(&pool, "étude").await, 1, "huruf kecil Unicode");
        assert_eq!(
            matches(&pool, "analisis sistem").await,
            1,
            "spasi di dalam kolom"
        );
        assert_eq!(matches(&pool, "2104010012").await, 1, "NIM");
        assert_eq!(
            matches(&pool, "rina étude analisis").await,
            0,
            "akhir nama + awal judul bukan satu kolom"
        );
        // Di `search_text` kolom-kolom hanya dipisah `SEARCH_SEPARATOR` (nama lalu email), jadi
        // kata kunci yang memuatnya bisa menyambung dua kolom. Pemanggil (getHistory) menolak
        // kata kunci itu.
        assert_eq!(
            matches(&pool, "étude\u{1f}mhs").await,
            1,
            "pemanggil harus menolak kata kunci yang memuat pemisah"
        );
    }

    #[tokio::test]
    async fn ids_with_prefix_returns_only_that_prefix_in_order() {
        let (_dir, pool) = test_db().await;
        let all = [
            "TRN-20261205-002",
            "TRN-20261205-001",
            "TRN-20261204-001",
            "TRN-202612050-1",
            "TRN-2026125-1",
            "café-2",
            "café-1",
            "café-10",
            "cafz-1",
            "zz",
        ];
        for id_tiket in all {
            let mut t = ticket(TicketStatus::Menunggu, 0, 0);
            t.id_tiket = id_tiket.into();
            t.insert(&pool).await.expect("menyimpan tiket");
        }
        async fn ids(pool: &sqlx::SqlitePool, prefix: &str) -> Vec<String> {
            Ticket::ids_with_prefix(pool, prefix)
                .await
                .expect("prefiks")
        }

        assert_eq!(
            ids(&pool, "TRN-20261205-").await,
            ["TRN-20261205-001", "TRN-20261205-002"],
            "`TRN-202612050-1` dan `TRN-2026125-1` bukan awalan yang sama"
        );
        assert_eq!(
            ids(&pool, "café").await,
            ["café-1", "café-10", "café-2"],
            "jalur cadangan"
        );
        let mut expected = all.to_vec();
        expected.sort_unstable();
        assert_eq!(ids(&pool, "").await, expected);

        // Tiket yang sudah dihapus tetap dihitung, di kedua jalur, supaya nomornya tidak
        // dipakai ulang.
        let deleted = ["TRN-20261205-010", "TRN-20261204-007", "café-20"];
        for id_tiket in deleted {
            Ticket::record_deletion(&pool, id_tiket, "admin", "2026-12-05T00:00:00.000Z")
                .await
                .expect("mencatat penghapusan");
        }
        Ticket::record_deletion(&pool, "café-20", "admin", "2026-12-06T00:00:00.000Z")
            .await
            .expect("ID yang sudah tercatat boleh dicatat lagi");
        assert_eq!(
            ids(&pool, "TRN-20261205-").await,
            ["TRN-20261205-001", "TRN-20261205-002", "TRN-20261205-010"]
        );
        assert_eq!(
            ids(&pool, "café").await,
            ["café-1", "café-10", "café-2", "café-20"],
            "jalur cadangan"
        );
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-05T02:00:00.000Z")
            .expect("waktu tes valid")
            .with_timezone(&chrono::Utc);
        assert_eq!(
            crate::util::generate_ticket_id(now, ids(&pool, "TRN-20261205-").await),
            "TRN-20261205-011",
            "nomor 10 sudah pernah dipakai, jadi tidak dikeluarkan lagi"
        );
    }

    #[tokio::test]
    async fn deleting_a_ticket_removes_only_its_row_and_keeps_its_number_taken() {
        let (_dir, pool) = test_db().await;
        let kept = ticket(TicketStatus::Menunggu, 0, 0);
        kept.insert(&pool).await.expect("menyimpan tiket");
        let mut removed = kept.clone();
        removed.id_tiket = "TRN-20261204-002".into();
        removed.insert(&pool).await.expect("menyimpan tiket");

        Ticket::delete(&pool, "TRN-20261204-002")
            .await
            .expect("menghapus tiket");
        Ticket::record_deletion(
            &pool,
            "TRN-20261204-002",
            "admin",
            "2026-12-05T00:00:00.000Z",
        )
        .await
        .expect("mencatat penghapusan");

        assert!(
            Ticket::load(&pool, "TRN-20261204-002")
                .await
                .expect("memuat")
                .is_none()
        );
        assert_eq!(
            Ticket::load(&pool, &kept.id_tiket)
                .await
                .expect("memuat")
                .expect("tiket lain tidak terhapus")
                .id_tiket,
            kept.id_tiket
        );
        assert_eq!(
            Ticket::ids_with_prefix(&pool, "TRN-20261204-")
                .await
                .expect("prefiks"),
            ["TRN-20261204-001", "TRN-20261204-002"]
        );
        // Menghapus ID yang tidak ada bukan error, dan tidak mencatat apa pun.
        Ticket::delete(&pool, "TRN-tidak-ada")
            .await
            .expect("menghapus ID yang tidak ada");
        let recorded: i64 = sqlx::query_scalar("SELECT count(*) FROM deleted_tickets")
            .fetch_one(&pool)
            .await
            .expect("menghitung");
        assert_eq!(recorded, 1);
    }

    async fn registered_file(pool: &sqlx::SqlitePool, id: &str) {
        StoredFile {
            id: id.into(),
            kind: "naskah".into(),
            path: format!("naskah/2025-06/{id}.pdf"),
            file_name: format!("{id}.pdf"),
            mime_type: "application/pdf".into(),
            size_bytes: 10,
            created_at: "2025-06-01T00:00:00.000Z".into(),
        }
        .insert(pool)
        .await
        .expect("mencatat berkas");
    }

    /// Hapus massal menurut saringan riwayat hanya mengambil tiket yang lolos saringan itu, dan
    /// berkasnya hanya yang tidak lagi dipakai tiket lain — lewat kolom maupun lewat putaran
    /// ceknya. `NOT` di `OTHER_FILE_OWNERS_SQL` harus membalik seluruh saringan; tanpa kurung
    /// ia hanya membalik syarat "sudah selesai", dan semua berkas dianggap tak dipakai lagi.
    #[tokio::test]
    async fn bulk_delete_queries_follow_the_filter_and_spare_files_of_other_tickets() {
        let (_dir, pool) = test_db().await;
        let mut in_range = ticket(TicketStatus::Lulus, 1, 1);
        in_range.file_naskah_id = "n-in".into();
        in_range.file_bukti_bayar_id = "b-in".into();
        in_range.file_hasil_id = "h-in".into();
        in_range.waktu_selesai = "2025-06-01T02:00:00.000Z".into();
        in_range.insert(&pool).await.expect("menyimpan tiket");

        // Riwayat di luar periode: memakai bukti yang sama.
        let mut later = ticket(TicketStatus::Lulus, 1, 1);
        later.id_tiket = "TRN-20250701-001".into();
        later.file_bukti_bayar_id = "b-in".into();
        later.waktu_selesai = "2025-07-01T02:00:00.000Z".into();
        later.insert(&pool).await.expect("menyimpan tiket");

        // Belum selesai: putaran ceknya menunjuk naskah yang sama.
        let mut open = ticket(TicketStatus::Revisi, 1, 1);
        open.id_tiket = "TRN-20250801-001".into();
        open.riwayat_cek[0].file_naskah_id = "n-in".into();
        open.insert(&pool).await.expect("menyimpan tiket");

        for id in ["b-in", "h-in", "n-in"] {
            registered_file(&pool, id).await;
        }
        let filter = HistoryFilter {
            key_to: Some("2025-06-30T16:59:59.999Z"),
            ..history_filter(3.0)
        };
        let mut connection = pool.acquire().await.expect("koneksi");
        let doomed = Ticket::files_only_used_by_history(&mut connection, &filter)
            .await
            .expect("berkas yang ikut terhapus");
        let mut doomed_ids = doomed
            .iter()
            .map(|file| file.id.as_str())
            .collect::<Vec<_>>();
        doomed_ids.sort_unstable();
        assert_eq!(
            doomed_ids,
            ["h-in"],
            "naskah dan bukti masih dipakai tiket lain"
        );

        Ticket::record_history_deletion(&pool, &filter, "admin", "2025-12-06T00:00:00.000Z")
            .await
            .expect("mencatat nomor tiket");
        assert_eq!(
            Ticket::delete_history(&pool, &filter)
                .await
                .expect("menghapus riwayat"),
            1,
            "hanya tiket di dalam periode"
        );
        assert!(
            Ticket::load(&pool, &in_range.id_tiket)
                .await
                .expect("memuat")
                .is_none()
        );
        for kept in [&later, &open] {
            assert!(
                Ticket::load(&pool, &kept.id_tiket)
                    .await
                    .expect("memuat")
                    .is_some(),
                "{} tidak terhapus",
                kept.id_tiket
            );
        }
        let recorded: i64 = sqlx::query_scalar("SELECT count(*) FROM deleted_tickets")
            .fetch_one(&pool)
            .await
            .expect("menghitung");
        assert_eq!(recorded, 1, "nomor tiket yang dihapus dicatat");

        // Tanpa batas periode, saringan yang sama mencakup semua tiket yang sudah selesai.
        let deleted = Ticket::delete_history(&pool, &history_filter(3.0))
            .await
            .expect("menghapus riwayat");
        assert_eq!(
            deleted, 1,
            "tiket Revisi yang masih punya kuota bukan riwayat"
        );
    }
}
