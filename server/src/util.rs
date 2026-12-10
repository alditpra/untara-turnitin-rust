//! Utilitas murni: normalisasi nomor WhatsApp, sanitasi nama berkas, validasi unggahan, dan
//! semantika nilai JSON ala JavaScript (`String(x || '')`, `Number`, `parseInt`), sesuai cara
//! frontend mengirim dan membaca nilainya.

use std::cell::Cell;
use std::fmt;

use anyhow::Context;
use base64::Engine;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde::de::{DeserializeSeed, Error as DeError, MapAccess, SeqAccess, Visitor};
use serde_json::{Number, Value};

use crate::error::AppError;
use crate::time::jakarta_yyyy_mm_dd;

/// Menjalankan kerja berat (parse JSON besar, encode/decode base64) di thread pool blocking
/// agar tidak menahan worker Tokio.
pub async fn run_blocking<T, F>(f: F) -> anyhow::Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> anyhow::Result<T> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| anyhow::anyhow!("task blocking dibatalkan: {e}"))?
}

// ===================== Body JSON permintaan =====================

/// Batas jumlah nilai JSON dalam satu body permintaan: setiap skalar, array, objek, dan
/// anggotanya dihitung satu. Frontend mengirim paling banyak ±20 nilai per permintaan (unggahan
/// = objek dengan empat field). Body dibaca sebelum token diperiksa, dan tanpa batas ini body
/// berisi jutaan angka kecil menjadi pohon [`Value`] ±32 kali lebih besar dari body-nya.
pub const MAX_JSON_VALUES: usize = 1_000;

/// `Permintaan terlalu rumit untuk dibaca.`
const TOO_COMPLEX_MESSAGE: &str = "Permintaan terlalu rumit untuk dibaca.";

/// Membaca body permintaan JSON di thread pool blocking, dengan jumlah nilai dibatasi
/// [`MAX_JSON_VALUES`]. JSON rusak menjadi error biasa (`INTERNAL_ERROR` generik); anggaran yang
/// habis menjadi `BAD_REQUEST`, karena hanya permintaan yang tidak mungkin dikirim frontend.
pub async fn parse_json<B>(body: B) -> anyhow::Result<Value>
where
    B: AsRef<[u8]> + Send + 'static,
{
    run_blocking(move || parse_json_bounded(body.as_ref(), MAX_JSON_VALUES)).await
}

/// [`parse_json`] tanpa thread pool dan dengan anggaran sendiri (dipakai tes untuk memeriksa
/// hitungannya tepat di batas).
fn parse_json_bounded(body: &[u8], max_values: usize) -> anyhow::Result<Value> {
    let mut decoder = serde_json::Deserializer::from_slice(body);
    let left = Cell::new(max_values);
    let value = match ValueBudget(&left).deserialize(&mut decoder) {
        Ok(value) => value,
        // Kegagalan yang dilaporkan pembaca nilainya sendiri (anggaran habis) ditolak sekarang;
        // kegagalan sintaks JSON (`Syntax`/`Eof`) tidak membawa pesan ke klien.
        Err(error) if error.classify() == serde_json::error::Category::Data => {
            return Err(AppError::bad_request(TOO_COMPLEX_MESSAGE).into());
        }
        Err(error) => {
            return Err(anyhow::Error::from(error).context("body permintaan bukan JSON valid"));
        }
    };
    decoder.end().context("body permintaan bukan JSON valid")?;
    Ok(value)
}

/// Membaca satu nilai JSON menjadi [`Value`] sambil mengurangi anggaran. Dibagikan lewat
/// referensi, sehingga semua tingkat kedalaman memakai anggaran yang sama.
struct ValueBudget<'a>(&'a Cell<usize>);

impl<'de> DeserializeSeed<'de> for ValueBudget<'_> {
    type Value = Value;

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for ValueBudget<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("nilai JSON apa pun")
    }

    fn visit_unit<E: DeError>(self) -> Result<Value, E> {
        self.spend()?;
        Ok(Value::Null)
    }

    fn visit_bool<E: DeError>(self, value: bool) -> Result<Value, E> {
        self.spend()?;
        Ok(Value::Bool(value))
    }

    fn visit_i64<E: DeError>(self, value: i64) -> Result<Value, E> {
        self.spend()?;
        Ok(Value::Number(value.into()))
    }

    fn visit_u64<E: DeError>(self, value: u64) -> Result<Value, E> {
        self.spend()?;
        Ok(Value::Number(value.into()))
    }

    fn visit_f64<E: DeError>(self, value: f64) -> Result<Value, E> {
        self.spend()?;
        // Pembaca JSON tidak pernah menghasilkan NaN/infinity, tetapi `Number` tetap tidak
        // boleh dibangun dari nilai itu.
        match Number::from_f64(value) {
            Some(number) => Ok(Value::Number(number)),
            None => Err(E::custom("angka tidak berhingga")),
        }
    }

    fn visit_borrowed_str<E: DeError>(self, value: &'de str) -> Result<Value, E> {
        self.visit_str(value)
    }

    fn visit_str<E: DeError>(self, value: &str) -> Result<Value, E> {
        self.spend()?;
        Ok(Value::String(value.to_string()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        self.spend()?;
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(ValueBudget(self.0))? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        self.spend()?;
        let mut object = serde_json::Map::new();
        while let Some(key) = map.next_key::<String>()? {
            // Kunci yang sama: nilai terakhir menang, seperti `JSON.parse`.
            let value = map.next_value_seed(ValueBudget(self.0))?;
            object.insert(key, value);
        }
        Ok(Value::Object(object))
    }
}

impl ValueBudget<'_> {
    fn spend<E: DeError>(&self) -> Result<(), E> {
        match self.0.get() {
            0 => Err(E::custom("jumlah nilai JSON melebihi batas")),
            _ => {
                self.0.set(self.0.get() - 1);
                Ok(())
            }
        }
    }
}

// ===================== Nomor WhatsApp =====================

/// Normalisasi nomor WhatsApp: hanya digit, awalan `+62`/`62` menjadi `0`.
pub fn normalize_whatsapp(raw: &str) -> String {
    let digits_and_plus: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '+')
        .collect();
    let local = if let Some(rest) = digits_and_plus.strip_prefix("+62") {
        format!("0{rest}")
    } else if let Some(rest) = digits_and_plus.strip_prefix("62") {
        format!("0{rest}")
    } else {
        digits_and_plus
    };
    local.chars().filter(char::is_ascii_digit).collect()
}

/// Apakah nomor memenuhi `^08\d{7,13}$`.
pub fn is_valid_whatsapp(digits: &str) -> bool {
    (9..=15).contains(&digits.len())
        && digits.starts_with("08")
        && digits.bytes().all(|b| b.is_ascii_digit())
}

// ===================== Nama berkas dan ID tiket =====================

/// Bagian nama berkas dari teks bebas: hanya huruf dan angka (huruf non-Latin ikut, jadi nama
/// seperti "Şöndra" atau nama Tionghoa tetap terbaca), `_`, dan `-` yang tersisa; whitespace,
/// tanda baca, dan simbol terbuang. Tidak ada yang tersisa → `Unknown`.
pub fn sanitize_file_part(s: &str) -> String {
    let kept: String = s
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if kept.is_empty() {
        "Unknown".to_string()
    } else {
        kept
    }
}

/// Ekstensi berkas: segmen setelah titik terakhir (lowercase); tanpa titik → `bin`.
pub fn extension(file_name: &str) -> String {
    match file_name.rsplit_once('.') {
        Some((_, ext)) => ext.to_lowercase(),
        None => "bin".to_string(),
    }
}

/// MIME type berdasarkan ekstensi yang sudah divalidasi. MIME yang dicatat dan dikirim balik ke
/// browser ditetapkan dari sini, tidak dari `mimeType` klien: nilai itu bisa dipalsukan (mis.
/// `text/html`), dan MIME menentukan cara browser membuka berkas. Ekstensi lain menjadi
/// `application/octet-stream` (diunduh, bukan dirender).
pub fn mime_for_extension(ext: &str) -> &'static str {
    match ext {
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        _ => "application/octet-stream",
    }
}

/// NIM di dalam nama berkas. NIM (normalnya hanya angka) dipakai apa adanya, tetapi di
/// disk karakter yang berarti path (`/`, `\`) atau karakter kontrol akan membuat nama
/// mengarah ke folder lain atau ditolak sistem berkas, jadi diganti `_`. NIM biasa tidak
/// berubah.
pub fn file_safe_nim(nim: &str) -> String {
    nim.chars()
        .map(|c| {
            if matches!(c, '/' | '\\') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// ID tiket baru `TRN-yyyyMMdd-NNN`, nomor urut naik dari yang sudah ada pada
/// tanggal (Jakarta) yang sama.
pub fn generate_ticket_id(
    now: DateTime<Utc>,
    existing_ids: impl IntoIterator<Item = impl AsRef<str>>,
) -> String {
    let prefix = format!("TRN-{}-", jakarta_yyyy_mm_dd(now));
    let max_seq = existing_ids
        .into_iter()
        .filter_map(|id| parse_leading_int(id.as_ref().strip_prefix(&prefix)?))
        .fold(0_i64, i64::max);
    format!("{prefix}{:03}", max_seq + 1)
}

// ===================== Validasi unggahan =====================

/// Aturan unggahan: ekstensi yang diizinkan dan ukuran maksimum.
#[derive(Debug, Clone, Copy)]
pub struct UploadRules {
    /// Ekstensi (lowercase) yang diterima.
    pub extensions: &'static [&'static str],
    /// Ukuran maksimum dalam byte untuk ekstensi yang tidak punya batas khusus di
    /// [`UploadRules::max_bytes_by_ext`].
    pub max_bytes: usize,
    /// Ukuran maksimum khusus untuk ekstensi tertentu, mis. PDF yang tidak dikompresi di browser.
    pub max_bytes_by_ext: &'static [(&'static str, usize)],
}

impl UploadRules {
    /// Ukuran maksimum untuk sebuah ekstensi (lowercase).
    fn max_bytes_for(&self, ext: &str) -> usize {
        self.max_bytes_by_ext
            .iter()
            .find(|(allowed, _)| *allowed == ext)
            .map_or(self.max_bytes, |(_, max_bytes)| *max_bytes)
    }
}

/// Naskah `.docx`, maksimal 10 MiB.
pub const NASKAH_RULES: UploadRules = UploadRules {
    extensions: &["docx"],
    max_bytes: 10 * 1024 * 1024,
    max_bytes_by_ext: &[],
};

/// Surat lampiran: gambar `jpg`/`jpeg`/`png` maksimal 600 KiB (sudah dikompresi di browser), atau
/// `pdf` maksimal 5 MiB (tidak dikompresi di browser).
pub const BUKTI_RULES: UploadRules = UploadRules {
    extensions: &["jpg", "jpeg", "png", "pdf"],
    max_bytes: 600 * 1024,
    max_bytes_by_ext: &[("pdf", 5 * 1024 * 1024)],
};

/// PDF hasil Turnitin, maksimal 10 MiB.
pub const HASIL_RULES: UploadRules = UploadRules {
    extensions: &["pdf"],
    max_bytes: 10 * 1024 * 1024,
    max_bytes_by_ext: &[],
};

/// Berkas unggahan dari frontend: `{fileName, mimeType, base64}`.
///
/// `mimeType` dan field lain (mis. `sizeBytes`) tidak dibaca: MIME dicatat dari ekstensi
/// ([`mime_for_extension`]) dan ukuran dihitung dari panjang base64.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadFile {
    /// Nama berkas asli dari komputer pengguna.
    pub file_name: String,
    /// Isi berkas dalam base64, tanpa awalan data URL.
    pub base64: String,
}

// Panjang base64 hanya perkiraan ukuran, jadi diberi toleransi 1 KiB.
const SIZE_SLACK_BYTES: usize = 1024;

/// Validasi unggahan: memeriksa ekstensi dan ukuran. Ukuran dihitung dari panjang
/// base64, bukan dari `sizeBytes` yang dikirim klien, dan batasnya mengikuti ekstensi
/// bila aturannya punya batas khusus untuk ekstensi itu.
pub fn validate_upload(
    file: &UploadFile,
    rules: &UploadRules,
    label: &str,
) -> Result<(), AppError> {
    let ext = extension(&file.file_name);
    if !rules.extensions.contains(&ext.as_str()) {
        let allowed = rules
            .extensions
            .iter()
            .map(|e| e.to_uppercase())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(AppError::validation(format!(
            "{label} harus berformat: {allowed}"
        )));
    }

    // `Math.ceil(length * 3 / 4)`: ukuran asli tidak diketahui dari base64 tanpa padding.
    let approx_bytes = (file.base64.len() * 3).div_ceil(4);
    let max_bytes = rules.max_bytes_for(&ext);
    if approx_bytes > max_bytes + SIZE_SLACK_BYTES {
        return Err(AppError::validation(format!(
            "{label} melebihi batas ukuran maksimal ({}).",
            size_label(max_bytes)
        )));
    }
    Ok(())
}

fn size_label(max_bytes: usize) -> String {
    const KIB: usize = 1024;
    const MIB: usize = 1024 * 1024;
    if max_bytes >= MIB {
        format!("{} MB", max_bytes.div_ceil(MIB))
    } else {
        format!("{} KB", max_bytes.div_ceil(KIB))
    }
}

/// Decode isi unggahan; awalan `data:...;base64,` dibuang.
pub fn decode_base64(data: &str) -> anyhow::Result<Vec<u8>> {
    let payload = match data.strip_prefix("data:") {
        Some(rest) => match rest.find(";base64,") {
            Some(i) => &rest[i + ";base64,".len()..],
            None => rest,
        },
        None => data,
    };
    Ok(base64::engine::general_purpose::STANDARD.decode(payload)?)
}

/// Encode berkas ke base64 standar untuk dikirim ke frontend.
pub fn encode_base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

// ===================== Semantika nilai JSON ala JavaScript =====================

/// Kebenaran ala JavaScript (`!x`, `x || y`): `null`, `false`, `0`, dan `''` falsy; array dan
/// objek selalu truthy.
pub fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `String(value || '')`: nilai falsy (`null`, `false`, `0`, `''`) dan field yang tidak ada
/// menjadi kosong. Array/objek juga dibaca kosong (JS memanggil `toString()`), satu-satunya
/// penyederhanaan: nilai seperti itu tidak pernah dikirim frontend dan tetap gagal validasi.
pub fn text(value: Option<&Value>) -> String {
    match value {
        Some(value) if is_truthy(value) => match value {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(true) => "true".to_string(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

/// `String(value || fallback).trim()` untuk filter opsional seperti `payload.status || 'ALL'`.
pub fn text_or(value: Option<&Value>, fallback: &str) -> String {
    match value {
        Some(value) if is_truthy(value) => text(Some(value)),
        _ => fallback.to_string(),
    }
}

/// `Number(value)`: `null` dan `''` menjadi 0; tidak ada atau tidak valid menjadi NaN.
pub fn number(value: Option<&Value>) -> f64 {
    match value {
        // `undefined` → NaN. Array dan objek juga NaN: JS membaca `Number([])` sebagai 0,
        // tetapi frontend tidak pernah mengirim nilai seperti itu untuk angka.
        None | Some(Value::Array(_) | Value::Object(_)) => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) if s.trim().is_empty() => 0.0,
        Some(Value::String(s)) => s.trim().parse().unwrap_or(f64::NAN),
    }
}

/// `String(number)` untuk angka di dalam pesan: `3`, bukan `3.0`.
pub fn number_text(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 9.0e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// Paling banyak `max_chars` karakter pertama `s`; lebih dari itu dipotong dan diberi `…`.
/// Dipakai untuk teks dari klien yang diulang di pesan error, supaya pesannya tidak sepanjang
/// body permintaan.
pub fn truncate(s: &str, max_chars: usize) -> String {
    // Batas byte tempat karakter ke-(`max_chars` + 1) mulai; `s.len()` bila teksnya lebih pendek.
    let cut = s
        .char_indices()
        .map(|(byte, _)| byte)
        .chain(std::iter::once(s.len()))
        .nth(max_chars);
    match cut {
        Some(cut) if cut < s.len() => format!("{}…", &s[..cut]),
        _ => s.to_string(),
    }
}

/// `parseInt(value, 10)` untuk nilai JSON; tanpa angka yang bisa dibaca → `None`.
pub fn parse_int(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Number(n)) => n
            .as_f64()
            .filter(|n| n.is_finite())
            .map(|n| n.trunc() as i64),
        Some(Value::String(s)) => parse_leading_int(s),
        _ => None,
    }
}

/// `parseInt(s, 10)` untuk string: hanya angka di awal yang dibaca, boleh bertanda.
pub fn parse_leading_int(s: &str) -> Option<i64> {
    let trimmed = s.trim_start();
    let unsigned = trimmed.strip_prefix('+').unwrap_or(trimmed);
    let (negative, digits) = match unsigned.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, unsigned),
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    let value: i64 = digits[..end].parse().ok()?;
    Some(if negative { -value } else { value })
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};
    use serde_json::json;

    use super::*;
    use crate::error::ErrorCode;

    /// MIME type DOCX standar, sama dengan yang dilaporkan browser untuk berkas Word.
    const DOCX_MIME: &str =
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

    fn instant(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s)
            .expect("fixture waktu harus valid")
            .with_timezone(&Utc)
    }

    fn upload(file_name: &str, raw_bytes: usize) -> UploadFile {
        UploadFile {
            file_name: file_name.to_string(),
            base64: encode_base64(&vec![0_u8; raw_bytes]),
        }
    }

    #[test]
    fn normalize_whatsapp_handles_62_prefix_and_separators() {
        assert_eq!(normalize_whatsapp("+62 812-3456-7890"), "081234567890");
        assert_eq!(normalize_whatsapp("6281298765432"), "081298765432");
        assert_eq!(normalize_whatsapp("0812 3456 7890"), "081234567890");
        assert_eq!(normalize_whatsapp(""), "");
    }

    #[test]
    fn is_valid_whatsapp_follows_regex_08_then_7_to_13_digits() {
        assert!(is_valid_whatsapp("081234567890"));
        assert!(is_valid_whatsapp("0800000000"), "08 + 7 digit sah");
        assert!(is_valid_whatsapp("081234567890123"), "08 + 13 digit sah");
        assert!(
            !is_valid_whatsapp("0812345678901234"),
            "08 + 14 digit ditolak"
        );
        assert!(!is_valid_whatsapp("08123456"), "08 + 6 digit ditolak");
        assert!(!is_valid_whatsapp("6281234567890"));
        assert!(!is_valid_whatsapp(""));
    }

    #[test]
    fn sanitize_file_part_keeps_letters_digits_and_non_latin_names() {
        assert_eq!(sanitize_file_part("Rina Mahasiswi"), "RinaMahasiswi");
        assert_eq!(sanitize_file_part("Budi, S.Kom."), "BudiSKom");
        assert_eq!(sanitize_file_part("a_b-c"), "a_b-c");
        // Huruf non-Latin dipertahankan; yang bukan huruf/angka terbuang.
        assert_eq!(sanitize_file_part("Şöndra ünicode"), "Şöndraünicode");
        assert_eq!(sanitize_file_part("陈小明 王芳"), "陈小明王芳");
        assert_eq!(sanitize_file_part("عبد الله"), "عبدالله");
        // Tanda diakritik terpisah (NFD) bukan huruf: huruf dasarnya tetap tersisa.
        assert_eq!(sanitize_file_part("e\u{301}tape"), "etape");
        assert_eq!(sanitize_file_part("🎈"), "Unknown", "tanpa huruf/angka");
        assert_eq!(sanitize_file_part(""), "Unknown");
    }

    #[test]
    fn mime_follows_the_validated_extension() {
        assert_eq!(mime_for_extension("docx"), DOCX_MIME);
        assert_eq!(mime_for_extension("pdf"), "application/pdf");
        assert_eq!(mime_for_extension("png"), "image/png");
        assert_eq!(mime_for_extension("jpg"), "image/jpeg");
        assert_eq!(mime_for_extension("jpeg"), "image/jpeg");
        assert_eq!(
            mime_for_extension("html"),
            "application/octet-stream",
            "ekstensi yang tidak dikenal tidak dirender"
        );
    }

    #[test]
    fn upload_file_ignores_mime_type_and_other_extra_fields() {
        let file: UploadFile = serde_json::from_value(json!({
            "fileName": "naskah.docx",
            "mimeType": "text/html",
            "sizeBytes": 12,
            "base64": "YWJj",
        }))
        .expect("field asli dibaca, field lain diabaikan");
        assert_eq!(file.file_name, "naskah.docx");
        assert_eq!(file.base64, "YWJj");
    }

    #[test]
    fn parse_json_counts_every_value_towards_the_budget() {
        // Objek luar dan array-nya: 2 nilai pembungkus (kunci objek bukan nilai), lalu satu per
        // anggota array.
        let body = |members: usize| format!(r#"{{"payload":[{}]}}"#, vec!["0"; members].join(","));
        assert!(
            parse_json_bounded(body(MAX_JSON_VALUES - 2).as_bytes(), MAX_JSON_VALUES).is_ok(),
            "tepat di batas masih dibaca"
        );
        let err = parse_json_bounded(body(MAX_JSON_VALUES - 1).as_bytes(), MAX_JSON_VALUES)
            .expect_err("satu nilai di atas batas ditolak");
        assert_eq!(
            err.downcast_ref::<AppError>()
                .expect("anggaran habis adalah AppError")
                .code,
            ErrorCode::BadRequest
        );

        // Nilai bersarang ikut dihitung: {a:[1,2],b:{c:3},d:"x"} = 2 + 2 + 2 + 1 = 7 nilai.
        let nested = br#"{"a":[1,2],"b":{"c":3},"d":"x"}"#;
        assert!(parse_json_bounded(nested, 7).is_ok());
        assert!(parse_json_bounded(nested, 6).is_err());

        // Wadah kosong dan skalar tetap satu nilai; string panjang juga satu nilai.
        assert!(parse_json_bounded(b"[]", 1).is_ok());
        assert!(parse_json_bounded(b"[]", 0).is_err());
        assert!(parse_json_bounded(b"null", 1).is_ok());
        // Empat angka dan empat array.
        assert!(parse_json_bounded(b"[1,[2,[3,[4]]]]", 8).is_ok());
        assert!(parse_json_bounded(b"[1,[2,[3,[4]]]]", 7).is_err());
        let long = format!(r#""{}""#, "x".repeat(100_000));
        assert!(parse_json_bounded(long.as_bytes(), 1).is_ok());
    }

    #[test]
    fn parse_json_keeps_javascript_rules_and_hides_syntax_errors() {
        let parse = |body: &[u8]| parse_json_bounded(body, MAX_JSON_VALUES);

        // Kunci yang sama: nilai terakhir menang, seperti `JSON.parse`.
        let value = parse(br#"{"a":1,"a":2,"b":[true,null,"t",1.5,-3]}"#).expect("JSON valid");
        assert_eq!(value, json!({"a": 2, "b": [true, null, "t", 1.5, -3]}));
        // String dengan escape, termasuk yang bukan ASCII.
        assert_eq!(
            parse(br#"{"s":"a\n\u00e9"}"#).expect("escape dibaca"),
            json!({ "s": "a\né" })
        );

        for broken in [r#"{"a":1,"#, "bukan json", "{bukan json", "{} {}", ""] {
            let err = parse(broken.as_bytes()).expect_err("JSON rusak ditolak");
            assert!(
                err.downcast_ref::<AppError>().is_none(),
                "JSON rusak bukan AppError (pesan detailnya tidak dikirim): {err:#}"
            );
        }
    }

    #[test]
    fn extension_is_last_dot_segment_lowercase() {
        assert_eq!(extension("naskah.DOCX"), "docx");
        assert_eq!(extension("arsip.tar.gz"), "gz");
        assert_eq!(extension("tanpa-ekstensi"), "bin");
        assert_eq!(extension(""), "bin");
        assert_eq!(extension("berkas."), "");
    }

    #[test]
    fn generate_ticket_id_uses_jakarta_date_and_next_sequence() {
        let now = instant("2026-12-03T17:00:05.000Z"); // 04 Des 00:00 WIB
        assert_eq!(
            generate_ticket_id(now, std::iter::empty::<&str>()),
            "TRN-20261204-001"
        );

        let existing = [
            "TRN-20261204-001",
            "TRN-20261204-007",
            "TRN-20261203-099",
            "lain",
        ];
        assert_eq!(generate_ticket_id(now, existing), "TRN-20261204-008");

        let before_midnight = instant("2026-12-03T16:59:59.000Z"); // masih 03 Des WIB
        assert_eq!(
            generate_ticket_id(before_midnight, existing),
            "TRN-20261203-100"
        );
    }

    #[test]
    fn generate_ticket_id_does_not_pad_beyond_three_digits() {
        let now = instant("2026-12-03T17:00:05.000Z");
        assert_eq!(
            generate_ticket_id(now, ["TRN-20261204-999"]),
            "TRN-20261204-1000"
        );
    }

    #[test]
    fn validate_upload_rejects_wrong_extension_with_uppercase_list() {
        let err = validate_upload(&upload("naskah.pdf", 6), &NASKAH_RULES, "File Naskah")
            .expect_err("pdf bukan format naskah");
        assert_eq!(err.code, crate::error::ErrorCode::Validation);
        assert_eq!(err.message, "File Naskah harus berformat: DOCX");

        let err = validate_upload(&upload("struk.docx", 6), &BUKTI_RULES, "Surat Lampiran")
            .expect_err("docx bukan format surat lampiran");
        assert_eq!(
            err.message,
            "Surat Lampiran harus berformat: JPG, JPEG, PNG, PDF"
        );
    }

    #[test]
    fn validate_upload_measures_size_from_base64_length() {
        let label = "Surat Lampiran";
        let kib = 1024;
        assert!(validate_upload(&upload("bukti.jpg", 600 * kib), &BUKTI_RULES, label).is_ok());
        // Toleransi 1 KiB.
        assert!(
            validate_upload(&upload("bukti.jpg", 600 * kib + 512), &BUKTI_RULES, label).is_ok()
        );

        let err = validate_upload(&upload("bukti.jpg", 602 * kib), &BUKTI_RULES, label)
            .expect_err("602 KiB di atas batas + toleransi");
        assert_eq!(
            err.message,
            "Surat Lampiran melebihi batas ukuran maksimal (600 KB)."
        );

        // PDF surat lampiran tidak dikompresi di browser, jadi batasnya lebih besar.
        let mib = 1024 * kib;
        assert!(validate_upload(&upload("lampiran.pdf", 5 * mib), &BUKTI_RULES, label).is_ok());
        let err = validate_upload(
            &upload("lampiran.pdf", 5 * mib + 2 * kib),
            &BUKTI_RULES,
            label,
        )
        .expect_err("5 MiB + 2 KiB di atas batas + toleransi");
        assert_eq!(
            err.message,
            "Surat Lampiran melebihi batas ukuran maksimal (5 MB)."
        );

        let err = validate_upload(
            &upload("hasil.pdf", 10 * 1024 * kib + 3 * kib),
            &HASIL_RULES,
            "PDF Hasil Turnitin",
        )
        .expect_err("10 MiB + 3 KiB di atas batas + toleransi");
        assert_eq!(
            err.message,
            "PDF Hasil Turnitin melebihi batas ukuran maksimal (10 MB)."
        );
        assert!(
            validate_upload(
                &upload("hasil.pdf", 10 * 1024 * kib),
                &HASIL_RULES,
                "PDF Hasil Turnitin"
            )
            .is_ok()
        );
    }

    #[test]
    fn upload_size_follows_math_ceil_length_times_3_over_4() {
        // Tepat di batas: `ceil(1365 * 3 / 4) = 1024` tidak melebihi `0 + 1024`, jadi diterima.
        // Pembulatan lain (mis. `ceil(len / 4) * 3 = 1026`) akan salah menolaknya.
        let rules = UploadRules {
            extensions: &["jpg"],
            max_bytes: 0,
            max_bytes_by_ext: &[],
        };
        let crafted = |length: usize| UploadFile {
            file_name: "bukti.jpg".to_string(),
            base64: "A".repeat(length),
        };
        assert!(validate_upload(&crafted(1365), &rules, "Bukti").is_ok());
        assert!(validate_upload(&crafted(1366), &rules, "Bukti").is_err());
    }

    #[test]
    fn file_safe_nim_only_changes_characters_that_break_file_names() {
        assert_eq!(file_safe_nim("2104010012"), "2104010012");
        assert_eq!(file_safe_nim("2104/0012"), "2104_0012");
        assert_eq!(file_safe_nim("21\\04\t0012"), "21_04_0012");
        assert_eq!(
            file_safe_nim("é-1_a"),
            "é-1_a",
            "karakter biasa tidak disentuh"
        );
    }

    #[test]
    fn decode_base64_strips_data_url_prefix_and_round_trips() {
        let raw = encode_base64(b"dummy-docx");
        assert_eq!(decode_base64(&raw).expect("base64 valid"), b"dummy-docx");
        let with_prefix = format!("data:application/pdf;base64,{raw}");
        assert_eq!(
            decode_base64(&with_prefix).expect("awalan data URL dibuang"),
            b"dummy-docx"
        );
        assert!(decode_base64("bukan-base64-!!!").is_err());
    }

    #[test]
    fn truncate_keeps_short_text_and_marks_cut_text() {
        assert_eq!(truncate("abc", 3), "abc");
        assert_eq!(truncate("abcd", 3), "abc…");
        assert_eq!(truncate("", 3), "");
        // Dihitung per karakter, bukan per byte.
        assert_eq!(truncate("éééé", 3), "ééé…");
        assert_eq!(truncate(&"x".repeat(1_000_000), 64).chars().count(), 65);
    }

    #[test]
    fn javascript_value_semantics() {
        let payload = json!({
            "s": "teks", "n": 12, "zero": 0, "t": true, "f": false, "z": null,
            "empty": "", "f64": 2.5, "str": "7", "bad": "abc"
        });
        let f = |key: &str| payload.get(key);

        assert_eq!(text(f("s")), "teks");
        assert_eq!(text(f("n")), "12");
        assert_eq!(text(f("zero")), "", "`0 || ''` menjadi kosong");
        assert_eq!(text(f("t")), "true");
        assert_eq!(text(f("f")), "");
        assert_eq!(text(f("z")), "");
        assert_eq!(text(f("tidak-ada")), "");
        assert_eq!(text_or(f("zero"), "ALL"), "ALL");
        assert_eq!(text_or(f("s"), "ALL"), "teks");
        assert_eq!(text_or(f("tidak-ada"), "ALL"), "ALL");

        for (value, truthy) in [
            (json!(null), false),
            (json!(false), false),
            (json!(true), true),
            (json!(0), false),
            (json!(1), true),
            (json!(""), false),
            (json!("x"), true),
            (json!([]), true),
            (json!({}), true),
        ] {
            assert_eq!(is_truthy(&value), truthy, "{value}");
        }

        assert!(number(f("tidak-ada")).is_nan(), "undefined → NaN");
        assert_eq!(number(f("z")), 0.0, "null → 0");
        assert_eq!(number(f("empty")), 0.0, "'' → 0");
        assert_eq!(number(f("t")), 1.0);
        assert_eq!(number(f("n")), 12.0);
        assert_eq!(number(f("f64")), 2.5);
        assert_eq!(number(f("str")), 7.0);
        assert!(number(f("bad")).is_nan());

        assert_eq!(parse_int(f("n")), Some(12));
        assert_eq!(parse_int(f("f64")), Some(2), "parseInt memotong");
        assert_eq!(parse_int(f("s")), None, "'teks' → NaN");
        assert_eq!(parse_int(f("z")), None);
        assert_eq!(parse_int(Some(&json!("20abc"))), Some(20));
        assert_eq!(parse_int(Some(&json!(" -3.7 "))), Some(-3));
        assert_eq!(parse_leading_int("005x"), Some(5));
        assert_eq!(parse_leading_int(""), None);
    }
}
