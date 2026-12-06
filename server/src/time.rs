//! Waktu dalam zona Asia/Jakarta dan format ISO-8601 UTC.
//!
//! Tanggal tiket dan batas tanggal riwayat selalu memakai zona Asia/Jakarta, apa pun `TZ` di
//! server, karena admin dan mahasiswanya berada di zona itu.

use chrono::{DateTime, NaiveDate, NaiveTime, TimeDelta, Utc};
use chrono_tz::Asia::Jakarta;

// Format keluaran `Date.prototype.toISOString()` di JavaScript, yang dibaca frontend.
const ISO_FORMAT: &str = "%Y-%m-%dT%H:%M:%S%.3fZ";

/// Waktu sekarang (UTC).
pub fn now() -> DateTime<Utc> {
    Utc::now()
}

/// Format ISO-8601 UTC dengan milidetik dan akhiran `Z`.
pub fn to_iso(t: DateTime<Utc>) -> String {
    t.format(ISO_FORMAT).to_string()
}

/// `yyyyMMdd` tanggal di Jakarta, untuk prefiks ID tiket.
pub fn jakarta_yyyy_mm_dd(t: DateTime<Utc>) -> String {
    t.with_timezone(&Jakarta).format("%Y%m%d").to_string()
}

/// `yyyy-MM-dd` tanggal di Jakarta.
pub fn jakarta_ymd(t: DateTime<Utc>) -> String {
    t.with_timezone(&Jakarta).format("%Y-%m-%d").to_string()
}

/// `yyyy-MM` bulan di Jakarta, untuk folder bulanan berkas.
pub fn jakarta_month(t: DateTime<Utc>) -> String {
    t.with_timezone(&Jakarta).format("%Y-%m").to_string()
}

/// Apakah `value` (waktu ISO dari database) jatuh pada tanggal Jakarta `today_ymd`
/// Waktu kosong atau tidak terbaca dianggap tidak sama.
pub fn is_same_jakarta_date(value: &str, today_ymd: &str) -> bool {
    if value.is_empty() {
        return false;
    }
    DateTime::parse_from_rfc3339(value)
        .is_ok_and(|t| t.with_timezone(&Jakarta).format("%Y-%m-%d").to_string() == today_ymd)
}

/// Tengah malam tanggal Jakarta yang memuat `t`, sebagai waktu UTC: awal hari menurut admin.
pub fn jakarta_day_start(t: DateTime<Utc>) -> DateTime<Utc> {
    t - (t.with_timezone(&Jakarta).time() - NaiveTime::MIN)
}

/// Tengah malam tanggal Jakarta `date`, sebagai waktu UTC.
pub fn jakarta_midnight(date: NaiveDate) -> DateTime<Utc> {
    // 12.00 UTC selalu jatuh pada tanggal `date` di Jakarta (UTC+7).
    jakarta_day_start(date.and_time(NaiveTime::MIN).and_utc() + TimeDelta::hours(12))
}

/// Sesaat sebelum tengah malam tanggal berikutnya, sebagai waktu UTC: ujung hari `date`
/// menurut admin. Karena waktu disimpan dengan milidetik, batas ini inklusif.
pub fn jakarta_day_end(date: NaiveDate) -> DateTime<Utc> {
    jakarta_midnight(date) + TimeDelta::days(1) - TimeDelta::milliseconds(1)
}

/// Tanggal kalender `yyyy-MM-dd` dari payload, seperti [`jakarta_ymd`] menghasilkan. Hanya
/// bentuk baku 10 karakter yang diterima: `2026-2-5`, `05/12/2026`, atau tanggal yang tidak
/// ada (`2026-02-30`) → `None`.
pub fn parse_ymd(value: &str) -> Option<NaiveDate> {
    let canonical = value.len() == 10
        && value.bytes().enumerate().all(|(i, byte)| {
            if i == 4 || i == 7 {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        });
    if !canonical {
        return None;
    }
    NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use super::*;

    fn instant(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s)
            .expect("fixture waktu harus valid")
            .with_timezone(&Utc)
    }

    #[test]
    fn to_iso_matches_javascript_to_iso_string() {
        assert_eq!(
            to_iso(instant("2026-12-04T17:30:05.123Z")),
            "2026-12-04T17:30:05.123Z"
        );
    }

    #[test]
    fn jakarta_date_rolls_over_at_17_00_utc() {
        // 17:00 UTC adalah tengah malam WIB.
        assert_eq!(
            jakarta_yyyy_mm_dd(instant("2026-12-03T16:59:59Z")),
            "20261203"
        );
        assert_eq!(
            jakarta_yyyy_mm_dd(instant("2026-12-03T17:00:00Z")),
            "20261204"
        );
        assert_eq!(jakarta_ymd(instant("2026-12-03T17:00:00Z")), "2026-12-04");
        assert_eq!(jakarta_month(instant("2027-01-31T17:00:00Z")), "2027-02");
    }

    #[test]
    fn is_same_jakarta_date_compares_in_jakarta() {
        let checked = to_iso(instant("2026-12-03T17:30:00Z")); // 04 Des 00:30 WIB
        assert!(is_same_jakarta_date(&checked, "2026-12-04"));
        assert!(!is_same_jakarta_date(&checked, "2026-12-03"));
    }

    #[test]
    fn is_same_jakarta_date_rejects_empty_and_invalid() {
        assert!(!is_same_jakarta_date("", "2026-12-04"));
        assert!(!is_same_jakarta_date("kemarin", "2026-12-04"));
    }

    #[test]
    fn jakarta_day_start_is_17_00_utc_of_the_previous_day() {
        // 17:00 UTC adalah tengah malam WIB.
        for (at, start) in [
            ("2026-12-03T17:00:00.000Z", "2026-12-03T17:00:00.000Z"),
            ("2026-12-04T02:30:00.000Z", "2026-12-03T17:00:00.000Z"),
            ("2026-12-04T16:59:59.999Z", "2026-12-03T17:00:00.000Z"),
            ("2026-12-04T17:00:00.000Z", "2026-12-04T17:00:00.000Z"),
        ] {
            assert_eq!(to_iso(jakarta_day_start(instant(at))), start, "{at}");
        }
    }

    #[test]
    fn jakarta_day_bounds_cover_the_whole_calendar_date() {
        let dec_4 = NaiveDate::from_ymd_opt(2026, 12, 4).expect("tanggal tes valid");
        assert_eq!(to_iso(jakarta_midnight(dec_4)), "2026-12-03T17:00:00.000Z");
        assert_eq!(to_iso(jakarta_day_end(dec_4)), "2026-12-04T16:59:59.999Z");

        // Lintas tahun.
        let jan_1 = NaiveDate::from_ymd_opt(2027, 1, 1).expect("tanggal tes valid");
        assert_eq!(to_iso(jakarta_midnight(jan_1)), "2026-12-31T17:00:00.000Z");
        assert_eq!(to_iso(jakarta_day_end(jan_1)), "2027-01-01T16:59:59.999Z");

        // Ujung hari `date` tepat sebelum tengah malam `date` berikutnya.
        let dec_5 = NaiveDate::from_ymd_opt(2026, 12, 5).expect("tanggal tes valid");
        assert_eq!(
            jakarta_day_end(dec_4) + TimeDelta::milliseconds(1),
            jakarta_midnight(dec_5)
        );
    }

    #[test]
    fn parse_ymd_accepts_only_canonical_calendar_dates() {
        assert_eq!(
            parse_ymd("2026-12-05"),
            NaiveDate::from_ymd_opt(2026, 12, 5),
            "bentuk baku"
        );
        assert_eq!(
            parse_ymd("2024-02-29"),
            NaiveDate::from_ymd_opt(2024, 2, 29),
            "29 Februari tahun kabisat"
        );
        assert_eq!(parse_ymd("2026-13-01"), None, "bulan 13");
        assert_eq!(parse_ymd("2023-02-29"), None, "bukan tahun kabisat");
        assert_eq!(parse_ymd("2026-04-31"), None, "April hanya 30 hari");
        assert_eq!(parse_ymd("2026-00-10"), None, "bulan 0");
        assert_eq!(parse_ymd("2026-12-00"), None, "tanggal 0");
        for other_shape in [
            "2026-2-5",
            "05/12/2026",
            "05-12-2026",
            "2026-12-05T00:00:00Z",
            " 2026-12-05",
            "2026-12-05 ",
            "+2026-12-05",
            "",
        ] {
            assert_eq!(parse_ymd(other_shape), None, "bentuk lain: {other_shape:?}");
        }
    }
}
