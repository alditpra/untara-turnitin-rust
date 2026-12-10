//! Pengaturan portal: kunci, nilai default, dan cara membacanya.
//!
//! Disimpan di tabel `settings`; nilai yang berlaku dibaca ulang tiap permintaan.

use std::collections::BTreeMap;
use std::str::FromStr;

use serde::Serialize;
use serde::Serializer;
use serde_json::Value;
use sqlx::Executor;
use sqlx::Sqlite;

use crate::models::UnknownValue;
use crate::util;

/// Kunci pengaturan. Satu nama per pengaturan: dipakai di CLI (`setting set <Kunci> …`), di
/// tabel `settings`, dan sebagai nama field JSON-nya.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKey {
    /// Skor similarity maksimum untuk lulus (persen).
    BatasLulusSimilarity,
    /// Jumlah tiket aktif maksimum per mahasiswa.
    MaksAntreanAktif,
    /// Total cek Turnitin per tiket/pembayaran.
    MaksCekPerTiket,
    /// Nomor WhatsApp resmi admin LPPM; kosong = tombol WhatsApp disembunyikan.
    NoWhatsappLppm,
    /// Domain email yang diizinkan (dipisah koma); kosong = semua domain.
    DomainDiizinkan,
    /// Daftar program studi (JSON array).
    DaftarProdi,
    /// Daftar jenis dokumen (JSON array).
    DaftarJenisDokumen,
    /// Alasan perbaikan naskah (JSON array).
    DaftarAlasanPerbaikanNaskah,
    /// Alasan perbaikan surat lampiran (JSON array).
    DaftarAlasanPerbaikanBayar,
    /// Alasan penolakan permanen (JSON array).
    DaftarAlasanTolakPermanen,
}

impl SettingKey {
    /// Semua kunci, dalam urutan yang sama dengan tabel di `API.md`.
    pub const ALL: [SettingKey; 10] = [
        Self::BatasLulusSimilarity,
        Self::MaksAntreanAktif,
        Self::MaksCekPerTiket,
        Self::NoWhatsappLppm,
        Self::DomainDiizinkan,
        Self::DaftarProdi,
        Self::DaftarJenisDokumen,
        Self::DaftarAlasanPerbaikanNaskah,
        Self::DaftarAlasanPerbaikanBayar,
        Self::DaftarAlasanTolakPermanen,
    ];

    /// Nama kunci seperti yang dipakai di CLI, di database, dan di JSON `settings`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BatasLulusSimilarity => "batasLulusSimilarity",
            Self::MaksAntreanAktif => "maksAntreanAktif",
            Self::MaksCekPerTiket => "maksCekPerTiket",
            Self::NoWhatsappLppm => "whatsappLppm",
            Self::DomainDiizinkan => "domainDiizinkan",
            Self::DaftarProdi => "daftarProdi",
            Self::DaftarJenisDokumen => "daftarJenisDokumen",
            Self::DaftarAlasanPerbaikanNaskah => "daftarAlasanPerbaikanNaskah",
            Self::DaftarAlasanPerbaikanBayar => "daftarAlasanPerbaikanBayar",
            Self::DaftarAlasanTolakPermanen => "daftarAlasanTolakPermanen",
        }
    }

    /// Tiga pengaturan yang dibaca sebagai angka.
    pub fn is_number(self) -> bool {
        matches!(
            self,
            Self::BatasLulusSimilarity | Self::MaksAntreanAktif | Self::MaksCekPerTiket
        )
    }

    /// Pemeriksaan nilai sebelum disimpan lewat CLI. Nilai yang tidak masuk akal atau tidak
    /// akan pernah berlaku ditolak di sini: angka yang tidak terbaca atau 0 diam-diam diganti
    /// nilai default saat dibaca (lihat [`parse`]), nomor WhatsApp yang tidak sah membuat portal
    /// menyembunyikan tombolnya, dan jumlah tiket/cek pecahan atau batas skor di luar 1–100
    /// tidak punya arti. Salah ketik harus ketahuan sekarang, bukan saat dipakai.
    pub fn validate_value(self, value: &str) -> Result<(), String> {
        let value = value.trim();
        let name = self.as_str();
        if self.is_number() {
            let number: f64 = value
                .parse()
                .map_err(|_| format!("{name} harus berupa angka, bukan {value:?}"))?;
            if !number.is_finite() {
                return Err(format!("{name} harus berupa angka berhingga"));
            }
            if number == 0.0 {
                return Err(format!(
                    "{name} tidak boleh 0: nilai 0 diabaikan dan nilai default ({}) yang dipakai",
                    self.default_value()
                ));
            }
            let out_of_range = match self {
                // Skor similarity 0–100; di luar itu sama saja dengan meloloskan semua orang
                // atau tidak meloloskan siapa pun.
                Self::BatasLulusSimilarity => !(1.0..=100.0).contains(&number),
                // Jumlah tiket dan jumlah cek: harus bulat, dan minimal 1.
                Self::MaksAntreanAktif | Self::MaksCekPerTiket => {
                    number < 1.0 || number.fract() != 0.0
                }
                _ => false,
            };
            if out_of_range {
                return Err(match self {
                    Self::BatasLulusSimilarity => {
                        format!("{name} harus antara 1 dan 100 (persen similarity)")
                    }
                    _ => format!("{name} harus bilangan bulat 1 atau lebih"),
                });
            }
        } else if self == Self::NoWhatsappLppm
            && !value.is_empty()
            && !util::is_valid_whatsapp(&util::normalize_whatsapp(value))
        {
            // Aturan yang sama dengan portal (`^08\d{7,13}$` setelah normalisasi).
            return Err(format!(
                "{name} bukan nomor WhatsApp Indonesia yang sah (contoh: 081234567890); \
                 nomor lain diabaikan portal sehingga tombol WhatsApp tidak muncul"
            ));
        } else if value.starts_with('[')
            && !matches!(serde_json::from_str::<Value>(value), Ok(Value::Array(_)))
        {
            return Err(format!(
                "{name} diawali '[' tetapi bukan JSON array yang sah (contoh: [\"A\",\"B\"])"
            ));
        }
        Ok(())
    }

    /// Nilai default.
    pub fn default_value(self) -> String {
        match self {
            Self::BatasLulusSimilarity => "25".to_string(),
            Self::MaksAntreanAktif => "3".to_string(),
            Self::MaksCekPerTiket => "3".to_string(),
            Self::NoWhatsappLppm | Self::DomainDiizinkan => String::new(),
            Self::DaftarProdi => json_list(&DEFAULT_PRODI),
            Self::DaftarJenisDokumen => json_list(&DEFAULT_JENIS_DOKUMEN),
            Self::DaftarAlasanPerbaikanNaskah => json_list(&DEFAULT_ALASAN_NASKAH),
            Self::DaftarAlasanPerbaikanBayar => json_list(&DEFAULT_ALASAN_BAYAR),
            Self::DaftarAlasanTolakPermanen => json_list(&DEFAULT_ALASAN_TOLAK),
        }
    }
}

impl FromStr for SettingKey {
    type Err = UnknownValue;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|key| key.as_str() == s)
            .ok_or_else(|| UnknownValue::new("kunci pengaturan", s))
    }
}

const DEFAULT_PRODI: [&str; 15] = [
    "Teknologi Informasi",
    "Teknik Industri",
    "Teknik Sipil",
    "Manajemen",
    "Akuntansi",
    "Bisnis Digital",
    "Hukum",
    "Pendidikan Bahasa & Sastra Indonesia",
    "Pendidikan Bahasa Inggris",
    "Pendidikan Biologi",
    "Pendidikan Fisika",
    "Pendidikan Matematika",
    "Pendidikan Guru Sekolah Dasar (PGSD)",
    "Pendidikan Guru Pendidikan Anak Usia Dini (PGPAUD)",
    "Pendidikan Kepelatihan Olahraga",
];

const DEFAULT_JENIS_DOKUMEN: [&str; 5] = [
    "Proposal Skripsi",
    "Skripsi / Tugas Akhir",
    "Artikel Jurnal",
    "Tesis / Disertasi",
    "Laporan Penelitian",
];

const DEFAULT_ALASAN_NASKAH: [&str; 3] = [
    "Daftar pustaka / lampiran masih terbawa",
    "File naskah korup / tidak bisa dibuka",
    "Format halaman / cover belum dihapus",
];

const DEFAULT_ALASAN_BAYAR: [&str; 3] = [
    "Surat lampiran buram / terpotong / tidak terbaca",
    "Surat lampiran belum ditandatangani atau belum lengkap",
    "Surat lampiran tidak sesuai dengan naskah yang diajukan",
];

const DEFAULT_ALASAN_TOLAK: [&str; 3] = [
    "Surat lampiran palsu atau hasil rekayasa",
    "Penggunaan ulang surat lampiran lama (duplikat)",
    "Pembatalan atas permintaan mahasiswa",
];

/// Bentuk JSON ringkas tanpa spasi (`["A","B"]`).
fn json_list(items: &[&str]) -> String {
    serde_json::to_string(items).expect("daftar string selalu bisa diserialisasi")
}

/// Pengaturan yang sudah dibaca. Bentuk JSON-nya sama dengan
/// objek `settings` yang dikirim frontend.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Skor similarity maksimum untuk lulus.
    #[serde(serialize_with = "serialize_number")]
    pub batas_lulus_similarity: f64,
    /// Jumlah tiket aktif maksimum per mahasiswa.
    #[serde(serialize_with = "serialize_number")]
    pub maks_antrean_aktif: f64,
    /// Total cek Turnitin per tiket.
    #[serde(serialize_with = "serialize_number")]
    pub maks_cek_per_tiket: f64,
    /// Nomor WhatsApp admin LPPM.
    pub whatsapp_lppm: String,
    /// Domain email yang diizinkan, mentah (dipisah koma).
    pub domain_diizinkan: String,
    /// Daftar program studi.
    pub daftar_prodi: Vec<String>,
    /// Daftar jenis dokumen.
    pub daftar_jenis_dokumen: Vec<String>,
    /// Alasan perbaikan naskah.
    pub daftar_alasan_perbaikan_naskah: Vec<String>,
    /// Alasan perbaikan surat lampiran.
    pub daftar_alasan_perbaikan_bayar: Vec<String>,
    /// Alasan penolakan permanen.
    pub daftar_alasan_tolak_permanen: Vec<String>,
}

/// `Number(value) || fallback`: kosong, nol, atau bukan angka memakai nilai default.
/// Karena itu nilai `0` tidak pernah berlaku (perilaku yang disengaja; lihat `API.md`).
fn number_or(value: &str, fallback: f64) -> f64 {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|n| *n != 0.0)
        .unwrap_or(fallback)
}

/// Nilai daftar: JSON array, atau teks yang dipisah baris/koma/titik koma.
pub fn parse_list_setting(value: &str) -> Vec<String> {
    let trimmed = value.trim();
    if trimmed.starts_with('[')
        && let Ok(Value::Array(items)) = serde_json::from_str::<serde_json::Value>(trimmed)
    {
        return items.into_iter().map(js_string).collect();
    }
    trimmed
        .split(['\n', ',', ';'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(String::from)
        .collect()
}

/// `String(item)` untuk item JSON.
fn js_string(item: Value) -> String {
    match item {
        Value::String(s) => s,
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => serde_json::to_string(&other).unwrap_or_default(),
    }
}

/// Angka diserialisasi sebagai bilangan bulat bila bulat (seperti `Number` di JavaScript:
/// `25`, bukan `25.0`).
fn serialize_number<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    if value.fract() == 0.0 && value.abs() < 9.0e15 {
        serializer.serialize_i64(*value as i64)
    } else {
        serializer.serialize_f64(*value)
    }
}

impl Default for Settings {
    fn default() -> Self {
        parse(&BTreeMap::new())
    }
}

impl Settings {
    /// Domain yang diizinkan (lowercase); kosong berarti semua domain boleh.
    pub fn allowed_domains(&self) -> Vec<String> {
        self.domain_diizinkan
            .split(',')
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(str::to_lowercase)
            .collect()
    }

    /// Membaca pengaturan dari tabel `settings`.
    pub async fn load<'e, E>(executor: E) -> anyhow::Result<Self>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        Ok(parse(&load_raw(executor).await?))
    }
}

/// Mengisi kunci yang belum ada dengan nilai default, saat aplikasi start.
pub async fn seed_defaults(pool: &sqlx::SqlitePool) -> anyhow::Result<()> {
    for key in SettingKey::ALL {
        sqlx::query("INSERT OR IGNORE INTO settings (name, value) VALUES (?, ?)")
            .bind(key.as_str())
            .bind(key.default_value())
            .execute(pool)
            .await?;
    }
    Ok(())
}

/// Mengubah satu pengaturan; berlaku segera karena pengaturan dibaca per permintaan.
pub async fn set(pool: &sqlx::SqlitePool, key: SettingKey, value: &str) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO settings (name, value) VALUES (?, ?) \
         ON CONFLICT(name) DO UPDATE SET value = excluded.value",
    )
    .bind(key.as_str())
    .bind(value)
    .execute(pool)
    .await?;
    Ok(())
}

/// Semua pasangan kunci–nilai mentah dari tabel `settings`.
pub async fn load_raw<'e, E>(executor: E) -> anyhow::Result<BTreeMap<String, String>>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT name, value FROM settings")
        .fetch_all(executor)
        .await?;
    Ok(rows.into_iter().collect())
}

/// Membaca pengaturan: mulai dari nilai default, ditimpa nilai yang tersimpan, lalu diparse.
/// Kunci yang belum ada di tabel jatuh ke nilai default.
pub fn parse(stored: &BTreeMap<String, String>) -> Settings {
    let mut raw: BTreeMap<String, String> = SettingKey::ALL
        .into_iter()
        .map(|key| (key.as_str().to_string(), key.default_value()))
        .collect();
    raw.extend(
        stored
            .iter()
            .map(|(key, value)| (key.clone(), value.clone())),
    );
    let value = |key: SettingKey| raw.get(key.as_str()).map(String::as_str).unwrap_or("");
    Settings {
        batas_lulus_similarity: number_or(value(SettingKey::BatasLulusSimilarity), 25.0),
        maks_antrean_aktif: number_or(value(SettingKey::MaksAntreanAktif), 3.0),
        maks_cek_per_tiket: number_or(value(SettingKey::MaksCekPerTiket), 3.0).max(1.0),
        whatsapp_lppm: util::normalize_whatsapp(value(SettingKey::NoWhatsappLppm)),
        domain_diizinkan: value(SettingKey::DomainDiizinkan).to_string(),
        daftar_prodi: parse_list_setting(value(SettingKey::DaftarProdi)),
        daftar_jenis_dokumen: parse_list_setting(value(SettingKey::DaftarJenisDokumen)),
        daftar_alasan_perbaikan_naskah: parse_list_setting(value(
            SettingKey::DaftarAlasanPerbaikanNaskah,
        )),
        daftar_alasan_perbaikan_bayar: parse_list_setting(value(
            SettingKey::DaftarAlasanPerbaikanBayar,
        )),
        daftar_alasan_tolak_permanen: parse_list_setting(value(
            SettingKey::DaftarAlasanTolakPermanen,
        )),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn defaults() -> BTreeMap<String, String> {
        SettingKey::ALL
            .into_iter()
            .map(|key| (key.as_str().to_string(), key.default_value()))
            .collect()
    }

    #[test]
    fn defaults_match_documented_values() {
        let s = parse(&defaults());
        assert_eq!(s.batas_lulus_similarity, 25.0);
        assert_eq!(s.maks_antrean_aktif, 3.0);
        assert_eq!(s.maks_cek_per_tiket, 3.0);
        assert_eq!(s.whatsapp_lppm, "");
        assert_eq!(s.domain_diizinkan, "");
        assert_eq!(s.daftar_prodi.len(), 15);
        assert_eq!(s.daftar_prodi[0], "Teknologi Informasi");
        assert_eq!(s.daftar_prodi[14], "Pendidikan Kepelatihan Olahraga");
        assert_eq!(s.daftar_jenis_dokumen.len(), 5);
        assert_eq!(s.daftar_jenis_dokumen[1], "Skripsi / Tugas Akhir");
        assert_eq!(s.daftar_alasan_perbaikan_naskah.len(), 3);
        assert_eq!(s.daftar_alasan_perbaikan_bayar.len(), 3);
        assert_eq!(s.daftar_alasan_tolak_permanen.len(), 3);
    }

    #[test]
    fn defaults_are_valid_for_every_key_and_json_is_compact_like_json_stringify() {
        for key in SettingKey::ALL {
            let raw = key.default_value();
            let parsed: SettingKey = key.as_str().parse().expect("kunci dikenal");
            assert_eq!(parsed, key);
            assert!(!raw.contains(", "), "{} diperiksa", key.as_str());
        }
        assert!(
            SettingKey::DaftarProdi
                .default_value()
                .starts_with("[\"Teknologi Informasi\",\"Teknik")
        );
    }

    #[test]
    fn cli_values_reject_typos_that_would_silently_fall_back_to_defaults() {
        // Nilai yang tidak terbaca atau 0 akan diam-diam menjadi nilai default saat dibaca.
        for bad in ["5x", "", "0", "abc", "NaN", "inf"] {
            assert!(
                SettingKey::MaksCekPerTiket.validate_value(bad).is_err(),
                "{bad:?} harus ditolak"
            );
        }
        assert!(SettingKey::MaksCekPerTiket.validate_value(" 5 ").is_ok());
        assert!(
            SettingKey::BatasLulusSimilarity
                .validate_value("30")
                .is_ok()
        );

        // Rentang: skor 1–100 (pecahan boleh), jumlah tiket/cek bilangan bulat >= 1.
        for bad in ["101", "150", "0.5", "-5"] {
            assert!(
                SettingKey::BatasLulusSimilarity
                    .validate_value(bad)
                    .is_err(),
                "{bad:?} di luar 1–100 harus ditolak"
            );
        }
        for good in ["1", "100", "25.5"] {
            assert!(
                SettingKey::BatasLulusSimilarity
                    .validate_value(good)
                    .is_ok(),
                "{good:?} harus diterima"
            );
        }
        for key in [SettingKey::MaksAntreanAktif, SettingKey::MaksCekPerTiket] {
            for bad in ["2.5", "0.5", "-3"] {
                assert!(
                    key.validate_value(bad).is_err(),
                    "{} = {bad:?} harus ditolak",
                    key.as_str()
                );
            }
            assert!(key.validate_value("1").is_ok());
            assert!(key.validate_value("10").is_ok());
        }
        assert_eq!(
            SettingKey::BatasLulusSimilarity
                .validate_value("101")
                .expect_err("di luar rentang"),
            "batasLulusSimilarity harus antara 1 dan 100 (persen similarity)"
        );
        assert_eq!(
            SettingKey::MaksCekPerTiket
                .validate_value("2.5")
                .expect_err("pecahan"),
            "maksCekPerTiket harus bilangan bulat 1 atau lebih"
        );

        // Daftar: JSON array sah, teks biasa, dan kosong diterima; '[' tanpa penutup ditolak.
        assert!(
            SettingKey::DaftarProdi
                .validate_value(r#"["A","B"]"#)
                .is_ok()
        );
        assert!(SettingKey::DaftarProdi.validate_value("A, B").is_ok());
        assert!(SettingKey::DaftarProdi.validate_value("").is_ok());
        assert!(SettingKey::DaftarProdi.validate_value("[A, B").is_err());

        // Nomor WhatsApp: sama dengan aturan portal; kosong (= tombol disembunyikan) boleh.
        for bad in ["0812", "lppm", "0215551234", "08", "081234567890123456"] {
            assert!(
                SettingKey::NoWhatsappLppm.validate_value(bad).is_err(),
                "{bad:?} harus ditolak: portal mengabaikan nomor itu"
            );
        }
        assert!(SettingKey::NoWhatsappLppm.validate_value("").is_ok());
        assert!(
            SettingKey::NoWhatsappLppm
                .validate_value("+62 812-3456-7890")
                .is_ok()
        );

        // Teks bebas tidak divalidasi.
        assert!(
            SettingKey::DomainDiizinkan
                .validate_value("untara.ac.id, student.untara.ac.id")
                .is_ok()
        );
    }

    #[test]
    fn missing_keys_fall_back_to_defaults() {
        let s = parse(&BTreeMap::new());
        assert_eq!(
            s,
            parse(&defaults()),
            "tanpa baris tersimpan = nilai default"
        );

        let only_one: BTreeMap<String, String> =
            [("daftarProdi".to_string(), r#"["Prodi Baru"]"#.to_string())].into();
        let s = parse(&only_one);
        assert_eq!(
            s.daftar_prodi,
            ["Prodi Baru"],
            "nilai tersimpan menimpa default"
        );
        assert_eq!(s.daftar_jenis_dokumen.len(), 5, "kunci lain tetap default");
        assert_eq!(s.batas_lulus_similarity, 25.0);
    }

    #[test]
    fn zero_and_invalid_numbers_fall_back_to_default_but_valid_values_override() {
        let mut raw = defaults();
        raw.insert("batasLulusSimilarity".into(), "30".into());
        raw.insert("maksAntreanAktif".into(), "5".into());
        raw.insert("maksCekPerTiket".into(), "0".into());
        raw.insert("whatsappLppm".into(), "+62 812-3456-7890".into());
        let s = parse(&raw);
        assert_eq!(s.batas_lulus_similarity, 30.0);
        assert_eq!(s.maks_antrean_aktif, 5.0);
        assert_eq!(s.maks_cek_per_tiket, 3.0, "0 jatuh ke default");
        assert_eq!(s.whatsapp_lppm, "081234567890");

        raw.insert("batasLulusSimilarity".into(), "abc".into());
        raw.insert("maksAntreanAktif".into(), "0".into());
        raw.insert("maksCekPerTiket".into(), "-2".into());
        let s = parse(&raw);
        assert_eq!(
            s.batas_lulus_similarity, 25.0,
            "bukan angka jatuh ke default"
        );
        assert_eq!(s.maks_antrean_aktif, 3.0);
        assert_eq!(s.maks_cek_per_tiket, 1.0, "Math.max(1, n)");
    }

    #[test]
    fn parse_list_setting_accepts_json_array_or_separated_text() {
        assert_eq!(parse_list_setting(r#"["A","B C"]"#), ["A", "B C"]);
        assert_eq!(parse_list_setting("A, B;C\nD"), ["A", "B", "C", "D"]);
        assert_eq!(parse_list_setting("  "), Vec::<String>::new());
        assert_eq!(parse_list_setting("[rusak, x"), ["[rusak", "x"]);
        assert_eq!(parse_list_setting("[1,true,null]"), ["1", "true", "null"]);
    }

    #[test]
    fn allowed_domains_are_trimmed_and_lowercased() {
        let mut s = Settings::default();
        assert!(s.allowed_domains().is_empty());
        s.domain_diizinkan = " UNTARA.ac.id , student.untara.ac.id ".into();
        assert_eq!(
            s.allowed_domains(),
            ["untara.ac.id", "student.untara.ac.id"]
        );
        s.domain_diizinkan = " , ".into();
        assert!(
            s.allowed_domains().is_empty(),
            "hanya pemisah = tidak ada pembatasan"
        );
    }

    #[test]
    fn settings_json_uses_camel_case_and_integer_numbers() {
        let json = serde_json::to_value(Settings::default()).expect("serialisasi");
        assert_eq!(json["batasLulusSimilarity"], json!(25));
        assert_eq!(json["maksAntreanAktif"], json!(3));
        assert_eq!(json["maksCekPerTiket"], json!(3));
        assert_eq!(json["domainDiizinkan"], json!(""));
        assert_eq!(json["whatsappLppm"], json!(""));
        assert_eq!(json["daftarProdi"].as_array().expect("array").len(), 15);
        assert!(json.get("daftar_alasan_tolak_permanen").is_none());
    }

    #[test]
    fn key_names_are_the_json_field_names() {
        let json = serde_json::to_value(Settings::default()).expect("serialisasi");
        for key in SettingKey::ALL {
            assert!(
                json.get(key.as_str()).is_some_and(|value| !value.is_null()),
                "{} bukan nama field di JSON settings",
                key.as_str()
            );
        }
        assert_eq!(
            json.as_object().expect("objek").len(),
            SettingKey::ALL.len(),
            "setiap field JSON adalah satu kunci"
        );
    }
}
