//! Penyimpanan berkas mahasiswa di disk.
//!
//! Struktur foldernya `<DATA_DIR>/files/<jenis>/<yyyy-MM>/<nama berkas>`, mis.
//! `<DATA_DIR>/files/01_Naskah_Masuk/2026-12/TRN-20261204-001_2104010012_Rina.docx`.

use std::fmt;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;

use anyhow::Context;
use sqlx::{Executor, Sqlite};
use tracing::{debug, warn};
use uuid::Uuid;

use crate::models::UnknownValue;
use crate::util;

/// Batas aman panjang nama berkas dalam byte. Linux membatasi 255 byte per nama; nama lebih
/// panjang dari itu (NIM atau nama mahasiswa yang sangat panjang) dipotong oleh
/// [`fit_file_name`].
const MAX_FILE_NAME_BYTES: usize = 200;

/// Penanda bagian yang dipotong dari nama berkas yang terlalu panjang.
const ELLIPSIS: &str = "~";

/// Menulis `bytes` ke `temporary`, menyamakannya ke disk, lalu menggantikan `target`.
/// Isi berkas sudah lengkap di disk sebelum nama akhirnya muncul, sehingga baris database
/// yang mencatat berkas ini tidak pernah menunjuk berkas kosong.
///
/// Semua langkah dijalankan di satu task blocking dengan `std::fs`, dan `bytes` tinggal
/// dipindahkan ke sana. `tokio::fs::File::write` menyalin buffer yang ditulis — untuk PDF hasil
/// 10 MiB itu satu salinan ekstra per unggahan yang sedang diproses.
async fn write_then_rename(
    temporary: PathBuf,
    target: PathBuf,
    folder: PathBuf,
    bytes: Vec<u8>,
) -> anyhow::Result<()> {
    util::run_blocking(move || {
        // `temporary` dan `folder` hanya memuat nama acak, jenis berkas, dan bulan, tanpa data
        // mahasiswa; `target` memuat nama mahasiswa, jadi tidak dicetak.
        let mut file = std::fs::File::create(&temporary)
            .with_context(|| format!("membuat berkas sementara {}", temporary.display()))?;
        file.write_all(&bytes)
            .with_context(|| format!("menulis berkas sementara {}", temporary.display()))?;
        file.sync_all()
            .with_context(|| format!("menyamakan berkas ke disk {}", temporary.display()))?;
        drop(file);
        std::fs::rename(&temporary, &target).with_context(|| {
            format!(
                "memindahkan berkas ke nama akhirnya di {}",
                folder.display()
            )
        })?;
        sync_folder(&folder);
        Ok(())
    })
    .await
}

/// Menyamakan folder ke disk setelah nama baru muncul di dalamnya. `sync_all` pada berkas
/// hanya menjamin isinya; tanpa ini, nama berkas bisa hilang setelah mati listrik meski isinya
/// sudah tersimpan. Kegagalan hanya dicatat: beberapa sistem berkas tidak mendukungnya, dan
/// unggahan yang sudah ditulis utuh tetap lebih berguna daripada gagal total.
fn sync_folder(folder: &Path) {
    let synced = std::fs::File::open(folder).and_then(|handle| handle.sync_all());
    if let Err(error) = synced {
        // Path folder hanya memuat jenis berkas dan bulan, tanpa data mahasiswa.
        warn!(folder = %folder.display(), error = %error, "gagal menyamakan folder berkas ke disk");
    }
}

/// Nama berkas yang terlalu panjang dipotong di bagian tengah. Bagian awal (ID tiket, yang
/// membuat nama unik) dan bagian akhir (penanda revisi/perbaikan dan ekstensi) dipertahankan,
/// jadi berkas tetap bisa dibedakan dan tipenya tetap terbaca. Nama yang muat dikembalikan
/// apa adanya, tanpa potongan.
fn fit_file_name(name: &str) -> String {
    if name.len() <= MAX_FILE_NAME_BYTES {
        return name.to_string();
    }
    let budget = MAX_FILE_NAME_BYTES - ELLIPSIS.len();
    let head_end = name.floor_char_boundary(budget / 2);
    // Bila batas ekor memotong karakter UTF-8, ekor menjadi sampai 3 byte lebih panjang;
    // totalnya tetap jauh di bawah 255 byte.
    let tail_start = name.floor_char_boundary(name.len() - (budget - head_end));
    format!("{}{ELLIPSIS}{}", &name[..head_end], &name[tail_start..])
}

/// Jenis berkas; setiap jenis disimpan di folder sendiri.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// Naskah mahasiswa (docx).
    Naskah,
    /// PDF hasil Turnitin dari admin.
    Hasil,
    /// Bukti pembayaran.
    Bukti,
}

impl FileKind {
    /// Nama subfolder untuk jenis ini.
    pub fn dir_name(self) -> &'static str {
        match self {
            Self::Naskah => "01_Naskah_Masuk",
            Self::Hasil => "02_Hasil_Turnitin",
            Self::Bukti => "03_Bukti_Pembayaran",
        }
    }
}

impl FromStr for FileKind {
    type Err = UnknownValue;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "01_Naskah_Masuk" => Ok(Self::Naskah),
            "02_Hasil_Turnitin" => Ok(Self::Hasil),
            "03_Bukti_Pembayaran" => Ok(Self::Bukti),
            other => Err(UnknownValue::new("jenis berkas", other)),
        }
    }
}

impl fmt::Display for FileKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.dir_name())
    }
}

/// Satu berkas di tabel `files`.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct StoredFile {
    /// ID acak yang dikirim ke frontend sebagai `fileNaskahId` dan sejenisnya.
    pub id: String,
    /// Nama folder jenis (`FileKind::dir_name`).
    pub kind: String,
    /// Path relatif terhadap folder `files`.
    pub path: String,
    /// Nama berkas yang ditampilkan dan diunduh.
    pub file_name: String,
    /// MIME type saat disimpan.
    pub mime_type: String,
    /// Ukuran dalam byte.
    pub size_bytes: i64,
    /// Waktu disimpan (ISO-8601 UTC).
    pub created_at: String,
}

impl StoredFile {
    /// Mencatat berkas di registri.
    pub async fn insert<'e, E>(&self, executor: E) -> anyhow::Result<()>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        sqlx::query(
            "INSERT INTO files (id, kind, path, file_name, mime_type, size_bytes, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&self.id)
        .bind(&self.kind)
        .bind(&self.path)
        .bind(&self.file_name)
        .bind(&self.mime_type)
        .bind(self.size_bytes)
        .bind(&self.created_at)
        .execute(executor)
        .await?;
        Ok(())
    }

    /// Mencari berkas di registri berdasarkan ID.
    pub async fn load<'e, E>(executor: E, id: &str) -> anyhow::Result<Option<Self>>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        Ok(
            sqlx::query_as::<_, Self>("SELECT id, kind, path, file_name, mime_type, size_bytes, created_at FROM files WHERE id = ?")
                .bind(id)
                .fetch_optional(executor)
                .await?,
        )
    }

    /// Mencari berkas-berkas `ids` di registri, urut naik menurut ID. ID yang tidak ada
    /// dilewati.
    pub async fn load_all<'e, E>(executor: E, ids: &[String]) -> anyhow::Result<Vec<Self>>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Ok(sqlx::query_as::<_, Self>(concat!(
            "SELECT id, kind, path, file_name, mime_type, size_bytes, created_at FROM files ",
            "WHERE id IN (SELECT value FROM json_each(?)) ORDER BY id"
        ))
        .bind(serde_json::to_string(ids)?)
        .fetch_all(executor)
        .await?)
    }

    /// Menghapus berkas-berkas `files` dari registri; mengembalikan jumlah baris yang
    /// dihapus. Berkasnya di disk **tidak** ikut terhapus di sini — itu dilakukan pemanggil
    /// setelah transaksinya commit.
    pub async fn delete_all<'e, E>(executor: E, files: &[Self]) -> anyhow::Result<u64>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        if files.is_empty() {
            return Ok(0);
        }
        let ids: Vec<&str> = files.iter().map(|file| file.id.as_str()).collect();
        let result = sqlx::query("DELETE FROM files WHERE id IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(&ids)?)
            .execute(executor)
            .await?;
        Ok(result.rows_affected())
    }

    /// Total ukuran semua berkas di registri, dalam byte. Registri kosong → `0`.
    pub async fn total_bytes<'e, E>(executor: E) -> anyhow::Result<i64>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        let total: i64 = sqlx::query_scalar("SELECT coalesce(sum(size_bytes), 0) FROM files")
            .fetch_one(executor)
            .await?;
        Ok(total)
    }
}

/// Folder `DATA_DIR/files` tempat semua berkas pengguna disimpan.
#[derive(Debug, Clone)]
pub struct FileStore {
    root: PathBuf,
}

impl FileStore {
    /// `root` adalah folder `files` di dalam `DATA_DIR`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Folder utama penyimpanan berkas.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Menyimpan berkas ke `<jenis>/<bulan>/<nama>` secara atomik: ditulis ke berkas sementara
    /// di folder yang sama, disamakan ke disk, lalu di-rename. MIME type yang dicatat ditetapkan
    /// dari ekstensi `file_name` (lihat [`util::mime_for_extension`]), bukan dari klien.
    pub async fn save(
        &self,
        kind: FileKind,
        month: &str,
        file_name: &str,
        bytes: Vec<u8>,
        created_at: &str,
    ) -> anyhow::Result<StoredFile> {
        let is_yyyy_mm = month.len() == 7
            && month.as_bytes()[4] == b'-'
            && month
                .bytes()
                .enumerate()
                .all(|(i, b)| i == 4 || b.is_ascii_digit());
        anyhow::ensure!(is_yyyy_mm, "format bulan tidak valid: {month:?}");

        let file_name = fit_file_name(file_name);
        let relative = format!("{}/{month}/{file_name}", kind.dir_name());
        let target = self.resolve(&relative)?;
        let directory = target.parent().context("path berkas tanpa folder induk")?;
        tokio::fs::create_dir_all(directory)
            .await
            .with_context(|| format!("membuat folder {}", directory.display()))?;

        let id = Uuid::new_v4().to_string();
        let temporary = directory.join(format!(".{id}.part"));
        let size_bytes = i64::try_from(bytes.len()).context("ukuran berkas di luar rentang")?;
        let folder = directory.to_path_buf();
        // Nama berkas sementara dipisah: masih diperlukan untuk membersihkannya bila gagal.
        let part = temporary.clone();
        if let Err(err) = write_then_rename(part, target, folder, bytes).await {
            // Berkas sementara tidak boleh tertinggal kalau gagal sebelum sempat di-rename.
            let _ = tokio::fs::remove_file(&temporary).await;
            return Err(err);
        }

        // Nama yang dipotong tetap menyimpan ekstensinya, jadi ini ekstensi berkas asli.
        let mime_type = util::mime_for_extension(&util::extension(&file_name)).to_string();
        Ok(StoredFile {
            id,
            kind: kind.dir_name().to_string(),
            path: relative,
            file_name,
            mime_type,
            size_bytes,
            created_at: created_at.to_string(),
        })
    }

    /// Membaca isi berkas. Nama berkas memuat NIM dan nama mahasiswa, jadi pesan error hanya
    /// menyebut ID berkas di registri.
    pub async fn read(&self, stored: &StoredFile) -> anyhow::Result<Vec<u8>> {
        let path = self.resolve(&stored.path)?;
        tokio::fs::read(&path)
            .await
            .with_context(|| format!("membaca berkas {} (id {})", stored.kind, stored.id))
    }

    /// Menghapus berkas; sudah tidak ada dianggap berhasil. Folder bulannya ikut dihapus bila
    /// jadi kosong, supaya folder `yyyy-MM` yang sudah lama tidak menumpak.
    pub async fn remove(&self, stored: &StoredFile) -> anyhow::Result<()> {
        let path = self.resolve(&stored.path)?;
        match tokio::fs::remove_file(&path).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| {
                    format!("menghapus berkas {} (id {})", stored.kind, stored.id)
                });
            }
            _ => {}
        }
        // Hanya folder kosong yang bisa dihapus (`remove_dir` tidak pernah rekursif), dan itu
        // bukan folder utamanya: path di registri selalu `<jenis>/<bulan>/<nama berkas>`.
        if let Some(month) = path.parent().filter(|folder| *folder != self.root) {
            match tokio::fs::remove_dir(month).await {
                // Masih berisi berkas lain (keadaan yang paling biasa) atau sudah tidak ada
                // bukan kegagalan.
                Err(e)
                    if !matches!(
                        e.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::DirectoryNotEmpty
                    ) =>
                {
                    debug!(folder = %month.display(), error = %e, "folder bulan kosong tidak terhapus");
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Path absolut untuk path relatif dari registri; menolak `..` dan path absolut. Isi
    /// path-nya sengaja tidak ikut ke pesan error karena memuat nama mahasiswa.
    fn resolve(&self, relative: &str) -> anyhow::Result<PathBuf> {
        let relative_path = Path::new(relative);
        let mut components = relative_path.components();
        let first_is_normal = matches!(components.next(), Some(Component::Normal(_)));
        let is_plain = first_is_normal && components.all(|c| matches!(c, Component::Normal(_)));
        anyhow::ensure!(is_plain, "path berkas di registri tidak valid");
        Ok(self.root.join(relative_path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Database sementara yang sudah dimigrasikan, seperti server uji.
    async fn test_db() -> (tempfile::TempDir, sqlx::SqlitePool) {
        let dir = tempfile::tempdir().expect("folder sementara");
        let pool = crate::db::open(dir.path()).await.expect("membuka database");
        crate::db::migrate(&pool).await.expect("migrasi");
        (dir, pool)
    }

    /// Ukuran total menjumlah `size_bytes` seluruh baris — bukan jumlah barisnya — dan registri
    /// kosong menghasilkan `0`, bukan `NULL`.
    #[tokio::test]
    async fn total_bytes_sums_every_registered_file_and_is_zero_when_empty() {
        let (_dir, pool) = test_db().await;
        assert_eq!(
            StoredFile::total_bytes(&pool)
                .await
                .expect("registri kosong"),
            0
        );

        let file = |id: &str, size_bytes: i64| StoredFile {
            id: id.into(),
            kind: "01_Naskah_Masuk".into(),
            path: format!("01_Naskah_Masuk/2026-12/{id}.docx"),
            file_name: format!("{id}.docx"),
            mime_type: "application/octet-stream".into(),
            size_bytes,
            created_at: "2026-12-04T10:00:00.000Z".into(),
        };
        file("naskah", 524_288)
            .insert(&pool)
            .await
            .expect("mencatat berkas");
        file("hasil", 1_048_576)
            .insert(&pool)
            .await
            .expect("mencatat berkas");

        assert_eq!(
            StoredFile::total_bytes(&pool).await.expect("dua berkas"),
            1_572_864,
            "512 KiB + 1 MiB"
        );

        StoredFile::delete_all(&pool, &[file("naskah", 0)])
            .await
            .expect("menghapus satu berkas");
        assert_eq!(
            StoredFile::total_bytes(&pool)
                .await
                .expect("satu berkas tersisa"),
            1_048_576
        );
    }
    #[test]
    fn file_kind_round_trips_through_folder_names() {
        for name in [
            "01_Naskah_Masuk",
            "02_Hasil_Turnitin",
            "03_Bukti_Pembayaran",
        ] {
            let kind: FileKind = name.parse().expect("jenis dikenal");
            assert_eq!(kind.dir_name(), name);
        }
        assert!("naskah".parse::<FileKind>().is_err());
    }

    #[test]
    fn resolve_rejects_traversal_and_absolute_paths() {
        let store = FileStore::new("/var/lib/lppm/files");
        let ok = store
            .resolve("01_Naskah_Masuk/2026-12/TRN-1.docx")
            .expect("path relatif biasa");
        assert_eq!(
            ok,
            Path::new("/var/lib/lppm/files/01_Naskah_Masuk/2026-12/TRN-1.docx")
        );

        for bad in ["../lppm_turnitin.db", "/etc/passwd", "a/../../x", ""] {
            assert!(store.resolve(bad).is_err(), "{bad:?} harus ditolak");
        }
    }

    #[tokio::test]
    async fn save_read_and_remove_keep_drive_folder_layout() {
        let dir = tempfile::tempdir().expect("folder sementara");
        let store = FileStore::new(dir.path().join("files"));

        let stored = store
            .save(
                FileKind::Naskah,
                "2026-12",
                "TRN-20261204-001_2104_Rina_ProposalSkripsi.docx",
                b"dummy-docx".to_vec(),
                "2026-12-04T10:00:00.000Z",
            )
            .await
            .expect("menyimpan berkas");

        assert_eq!(
            stored.path,
            "01_Naskah_Masuk/2026-12/TRN-20261204-001_2104_Rina_ProposalSkripsi.docx"
        );
        // MIME ditetapkan dari ekstensi nama berkas.
        assert_eq!(stored.mime_type, util::mime_for_extension("docx"));
        assert_eq!(
            stored.mime_type,
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        );
        assert_eq!(stored.size_bytes, 10);
        assert_eq!(store.read(&stored).await.expect("membaca"), b"dummy-docx");
        assert!(
            dir.path()
                .join("files/01_Naskah_Masuk/2026-12")
                .join(&stored.file_name)
                .exists(),
            "struktur folder <jenis>/<bulan>/<nama>"
        );

        // Selama masih ada berkas lain di bulan itu, foldernya tetap.
        let sibling = store
            .save(
                FileKind::Naskah,
                "2026-12",
                "TRN-20261204-002_2104_Rina_Skripsi.docx",
                b"dummy-docx-2".to_vec(),
                "2026-12-04T11:00:00.000Z",
            )
            .await
            .expect("menyimpan berkas kedua");
        store.remove(&stored).await.expect("menghapus");
        let month = dir.path().join("files/01_Naskah_Masuk/2026-12");
        assert!(month.is_dir(), "folder bulan masih berisi berkas kedua");

        // Berkas terakhir di bulan itu dihapus: folder bulannya ikut, folder jenisnya tetap.
        store.remove(&sibling).await.expect("menghapus");
        assert!(!month.exists(), "folder bulan yang kosong ikut terhapus");
        assert!(
            dir.path().join("files/01_Naskah_Masuk").is_dir(),
            "folder jenis tidak dihapus"
        );
        store
            .remove(&sibling)
            .await
            .expect("menghapus lagi tetap berhasil");
        assert!(store.read(&sibling).await.is_err());
    }

    #[test]
    fn long_file_names_are_shortened_keeping_id_and_suffix() {
        // NIM dan nama yang sangat panjang: melebihi 255 byte bila tidak dipotong.
        let middle = format!("{}{}", "9".repeat(150), "NamaSangatPanjang".repeat(30));
        let naskah = format!("TRN-20261204-001_{middle}_ProposalSkripsi.docx");
        let fitted = fit_file_name(&naskah);
        assert!(naskah.len() > 255);
        assert!(
            fitted.len() <= MAX_FILE_NAME_BYTES + 3,
            "{} byte",
            fitted.len()
        );
        assert!(
            fitted.starts_with("TRN-20261204-001_"),
            "ID tiket dipertahankan"
        );
        assert!(
            fitted.ends_with("_ProposalSkripsi.docx"),
            "ekstensi dipertahankan"
        );
        assert!(fitted.contains(ELLIPSIS));

        // Berkas tiket yang sama tetap dibedakan oleh akhiran revisi/perbaikan/putaran.
        assert!(
            fit_file_name(&format!("TRN-20261204-001_{middle}_FIX2.docx")).ends_with("_FIX2.docx")
        );
        assert!(
            fit_file_name(&format!("TRN-20261204-001_{middle}_REV1.docx")).ends_with("_REV1.docx")
        );
        let hasil = format!("HASIL_TRN-20261204-001_{middle}_Cek3_28%.pdf");
        assert!(fit_file_name(&hasil).starts_with("HASIL_TRN-20261204-001_"));
        assert!(fit_file_name(&hasil).ends_with("_Cek3_28%.pdf"));

        // Dua tiket berbeda tetap menghasilkan nama berbeda.
        let lain = format!("TRN-20261204-002_{middle}_ProposalSkripsi.docx");
        assert_ne!(fit_file_name(&naskah), fit_file_name(&lain));
    }

    #[test]
    fn normal_and_multibyte_file_names_are_kept_intact() {
        let normal = "TRN-20261204-001_2104010012_RinaMahasiswi_ProposalSkripsi.docx";
        assert_eq!(fit_file_name(normal), normal);

        // NIM berisi karakter multibyte: batas potongan tidak boleh memotong karakter.
        let name = format!("TRN-1_{}{}.docx", "é".repeat(120), "a".repeat(60));
        let fitted = fit_file_name(&name);
        assert!(
            fitted.len() <= MAX_FILE_NAME_BYTES + 3,
            "{} byte",
            fitted.len()
        );
        assert!(fitted.ends_with(".docx"));
    }

    #[tokio::test]
    async fn save_rejects_month_that_is_not_yyyy_mm() {
        let dir = tempfile::tempdir().expect("folder sementara");
        let store = FileStore::new(dir.path());
        let result = store
            .save(FileKind::Hasil, "../x", "a.pdf", vec![1], "t")
            .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn save_leaves_no_temporary_file_and_no_partial_directory_entry() {
        let dir = tempfile::tempdir().expect("folder sementara");
        let store = FileStore::new(dir.path().join("files"));
        let stored = store
            .save(
                FileKind::Bukti,
                "2026-12",
                "BUKTI_TRN-20261204-001_2104_Rina.jpg",
                b"dummy-jpg".to_vec(),
                "2026-12-04T10:00:00.000Z",
            )
            .await
            .expect("menyimpan berkas");
        assert_eq!(stored.mime_type, "image/jpeg");

        let month = dir.path().join("files/03_Bukti_Pembayaran/2026-12");
        let mut names: Vec<String> = std::fs::read_dir(&month)
            .expect("folder bulan ada")
            .map(|entry| {
                entry
                    .expect("entri")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        assert_eq!(
            names,
            ["BUKTI_TRN-20261204-001_2104_Rina.jpg"],
            "hanya berkas akhir; tidak ada `.part` yang tertinggal"
        );
    }
}
