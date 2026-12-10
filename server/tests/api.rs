//! Tes integrasi API lewat HTTP sungguhan (server uji + SQLite + disk, tanpa Google).
//!
//! Dua kelompok:
//! 1. **Padanan Mode Demo** — sepuluh tes `src/lib/api/mockBackend.test.ts` di frontend dijalankan
//!    ulang terhadap server asli, satu tes Rust per tes frontend, supaya keduanya berperilaku
//!    sama (nama tesnya mencantumkan judul aslinya).
//! 2. **Aturan server** — perilaku yang tidak ada di mock frontend, termasuk kontrak HTTP yang
//!    diandalkan client.ts.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Asia::Jakarta;
use lppm_turnitin::auth;
use lppm_turnitin::error::INTERNAL_ERROR_MESSAGE;
use lppm_turnitin::http::{API_PATH, MAX_BODY_BYTES};
use lppm_turnitin::mail::Mail;
use lppm_turnitin::models::Staff;
use lppm_turnitin::settings::{self, SettingKey};
use lppm_turnitin::test_util::*;
use lppm_turnitin::util::{MAX_JSON_VALUES, encode_base64};
use reqwest::header::{CONTENT_TYPE, ORIGIN};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

const DOCX_MIME: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

// ===================== Helper =====================

/// `data` dari respons sukses; memastikan HTTP 200 dan `ok: true` seperti yang diharapkan client.ts.
async fn ok(response: reqwest::Response) -> Value {
    let status = response.status();
    let body: Value = response.json().await.expect("respons JSON");
    assert_eq!(status, StatusCode::OK, "status HTTP; body: {body}");
    assert_eq!(body["ok"], json!(true), "ok; body: {body}");
    body["data"].clone()
}

/// `(code, message)` dari respons error; error aplikasi selalu HTTP 200 dan `ok: false`.
async fn rejected(response: reqwest::Response) -> (String, String) {
    let status = response.status();
    let body: Value = response.json().await.expect("respons JSON");
    assert_eq!(status, StatusCode::OK, "status HTTP; body: {body}");
    assert_eq!(body["ok"], json!(false), "ok; body: {body}");
    assert!(
        body.get("data").is_none(),
        "error tidak membawa data: {body}"
    );
    (
        body["error"]["code"]
            .as_str()
            .expect("error.code ada")
            .to_string(),
        body["error"]["message"]
            .as_str()
            .expect("error.message ada")
            .to_string(),
    )
}

/// Memastikan kode error dan mengembalikan pesannya.
async fn expect_code(response: reqwest::Response, code: &str) -> String {
    let (actual, message) = rejected(response).await;
    assert_eq!(actual, code, "kode error; pesan: {message}");
    message
}

fn upload(file_name: &str, mime_type: &str, content: &[u8]) -> Value {
    json!({
        "fileName": file_name,
        "mimeType": mime_type,
        "base64": encode_base64(content),
        "sizeBytes": content.len(),
    })
}

fn naskah() -> Value {
    upload("naskah.docx", DOCX_MIME, b"dummy-docx")
}

fn bukti() -> Value {
    upload("struk.png", "image/png", b"dummy-png")
}

fn hasil(file_name: &str) -> Value {
    upload(file_name, "application/pdf", b"dummy-pdf")
}

/// Prefiks ID tiket hari ini di Jakarta, dihitung sendiri oleh tes (bukan lewat kode produksi).
fn today_prefix() -> String {
    format!(
        "TRN-{}-",
        Utc::now().with_timezone(&Jakarta).format("%Y%m%d")
    )
}

fn id(ticket: &Value) -> String {
    ticket["idTiket"].as_str().expect("idTiket ada").to_string()
}

fn ids(tickets: &Value) -> Vec<String> {
    tickets
        .as_array()
        .expect("tickets adalah array")
        .iter()
        .map(id)
        .collect()
}

async fn register(server: &TestServer, token: &str, nama: &str, nim: &str, prodi: &str) {
    ok(server
        .call(
            token,
            "saveProfile",
            json!({
                "namaLengkap": nama,
                "nim": nim,
                "prodi": prodi,
                "noWhatsapp": "081234567890",
            }),
        )
        .await)
    .await;
}

/// Rina: NIM 2104010012, Teknologi Informasi (profil demo di frontend).
async fn register_rina(server: &TestServer) {
    register(
        server,
        TOKEN_STUDENT,
        "Rina Mahasiswi",
        "2104010012",
        "Teknologi Informasi",
    )
    .await;
}

/// Dimas: NIM 2003010099, Manajemen.
async fn register_dimas(server: &TestServer) {
    register(
        server,
        TOKEN_STUDENT_2,
        "Dimas Pratama",
        "2003010099",
        "Manajemen",
    )
    .await;
}

async fn submit(server: &TestServer, token: &str, judul: &str) -> Value {
    let data = ok(server
        .call(
            token,
            "submitTicket",
            json!({
                "jenisDokumen": "Proposal Skripsi",
                "judulSingkat": judul,
                "naskah": naskah(),
                "buktiBayar": bukti(),
            }),
        )
        .await)
    .await;
    data["ticket"].clone()
}

async fn claim(server: &TestServer, ticket_id: &str) -> Value {
    let data = ok(server
        .call(TOKEN_STAFF, "claimTicket", json!({ "ticketId": ticket_id }))
        .await)
    .await;
    data["ticket"].clone()
}

async fn submit_result(server: &TestServer, ticket_id: &str, skor: i64, catatan: &str) -> Value {
    let data = ok(server
        .call(
            TOKEN_STAFF,
            "submitResult",
            json!({
                "ticketId": ticket_id,
                "skorSimilarity": skor,
                "catatanStaff": catatan,
                "fileHasil": hasil("hasil.pdf"),
            }),
        )
        .await)
    .await;
    data["ticket"].clone()
}

async fn submit_revision(server: &TestServer, ticket_id: &str) -> Value {
    let data = ok(server
        .call(
            TOKEN_STUDENT,
            "submitRevision",
            json!({ "ticketId": ticket_id, "naskah": naskah() }),
        )
        .await)
    .await;
    data["ticket"].clone()
}

/// `getFileBlob` dan mengembalikan `data`; `putaran` `None` = berkas saat ini.
async fn get_file(
    server: &TestServer,
    token: &str,
    ticket_id: &str,
    file_type: &str,
    putaran: Option<i64>,
) -> Value {
    let mut payload = json!({ "ticketId": ticket_id, "fileType": file_type });
    if let Some(putaran) = putaran {
        payload["putaran"] = json!(putaran);
    }
    ok(server.call(token, "getFileBlob", payload).await).await
}

/// `releaseTicket` sebagai staf.
async fn release_ticket(server: &TestServer, ticket_id: &str) -> reqwest::Response {
    server
        .call(
            TOKEN_STAFF,
            "releaseTicket",
            json!({ "ticketId": ticket_id }),
        )
        .await
}

/// Memanggil `getHistory` sebagai staf dan mengembalikan `data`.
async fn history(server: &TestServer, payload: Value) -> Value {
    ok(server.call(TOKEN_STAFF, "getHistory", payload).await).await
}

async fn raw_post(server: &TestServer, body: String) -> reqwest::Response {
    TestServer::client()
        .post(format!("{}{API_PATH}", server.url))
        .header(CONTENT_TYPE, "text/plain;charset=utf-8")
        .body(body)
        .send()
        .await
        .expect("permintaan mentah terkirim")
}

/// Menunggu `count` email sampai terkirim (email dikirim di background setelah respons).
async fn wait_mails(server: &TestServer, count: usize) -> Vec<Mail> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let sent = server.mailer.sent();
        if sent.len() >= count {
            return sent;
        }
        assert!(
            Instant::now() < deadline,
            "email tidak terkirim; sudah terkirim: {}",
            sent.len()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Email ke-`already` (0-based) setelah terkirim; `already` = jumlah email yang sudah diperiksa.
async fn next_mail(server: &TestServer, already: usize) -> Mail {
    wait_mails(server, already + 1).await[already].clone()
}

// ===================== Padanan tes mockBackend.test.ts =====================

/// Padanan mockBackend.test.ts: "routes staff, existing student, and onboarding student properly".
#[tokio::test]
async fn routes_staff_existing_student_and_onboarding_properly() {
    let server = TestServer::start().await;
    register_rina(&server).await;

    let opened = submit(&server, TOKEN_STUDENT, "Tiket dibuka").await;
    let passed = submit(&server, TOKEN_STUDENT, "Tiket lulus").await;
    claim(&server, &id(&passed)).await;
    submit_result(&server, &id(&passed), 10, "Lolos").await;

    let staff_boot = ok(server.call(TOKEN_STAFF, "getBootstrap", json!({})).await).await;
    assert_eq!(staff_boot["role"], "staff");
    assert_eq!(staff_boot["user"]["email"], STAFF_EMAIL);
    assert_eq!(staff_boot["user"]["name"], STAFF_NAME);
    assert_eq!(staff_boot["user"]["staffRole"], "Admin");
    assert!(staff_boot["profile"].is_null());
    assert_eq!(
        ids(&staff_boot["tickets"]),
        [id(&opened)],
        "tiket selesai tidak masuk daftar staf"
    );
    assert_eq!(
        staff_boot["storageBytes"],
        json!((10 + 9) * 2 + 9),
        "naskah dan bukti kedua tiket, ditambah PDF hasil tiket yang lulus"
    );
    assert_eq!(staff_boot["settings"]["maksCekPerTiket"], json!(3));

    let student_boot = ok(server.call(TOKEN_STUDENT, "getBootstrap", json!({})).await).await;
    assert_eq!(student_boot["role"], "student");
    assert_eq!(
        student_boot["user"]["name"], "Rina Mahasiswi",
        "nama diambil dari profil"
    );
    assert_eq!(student_boot["profile"]["nim"], "2104010012");
    let emails: HashSet<&str> = student_boot["tickets"]
        .as_array()
        .expect("array")
        .iter()
        .map(|t| t["email"].as_str().expect("email"))
        .collect();
    assert_eq!(emails, HashSet::from([STUDENT_EMAIL]));
    assert_eq!(
        ids(&student_boot["tickets"]),
        [id(&passed), id(&opened)],
        "terbaru lebih dulu"
    );
    assert!(
        student_boot.get("storageBytes").is_none(),
        "hanya untuk staf"
    );

    let onboarding = ok(server
        .call(TOKEN_ONBOARDING, "getBootstrap", json!({}))
        .await)
    .await;
    assert_eq!(onboarding["role"], "onboarding");
    assert!(onboarding["profile"].is_null());
    assert_eq!(onboarding["tickets"], json!([]));
}

/// Padanan mockBackend.test.ts: "completes onboarding 1x and enforces active queue limit".
#[tokio::test]
async fn completes_onboarding_once_and_enforces_active_queue_limit() {
    let server = TestServer::start().await;
    let token = TOKEN_ONBOARDING;

    let saved = ok(server
        .call(
            token,
            "saveProfile",
            json!({
                "namaLengkap": "Budi Santoso",
                "nim": "22010011",
                "prodi": "Teknologi Informasi",
                "noWhatsapp": "+62 812-3456-7890",
            }),
        )
        .await)
    .await;
    assert_eq!(saved["role"], "student");
    assert_eq!(saved["profile"]["nim"], "22010011");
    assert_eq!(
        saved["profile"]["noWhatsapp"], "081234567890",
        "+62 dinormalkan ke 08"
    );
    assert_eq!(
        saved["settings"]["daftarProdi"]
            .as_array()
            .expect("array")
            .len(),
        15
    );

    let edited = ok(server
        .call(
            token,
            "saveProfile",
            json!({
                "namaLengkap": "Budi Santoso, S.Kom.",
                "nim": "22010011",
                "prodi": "Bisnis Digital",
                "noWhatsapp": "085299887766",
            }),
        )
        .await)
    .await;
    assert_eq!(edited["profile"]["namaLengkap"], "Budi Santoso, S.Kom.");
    assert_eq!(edited["profile"]["prodi"], "Bisnis Digital");
    assert_eq!(edited["profile"]["noWhatsapp"], "085299887766");

    let submit_with = |naskah: Value, bukti: Value, judul: &str| {
        json!({
            "jenisDokumen": "Proposal Skripsi",
            "judulSingkat": judul,
            "naskah": naskah,
            "buktiBayar": bukti,
        })
    };

    let message = expect_code(
        server
            .call(
                token,
                "submitTicket",
                submit_with(
                    upload("naskah.pdf", "application/pdf", b"dummy-pdf"),
                    bukti(),
                    "Tolak PDF Naskah",
                ),
            )
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "File Naskah harus berformat: DOCX");

    // Surat lampiran boleh gambar atau PDF; format lain ditolak dengan daftar keduanya.
    let message = expect_code(
        server
            .call(
                token,
                "submitTicket",
                submit_with(
                    naskah(),
                    upload("lampiran.docx", DOCX_MIME, b"dummy-docx"),
                    "Tolak Lampiran DOCX",
                ),
            )
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(
        message,
        "Surat Lampiran harus berformat: JPG, JPEG, PNG, PDF"
    );

    // Ukuran dihitung dari panjang base64, dan batasnya berbeda untuk gambar dan PDF.
    for (lampiran, judul, batas) in [
        (
            upload("struk.jpg", "image/jpeg", &vec![0_u8; 650 * 1024]),
            "Tolak Lampiran Gambar Terlalu Besar",
            "600 KB",
        ),
        (
            upload(
                "lampiran.pdf",
                "application/pdf",
                &vec![0_u8; 5 * 1024 * 1024 + 2048],
            ),
            "Tolak Lampiran PDF Terlalu Besar",
            "5 MB",
        ),
    ] {
        let message = expect_code(
            server
                .call(
                    token,
                    "submitTicket",
                    submit_with(naskah(), lampiran, judul),
                )
                .await,
            "VALIDATION_ERROR",
        )
        .await;
        assert_eq!(
            message,
            format!("Surat Lampiran melebihi batas ukuran maksimal ({batas}).")
        );
    }

    // Yang ketiga memakai surat lampiran PDF: kuota tidak peduli jenis lampirannya.
    for i in 1..=3 {
        let lampiran = if i == 3 {
            upload("lampiran.pdf", "application/pdf", b"dummy-pdf")
        } else {
            bukti()
        };
        let data = ok(server
            .call(
                token,
                "submitTicket",
                submit_with(naskah(), lampiran, &format!("Pengajuan {i}")),
            )
            .await)
        .await;
        assert_eq!(data["ticket"]["status"], "Menunggu");
    }

    let message = expect_code(
        server
            .call(
                token,
                "submitTicket",
                submit_with(naskah(), bukti(), "Pengajuan Ke-4 (Harus Ditolak)"),
            )
            .await,
        "QUEUE_LIMIT_REACHED",
    )
    .await;
    assert_eq!(
        message,
        "Batas maksimal pengajuan aktif (3 tiket) tercapai. Tunggu hingga salah satu selesai diproses."
    );

    // Berkas diperiksa lebih dulu daripada kuota: format salah tetap VALIDATION_ERROR.
    let message = expect_code(
        server
            .call(
                token,
                "submitTicket",
                submit_with(
                    upload("naskah.pdf", "application/pdf", b"dummy-pdf"),
                    bukti(),
                    "Pengajuan Ke-4 (Berkas Salah)",
                ),
            )
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "File Naskah harus berformat: DOCX");
}

/// Padanan mockBackend.test.ts: "preserves 1 ticket = 1 payment during Perlu Perbaikan -> submitFix -> Menunggu".
#[tokio::test]
async fn perlu_perbaikan_submit_fix_keeps_one_ticket_one_payment() {
    let server = TestServer::start().await;
    register_rina(&server).await;

    // Di mock, TRN-20261201-001 sudah "Perlu Perbaikan"; di sini keadaannya dibuat lewat API.
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Perlu perbaikan").await);
    ok(server
        .call(
            TOKEN_STAFF,
            "requestFix",
            json!({
                "ticketId": ticket_id,
                "targetPerbaikan": "Naskah",
                "alasan": "Daftar pustaka / lampiran masih terbawa",
                "catatanTambahan": "",
            }),
        )
        .await)
    .await;

    let fixed = ok(server
        .call(
            TOKEN_STUDENT,
            "submitFix",
            json!({
                "ticketId": ticket_id,
                "naskah": upload("revisi_naskah.docx", DOCX_MIME, b"updated-naskah"),
            }),
        )
        .await)
    .await;
    assert_eq!(fixed["ticket"]["status"], "Menunggu");
    assert_eq!(fixed["ticket"]["jumlahPerbaikan"], json!(1));
    assert_eq!(fixed["ticket"]["targetPerbaikan"], "");

    let message = expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "submitFix",
                json!({
                    "ticketId": ticket_id,
                    "naskah": upload("revisi_naskah2.docx", DOCX_MIME, b"again"),
                }),
            )
            .await,
        "INVALID_STATE",
    )
    .await;
    assert_eq!(
        message,
        "Perbaikan berkas hanya dapat dilakukan saat status tiket Perlu Perbaikan."
    );

    assert_eq!(claim(&server, &ticket_id).await["status"], "Diproses");

    let released = ok(server
        .call(
            TOKEN_STAFF,
            "releaseTicket",
            json!({ "ticketId": ticket_id }),
        )
        .await)
    .await;
    assert_eq!(released["ticket"]["status"], "Menunggu");

    let result = submit_result(&server, &ticket_id, 22, "Lolos cek").await;
    assert_eq!(result["status"], "Lulus");
    assert_eq!(result["skorSimilarity"], json!(22));
    assert_eq!(
        result["jumlahPerbaikan"],
        json!(1),
        "1 tiket = 1 pembayaran"
    );
    assert_eq!(result["jumlahCek"], json!(1));
    assert_eq!(result["riwayatCek"].as_array().expect("array").len(), 1);
}

/// Padanan mockBackend.test.ts: "allows up to 3 total Turnitin checks (1 initial + 2 revisions)
/// per paid ticket and preserves history".
/// `Jumlah_Perbaikan` hanya dihitung, tidak dibatasi — siklus
/// `requestFix` → `submitFix` boleh diulang sebanyak apa pun pada tiket yang sama.
#[tokio::test]
async fn fix_count_increases_without_a_limit() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Berulang").await);

    for round in 1..=4_i64 {
        ok(server
            .call(
                TOKEN_STAFF,
                "requestFix",
                json!({ "ticketId": ticket_id, "targetPerbaikan": "Naskah", "alasan": "Ke-{round}" }),
            )
            .await)
        .await;
        let fixed = ok(server
            .call(
                TOKEN_STUDENT,
                "submitFix",
                json!({ "ticketId": ticket_id, "naskah": naskah() }),
            )
            .await)
        .await;
        assert_eq!(fixed["ticket"]["status"], "Menunggu", "putaran {round}");
        assert_eq!(fixed["ticket"]["jumlahPerbaikan"], round, "putaran {round}");
    }

    // Naskah pengganti tiap putaran tetap bisa diunduh.
    let naskah_blob = get_file(&server, TOKEN_STUDENT, &ticket_id, "naskah", None).await;
    assert!(
        naskah_blob["fileName"]
            .as_str()
            .expect("nama")
            .contains("_FIX4.")
    );
}

/// Antrean staf diurutkan dari tiket tertua, sedangkan daftar mahasiswa dari yang terbaru.
#[tokio::test]
async fn staff_queue_is_oldest_first_and_student_list_newest_first() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let first = submit(&server, TOKEN_STUDENT, "Pertama").await;
    let second = submit(&server, TOKEN_STUDENT, "Kedua").await;
    let third = submit(&server, TOKEN_STUDENT, "Ketiga").await;

    let staff_boot = ok(server.call(TOKEN_STAFF, "getBootstrap", json!({})).await).await;
    assert_eq!(
        ids(&staff_boot["tickets"]),
        [id(&first), id(&second), id(&third)]
    );

    let student_boot = ok(server.call(TOKEN_STUDENT, "getBootstrap", json!({})).await).await;
    assert_eq!(
        ids(&student_boot["tickets"]),
        [id(&third), id(&second), id(&first)]
    );
}

#[tokio::test]
async fn allows_three_total_checks_and_preserves_history() {
    let server = TestServer::start().await;
    register_rina(&server).await;

    // Di mock, TRN-20261127-008 mulai dari 1/3 cek (Revisi 34%); di sini cek pertama dilakukan.
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Skripsi tiga putaran").await);
    submit_result(&server, &ticket_id, 34, "Masih di atas 25%.").await;

    let rev1 = submit_revision(&server, &ticket_id).await;
    assert_eq!(rev1["status"], "Menunggu");
    assert_eq!(rev1["jumlahCek"], json!(1));

    let res2 = submit_result(
        &server,
        &ticket_id,
        29,
        "Masih di atas 25%, sisa 1x revisi.",
    )
    .await;
    assert_eq!(res2["status"], "Revisi");
    assert_eq!(res2["jumlahCek"], json!(2));
    assert_eq!(res2["waktuSelesai"], "");
    assert_eq!(res2["riwayatCek"].as_array().expect("array").len(), 2);

    // Revisi kedua (cek ke-3 dari 3).
    submit_revision(&server, &ticket_id).await;

    let res3 = submit_result(&server, &ticket_id, 27, "Kuota 3x cek habis.").await;
    assert_eq!(res3["status"], "Revisi");
    assert_eq!(res3["jumlahCek"], json!(3));
    assert_ne!(res3["waktuSelesai"], "", "kuota habis = tiket selesai");
    let scores: Vec<i64> = res3["riwayatCek"]
        .as_array()
        .expect("array")
        .iter()
        .map(|c| c["skorSimilarity"].as_i64().expect("angka"))
        .collect();
    assert_eq!(scores, [34, 29, 27]);

    let message = expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "submitRevision",
                json!({
                    "ticketId": ticket_id,
                    "naskah": upload("skripsi_rev3.docx", DOCX_MIME, b"rev3-docx"),
                }),
            )
            .await,
        "REVISION_LIMIT_REACHED",
    )
    .await;
    assert_eq!(
        message,
        "Kuota pengecekan untuk tiket ini (3x cek) sudah habis. Silakan buat pengajuan baru."
    );

    // Semua PDF lama tetap bisa diunduh per putaran.
    let round1 = get_file(&server, TOKEN_STUDENT, &ticket_id, "hasil", Some(1)).await;
    assert!(round1["fileName"].as_str().expect("nama").contains("34%"));
    let round2 = get_file(&server, TOKEN_STUDENT, &ticket_id, "hasil", Some(2)).await;
    assert!(
        round2["fileName"]
            .as_str()
            .expect("nama")
            .contains("Cek2_29%")
    );
}

/// Padanan mockBackend.test.ts: "handles requestFix, Revisi threshold (>25%), cancelTicket, and getFileBlob".
#[tokio::test]
async fn handles_request_fix_revisi_threshold_cancel_and_get_file_blob() {
    let server = TestServer::start().await;
    register_rina(&server).await;

    let ticket_a = id(&submit(&server, TOKEN_STUDENT, "Tiket bukti buram").await);
    let ticket_b = id(&submit(&server, TOKEN_STUDENT, "Tiket parafrase").await);

    let req_fix = ok(server
        .call(
            TOKEN_STAFF,
            "requestFix",
            json!({
                "ticketId": ticket_a,
                "targetPerbaikan": "Bukti_Bayar",
                "alasan": "Surat lampiran buram / terpotong / tidak terbaca",
                "catatanTambahan": "Mohon foto ulang",
            }),
        )
        .await)
    .await;
    assert_eq!(req_fix["ticket"]["status"], "Perlu Perbaikan");
    assert_eq!(req_fix["ticket"]["targetPerbaikan"], "Bukti_Bayar");
    assert!(
        req_fix["ticket"]["catatanStaff"]
            .as_str()
            .expect("catatan")
            .contains("Mohon foto ulang")
    );

    claim(&server, &ticket_b).await;
    let revisi = submit_result(&server, &ticket_b, 31, "Perlu parafrase Bab 3").await;
    assert_eq!(revisi["status"], "Revisi");

    let cancelled = ok(server
        .call(
            TOKEN_STAFF,
            "cancelTicket",
            json!({ "ticketId": ticket_a, "alasan": "Pembatalan atas permintaan mahasiswa" }),
        )
        .await)
    .await;
    assert_eq!(cancelled["ticket"]["status"], "Ditolak");

    let proof_blob = get_file(&server, TOKEN_STAFF, &ticket_b, "bukti", None).await;
    assert_eq!(proof_blob["base64"], encode_base64(b"dummy-png"));
    assert_eq!(proof_blob["mimeType"], "image/png");

    let hasil_blob = get_file(&server, TOKEN_STAFF, &ticket_b, "hasil", None).await;
    assert!(
        hasil_blob["fileName"]
            .as_str()
            .expect("nama")
            .contains("31%")
    );
}

/// Padanan mockBackend.test.ts: "paginates and filters closed staff history via getHistory".
#[tokio::test]
async fn paginates_and_filters_closed_staff_history() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    register_dimas(&server).await;

    // Dua tiket Lulus, ditambah tiket yang belum selesai (tidak boleh muncul di riwayat).
    let rina_pass = submit(&server, TOKEN_STUDENT, "Tiket Rina lulus").await;
    submit_result(&server, &id(&rina_pass), 10, "").await;
    let dimas_pass = submit(&server, TOKEN_STUDENT_2, "Tiket Dimas lulus").await;
    submit_result(&server, &id(&dimas_pass), 12, "").await;
    let still_revisi = submit(&server, TOKEN_STUDENT, "Masih bisa revisi").await;
    submit_result(&server, &id(&still_revisi), 40, "").await;
    submit(&server, TOKEN_STUDENT, "Masih menunggu").await;

    let query = |page: i64, page_size: i64, status: &str, prodi: &str, search: &str| json!({ "page": page, "pageSize": page_size, "status": status, "prodi": prodi, "search": search });

    let page1 = history(&server, query(1, 1, "ALL", "ALL", "")).await;
    assert_eq!(page1["totalItems"], json!(2));
    assert_eq!(page1["totalPages"], json!(2));
    assert_eq!(page1["page"], json!(1));
    assert_eq!(page1["pageSize"], json!(1));
    assert_eq!(page1["items"].as_array().expect("array").len(), 1);

    let page2 = history(&server, query(2, 1, "ALL", "ALL", "")).await;
    assert_eq!(page2["page"], json!(2));
    assert_eq!(page2["items"].as_array().expect("array").len(), 1);
    assert_ne!(page2["items"][0]["idTiket"], page1["items"][0]["idTiket"]);

    let filtered = history(&server, query(99, 20, "Lulus", "Manajemen", "Dimas")).await;
    assert_eq!(filtered["totalItems"], json!(1));
    assert_eq!(filtered["page"], json!(1), "halaman dijepit ke totalPages");
    assert_eq!(filtered["items"][0]["nim"], "2003010099");

    expect_code(
        server
            .call(TOKEN_STUDENT, "getHistory", query(1, 20, "ALL", "ALL", ""))
            .await,
        "FORBIDDEN",
    )
    .await;
}

/// Padanan mockBackend.test.ts: "filters closed history by completion date range".
#[tokio::test]
async fn filters_closed_history_by_completion_date_range() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    register_dimas(&server).await;

    let rina_pass = submit(&server, TOKEN_STUDENT, "Selesai skarang").await;
    submit_result(&server, &id(&rina_pass), 10, "").await;
    let dimas_pass = submit(&server, TOKEN_STUDENT_2, "Selesai juga").await;
    submit_result(&server, &id(&dimas_pass), 12, "").await;
    // Belum selesai: tidak boleh muncul pada periode apa pun.
    submit(&server, TOKEN_STUDENT, "Masih menunggu").await;

    // Tanggal selesai dihitung tes sendiri dari data yang dikembalikan, supaya tes tidak
    // bergantung pada jam Jakarta saat dijalankan.
    let all = history(&server, json!({})).await;
    assert_eq!(all["totalItems"], json!(2));
    let today = jakarta_ymd(
        all["items"][0]["waktuSelesai"]
            .as_str()
            .expect("waktuSelesai"),
    );
    let today = NaiveDate::parse_from_str(&today, "%Y-%m-%d").expect("yyyy-MM-dd");
    let yesterday = today.pred_opt().expect("bukan tanggal terkecil");
    let tomorrow = today.succ_opt().expect("bukan tanggal terbesar");
    let range = |dari: &str, sampai: &str| json!({ "tanggalDari": dari, "tanggalSampai": sampai });

    // Kedua batas inklusif.
    assert_eq!(
        history(&server, range(&today.to_string(), &today.to_string())).await["totalItems"],
        json!(2),
        "tanggal selesai sendiri"
    );
    assert_eq!(
        history(
            &server,
            range(&yesterday.to_string(), &yesterday.to_string())
        )
        .await["totalItems"],
        json!(0),
        "sehari sebelum tanggal selesai"
    );
    assert_eq!(
        history(&server, range(&tomorrow.to_string(), &tomorrow.to_string())).await["totalItems"],
        json!(0),
        "sehari sesudah tanggal selesai"
    );

    // Satu batas saja: terbuka di sisi lainnya.
    assert_eq!(
        history(&server, range(&today.to_string(), "")).await["totalItems"],
        json!(2),
        "sehari ini ke atas"
    );
    assert_eq!(
        history(&server, range("", &today.to_string())).await["totalItems"],
        json!(2),
        "sampai hari ini"
    );
    assert_eq!(
        history(&server, range(&tomorrow.to_string(), "")).await["totalItems"],
        json!(0)
    );
    assert_eq!(
        history(&server, range("", &yesterday.to_string())).await["totalItems"],
        json!(0)
    );

    // Digabung dengan filter lain.
    let manajemen_today = history(
        &server,
        json!({ "tanggalDari": today.to_string(), "prodi": "Manajemen" }),
    )
    .await;
    assert_eq!(manajemen_today["totalItems"], json!(1));
    assert_eq!(manajemen_today["items"][0]["nim"], "2003010099");

    // Format salah dan rentang terbalik ditolak.
    let message = expect_code(
        server
            .call(TOKEN_STAFF, "getHistory", range("2026-13-01", ""))
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(
        message,
        "Format `tanggalDari` tidak valid (gunakan YYYY-MM-DD)."
    );
    let message = expect_code(
        server
            .call(TOKEN_STAFF, "getHistory", range("", "05-12-2026"))
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(
        message,
        "Format `tanggalSampai` tidak valid (gunakan YYYY-MM-DD)."
    );
    let message = expect_code(
        server
            .call(
                TOKEN_STAFF,
                "getHistory",
                range(&tomorrow.to_string(), &today.to_string()),
            )
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "Tanggal awal tidak boleh melebihi tanggal akhir.");

    expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "getHistory",
                range(&today.to_string(), &today.to_string()),
            )
            .await,
        "FORBIDDEN",
    )
    .await;
}

/// `yyyy-MM-dd` tanggal Jakarta dari sebuah waktu ISO, dihitung sendiri oleh tes (bukan lewat
/// kode produksi).
fn jakarta_ymd(iso: &str) -> String {
    DateTime::parse_from_rfc3339(iso)
        .expect("waktu ISO valid")
        .with_timezone(&Jakarta)
        .format("%Y-%m-%d")
        .to_string()
}

// ===================== Aturan server: kontrak HTTP dengan client.ts =====================

/// `client.ts` hanya membaca `error.code` bila status 2xx; 401/403 akan menjadi `HTTP_ERROR`
/// dan modal "sesi kedaluwarsa" tidak pernah muncul.
#[tokio::test]
async fn app_errors_are_http_200_with_code_and_message() {
    let server = TestServer::start().await;

    let message = expect_code(
        server.call(TOKEN_STAFF, "aksiAsal", json!({})).await,
        "UNKNOWN_ACTION",
    )
    .await;
    assert_eq!(message, "Aksi tidak dikenali: aksiAsal");

    // Nama aksi yang panjang tidak diulang seluruhnya: itu teks dari klien.
    let message = expect_code(
        server.call(TOKEN_STAFF, &"x".repeat(500), json!({})).await,
        "UNKNOWN_ACTION",
    )
    .await;
    assert_eq!(message, format!("Aksi tidak dikenali: {}…", "x".repeat(64)));

    let message = expect_code(
        server.call(TOKEN_UNKNOWN, "getBootstrap", json!({})).await,
        "TOKEN_EXPIRED",
    )
    .await;
    assert_eq!(message, auth::TOKEN_INVALID);

    // Token diverifikasi sebelum aksi dikenali (urutan yang sama dengan doPost).
    expect_code(
        server.call(TOKEN_UNKNOWN, "aksiAsal", json!({})).await,
        "TOKEN_EXPIRED",
    )
    .await;

    let message = expect_code(
        raw_post(
            &server,
            r#"{"action":"getBootstrap","payload":{}}"#.to_string(),
        )
        .await,
        "UNAUTHORIZED",
    )
    .await;
    assert_eq!(message, "Token autentikasi Google tidak ditemukan.");

    let message = expect_code(raw_post(&server, String::new()).await, "BAD_REQUEST").await;
    assert_eq!(message, "Payload kosong.");

    // `body.action` pada JSON tanpa field action adalah `undefined` → BAD_REQUEST, apa pun
    // bentuk body-nya (objek kosong, array, string), seperti di doPost.
    for body in [
        format!(r#"{{"idToken":"{TOKEN_STAFF}"}}"#),
        "{}".to_string(),
        "[]".to_string(),
        r#""abc""#.to_string(),
    ] {
        let message = expect_code(raw_post(&server, body.clone()).await, "BAD_REQUEST").await;
        assert_eq!(message, "Parameter action wajib diisi.", "body: {body}");
    }

    // `null` tidak punya field yang bisa dibaca.
    let (code, message) = rejected(raw_post(&server, "null".to_string()).await).await;
    assert_eq!(code, "INTERNAL_ERROR");
    assert_eq!(message, INTERNAL_ERROR_MESSAGE);

    let (code, message) = rejected(raw_post(&server, "{bukan json".to_string()).await).await;
    assert_eq!(code, "INTERNAL_ERROR");
    assert_eq!(
        message, INTERNAL_ERROR_MESSAGE,
        "detail internal tidak bocor"
    );
}

/// Frontend di Cloudflare Pages memanggil API di origin lain.
#[tokio::test]
async fn cors_allows_only_configured_origins() {
    let server = TestServer::start().await;
    let client = TestServer::client();
    let url = format!("{}{API_PATH}", server.url);
    let body = r#"{"action":"getBootstrap","payload":{}}"#;

    // Respons error pun harus terbaca oleh browser di origin frontend.
    let allowed = client
        .post(&url)
        .header(ORIGIN, ALLOWED_ORIGIN)
        .header(CONTENT_TYPE, "text/plain;charset=utf-8")
        .body(body)
        .send()
        .await
        .expect("terkirim");
    assert_eq!(
        allowed
            .headers()
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok()),
        Some(ALLOWED_ORIGIN)
    );
    expect_code(allowed, "UNAUTHORIZED").await;

    let foreign = client
        .post(&url)
        .header(ORIGIN, FOREIGN_ORIGIN)
        .header(CONTENT_TYPE, "text/plain;charset=utf-8")
        .body(body)
        .send()
        .await
        .expect("terkirim");
    assert!(
        foreign
            .headers()
            .get("access-control-allow-origin")
            .is_none()
    );

    // Preflight (dipakai bila frontend nanti mengirim Content-Type application/json).
    let preflight = client
        .request(Method::OPTIONS, &url)
        .header(ORIGIN, ALLOWED_ORIGIN)
        .header("access-control-request-method", "POST")
        .header("access-control-request-headers", "content-type")
        .send()
        .await
        .expect("terkirim");
    let headers = preflight.headers().clone();
    assert_eq!(
        headers
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok()),
        Some(ALLOWED_ORIGIN)
    );
    let allows = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_lowercase()
    };
    assert!(allows("access-control-allow-methods").contains("post"));
    assert!(allows("access-control-allow-headers").contains("content-type"));
}

/// `DefaultBodyLimit` bawaan axum 2 MiB akan menolak PDF hasil (10 MiB → ±13 MiB base64).
#[tokio::test]
async fn body_over_limit_is_rejected() {
    let server = TestServer::start().await;
    let oversized = vec![b' '; MAX_BODY_BYTES + 1];
    let outcome = TestServer::client()
        .post(format!("{}{API_PATH}", server.url))
        .header(CONTENT_TYPE, "text/plain;charset=utf-8")
        .body(oversized)
        .send()
        .await;
    // Server boleh menutup koneksi saat klien masih mengirim; kalau dijawab, harus 413.
    if let Ok(response) = outcome {
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }
}

/// Unggahan sah terbesar (PDF hasil 10 MiB → ±13,3 MiB base64) masih masuk batas body, dan
/// unggahan yang sedikit melebihi batas ukurannya masih mendapat pesan aplikasi yang
/// menerangkan batas sebenarnya, bukan HTTP 413.
#[tokio::test]
async fn largest_legit_upload_fits_the_body_limit() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let mib = 1024 * 1024;

    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Unggahan terbesar").await);
    let data = ok(server
        .call(
            TOKEN_STAFF,
            "submitResult",
            json!({
                "ticketId": ticket_id,
                "skorSimilarity": 10,
                "catatanStaff": "",
                "fileHasil": upload("hasil.pdf", "application/pdf", &vec![0_u8; 10 * mib]),
            }),
        )
        .await)
    .await;
    assert_eq!(data["ticket"]["status"], "Lulus");
    assert!(
        !data["ticket"]["fileHasilId"]
            .as_str()
            .unwrap_or_default()
            .is_empty()
    );

    // 18 MiB − 4 KiB: base64-nya nyaris tepat di batas body (24 MiB), jadi permintaan masih
    // dibaca dan ditolak oleh validasi ukuran.
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Unggahan kelewat besar").await);
    let message = expect_code(
        server
            .call(
                TOKEN_STAFF,
                "submitResult",
                json!({
                    "ticketId": ticket_id,
                    "skorSimilarity": 10,
                    "catatanStaff": "",
                    "fileHasil": upload("hasil.pdf", "application/pdf", &vec![0_u8; 18 * mib - 4096]),
                }),
            )
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(
        message,
        "PDF Hasil Turnitin melebihi batas ukuran maksimal (10 MB)."
    );
}

/// Naskah terbesar yang diizinkan (10 MiB → ±13,3 MiB base64) masih masuk batas body, seperti
/// PDF hasil: unggahan mahasiswa yang sah tidak ditolak dengan HTTP 413.
#[tokio::test]
async fn largest_legit_naskah_fits_the_body_limit() {
    let server = TestServer::start().await;
    register_rina(&server).await;

    let data = ok(server
        .call(
            TOKEN_STUDENT,
            "submitTicket",
            json!({
                "jenisDokumen": "Proposal Skripsi",
                "judulSingkat": "Naskah terbesar",
                "naskah": upload("naskah.docx", DOCX_MIME, &vec![0_u8; 10 * 1024 * 1024]),
                "buktiBayar": bukti(),
            }),
        )
        .await)
    .await;
    assert_eq!(data["ticket"]["status"], "Menunggu");
}

/// Pengajuan baru terbesar yang diizinkan — naskah 10 MiB ditambah surat lampiran PDF 5 MiB
/// (±20 MiB sebagai base64) — masih masuk batas body, dan PDF lampiran tersimpan dengan MIME
/// dari ekstensinya.
#[tokio::test]
async fn largest_legit_pengajuan_fits_the_body_limit() {
    let server = TestServer::start().await;
    register_rina(&server).await;

    let pdf = vec![0_u8; 5 * 1024 * 1024];
    let data = ok(server
        .call(
            TOKEN_STUDENT,
            "submitTicket",
            json!({
                "jenisDokumen": "Proposal Skripsi",
                "judulSingkat": "Pengajuan terbesar",
                "naskah": upload("naskah.docx", DOCX_MIME, &vec![0_u8; 10 * 1024 * 1024]),
                "buktiBayar": upload("lampiran.pdf", "application/pdf", &pdf),
            }),
        )
        .await)
    .await;
    assert_eq!(data["ticket"]["status"], "Menunggu");

    let ticket_id = id(&data["ticket"]);
    let lampiran = get_file(&server, TOKEN_STUDENT, &ticket_id, "bukti", None).await;
    assert_eq!(lampiran["mimeType"], "application/pdf");
    assert_eq!(lampiran["base64"], encode_base64(&pdf));
    let file_name = lampiran["fileName"].as_str().expect("fileName ada");
    assert!(
        file_name.starts_with("BUKTI_") && file_name.ends_with(".pdf"),
        "{file_name}"
    );
}

/// Body dengan terlalu banyak nilai JSON ditolak sebelum token diperiksa. Tanpa batas ini,
/// body berisi jutaan angka kecil menjadi pohon JSON ±32 kali lebih besar dari body-nya.
#[tokio::test]
async fn body_with_too_many_json_values_is_rejected() {
    let server = TestServer::start().await;
    // Empat nilai pembungkus: objek luar, `action`, `idToken`, dan array `payload` itu sendiri.
    let body = |members: usize| {
        format!(
            r#"{{"action":"getBootstrap","idToken":"{TOKEN_STAFF}","payload":[{}]}}"#,
            vec!["0"; members].join(",")
        )
    };

    // Tepat di batas: dibaca dan dilayani seperti biasa.
    let data = ok(raw_post(&server, body(MAX_JSON_VALUES - 4)).await).await;
    assert_eq!(data["role"], "staff");

    let message = expect_code(
        raw_post(&server, body(MAX_JSON_VALUES - 3)).await,
        "BAD_REQUEST",
    )
    .await;
    assert_eq!(message, "Permintaan terlalu rumit untuk dibaca.");

    // Body diperiksa lebih dulu, sebelum token: tanpa login pun hasilnya sama.
    let anonymous = format!(
        r#"{{"action":"getBootstrap","payload":[{}]}}"#,
        vec!["0"; MAX_JSON_VALUES].join(",")
    );
    let message = expect_code(raw_post(&server, anonymous).await, "BAD_REQUEST").await;
    assert_eq!(message, "Permintaan terlalu rumit untuk dibaca.");
}

/// `GET /api` = `doGet`: pemeriksaan hidup untuk load balancer/monitoring.
#[tokio::test]
async fn health_endpoint_reports_service() {
    let server = TestServer::start().await;
    let response = TestServer::client()
        .get(format!("{}{API_PATH}", server.url))
        .send()
        .await
        .expect("terkirim");
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.expect("JSON");
    assert_eq!(body["ok"], json!(true));
    assert_eq!(body["service"], "Portal Layanan Cek Turnitin LPPM API");
    assert!(body["timestamp"].as_str().is_some_and(|t| t.ends_with('Z')));
}

/// Body juga diterima dengan `Content-Type: application/json`.
#[tokio::test]
async fn application_json_content_type_is_accepted_too() {
    let server = TestServer::start().await;
    let response = TestServer::client()
        .post(format!("{}{API_PATH}", server.url))
        .header(CONTENT_TYPE, "application/json")
        .body(r#"{"action":"getBootstrap","idToken":"fake-token:staff","payload":{}}"#)
        .send()
        .await
        .expect("terkirim");
    assert_eq!(ok(response).await["role"], "staff");
}

// ===================== Aturan server =====================

#[tokio::test]
async fn ticket_ids_use_jakarta_date_and_increase() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let first = submit(&server, TOKEN_STUDENT, "Pertama").await;
    let second = submit(&server, TOKEN_STUDENT, "Kedua").await;
    let prefix = today_prefix();
    assert_eq!(id(&first), format!("{prefix}001"));
    assert_eq!(id(&second), format!("{prefix}002"));
}

#[tokio::test]
async fn new_ticket_has_the_documented_shape() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket = submit(&server, TOKEN_STUDENT, "Analisis data").await;
    let prefix = today_prefix();

    assert_eq!(ticket["email"], STUDENT_EMAIL);
    assert_eq!(ticket["nim"], "2104010012");
    assert_eq!(ticket["nama"], "Rina Mahasiswi");
    assert_eq!(ticket["prodi"], "Teknologi Informasi");
    assert_eq!(ticket["jenisDokumen"], "Proposal Skripsi");
    assert_eq!(ticket["judulSingkat"], "Analisis data");
    assert_eq!(ticket["status"], "Menunggu");
    assert_eq!(ticket["targetPerbaikan"], "");
    assert_eq!(ticket["jumlahPerbaikan"], json!(0));
    assert_eq!(ticket["jumlahCek"], json!(0));
    assert_eq!(ticket["riwayatCek"], json!([]));
    assert_eq!(ticket["skorSimilarity"], Value::Null, "belum dicek = null");
    assert_eq!(ticket["fileHasilId"], "");
    assert_eq!(ticket["catatanStaff"], "");
    assert_eq!(ticket["diprosesOleh"], "");
    assert_eq!(ticket["waktuSelesai"], "");
    assert_eq!(ticket["noWhatsapp"], "081234567890");
    assert!(
        ticket["fileNaskahId"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    assert!(
        ticket["fileBuktiBayarId"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );

    // Tanggal harus bisa dibaca `new Date(...)`; formatnya sama dengan toISOString().
    for key in ["timestamp", "waktuUpdate"] {
        let value = ticket[key].as_str().expect("tanggal");
        assert!(
            value.len() == 24
                && value.ends_with('Z')
                && value.as_bytes()[10] == b'T'
                && value.as_bytes()[19] == b'.'
                && chrono::DateTime::parse_from_rfc3339(value).is_ok(),
            "{key} bukan ISO-8601 UTC milidetik: {value}"
        );
    }
    assert_eq!(id(&ticket), format!("{prefix}001"));
}

#[tokio::test]
async fn files_are_stored_on_disk_with_drive_names_and_round_trip() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Analisis data").await);
    let month = Utc::now()
        .with_timezone(&Jakarta)
        .format("%Y-%m")
        .to_string();
    let files = server.data_dir().join("files");

    let naskah_name = format!("{ticket_id}_2104010012_RinaMahasiswi_ProposalSkripsi.docx");
    let bukti_name = format!("BUKTI_{ticket_id}_2104010012_RinaMahasiswi.png");
    let naskah_path = files
        .join("01_Naskah_Masuk")
        .join(&month)
        .join(&naskah_name);
    let bukti_path = files
        .join("03_Bukti_Pembayaran")
        .join(&month)
        .join(&bukti_name);
    assert_eq!(
        std::fs::read(&naskah_path).expect("naskah di disk"),
        b"dummy-docx"
    );
    assert_eq!(
        std::fs::read(&bukti_path).expect("bukti di disk"),
        b"dummy-png"
    );

    let naskah_blob = get_file(&server, TOKEN_STAFF, &ticket_id, "naskah", None).await;
    assert_eq!(naskah_blob["fileName"], naskah_name);
    assert_eq!(naskah_blob["base64"], encode_base64(b"dummy-docx"));
    assert_eq!(naskah_blob["mimeType"], DOCX_MIME);

    let bukti_blob = get_file(&server, TOKEN_STAFF, &ticket_id, "bukti", None).await;
    assert_eq!(bukti_blob["fileName"], bukti_name);

    submit_result(&server, &ticket_id, 10, "").await;
    let hasil_name = format!("HASIL_{ticket_id}_2104010012_RinaMahasiswi_Cek1_10%.pdf");
    let hasil_path = files
        .join("02_Hasil_Turnitin")
        .join(&month)
        .join(&hasil_name);
    assert_eq!(
        std::fs::read(&hasil_path).expect("hasil di disk"),
        b"dummy-pdf"
    );
    let hasil_blob = get_file(&server, TOKEN_STUDENT, &ticket_id, "hasil", None).await;
    assert_eq!(hasil_blob["mimeType"], "application/pdf");
    assert_eq!(hasil_blob["fileName"], hasil_name);
}

/// MIME type yang dikirim klien diabaikan: yang dicatat dan dikirim balik ditetapkan dari
/// ekstensi yang sudah divalidasi. Kalau tidak, `mimeType` bisa dipalsukan (mis. `text/html`)
/// dan browser akan merender isi unggahan sebagai halaman web.
#[tokio::test]
async fn mime_type_comes_from_the_extension_not_the_client() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket_id = id(&ok(server
        .call(
            TOKEN_STUDENT,
            "submitTicket",
            json!({
                "jenisDokumen": "Proposal Skripsi",
                "judulSingkat": "MIME dari klien dipalsukan",
                "naskah": upload("naskah.docx", "text/html", b"<script>alert(1)</script>"),
                "buktiBayar": upload("struk.jpg", "application/x-httpd-php", b"<?php echo 1;"),
            }),
        )
        .await)
    .await["ticket"]);

    let naskah = get_file(&server, TOKEN_STAFF, &ticket_id, "naskah", None).await;
    assert_eq!(naskah["mimeType"], DOCX_MIME);
    let bukti = get_file(&server, TOKEN_STAFF, &ticket_id, "bukti", None).await;
    assert_eq!(bukti["mimeType"], "image/jpeg");
    // Isinya tetap apa adanya; MIME-nya saja yang tidak dipercaya.
    assert_eq!(bukti["base64"], encode_base64(b"<?php echo 1;"));
}

/// Nama berkas disusun dari NIM, nama mahasiswa, dan jenis dokumen. Di disk, NIM yang memuat
/// `/` maupun ketiganya sepanjang batas maksimal yang diterima (32, 150, dan 100 karakter)
/// tidak boleh membuat pengajuan gagal atau menghasilkan nama yang ditolak sistem berkas.
#[tokio::test]
async fn file_names_stay_valid_for_odd_nim_and_very_long_names() {
    let server = TestServer::start().await;
    let nim = format!("21/04{}", "0".repeat(27));
    let nama = format!("{}abcdefghijklmn", "NamaSangatPanjang".repeat(8));
    let jenis = format!("{}Abcde", "JenisDokumenPanjang".repeat(5));
    assert_eq!(nim.chars().count(), 32);
    assert_eq!(nama.chars().count(), 150);
    assert_eq!(jenis.chars().count(), 100);
    ok(server
        .call(
            TOKEN_STUDENT,
            "saveProfile",
            json!({
                "namaLengkap": nama,
                "nim": nim,
                "prodi": "Teknologi Informasi",
                "noWhatsapp": "081234567890",
            }),
        )
        .await)
    .await;

    let ticket_id = id(&ok(server
        .call(
            TOKEN_STUDENT,
            "submitTicket",
            json!({
                "jenisDokumen": jenis,
                "judulSingkat": "Judul",
                "naskah": naskah(),
                "buktiBayar": bukti(),
            }),
        )
        .await)
    .await["ticket"]);
    claim(&server, &ticket_id).await;
    submit_result(&server, &ticket_id, 12, "").await;

    let mut stored = Vec::new();
    for kind in [
        "01_Naskah_Masuk",
        "02_Hasil_Turnitin",
        "03_Bukti_Pembayaran",
    ] {
        let month_dir = server.data_dir().join("files").join(kind);
        let month = std::fs::read_dir(&month_dir)
            .expect("folder jenis ada")
            .next()
            .expect("folder bulan ada")
            .expect("entri folder");
        for entry in std::fs::read_dir(month.path()).expect("folder bulan bisa dibaca") {
            stored.push(
                entry
                    .expect("entri berkas")
                    .file_name()
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    stored.sort();
    assert_eq!(stored.len(), 3, "naskah, bukti, dan hasil: {stored:?}");
    for name in &stored {
        assert!(
            name.len() <= 255,
            "nama berkas terlalu panjang: {} byte",
            name.len()
        );
        assert!(
            !name.contains('/'),
            "nama berkas memuat pemisah folder: {name}"
        );
        assert!(
            !name.contains(".part"),
            "tidak ada berkas sementara yang tertinggal: {name}"
        );
        assert!(name.contains('~'), "nama panjang ditandai dipotong: {name}");
    }
    // Urutan setelah sort: BUKTI_ < HASIL_ < TRN-.
    let [bukti, hasil, naskah] = [&stored[0], &stored[1], &stored[2]];
    assert!(
        bukti.starts_with("BUKTI_") && bukti.ends_with(".png"),
        "{bukti}"
    );
    assert!(
        hasil.starts_with("HASIL_") && hasil.ends_with("_Cek1_12%.pdf"),
        "{hasil}"
    );
    assert!(
        naskah.starts_with("TRN-") && naskah.ends_with(".docx"),
        "{naskah}"
    );

    // Berkas tetap bisa diunduh dengan nama yang tersimpan.
    let blob = get_file(&server, TOKEN_STUDENT, &ticket_id, "hasil", None).await;
    assert_eq!(blob["fileName"], hasil.as_str());
    let blob = get_file(&server, TOKEN_STUDENT, &ticket_id, "naskah", None).await;
    assert_eq!(blob["fileName"], naskah.as_str());
}

/// NIM biasa dipakai apa adanya di nama berkas, tanpa perubahan.
#[tokio::test]
async fn regular_nim_is_used_verbatim_in_file_names() {
    let server = TestServer::start().await;
    ok(server
        .call(
            TOKEN_STUDENT,
            "saveProfile",
            json!({
                "namaLengkap": "Rina Mahasiswi",
                "nim": "2104010012",
                "prodi": "Teknologi Informasi",
                "noWhatsapp": "081234567890",
            }),
        )
        .await)
    .await;
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Judul").await);
    let naskah = get_file(&server, TOKEN_STUDENT, &ticket_id, "naskah", None).await;
    assert_eq!(
        naskah["fileName"],
        format!("{ticket_id}_2104010012_RinaMahasiswi_ProposalSkripsi.docx")
    );
}

/// Huruf non-Latin pada nama mahasiswa tetap ada di nama berkas; nama tanpa huruf/angka sama
/// sekali menjadi `Unknown`.
#[tokio::test]
async fn non_latin_names_are_kept_in_file_names() {
    let server = TestServer::start().await;
    register(
        &server,
        TOKEN_STUDENT,
        "Şöndra Ünicode",
        "2104010101",
        "Teknologi Informasi",
    )
    .await;
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Judul").await);
    let naskah = get_file(&server, TOKEN_STUDENT, &ticket_id, "naskah", None).await;
    assert_eq!(
        naskah["fileName"],
        format!("{ticket_id}_2104010101_ŞöndraÜnicode_ProposalSkripsi.docx")
    );
    let bukti = get_file(&server, TOKEN_STUDENT, &ticket_id, "bukti", None).await;
    assert_eq!(
        bukti["fileName"],
        format!("BUKTI_{ticket_id}_2104010101_ŞöndraÜnicode.png")
    );
}

#[tokio::test]
async fn submit_fix_for_both_files_uses_fix_suffix_and_replaces_files() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Perbaikan keduanya").await);
    ok(server
        .call(
            TOKEN_STAFF,
            "requestFix",
            json!({
                "ticketId": ticket_id,
                "targetPerbaikan": "Keduanya",
                "alasan": "",
                "catatanTambahan": "Ulangi unggah",
            }),
        )
        .await)
    .await;

    let message = expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "submitFix",
                json!({ "ticketId": ticket_id, "naskah": naskah() }),
            )
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "Surat lampiran pengganti wajib diunggah.");

    let message = expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "submitFix",
                json!({ "ticketId": ticket_id, "buktiBayar": bukti() }),
            )
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "File naskah pengganti wajib diunggah.");

    let fixed = ok(server
        .call(
            TOKEN_STUDENT,
            "submitFix",
            json!({
                "ticketId": ticket_id,
                "naskah": upload("baru.docx", DOCX_MIME, b"naskah-baru"),
                "buktiBayar": upload("baru.jpg", "image/jpeg", b"bukti-baru"),
            }),
        )
        .await)
    .await;
    assert_eq!(fixed["ticket"]["status"], "Menunggu");
    assert_eq!(
        fixed["ticket"]["catatanStaff"], "",
        "catatan permintaan perbaikan dihapus"
    );
    assert_eq!(fixed["ticket"]["diprosesOleh"], "");

    let naskah_blob = get_file(&server, TOKEN_STAFF, &ticket_id, "naskah", None).await;
    assert_eq!(naskah_blob["base64"], encode_base64(b"naskah-baru"));
    assert!(
        naskah_blob["fileName"]
            .as_str()
            .expect("nama")
            .ends_with("_ProposalSkripsi_FIX1.docx"),
        "{}",
        naskah_blob["fileName"]
    );
    let bukti_blob = get_file(&server, TOKEN_STAFF, &ticket_id, "bukti", None).await;
    assert_eq!(bukti_blob["base64"], encode_base64(b"bukti-baru"));
    assert_eq!(bukti_blob["mimeType"], "image/jpeg");
    assert!(
        bukti_blob["fileName"]
            .as_str()
            .expect("nama")
            .ends_with("_RinaMahasiswi_FIX1.jpg"),
        "{}",
        bukti_blob["fileName"]
    );

    // Naskah dan bukti lama sudah tidak dipakai apa pun: dihapus, hanya penggantinya yang ada.
    let names = files_on_disk(&server);
    assert_eq!(names.len(), 2, "{names:?}");
}

/// Ukuran dihitung dari panjang base64,
/// `sizeBytes` dari klien diabaikan.
#[tokio::test]
async fn upload_size_ignores_client_reported_size_bytes() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let tiny_with_big_size = json!({
        "fileName": "struk.jpg",
        "mimeType": "image/jpeg",
        "base64": encode_base64(b"kecil"),
        "sizeBytes": 650 * 1024,
    });
    let data = ok(server
        .call(
            TOKEN_STUDENT,
            "submitTicket",
            json!({
                "jenisDokumen": "Proposal Skripsi",
                "judulSingkat": "SizeBytes diabaikan",
                "naskah": naskah(),
                "buktiBayar": tiny_with_big_size,
            }),
        )
        .await)
    .await;
    assert_eq!(data["ticket"]["status"], "Menunggu");
}

#[tokio::test]
async fn save_profile_rejects_staff_and_invalid_input() {
    let server = TestServer::start().await;
    let valid = json!({
        "namaLengkap": "Budi Santoso",
        "nim": "22010011",
        "prodi": "Teknologi Informasi",
        "noWhatsapp": "081234567890",
    });

    let message = expect_code(
        server.call(TOKEN_STAFF, "saveProfile", valid.clone()).await,
        "FORBIDDEN",
    )
    .await;
    assert_eq!(
        message,
        "Akun Admin LPPM tidak menggunakan profil mahasiswa."
    );

    for (field, value) in [
        ("namaLengkap", json!("")),
        ("nim", json!("  ")),
        ("prodi", json!("")),
        ("noWhatsapp", json!("")),
    ] {
        let mut payload = valid.clone();
        payload[field] = value;
        let message = expect_code(
            server.call(TOKEN_ONBOARDING, "saveProfile", payload).await,
            "VALIDATION_ERROR",
        )
        .await;
        assert_eq!(
            message,
            "Nama Lengkap, NIM, Program Studi, dan No. WhatsApp wajib diisi."
        );
    }

    let mut bad_wa = valid.clone();
    bad_wa["noWhatsapp"] = json!("12345");
    let message = expect_code(
        server.call(TOKEN_ONBOARDING, "saveProfile", bad_wa).await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(
        message,
        "Format No. WhatsApp tidak valid. Gunakan nomor aktif Indonesia (contoh: 081234567890)."
    );

    let boot = ok(server.call(TOKEN_ONBOARDING, "saveProfile", valid).await).await;
    assert_eq!(boot["role"], "student");
}

#[tokio::test]
async fn submit_ticket_requires_profile_and_valid_fields() {
    let server = TestServer::start().await;
    let base = json!({
        "jenisDokumen": "Proposal Skripsi",
        "judulSingkat": "Judul",
        "naskah": naskah(),
        "buktiBayar": bukti(),
    });

    // Profil dicari per email: belum pernah mengisi profil → onboarding.
    for token in [TOKEN_ONBOARDING, TOKEN_STUDENT] {
        let message = expect_code(
            server.call(token, "submitTicket", base.clone()).await,
            "PROFILE_REQUIRED",
        )
        .await;
        assert_eq!(
            message,
            "Silakan lengkapi profil mahasiswa terlebih dahulu."
        );
    }
    register_rina(&server).await;

    let mut missing_title = base.clone();
    missing_title["judulSingkat"] = json!("");
    let message = expect_code(
        server
            .call(TOKEN_STUDENT, "submitTicket", missing_title)
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "Jenis dokumen dan judul singkat wajib diisi.");

    let mut missing_naskah = base.clone();
    missing_naskah["naskah"] = Value::Null;
    let message = expect_code(
        server
            .call(TOKEN_STUDENT, "submitTicket", missing_naskah)
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "File naskah wajib diunggah.");

    let mut missing_bukti = base.clone();
    missing_bukti["buktiBayar"] =
        json!({ "fileName": "struk.png", "mimeType": "image/png", "base64": "" });
    let message = expect_code(
        server
            .call(TOKEN_STUDENT, "submitTicket", missing_bukti)
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "Surat lampiran wajib diunggah.");

    let mut oversize_naskah = base;
    oversize_naskah["naskah"] = upload(
        "naskah.docx",
        DOCX_MIME,
        &vec![0_u8; 10 * 1024 * 1024 + 2 * 1024],
    );
    let message = expect_code(
        server
            .call(TOKEN_STUDENT, "submitTicket", oversize_naskah)
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(
        message,
        "File Naskah melebihi batas ukuran maksimal (10 MB)."
    );
}

/// Teks bebas dibatasi panjangnya dan tidak boleh memuat karakter kontrol, supaya nilai yang
/// mustahil dari formulir tidak tersimpan lalu muncul di email dan di respons `getBootstrap`.
/// Mode Demo frontend tidak memeriksa batas ini; ini aturan server.
#[tokio::test]
async fn text_fields_are_limited_in_length_and_reject_control_characters() {
    let server = TestServer::start().await;
    let profile = json!({
        "namaLengkap": "Rina Mahasiswi",
        "nim": "2104010012",
        "prodi": "Teknologi Informasi",
        "noWhatsapp": "081234567890",
    });

    for (field, value, expected) in [
        (
            "namaLengkap",
            json!("a".repeat(151)),
            "Nama Lengkap terlalu panjang (maksimal 150 karakter).",
        ),
        (
            "nim",
            json!("2".repeat(33)),
            "NIM terlalu panjang (maksimal 32 karakter).",
        ),
        (
            "prodi",
            json!("p".repeat(101)),
            "Program Studi terlalu panjang (maksimal 100 karakter).",
        ),
        (
            "namaLengkap",
            json!("Rina\u{7f}"),
            "Nama Lengkap mengandung karakter kontrol yang tidak diizinkan.",
        ),
    ] {
        let mut payload = profile.clone();
        payload[field] = value;
        let message = expect_code(
            server.call(TOKEN_ONBOARDING, "saveProfile", payload).await,
            "VALIDATION_ERROR",
        )
        .await;
        assert_eq!(message, expected, "{field}");
    }

    // Tepat di batas diterima.
    let mut maximal = profile.clone();
    maximal["namaLengkap"] = json!("n".repeat(150));
    let boot = ok(server.call(TOKEN_ONBOARDING, "saveProfile", maximal).await).await;
    assert_eq!(boot["profile"]["namaLengkap"], "n".repeat(150));

    register_rina(&server).await;
    let ticket = json!({
        "jenisDokumen": "Proposal Skripsi",
        "judulSingkat": "Judul",
        "naskah": naskah(),
        "buktiBayar": bukti(),
    });
    for (field, value, expected) in [
        (
            "judulSingkat",
            json!("j".repeat(201)),
            "Judul singkat terlalu panjang (maksimal 200 karakter).",
        ),
        (
            "jenisDokumen",
            json!("j".repeat(101)),
            "Jenis dokumen terlalu panjang (maksimal 100 karakter).",
        ),
    ] {
        let mut payload = ticket.clone();
        payload[field] = value;
        let message = expect_code(
            server.call(TOKEN_STUDENT, "submitTicket", payload).await,
            "VALIDATION_ERROR",
        )
        .await;
        assert_eq!(message, expected, "{field}");
    }

    // Catatan staf: tiga tiket, satu untuk setiap aksi.
    let ids = [
        id(&submit(&server, TOKEN_STUDENT, "Judul satu").await),
        id(&submit(&server, TOKEN_STUDENT, "Judul dua").await),
        id(&submit(&server, TOKEN_STUDENT, "Judul tiga").await),
    ];

    let message = expect_code(
        server
            .call(
                TOKEN_STAFF,
                "requestFix",
                json!({
                    "ticketId": ids[0],
                    "targetPerbaikan": "Naskah",
                    "alasan": "a".repeat(2001),
                }),
            )
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(
        message,
        "Alasan perbaikan terlalu panjang (maksimal 2000 karakter)."
    );
    // Tepat di batas diterima, dan catatan boleh beberapa baris.
    let note = format!("{}\nbaris kedua", "a".repeat(1988));
    assert_eq!(note.chars().count(), 2000);
    let fixed = ok(server
        .call(
            TOKEN_STAFF,
            "requestFix",
            json!({ "ticketId": ids[0], "targetPerbaikan": "Naskah", "alasan": note }),
        )
        .await)
    .await;
    assert_eq!(fixed["ticket"]["catatanStaff"], note);

    let result = |catatan: &str| json!({ "ticketId": ids[1], "skorSimilarity": 10, "catatanStaff": catatan, "fileHasil": hasil("hasil.pdf") });
    let message = expect_code(
        server
            .call(TOKEN_STAFF, "submitResult", result(&"c".repeat(2001)))
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(
        message,
        "Catatan admin terlalu panjang (maksimal 2000 karakter)."
    );
    let done = ok(server
        .call(TOKEN_STAFF, "submitResult", result(&"c".repeat(2000)))
        .await)
    .await;
    assert_eq!(done["ticket"]["catatanStaff"], "c".repeat(2000));

    for (alasan, expected) in [
        (
            "b".repeat(2001),
            "Alasan pembatalan terlalu panjang (maksimal 2000 karakter).",
        ),
        (
            "ba\u{b}c".to_string(),
            "Alasan pembatalan mengandung karakter kontrol yang tidak diizinkan.",
        ),
    ] {
        let message = expect_code(
            server
                .call(
                    TOKEN_STAFF,
                    "cancelTicket",
                    json!({ "ticketId": ids[2], "alasan": alasan }),
                )
                .await,
            "VALIDATION_ERROR",
        )
        .await;
        assert_eq!(message, expected);
    }
    let cancelled = ok(server
        .call(
            TOKEN_STAFF,
            "cancelTicket",
            json!({ "ticketId": ids[2], "alasan": "b".repeat(2000) }),
        )
        .await)
    .await;
    assert_eq!(cancelled["ticket"]["status"], "Ditolak");
}

#[tokio::test]
async fn domain_restriction_applies_to_every_action() {
    let server = TestServer::start().await;
    settings::set(
        &server.state.db,
        SettingKey::DomainDiizinkan,
        "UNTARA.ac.id, student.untara.ac.id",
    )
    .await
    .expect("mengatur domain");

    let message = expect_code(
        server.call(TOKEN_STAFF, "getBootstrap", json!({})).await,
        "DOMAIN_RESTRICTED",
    )
    .await;
    assert_eq!(
        message,
        "Akses dibatasi hanya untuk akun Google domain: untara.ac.id, student.untara.ac.id"
    );
    expect_code(
        server.call(TOKEN_STAFF, "getHistory", json!({})).await,
        "DOMAIN_RESTRICTED",
    )
    .await;
    expect_code(
        server.call(TOKEN_STUDENT, "submitTicket", json!({})).await,
        "DOMAIN_RESTRICTED",
    )
    .await;

    // Pengaturan dibaca per permintaan; tidak perlu restart.
    settings::set(
        &server.state.db,
        SettingKey::DomainDiizinkan,
        "kampus.ac.id",
    )
    .await
    .expect("mengatur domain");
    assert_eq!(
        ok(server.call(TOKEN_STAFF, "getBootstrap", json!({})).await).await["role"],
        "staff"
    );

    // Hanya pemisah = tidak ada pembatasan.
    settings::set(&server.state.db, SettingKey::DomainDiizinkan, " , ")
        .await
        .expect("mengatur domain");
    assert_eq!(
        ok(server.call(TOKEN_STAFF, "getBootstrap", json!({})).await).await["role"],
        "staff"
    );
}

#[tokio::test]
async fn submit_revision_guards_ticket_id_owner_and_status() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Revisi").await);

    let message = expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "submitRevision",
                json!({ "naskah": naskah() }),
            )
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "ID Tiket wajib disertakan.");

    let message = expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "submitRevision",
                json!({ "ticketId": "TRN-19990101-001", "naskah": naskah() }),
            )
            .await,
        "NOT_FOUND",
    )
    .await;
    assert_eq!(message, "Tiket tidak ditemukan.");

    let message = expect_code(
        server
            .call(
                TOKEN_STUDENT_2,
                "submitRevision",
                json!({ "ticketId": ticket_id, "naskah": naskah() }),
            )
            .await,
        "FORBIDDEN",
    )
    .await;
    assert_eq!(message, "Anda tidak memiliki akses ke tiket ini.");

    let message = expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "submitRevision",
                json!({ "ticketId": ticket_id, "naskah": naskah() }),
            )
            .await,
        "INVALID_STATE",
    )
    .await;
    assert_eq!(
        message,
        "Pengiriman revisi hanya dapat dilakukan saat status tiket Revisi."
    );

    submit_result(&server, &ticket_id, 30, "").await;
    let message = expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "submitRevision",
                json!({ "ticketId": ticket_id, "naskah": upload("a.docx", DOCX_MIME, b"") }),
            )
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "File naskah revisi wajib diunggah.");

    // Skor dan PDF hasil sebelumnya direset saat tiket kembali ke antrean.
    let revised = submit_revision(&server, &ticket_id).await;
    assert_eq!(revised["status"], "Menunggu");
    assert_eq!(revised["skorSimilarity"], Value::Null);
    assert_eq!(revised["fileHasilId"], "");
    assert_eq!(revised["jumlahCek"], json!(1), "riwayat cek tetap");
}

#[tokio::test]
async fn claim_ticket_requires_staff_and_an_active_ticket() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Diklaim").await);

    let message = expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "claimTicket",
                json!({ "ticketId": ticket_id }),
            )
            .await,
        "FORBIDDEN",
    )
    .await;
    assert_eq!(message, "Aksi ini khusus untuk Admin LPPM.");

    let claimed = ok(server
        .call(TOKEN_STAFF, "claimTicket", json!({ "ticketId": ticket_id }))
        .await)
    .await;
    assert_eq!(claimed["ticket"]["status"], "Diproses");
    assert_eq!(claimed["ticket"]["diprosesOleh"], STAFF_NAME);
    assert_eq!(claimed["file"]["base64"], encode_base64(b"dummy-docx"));
    assert_eq!(claimed["file"]["mimeType"], DOCX_MIME);
    assert!(
        claimed["file"]["fileName"]
            .as_str()
            .expect("nama")
            .ends_with(".docx")
    );

    // Tiket yang sudah Diproses dikembalikan apa adanya (kunci lunak).
    let again = claim(&server, &ticket_id).await;
    assert_eq!(again["status"], "Diproses");
    assert_eq!(again["diprosesOleh"], STAFF_NAME);

    submit_result(&server, &ticket_id, 10, "").await;
    let message = expect_code(
        server
            .call(TOKEN_STAFF, "claimTicket", json!({ "ticketId": ticket_id }))
            .await,
        "INVALID_STATE",
    )
    .await;
    assert_eq!(message, "Tiket tidak berada dalam antrean aktif.");
}

#[tokio::test]
async fn release_ticket_only_for_diproses() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Lepas").await);
    let message = expect_code(release_ticket(&server, &ticket_id).await, "INVALID_STATE").await;
    assert_eq!(
        message,
        "Hanya tiket berstatus Diproses yang dapat dilepas kuncinya."
    );

    expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "releaseTicket",
                json!({ "ticketId": ticket_id }),
            )
            .await,
        "FORBIDDEN",
    )
    .await;

    claim(&server, &ticket_id).await;
    let released = ok(release_ticket(&server, &ticket_id).await).await;
    assert_eq!(released["ticket"]["status"], "Menunggu");
    assert_eq!(released["ticket"]["diprosesOleh"], "");
}

#[tokio::test]
async fn request_fix_validates_target_reason_and_state() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Minta perbaikan").await);
    let request = |target: &str, alasan: &str, catatan: &str| json!({ "ticketId": ticket_id, "targetPerbaikan": target, "alasan": alasan, "catatanTambahan": catatan });

    let message = expect_code(
        server
            .call(TOKEN_STAFF, "requestFix", request("Semua", "x", ""))
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "Target perbaikan tidak valid.");

    let message = expect_code(
        server
            .call(TOKEN_STAFF, "requestFix", request("Naskah", "", "  "))
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "Alasan atau catatan perbaikan wajib diisi.");

    expect_code(
        server
            .call(TOKEN_STUDENT, "requestFix", request("Naskah", "x", ""))
            .await,
        "FORBIDDEN",
    )
    .await;

    // Hanya catatan tambahan.
    let only_note = ok(server
        .call(
            TOKEN_STAFF,
            "requestFix",
            request("Naskah", "", "Mohon diperbaiki"),
        )
        .await)
    .await;
    assert_eq!(only_note["ticket"]["catatanStaff"], "Mohon diperbaiki");
    assert_eq!(only_note["ticket"]["diprosesOleh"], "", "penugas dihapus");
    assert_eq!(
        only_note["ticket"]["status"], "Perlu Perbaikan",
        "tiket berpindah status"
    );
    assert_eq!(only_note["ticket"]["targetPerbaikan"], "Naskah");

    // Sudah tidak aktif: tidak bisa diminta perbaikan lagi sampai mahasiswa mengirim ulang.
    let message = expect_code(
        server
            .call(TOKEN_STAFF, "requestFix", request("Keduanya", "x", "y"))
            .await,
        "INVALID_STATE",
    )
    .await;
    assert_eq!(
        message,
        "Permintaan perbaikan hanya berlaku untuk tiket berstatus Menunggu atau Diproses."
    );

    // Setelah submitFix tiket kembali ke Menunggu, jadi bisa diminta perbaikan lagi.
    ok(server
        .call(
            TOKEN_STUDENT,
            "submitFix",
            json!({ "ticketId": ticket_id, "naskah": naskah(), "buktiBayar": bukti() }),
        )
        .await)
    .await;
    // Alasan + catatan digabung dengan tanda pisah em.
    let both = ok(server
        .call(
            TOKEN_STAFF,
            "requestFix",
            request("Keduanya", "Berkas rusak", "Ulangi"),
        )
        .await)
    .await;
    assert_eq!(both["ticket"]["catatanStaff"], "Berkas rusak — Ulangi");
    assert_eq!(both["ticket"]["targetPerbaikan"], "Keduanya");

    // Tiket yang sudah selesai juga tidak berlaku.
    ok(server
        .call(
            TOKEN_STUDENT,
            "submitFix",
            json!({ "ticketId": ticket_id, "naskah": naskah(), "buktiBayar": bukti() }),
        )
        .await)
    .await;
    claim(&server, &ticket_id).await;
    submit_result(&server, &ticket_id, 5, "").await;
    let message = expect_code(
        server
            .call(TOKEN_STAFF, "requestFix", request("Naskah", "x", ""))
            .await,
        "INVALID_STATE",
    )
    .await;
    assert_eq!(
        message,
        "Permintaan perbaikan hanya berlaku untuk tiket berstatus Menunggu atau Diproses."
    );
}

#[tokio::test]
async fn submit_result_validates_score_file_state_and_quota() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Hasil").await);
    let call = |ticket_id: &str, skor: Value, file: Value| json!({ "ticketId": ticket_id, "skorSimilarity": skor, "catatanStaff": "", "fileHasil": file });

    for skor in [json!(101), json!(-1), json!("abc")] {
        let message = expect_code(
            server
                .call(
                    TOKEN_STAFF,
                    "submitResult",
                    call(&ticket_id, skor, hasil("hasil.pdf")),
                )
                .await,
            "VALIDATION_ERROR",
        )
        .await;
        assert_eq!(message, "Nilai similarity harus antara 0 hingga 100.");
    }

    for file in [
        Value::Null,
        json!({ "fileName": "hasil.pdf", "mimeType": "application/pdf", "base64": "" }),
    ] {
        let message = expect_code(
            server
                .call(
                    TOKEN_STAFF,
                    "submitResult",
                    call(&ticket_id, json!(20), file),
                )
                .await,
            "VALIDATION_ERROR",
        )
        .await;
        assert_eq!(message, "File PDF hasil Turnitin wajib diunggah.");
    }

    let message = expect_code(
        server
            .call(
                TOKEN_STAFF,
                "submitResult",
                call(&ticket_id, json!(20), upload("hasil.docx", DOCX_MIME, b"x")),
            )
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "PDF Hasil Turnitin harus berformat: PDF");

    expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "submitResult",
                call(&ticket_id, json!(20), hasil("hasil.pdf")),
            )
            .await,
        "FORBIDDEN",
    )
    .await;

    // `Number(null)` = 0, jadi skor kosong sah → 0 → Lulus.
    let passed = ok(server
        .call(
            TOKEN_STAFF,
            "submitResult",
            call(&ticket_id, Value::Null, hasil("hasil.pdf")),
        )
        .await)
    .await;
    assert_eq!(passed["ticket"]["status"], "Lulus");
    assert_eq!(passed["ticket"]["skorSimilarity"], json!(0));

    let message = expect_code(
        server
            .call(
                TOKEN_STAFF,
                "submitResult",
                call(&ticket_id, json!(50), hasil("h.pdf")),
            )
            .await,
        "INVALID_STATE",
    )
    .await;
    assert_eq!(message, "Tiket sudah tidak berada dalam status aktif.");

    // Kuota habis pada tiket yang masih aktif (batas diturunkan setelah cek pertama).
    let active_id = id(&submit(&server, TOKEN_STUDENT, "Hasil kedua").await);
    submit_result(&server, &active_id, 30, "").await; // Revisi, 1 cek
    submit_revision(&server, &active_id).await; // Menunggu, jumlahCek 1
    settings::set(&server.state.db, SettingKey::MaksCekPerTiket, "1")
        .await
        .expect("mengatur kuota");
    let message = expect_code(
        server
            .call(
                TOKEN_STAFF,
                "submitResult",
                call(&active_id, json!(20), hasil("hasil.pdf")),
            )
            .await,
        "INVALID_STATE",
    )
    .await;
    assert_eq!(message, "Kuota pengecekan untuk tiket ini sudah habis.");
}

#[tokio::test]
async fn submit_result_rounds_score_and_applies_threshold() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let mut ticket_ids = Vec::new();
    for judul in ["Tepat batas", "Pembulatan turun", "Pembulatan naik"] {
        ticket_ids.push(id(&submit(&server, TOKEN_STUDENT, judul).await));
    }
    let send = |ticket_id: &str, skor: f64| json!({ "ticketId": ticket_id, "skorSimilarity": skor, "catatanStaff": "", "fileHasil": hasil("hasil.pdf") });
    let outcome = |data: &Value, status: &str, skor: i64| {
        assert_eq!(data["ticket"]["status"], status);
        assert_eq!(data["ticket"]["skorSimilarity"], json!(skor));
    };

    let data = ok(server
        .call(TOKEN_STAFF, "submitResult", send(&ticket_ids[0], 25.0))
        .await)
    .await;
    outcome(&data, "Lulus", 25);

    let data = ok(server
        .call(TOKEN_STAFF, "submitResult", send(&ticket_ids[1], 25.4))
        .await)
    .await;
    outcome(&data, "Lulus", 25);

    let data = ok(server
        .call(TOKEN_STAFF, "submitResult", send(&ticket_ids[2], 25.5))
        .await)
    .await;
    outcome(&data, "Revisi", 26);
    assert_eq!(
        data["ticket"]["waktuSelesai"], "",
        "masih punya 2 kuota revisi"
    );
    assert_eq!(data["ticket"]["diprosesOleh"], STAFF_NAME);
}

#[tokio::test]
async fn cancel_ticket_rules() {
    let server = TestServer::start().await;
    register_rina(&server).await;

    // ID kosong tidak diperiksa secara khusus di sini: dianggap tiket tidak ditemukan.
    let message = expect_code(
        server
            .call(TOKEN_STAFF, "cancelTicket", json!({ "alasan": "x" }))
            .await,
        "NOT_FOUND",
    )
    .await;
    assert_eq!(message, "Tiket tidak ditemukan.");

    let menunggu = id(&submit(&server, TOKEN_STUDENT, "Dibatalkan saat menunggu").await);
    let message = expect_code(
        server
            .call(
                TOKEN_STAFF,
                "cancelTicket",
                json!({ "ticketId": menunggu, "alasan": "  " }),
            )
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "Alasan pembatalan wajib diisi.");

    expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "cancelTicket",
                json!({ "ticketId": menunggu, "alasan": "x" }),
            )
            .await,
        "FORBIDDEN",
    )
    .await;

    let cancelled = ok(server
        .call(
            TOKEN_STAFF,
            "cancelTicket",
            json!({ "ticketId": menunggu, "alasan": "Surat lampiran palsu atau hasil rekayasa" }),
        )
        .await)
    .await;
    assert_eq!(cancelled["ticket"]["status"], "Ditolak");
    assert_eq!(
        cancelled["ticket"]["catatanStaff"],
        "Surat lampiran palsu atau hasil rekayasa"
    );
    assert_eq!(cancelled["ticket"]["diprosesOleh"], STAFF_NAME);
    assert_ne!(cancelled["ticket"]["waktuSelesai"], "");

    // Revisi dengan sisa kuota boleh dibatalkan.
    let revisi = id(&submit(&server, TOKEN_STUDENT, "Masih boleh revisi").await);
    submit_result(&server, &revisi, 40, "").await;
    let cancelled = ok(server
        .call(
            TOKEN_STAFF,
            "cancelTicket",
            json!({ "ticketId": revisi, "alasan": "Pembatalan atas permintaan mahasiswa" }),
        )
        .await)
    .await;
    assert_eq!(cancelled["ticket"]["status"], "Ditolak");

    // Revisi dengan kuota habis = sudah selesai.
    let habis = id(&submit(&server, TOKEN_STUDENT, "Kuota habis").await);
    submit_result(&server, &habis, 40, "").await;
    submit_revision(&server, &habis).await;
    submit_result(&server, &habis, 40, "").await;
    submit_revision(&server, &habis).await;
    submit_result(&server, &habis, 40, "").await;
    let message = expect_code(
        server
            .call(
                TOKEN_STAFF,
                "cancelTicket",
                json!({ "ticketId": habis, "alasan": "x" }),
            )
            .await,
        "INVALID_STATE",
    )
    .await;
    assert_eq!(message, "Tiket yang sudah selesai tidak dapat dibatalkan.");
}

/// Nama berkas di bawah satu folder (termasuk subfoldernya), urut naik.
fn files_under(dir: &std::path::Path) -> Vec<String> {
    fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).expect("membaca folder") {
            let path = entry.expect("entri folder").path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                out.push(
                    path.file_name()
                        .expect("nama berkas")
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    let mut names = Vec::new();
    if dir.exists() {
        walk(dir, &mut names);
    }
    names.sort_unstable();
    names
}

/// Nama semua berkas di `DATA_DIR/files` server uji, urut naik.
fn files_on_disk(server: &TestServer) -> Vec<String> {
    files_under(server.state.files.root())
}

/// Padanan mockBackend.test.ts: "deletes a ticket with its files and never reuses its number".
#[tokio::test]
async fn deletes_a_ticket_with_its_files_and_never_reuses_its_number() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Tiket yang akan dihapus").await);
    claim(&server, &ticket_id).await;
    submit_result(&server, &ticket_id, 10, "").await; // Lulus: naskah, bukti, PDF hasil
    let delete = |payload: Value| server.call(TOKEN_STAFF, "deleteTicket", payload);

    expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "deleteTicket",
                json!({ "ticketId": ticket_id }),
            )
            .await,
        "FORBIDDEN",
    )
    .await;

    let staff_bootstrap =
        || async { ok(server.call(TOKEN_STAFF, "getBootstrap", json!({})).await).await };
    assert_eq!(
        staff_bootstrap().await["storageBytes"],
        json!(10 + 9 + 9),
        "naskah, bukti, dan PDF hasil tiket ini"
    );

    let deleted = ok(delete(json!({ "ticketId": ticket_id })).await).await;
    assert_eq!(
        deleted,
        json!({ "ticketId": ticket_id, "deletedFiles": 3, "deletedBytes": 10 + 9 + 9 })
    );
    assert!(
        files_on_disk(&server).is_empty(),
        "naskah, bukti, dan PDF hasil ikut terhapus dari disk"
    );
    assert_eq!(history(&server, json!({})).await["totalItems"], json!(0));
    let staff_boot = staff_bootstrap().await;
    assert!(
        ids(&staff_boot["tickets"]).is_empty(),
        "hilang dari antrean"
    );
    assert_eq!(
        staff_boot["storageBytes"],
        json!(0),
        "ukuran berkas yang dihapus lepas dari total"
    );
    let student_boot = ok(server.call(TOKEN_STUDENT, "getBootstrap", json!({})).await).await;
    assert!(
        ids(&student_boot["tickets"]).is_empty(),
        "hilang juga dari daftar mahasiswa"
    );
    let message = expect_code(
        server
            .call(
                TOKEN_STAFF,
                "getFileBlob",
                json!({ "ticketId": ticket_id, "fileType": "naskah" }),
            )
            .await,
        "NOT_FOUND",
    )
    .await;
    assert_eq!(message, "Tiket tidak ditemukan.");

    // Tiketnya sudah tidak ada: menghapus lagi tidak melakukan apa-apa.
    expect_code(delete(json!({ "ticketId": ticket_id })).await, "NOT_FOUND").await;
    expect_code(delete(json!({})).await, "NOT_FOUND").await;

    // Nomor tiket yang sudah pernah dipakai tidak dikeluarkan lagi.
    let next = submit(&server, TOKEN_STUDENT, "Pengajuan baru").await;
    assert_ne!(id(&next), ticket_id);
    let newest = submit(&server, TOKEN_STUDENT, "Pengajuan terbaru").await;
    let newest_id = id(&newest);
    ok(delete(json!({ "ticketId": newest_id })).await).await;
    let after = submit(&server, TOKEN_STUDENT, "Setelah yang terbaru dihapus").await;
    assert_ne!(
        id(&after),
        newest_id,
        "nomor terakhir yang dihapus tidak dipakai ulang"
    );
}

/// Tiket yang masih di antrean juga boleh dihapus, untuk status apa pun.
#[tokio::test]
async fn delete_ticket_works_for_every_status() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let waiting = submit(&server, TOKEN_STUDENT, "Menunggu").await;
    let processed = submit(&server, TOKEN_STUDENT, "Diproses").await;
    claim(&server, &id(&processed)).await;
    let needs_fix = submit(&server, TOKEN_STUDENT, "Perlu perbaikan").await;
    ok(server
        .call(
            TOKEN_STAFF,
            "requestFix",
            json!({
                "ticketId": id(&needs_fix),
                "targetPerbaikan": "Naskah",
                "alasan": "Daftar pustaka masih terbawa",
                "catatanTambahan": ""
            }),
        )
        .await)
    .await;
    for ticket in [&waiting, &processed, &needs_fix] {
        let deleted = ok(server
            .call(
                TOKEN_STAFF,
                "deleteTicket",
                json!({ "ticketId": id(ticket) }),
            )
            .await)
        .await;
        assert_eq!(
            deleted,
            json!({ "ticketId": id(ticket), "deletedFiles": 2, "deletedBytes": 10 + 9 }),
            "{}",
            ticket["status"]
        );
    }
    assert!(files_on_disk(&server).is_empty());
    assert_eq!(history(&server, json!({})).await["totalItems"], json!(0));
}

/// Berkas yang masih dipakai tiket lain tidak ikut terhapus.
#[tokio::test]
async fn deleting_a_ticket_spares_files_still_used_by_another_ticket() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    register_dimas(&server).await;
    let first = submit(&server, TOKEN_STUDENT, "Tiket pertama").await;
    let second = submit(&server, TOKEN_STUDENT_2, "Tiket kedua").await;
    // Lewat API dua tiket tidak mungkin berbagi berkas; disamakan langsung di database.
    let shared: &str = first["fileBuktiBayarId"].as_str().expect("ID bukti");
    sqlx::query("UPDATE tickets SET proof_file_id = ? WHERE id = ?")
        .bind(shared)
        .bind(id(&second))
        .execute(&server.state.db)
        .await
        .expect("berbagi surat lampiran");

    let deleted = ok(server
        .call(
            TOKEN_STAFF,
            "deleteTicket",
            json!({ "ticketId": id(&first) }),
        )
        .await)
    .await;
    assert_eq!(
        deleted["deletedFiles"],
        json!(1),
        "hanya naskah tiket pertama; buktinya masih dipakai tiket kedua"
    );
    assert_eq!(
        deleted["deletedBytes"],
        json!(10),
        "ukuran naskah saja; bukti bersama (9 byte) tidak ikut"
    );
    let names = files_on_disk(&server);
    let first_id = id(&first);
    assert!(
        !names
            .iter()
            .any(|name| name.contains(&first_id) && name.ends_with(".docx")),
        "naskah tiket pertama terhapus: {names:?}"
    );
    assert!(
        names
            .iter()
            .any(|name| name.contains(&first_id) && name.ends_with(".png")),
        "bukti bersama tetap ada: {names:?}"
    );
    let bukti = get_file(&server, TOKEN_STUDENT_2, &id(&second), "bukti", None).await;
    assert_eq!(bukti["base64"], encode_base64(b"dummy-png"));
}

/// Naskah yang sudah pernah dicek tetap disimpan meski diganti, karena putaran ceknya masih
/// menunjuk ke sana; naskah revisi yang belum pernah dicek dan bukti lama dihapus.
#[tokio::test]
async fn submit_fix_keeps_the_naskah_that_a_check_round_still_points_to() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Revisi lalu perbaikan").await);
    claim(&server, &ticket_id).await;
    submit_result(&server, &ticket_id, 40, "").await; // putaran 1 memakai naskah pertama
    submit_revision(&server, &ticket_id).await; // naskah revisi: belum pernah dicek
    assert_eq!(files_on_disk(&server).len(), 4);
    ok(server
        .call(
            TOKEN_STAFF,
            "requestFix",
            json!({
                "ticketId": ticket_id,
                "targetPerbaikan": "Keduanya",
                "alasan": "",
                "catatanTambahan": "Unggah ulang keduanya"
            }),
        )
        .await)
    .await;

    ok(server
        .call(
            TOKEN_STUDENT,
            "submitFix",
            json!({
                "ticketId": ticket_id,
                "naskah": upload("perbaikan.docx", DOCX_MIME, b"naskah-perbaikan"),
                "buktiBayar": upload("perbaikan.jpg", "image/jpeg", b"bukti-perbaikan"),
            }),
        )
        .await)
    .await;

    let names = files_on_disk(&server);
    assert_eq!(
        names.len(),
        4,
        "naskah pertama, naskah perbaikan, bukti perbaikan, PDF hasil 1: {names:?}"
    );
    assert!(
        names.iter().any(|name| name.ends_with("_Cek1_40%.pdf")),
        "{names:?}"
    );
    assert!(
        names.iter().any(|name| name.ends_with("_FIX1.docx")),
        "{names:?}"
    );
    assert!(
        names.iter().any(|name| name.ends_with("_FIX1.jpg")),
        "{names:?}"
    );
    assert!(
        names
            .iter()
            .any(|name| name.ends_with("_ProposalSkripsi.docx")),
        "naskah pertama tetap ada untuk diunduh per putaran: {names:?}"
    );
    let registry: i64 = sqlx::query_scalar("SELECT count(*) FROM files")
        .fetch_one(&server.state.db)
        .await
        .expect("menghitung berkas");
    assert_eq!(registry, 4, "registri dan disk selaras");

    let round_one = get_file(&server, TOKEN_STAFF, &ticket_id, "naskah", Some(1)).await;
    assert_eq!(round_one["base64"], encode_base64(b"dummy-docx"));
    let current = get_file(&server, TOKEN_STAFF, &ticket_id, "naskah", None).await;
    assert_eq!(current["base64"], encode_base64(b"naskah-perbaikan"));
}

#[tokio::test]
async fn get_file_blob_authorization_and_errors() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Berkas").await);

    // ID kosong tidak diperiksa secara khusus di sini: dianggap tiket tidak ditemukan.
    let message = expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "getFileBlob",
                json!({ "fileType": "naskah" }),
            )
            .await,
        "NOT_FOUND",
    )
    .await;
    assert_eq!(message, "Tiket tidak ditemukan.");

    expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "getFileBlob",
                json!({ "ticketId": "TRN-19990101-001", "fileType": "naskah" }),
            )
            .await,
        "NOT_FOUND",
    )
    .await;

    let message = expect_code(
        server
            .call(
                TOKEN_STUDENT_2,
                "getFileBlob",
                json!({ "ticketId": ticket_id, "fileType": "naskah" }),
            )
            .await,
        "FORBIDDEN",
    )
    .await;
    assert_eq!(message, "Anda tidak memiliki izin mengunduh berkas ini.");

    let message = expect_code(
        server
            .call(
                TOKEN_STUDENT,
                "getFileBlob",
                json!({ "ticketId": ticket_id, "fileType": "video" }),
            )
            .await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(message, "Jenis berkas tidak valid.");

    for payload in [
        json!({ "ticketId": ticket_id, "fileType": "hasil" }),
        json!({ "ticketId": ticket_id, "fileType": "hasil", "putaran": 1 }),
    ] {
        let message = expect_code(
            server.call(TOKEN_STUDENT, "getFileBlob", payload).await,
            "NOT_FOUND",
        )
        .await;
        assert_eq!(message, "Berkas belum tersedia.");
    }

    // Staf boleh mengunduh berkas tiket siapa pun.
    ok(server
        .call(
            TOKEN_STAFF,
            "getFileBlob",
            json!({ "ticketId": ticket_id, "fileType": "bukti" }),
        )
        .await)
    .await;
}

#[tokio::test]
async fn history_search_matches_five_fields_case_insensitively() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    register_dimas(&server).await;
    let ticket = submit(&server, TOKEN_STUDENT_2, "Pengaruh Media Sosial").await;
    submit_result(&server, &id(&ticket), 10, "").await;

    // idTiket, NIM, nama, email, judul singkat.
    for needle in [
        id(&ticket),
        "2003010099".to_string(),
        "DIMAS".to_string(),
        "dimas.pratama@KAMPUS".to_string(),
        "media sosial".to_string(),
    ] {
        let page = history(&server, json!({ "search": needle })).await;
        assert_eq!(page["totalItems"], json!(1), "pencarian {needle:?}");
    }
    assert_eq!(
        history(&server, json!({ "search": "tidak-ada" })).await["totalItems"],
        json!(0)
    );

    assert_eq!(
        history(&server, json!({ "status": "Revisi" })).await["totalItems"],
        json!(0)
    );
    assert_eq!(
        history(&server, json!({ "prodi": "Manajemen" })).await["totalItems"],
        json!(1)
    );
    assert_eq!(
        history(&server, json!({ "prodi": "Teknologi Informasi" })).await["totalItems"],
        json!(0)
    );
}

/// Padanan mockBackend.test.ts: "searches history case-insensitively across non-ASCII letters".
#[tokio::test]
async fn searches_history_case_insensitively_across_non_ascii_letters() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket = submit(&server, TOKEN_STUDENT, "Étude sur le Système").await;
    claim(&server, &id(&ticket)).await;
    submit_result(&server, &id(&ticket), 10, "Lolos cek").await;

    for needle in ["étude", "LE SYSTÈME"] {
        assert_eq!(
            history(&server, json!({ "search": needle })).await["totalItems"],
            json!(1),
            "pencarian {needle}"
        );
    }
    assert_eq!(
        history(&server, json!({ "search": "systeme" })).await["totalItems"],
        json!(0),
        "aksen tidak dilipat menjadi huruf biasa"
    );
}

/// Filter periode membandingkan waktu selesai dengan batas hari Jakarta di SQL: satu hari
/// Jakarta = 17.00 UTC kemarin s.d. 16.59.59.999 UTC hari itu.
#[tokio::test]
async fn history_date_filter_follows_jakarta_midnight() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let mut ticket_ids = Vec::new();
    for _ in 0..3 {
        let ticket = submit(&server, TOKEN_STUDENT, "Batas tengah malam").await;
        submit_result(&server, &id(&ticket), 10, "").await;
        ticket_ids.push(id(&ticket));
    }
    let times = [
        "2026-12-04T16:59:59.999Z", // 04 Des 23.59.59.999 WIB
        "2026-12-03T17:00:00.000Z", // 04 Des 00.00 WIB
        "2026-12-03T16:59:59.999Z", // 03 Des 23.59.59.999 WIB
    ];
    for (ticket_id, at) in ticket_ids.iter().zip(times) {
        sqlx::query("UPDATE tickets SET finished_at = ? WHERE id = ?")
            .bind(at)
            .bind(ticket_id)
            .execute(&server.state.db)
            .await
            .expect("menetapkan waktu selesai");
    }
    let range = |dari: &str, sampai: &str| json!({ "tanggalDari": dari, "tanggalSampai": sampai });

    let dec_4 = history(&server, range("2026-12-04", "2026-12-04")).await;
    assert_eq!(dec_4["totalItems"], json!(2));
    assert_eq!(
        ids(&dec_4["items"]),
        [ticket_ids[0].as_str(), ticket_ids[1].as_str()],
        "terbaru lebih dulu; 00.00 WIB masuk, 23.59 tanggal 3 tidak"
    );
    assert_eq!(
        history(&server, range("2026-12-03", "2026-12-03")).await["totalItems"],
        json!(1),
        "16.59.59 UTC masih tanggal 3"
    );
    assert_eq!(
        history(&server, range("", "2026-12-03")).await["totalItems"],
        json!(1),
        "hanya batas akhir"
    );
    assert_eq!(
        history(&server, range("2026-12-04", "")).await["totalItems"],
        json!(2),
        "hanya batas awal"
    );
    assert_eq!(
        history(&server, json!({})).await["totalItems"],
        json!(3),
        "tanpa filter tanggal semuanya muncul"
    );
}

/// Halaman-halaman riwayat tidak tumpang tindih, dan tiket yang sama waktu selesainya tetap
/// urut masuk (urutan stabil, seperti sebelum penyaringan dan pengurutan pindah ke SQL).
#[tokio::test]
async fn history_pages_do_not_overlap_and_ties_keep_insertion_order() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let mut submitted = Vec::new();
    for i in 0..5 {
        let ticket = submit(&server, TOKEN_STUDENT, &format!("Tiket {i}")).await;
        submit_result(&server, &id(&ticket), 10, "").await;
        submitted.push(id(&ticket));
    }
    sqlx::query("UPDATE tickets SET finished_at = '2026-12-05T10:00:00.000Z'")
        .execute(&server.state.db)
        .await
        .expect("menyamakan waktu selesai");

    let mut walked = Vec::new();
    for page in 1..=3 {
        let data = history(&server, json!({ "page": page, "pageSize": 2 })).await;
        assert_eq!(data["page"], json!(page));
        assert_eq!(data["totalPages"], json!(3));
        assert_eq!(data["totalItems"], json!(5));
        walked.extend(ids(&data["items"]));
    }
    assert_eq!(
        walked, submitted,
        "waktu selesainya sama semua, jadi tinggal urutan masuk"
    );
}

/// Kata kunci yang memuat U+001F (pemisah antarkolom di `search_text`) tidak mungkin ada di
/// dalam satu kolom mana pun, jadi hasilnya kosong, bukan semua tiket.
#[tokio::test]
async fn history_search_with_the_column_separator_matches_nothing() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket = submit(&server, TOKEN_STUDENT, "Rina Mahasiswi").await;
    submit_result(&server, &id(&ticket), 10, "").await;
    let student_email = ticket["email"].as_str().expect("email").to_string();

    for needle in [
        String::from("\u{1f}"),
        format!("rina\u{1f}{}", &student_email[..3]),
        format!("{}\u{1f}", id(&ticket)),
    ] {
        let page = history(&server, json!({ "search": needle })).await;
        assert_eq!(page["totalItems"], json!(0), "kata kunci {needle:?}");
        assert!(page["items"].as_array().expect("array").is_empty());
        assert_eq!(page["page"], json!(1));
        assert_eq!(page["totalPages"], json!(1));
    }
}

/// Menetapkan waktu selesai sebuah tiket yang sudah selesai, langsung di database, karena
/// tidak bisa diatur lewat API.
async fn finished_at(server: &TestServer, ticket_id: &str, iso: &str) {
    sqlx::query("UPDATE tickets SET finished_at = ? WHERE id = ?")
        .bind(iso)
        .bind(ticket_id)
        .execute(&server.state.db)
        .await
        .expect("menetapkan waktu selesai");
}

/// Ukuran total semua berkas di registri, dalam byte.
async fn registered_bytes(server: &TestServer) -> i64 {
    sqlx::query_scalar("SELECT coalesce(sum(size_bytes), 0) FROM files")
        .fetch_one(&server.state.db)
        .await
        .expect("menjumlahkan ukuran berkas")
}

/// `previewDeleteHistory` sebagai staf; mengembalikan `data`.
async fn preview_delete(server: &TestServer, payload: Value) -> Value {
    ok(server
        .call(TOKEN_STAFF, "previewDeleteHistory", payload)
        .await)
    .await
}

/// `deleteHistory` sebagai staf; mengembalikan `data`.
async fn bulk_delete(server: &TestServer, payload: Value) -> Value {
    ok(server.call(TOKEN_STAFF, "deleteHistory", payload).await).await
}

/// Padanan mockBackend.test.ts: "previews and bulk-deletes history by period filter".
#[tokio::test]
async fn previews_and_bulk_deletes_history_by_period_filter() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let waiting = submit(&server, TOKEN_STUDENT, "Masih di antrean").await;
    let mut done = Vec::new();
    for (number, at) in [
        "2025-05-10T02:00:00.000Z",
        "2025-07-20T02:00:00.000Z",
        "2025-09-05T02:00:00.000Z",
    ]
    .into_iter()
    .enumerate()
    {
        let ticket = submit(
            &server,
            TOKEN_STUDENT,
            &format!("Selesai ke-{}", number + 1),
        )
        .await;
        submit_result(&server, &id(&ticket), 10, "").await;
        finished_at(&server, &id(&ticket), at).await;
        done.push(ticket);
    }
    let until_august = json!({ "tanggalSampai": "2025-08-31" });

    // Hanya untuk staf.
    for action in ["previewDeleteHistory", "deleteHistory"] {
        expect_code(
            server
                .call(TOKEN_STUDENT, action, until_august.clone())
                .await,
            "FORBIDDEN",
        )
        .await;
    }

    // Tanggal yang salah ditolak seperti di `getHistory`.
    for action in ["previewDeleteHistory", "deleteHistory"] {
        let message = expect_code(
            server
                .call(
                    TOKEN_STAFF,
                    action,
                    json!({ "tanggalSampai": "Agustus 2025" }),
                )
                .await,
            "VALIDATION_ERROR",
        )
        .await;
        assert_eq!(
            message, "Format `tanggalSampai` tidak valid (gunakan YYYY-MM-DD).",
            "{action}"
        );
    }

    // Pratinjau: dua tiket yang selesai sebelum September — masing-masing naskah, bukti, dan
    // PDF hasil — beserta ukuran berkasnya. Tidak mengubah apa pun.
    let names_before = files_on_disk(&server);
    assert_eq!(
        names_before.len(),
        11,
        "3 tiket selesai × 3 berkas + 2 berkas tiket antrean: {names_before:?}"
    );
    let bytes_before = registered_bytes(&server).await;
    let preview = preview_delete(&server, until_august.clone()).await;
    assert_eq!(preview["tickets"], json!(2));
    assert_eq!(preview["files"], json!(6));
    let freed = preview["bytes"].as_i64().expect("byte");
    assert!(freed > 0, "ukuran berkas ikut dilaporkan: {preview}");
    assert_eq!(
        files_on_disk(&server),
        names_before,
        "pratinjau tidak menghapus"
    );

    // Yang dikonfirmasi adalah jumlah pada pratinjau: jumlah lain (atau yang tidak terbaca)
    // ditolak dan tidak menghapus apa pun.
    let mut stale = until_august.clone();
    stale["expectedTickets"] = json!(1);
    let message = expect_code(
        server.call(TOKEN_STAFF, "deleteHistory", stale).await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(
        message,
        "Jumlah tiket berubah sejak dihitung (pratinjau 1, sekarang 2). Hitung ulang, lalu hapus lagi."
    );
    let mut malformed = until_august.clone();
    malformed["expectedTickets"] = json!("dua");
    let message = expect_code(
        server.call(TOKEN_STAFF, "deleteHistory", malformed).await,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(
        message,
        "`expectedTickets` harus berupa bilangan bulat yang tidak negatif."
    );
    assert_eq!(
        history(&server, json!({})).await["totalItems"],
        json!(3),
        "penolakan di atas tidak menghapus apa pun"
    );

    let mut confirmed = until_august.clone();
    confirmed["expectedTickets"] = json!(2);
    let deleted = bulk_delete(&server, confirmed).await;
    assert_eq!(
        deleted,
        json!({ "deletedTickets": 2, "deletedFiles": 6, "bytes": freed })
    );
    assert_eq!(registered_bytes(&server).await, bytes_before - freed);

    // Riwayat tinggal tiket September; tiket antrean dan berkasnya tidak tersentuh.
    assert_eq!(
        ids(&history(&server, json!({})).await["items"]),
        [id(&done[2])]
    );
    let staff_boot = ok(server.call(TOKEN_STAFF, "getBootstrap", json!({})).await).await;
    assert_eq!(ids(&staff_boot["tickets"]), [id(&waiting)]);
    assert_eq!(
        staff_boot["storageBytes"],
        json!(bytes_before - freed),
        "ukuran total berkurang sebesar yang dihapus"
    );
    // Daftar mahasiswa memuat semua tiketnya (antrean dan riwayat), terbaru lebih dulu.
    let student_boot = ok(server.call(TOKEN_STUDENT, "getBootstrap", json!({})).await).await;
    assert_eq!(
        ids(&student_boot["tickets"]),
        [id(&done[2]), id(&waiting)],
        "dua tiket yang dihapus hilang juga dari daftar mahasiswa"
    );
    let names = files_on_disk(&server);
    assert_eq!(
        names.len(),
        5,
        "3 berkas tiket September + 2 berkas tiket antrean: {names:?}"
    );
    assert!(
        names
            .iter()
            .all(|name| name.contains(&id(&done[2])) || name.contains(&id(&waiting))),
        "{names:?}"
    );
    expect_code(
        server
            .call(
                TOKEN_STAFF,
                "getFileBlob",
                json!({ "ticketId": id(&done[0]), "fileType": "naskah" }),
            )
            .await,
        "NOT_FOUND",
    )
    .await;

    // Dihapus lagi: tidak ada yang cocok lagi, dan itu bukan error.
    assert_eq!(
        preview_delete(&server, until_august.clone()).await,
        json!({ "tickets": 0, "files": 0, "bytes": 0 })
    );
    assert_eq!(
        bulk_delete(&server, until_august.clone()).await,
        json!({ "deletedTickets": 0, "deletedFiles": 0, "bytes": 0 })
    );

    // Nomor tiket yang dihapus sekaligus pun tidak dipakai ulang — termasuk nomor terbesar.
    let newest = submit(&server, TOKEN_STUDENT, "Tiket bernomor terbesar").await;
    let newest_id = id(&newest);
    submit_result(&server, &newest_id, 10, "").await;
    finished_at(&server, &newest_id, "2025-10-01T02:00:00.000Z").await;
    assert_eq!(
        bulk_delete(&server, json!({ "tanggalDari": "2025-08-01" })).await["deletedTickets"],
        json!(2),
        "tiket September dan Oktober"
    );
    let after = submit(&server, TOKEN_STUDENT, "Setelah nomor terbesar dihapus").await;
    assert_ne!(
        id(&after),
        newest_id,
        "nomor terbesar yang sudah dihapus tidak dipakai ulang"
    );
    assert_eq!(
        history(&server, json!({})).await["totalItems"],
        json!(0),
        "riwayat kosong"
    );
}

/// Hapus massal memakai semua saringan Riwayat sekaligus: periode, status, prodi, dan kata
/// kunci.
#[tokio::test]
async fn bulk_delete_only_takes_tickets_matching_every_filter() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    register_dimas(&server).await;

    let rina_lulus = submit(&server, TOKEN_STUDENT, "Proposal Rina").await;
    submit_result(&server, &id(&rina_lulus), 10, "").await;
    finished_at(&server, &id(&rina_lulus), "2025-06-10T02:00:00.000Z").await;
    let rina_ditolak = submit(&server, TOKEN_STUDENT, "KKN Rina").await;
    ok(server
        .call(
            TOKEN_STAFF,
            "cancelTicket",
            json!({ "ticketId": id(&rina_ditolak), "alasan": "Berkas bukan milik sendiri" }),
        )
        .await)
    .await;
    finished_at(&server, &id(&rina_ditolak), "2025-06-11T02:00:00.000Z").await;
    let dimas_lulus = submit(&server, TOKEN_STUDENT_2, "Proposal Dimas").await;
    submit_result(&server, &id(&dimas_lulus), 12, "").await;
    finished_at(&server, &id(&dimas_lulus), "2025-06-12T02:00:00.000Z").await;

    let june = json!({ "tanggalDari": "2025-06-01", "tanggalSampai": "2025-06-30" });
    let preview = |extra: Value| {
        let mut payload = june.clone();
        for (key, value) in extra.as_object().expect("objek") {
            payload[key] = value.clone();
        }
        preview_delete(&server, payload)
    };
    assert_eq!(
        preview(json!({})).await["tickets"],
        json!(3),
        "periode saja"
    );
    assert_eq!(
        preview(json!({ "status": "Lulus" })).await["tickets"],
        json!(2)
    );
    assert_eq!(
        preview(json!({ "status": "Lulus", "prodi": "Manajemen" })).await["tickets"],
        json!(1)
    );
    assert_eq!(
        preview(json!({ "search": "rina" })).await["tickets"],
        json!(2)
    );
    let ditolak = preview(json!({ "search": "rina", "status": "Ditolak" })).await;
    assert_eq!(ditolak["tickets"], json!(1));
    assert_eq!(
        ditolak["files"],
        json!(2),
        "tiket Ditolak hanya punya naskah dan bukti"
    );
    assert_eq!(
        preview(json!({ "search": "tidak-ada-mahasiswa-seperti-ini" })).await,
        json!({ "tickets": 0, "files": 0, "bytes": 0 }),
        "kata kunci tidak cocok dengan apa pun"
    );

    // Penghapusannya mengikuti saringan yang sama.
    let mut manajemen = june.clone();
    manajemen["prodi"] = json!("Manajemen");
    let deleted = bulk_delete(&server, manajemen).await;
    assert_eq!(deleted["deletedTickets"], json!(1), "hanya Proposal Dimas");
    assert_eq!(deleted["deletedFiles"], json!(3));
    let mut ditolak = june;
    ditolak["status"] = json!("Ditolak");
    let deleted = bulk_delete(&server, ditolak).await;
    assert_eq!(deleted["deletedTickets"], json!(1), "hanya KKN Rina");
    assert_eq!(deleted["deletedFiles"], json!(2));
    assert_eq!(
        ids(&history(&server, json!({})).await["items"]),
        [id(&rina_lulus)],
        "sisanya hanya Proposal Rina"
    );
    assert_eq!(files_on_disk(&server).len(), 3);
}

/// Berkas yang masih dipakai tiket lain — di luar periode, lewat kolom maupun lewat putaran
/// ceknya — tidak ikut terhapus; berkas bersama dua tiket yang dihapus bersama ikut terhapus.
#[tokio::test]
async fn bulk_delete_spares_files_still_used_by_other_tickets() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    register_dimas(&server).await;

    let may = submit(&server, TOKEN_STUDENT, "Selesai Mei").await;
    submit_result(&server, &id(&may), 10, "").await;
    finished_at(&server, &id(&may), "2025-05-10T02:00:00.000Z").await;
    let july = submit(&server, TOKEN_STUDENT, "Selesai Juli").await;
    submit_result(&server, &id(&july), 10, "").await;
    finished_at(&server, &id(&july), "2025-07-10T02:00:00.000Z").await;
    let june = submit(&server, TOKEN_STUDENT_2, "Selesai Juni").await;
    submit_result(&server, &id(&june), 10, "").await;
    finished_at(&server, &id(&june), "2025-06-10T02:00:00.000Z").await;
    // Masih di antrean (Revisi, kuota belum habis) dan sudah punya satu putaran cek.
    let open = submit(&server, TOKEN_STUDENT, "Masih direvisi").await;
    submit_result(&server, &id(&open), 30, "").await;
    let open_id = id(&open);

    // Lewat API dua tiket tidak mungkin berbagi berkas; disamakan langsung di database:
    // - bukti tiket Mei juga dipakai tiket Juni (di luar periode pertama),
    // - naskah tiket Mei juga ditunjuk putaran cek tiket yang masih di antrean.
    let may_naskah = may["fileNaskahId"].as_str().expect("ID naskah").to_string();
    let may_bukti = may["fileBuktiBayarId"]
        .as_str()
        .expect("ID bukti")
        .to_string();
    sqlx::query("UPDATE tickets SET proof_file_id = ? WHERE id = ?")
        .bind(&may_bukti)
        .bind(id(&june))
        .execute(&server.state.db)
        .await
        .expect("berbagi surat lampiran");
    let open_history: String = sqlx::query_scalar("SELECT check_history FROM tickets WHERE id = ?")
        .bind(&open_id)
        .fetch_one(&server.state.db)
        .await
        .expect("riwayat cek");
    let mut checks: Value = serde_json::from_str(&open_history).expect("riwayat cek berupa JSON");
    checks[0]["fileNaskahId"] = json!(may_naskah);
    sqlx::query("UPDATE tickets SET check_history = ? WHERE id = ?")
        .bind(checks.to_string())
        .bind(&open_id)
        .execute(&server.state.db)
        .await
        .expect("putaran cek menunjuk naskah tiket Mei");

    // Sampai Mei: dari tiket Mei hanya PDF hasilnya yang ikut terhapus.
    let deleted = bulk_delete(&server, json!({ "tanggalSampai": "2025-05-31" })).await;
    assert_eq!(deleted["deletedTickets"], json!(1));
    assert_eq!(deleted["deletedFiles"], json!(1));
    assert_eq!(
        files_on_disk(&server).len(),
        11,
        "antrean 3 + Juni 3 + Juli 3 + naskah dan bukti Mei"
    );

    // Sampai Agustus: Juni dan Juli ikut, dan bukti bersama Mei–Juni kini sudah tidak dipakai
    // siapa pun.
    let deleted = bulk_delete(&server, json!({ "tanggalSampai": "2025-08-31" })).await;
    assert_eq!(deleted["deletedTickets"], json!(2));
    assert_eq!(deleted["deletedFiles"], json!(6));
    let names = files_on_disk(&server);
    // Yang tersisa: tiket antrean (naskah, bukti, PDF hasil), naskah Mei, dan bukti asli Juni —
    // berkas itu tidak lagi dirujuk tiket mana pun sejak diganti langsung di database di atas.
    // Lewat API hal seperti itu tidak terjadi: `submitFix` membuang berkas yang diganti.
    assert_eq!(names.len(), 5, "{names:?}");
    assert!(
        names
            .iter()
            .any(|name| name.contains(&id(&may)) && name.ends_with(".docx")),
        "naskah Mei tetap ada untuk putaran cek tiket antrean: {names:?}"
    );
    assert!(
        !names
            .iter()
            .any(|name| name.contains(&id(&may)) && name.ends_with(".png")),
        "bukti bersama ikut terhapus: {names:?}"
    );
    assert!(
        !names.iter().any(|name| name.contains(&id(&july))),
        "semua berkas Juli terhapus: {names:?}"
    );
    let registry: i64 = sqlx::query_scalar("SELECT count(*) FROM files")
        .fetch_one(&server.state.db)
        .await
        .expect("menghitung berkas");
    assert_eq!(registry, 5, "registri dan disk selaras");
    let round_one = get_file(&server, TOKEN_STAFF, &open_id, "naskah", Some(1)).await;
    assert_eq!(round_one["base64"], encode_base64(b"dummy-docx"));
    assert!(
        history(&server, json!({})).await["items"]
            .as_array()
            .expect("array")
            .is_empty(),
        "semua riwayat terhapus"
    );
    let staff_boot = ok(server.call(TOKEN_STAFF, "getBootstrap", json!({})).await).await;
    assert_eq!(
        ids(&staff_boot["tickets"]),
        [open_id],
        "tiket antrean tetap"
    );
}

/// Kata kunci yang memuat U+001F (pemisah antarkolom) tidak mungkin cocok dengan satu kolom
/// mana pun: pratinjau dan penghapusan melaporkan nol, bukan semua tiket.
#[tokio::test]
async fn bulk_delete_search_with_the_column_separator_matches_nothing() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket = submit(&server, TOKEN_STUDENT, "Rina Mahasiswi").await;
    submit_result(&server, &id(&ticket), 10, "").await;
    let payload = json!({ "search": format!("{}\u{1f}", id(&ticket)) });

    assert_eq!(
        preview_delete(&server, payload.clone()).await,
        json!({ "tickets": 0, "files": 0, "bytes": 0 })
    );
    assert_eq!(
        bulk_delete(&server, payload).await,
        json!({ "deletedTickets": 0, "deletedFiles": 0, "bytes": 0 })
    );
    assert_eq!(history(&server, json!({})).await["totalItems"], json!(1));
    assert_eq!(files_on_disk(&server).len(), 3);
}

/// Lebih dari 10.000 tiket sekali hapus ditolak, karena transaksinya memegang kunci tulis
/// selama berjalan; tepat di batas masih boleh.
#[tokio::test]
async fn bulk_delete_history_refuses_more_than_ten_thousand_tickets_at_once() {
    let server = TestServer::start().await;
    // 10.000 tiket yang selesai Januari dan 1 tiket yang selesai Februari, langsung di
    // database.
    sqlx::query(
        "INSERT INTO tickets (id, created_at, updated_at, email, status, finished_at, search_text) \
         WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 10001) \
         SELECT 'TRN-BULK-' || x, '2025-01-01T00:00:00.000Z', '2025-01-01T00:00:00.000Z', '', \
         'Lulus', CASE WHEN x <= 10000 THEN '2025-01-15T00:00:00.000Z' \
         ELSE '2025-02-15T00:00:00.000Z' END, 'bulk' FROM n",
    )
    .execute(&server.state.db)
    .await
    .expect("menanam 10.001 tiket");

    let everything = json!({ "tanggalSampai": "2025-12-31" });
    for action in ["previewDeleteHistory", "deleteHistory"] {
        let message = expect_code(
            server.call(TOKEN_STAFF, action, everything.clone()).await,
            "VALIDATION_ERROR",
        )
        .await;
        assert_eq!(
            message,
            "Terlalu banyak tiket untuk dihapus sekaligus (maksimal 10000 tiket). Persempit periodenya.",
            "{action}"
        );
    }
    assert_eq!(
        history(&server, json!({})).await["totalItems"],
        json!(10001),
        "tidak ada yang terhapus"
    );

    let january = json!({ "tanggalSampai": "2025-01-31" });
    assert_eq!(
        preview_delete(&server, january.clone()).await,
        json!({ "tickets": 10000, "files": 0, "bytes": 0 })
    );
    assert_eq!(
        bulk_delete(&server, january).await,
        json!({ "deletedTickets": 10000, "deletedFiles": 0, "bytes": 0 })
    );
    assert_eq!(history(&server, json!({})).await["totalItems"], json!(1));
    let recorded: i64 = sqlx::query_scalar("SELECT count(*) FROM deleted_tickets")
        .fetch_one(&server.state.db)
        .await
        .expect("menghitung nomor yang sudah dipakai");
    assert_eq!(recorded, 10000, "nomor setiap tiket yang dihapus dicatat");
}

/// Bootstrap staf hanya memuat tiket yang belum selesai, dan `storageBytes` menjumlah berkas
/// tiket di antrean maupun yang sudah selesai.
#[tokio::test]
async fn staff_bootstrap_lists_only_open_tickets_and_sums_every_file() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    register_dimas(&server).await;

    // Belum selesai: antrean, sedang dikerjakan, menunggu mahasiswa, dan Revisi bersisa kuota.
    let waiting = submit(&server, TOKEN_STUDENT, "Menunggu").await;
    let claimed = submit(&server, TOKEN_STUDENT_2, "Sedang dikerjakan").await;
    claim(&server, &id(&claimed)).await;
    let needs_fix = submit(&server, TOKEN_STUDENT_2, "Perlu perbaikan").await;
    ok(server
        .call(
            TOKEN_STAFF,
            "requestFix",
            json!({
                "ticketId": id(&needs_fix),
                "targetPerbaikan": "Bukti_Bayar",
                "alasan": "Foto buram",
                "catatanTambahan": "Mohon foto ulang",
            }),
        )
        .await)
    .await;
    let revision = submit(&server, TOKEN_STUDENT, "Masih bisa revisi").await;
    submit_result(&server, &id(&revision), 31, "").await;

    // Selesai: Lulus, Ditolak, dan Revisi yang kuotanya habis.
    let passed = submit(&server, TOKEN_STUDENT, "Lulus").await;
    submit_result(&server, &id(&passed), 10, "").await;
    let cancelled = submit(&server, TOKEN_STUDENT_2, "Dibatalkan").await;
    ok(server
        .call(
            TOKEN_STAFF,
            "cancelTicket",
            json!({ "ticketId": id(&cancelled), "alasan": "Surat lampiran palsu" }),
        )
        .await)
    .await;
    let exhausted = submit(&server, TOKEN_STUDENT, "Kuota habis").await;
    for _ in 0..2 {
        submit_result(&server, &id(&exhausted), 40, "").await;
        submit_revision(&server, &id(&exhausted)).await;
    }
    let last = submit_result(&server, &id(&exhausted), 40, "").await;
    assert_ne!(last["waktuSelesai"], "", "kuota habis = selesai");

    let staff_boot = ok(server.call(TOKEN_STAFF, "getBootstrap", json!({})).await).await;
    assert_eq!(
        ids(&staff_boot["tickets"]),
        [id(&waiting), id(&claimed), id(&needs_fix), id(&revision)],
        "antrean = semua yang belum selesai, tertua lebih dulu"
    );
    assert_eq!(
        history(&server, json!({})).await["totalItems"],
        json!(3),
        "riwayat = kebalikan antrean"
    );
    // Tiap tiket dimulai dengan naskah (10 byte) dan bukti (9 byte); tiap putaran cek menambah
    // PDF hasil (9 byte) dan tiap revisi menambah naskah baru (10 byte).
    assert_eq!(
        staff_boot["storageBytes"],
        json!(7 * (10 + 9) + 5 * 9 + 2 * 10),
        "berkas tiket yang sudah selesai ikut dihitung"
    );
}

#[tokio::test]
async fn history_page_size_defaults_to_20_and_is_clamped_to_1_100() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    for i in 0..3 {
        let ticket = submit(&server, TOKEN_STUDENT, &format!("Tiket {i}")).await;
        submit_result(&server, &id(&ticket), 10, "").await;
    }

    assert_eq!(
        history(&server, json!({})).await["pageSize"],
        json!(20),
        "default 20"
    );
    assert_eq!(
        history(&server, json!({ "pageSize": 0 })).await["pageSize"],
        json!(20),
        "0 → default"
    );
    assert_eq!(
        history(&server, json!({ "pageSize": 500 })).await["pageSize"],
        json!(100),
        "maks 100"
    );
    assert_eq!(
        history(&server, json!({ "pageSize": -7 })).await["pageSize"],
        json!(1),
        "minimal 1"
    );
    assert_eq!(
        history(&server, json!({ "pageSize": "2abc" })).await["pageSize"],
        json!(2),
        "parseInt('2abc') = 2"
    );
    assert_eq!(
        history(&server, json!({ "page": -5 })).await["page"],
        json!(1),
        "page minimal 1"
    );
    assert_eq!(
        history(&server, json!({ "page": 99 })).await["page"],
        json!(1),
        "page dijepit ke totalPages"
    );
}

/// Kata kunci pencarian dipotong ke 200 karakter, seperti `pageSize` yang dibatasi: kata kunci
/// dibandingkan dengan lima field setiap tiket, jadi panjangnya tidak boleh ditentukan klien.
#[tokio::test]
async fn history_search_is_cut_at_200_characters() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, &"a".repeat(200)).await);
    submit_result(&server, &ticket_id, 10, "").await;

    // Tanpa pemotongan, tanda seru di akhir membuat kata kunci tidak cocok dengan apa pun.
    let found = history(
        &server,
        json!({ "search": format!("{}{}", "a".repeat(200), "!".repeat(50)) }),
    )
    .await;
    assert_eq!(
        found["totalItems"], 1,
        "hanya 200 karakter pertama yang dipakai"
    );

    // Judulnya sendiri tepat 200 karakter, jadi kata kunci sepanjang itu masih mencocok.
    let found = history(&server, json!({ "search": "a".repeat(200) })).await;
    assert_eq!(found["totalItems"], 1);
}

#[tokio::test]
async fn staff_access_follows_the_staff_table() {
    let server = TestServer::start().await;
    Staff::upsert(
        &server.state.db,
        "admin2@kampus.ac.id",
        "Admin Kedua",
        "Admin",
    )
    .await
    .expect("menambah staf");

    // Pengguna biasa tidak mendapat dashboard staf.
    assert_eq!(
        ok(server
            .call(TOKEN_ONBOARDING, "getBootstrap", json!({}))
            .await)
        .await["role"],
        "onboarding"
    );

    Staff::deactivate(&server.state.db, STAFF_EMAIL)
        .await
        .expect("menonaktifkan staf");
    let message = expect_code(
        server.call(TOKEN_STAFF, "getHistory", json!({})).await,
        "FORBIDDEN",
    )
    .await;
    assert_eq!(message, "Aksi ini khusus untuk Admin LPPM.");
    assert_eq!(
        ok(server.call(TOKEN_STAFF, "getBootstrap", json!({})).await).await["role"],
        "onboarding",
        "staf nonaktif diperlakukan seperti pengguna biasa"
    );
}

// ===================== Aturan server: email notifikasi =====================

#[tokio::test]
async fn email_templates_match_the_documented_text() {
    let server = TestServer::start().await;
    register_rina(&server).await;
    let mut checked = 0;

    // 1) Konfirmasi pengajuan.
    let ticket_id = id(&submit(&server, TOKEN_STUDENT, "Analisis data").await);
    assert_eq!(
        next_mail(&server, checked).await,
        Mail {
            to: STUDENT_EMAIL.to_string(),
            subject: format!("[LPPM Turnitin] Konfirmasi Pengajuan {ticket_id}"),
            body: format!(
                "Halo Rina Mahasiswi,\n\nPengajuan cek Turnitin Anda telah masuk ke antrean.\n\
                 ID Tiket: {ticket_id}\nDokumen: Proposal Skripsi - Analisis data\n\
                 Status: Menunggu\n\nPantau status melalui portal: {PORTAL_URL}\n\nSalam,\nLPPM"
            ),
        }
    );
    checked += 1;

    // 2) Perlu perbaikan.
    ok(server
        .call(
            TOKEN_STAFF,
            "requestFix",
            json!({ "ticketId": ticket_id, "targetPerbaikan": "Keduanya", "alasan": "Berkas perlu diperbaiki", "catatanTambahan": "" }),
        )
        .await)
    .await;
    assert_eq!(
        next_mail(&server, checked).await,
        Mail {
            to: STUDENT_EMAIL.to_string(),
            subject: format!("[LPPM Turnitin] Perlu Perbaikan Berkas — {ticket_id}"),
            body: format!(
                "Halo Rina Mahasiswi,\n\nBerkas pada pengajuan {ticket_id} memerlukan perbaikan sebelum diproses ke Turnitin:\n\
                 - Berkas yang perlu diperbaiki: File Naskah dan Surat Lampiran\n\
                 - Catatan Admin: Berkas perlu diperbaiki\n\n\
                 PENTING: Anda TIDAK PERLU membayar ulang. Silakan buka portal dan klik tombol \"Perbaiki Berkas\" pada tiket ini:\n\
                 {PORTAL_URL}\n\nSalam,\nLPPM"
            ),
        }
    );
    checked += 1;

    // submitFix tidak mengirim email.
    ok(server
        .call(
            TOKEN_STUDENT,
            "submitFix",
            json!({ "ticketId": ticket_id, "naskah": naskah(), "buktiBayar": bukti() }),
        )
        .await)
    .await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(
        server.mailer.sent().len(),
        checked,
        "submitFix tidak mengirim email"
    );

    // 3) Hasil Revisi (sisa 2 kuota), dengan catatan admin.
    submit_result(&server, &ticket_id, 30, "Perlu parafrase").await;
    assert_eq!(
        next_mail(&server, checked).await,
        Mail {
            to: STUDENT_EMAIL.to_string(),
            subject: format!("[LPPM Turnitin] Hasil Cek #1 (Revisi - 30%) — {ticket_id}"),
            body: format!(
                "Halo Rina Mahasiswi,\n\nHasil cek Turnitin ke-1 untuk tiket {ticket_id} (Analisis data) telah tersedia:\n\
                 - Skor Similarity: 30%\n- Status: Revisi\n- Catatan Admin: Perlu parafrase\n\n\
                 Skor similarity melebihi batas kelulusan (25%). Anda masih memiliki 2x kesempatan revisi (putaran 1/3) TANPA membayar ulang. \
                 Silakan unduh PDF hasil untuk meninjau bagian yang perlu direvisi, lalu klik \"Kirim revisi\" pada tiket yang sama di portal.\n\n\
                 Portal LPPM: {PORTAL_URL}\n\nSalam,\nLPPM"
            ),
        }
    );
    checked += 1;

    // 4) Naskah revisi masuk (putaran 2 dari 3).
    submit_revision(&server, &ticket_id).await;
    assert_eq!(
        next_mail(&server, checked).await,
        Mail {
            to: STUDENT_EMAIL.to_string(),
            subject: format!("[LPPM Turnitin] Naskah Revisi Masuk Antrean — {ticket_id}"),
            body: format!(
                "Halo Rina Mahasiswi,\n\nNaskah revisi Anda untuk tiket {ticket_id} (Analisis data) telah masuk kembali ke antrean tanpa membayar ulang.\n\
                 - Putaran Cek: 2 dari 3\n- Status: Menunggu\n\n\
                 Pantau status melalui portal: {PORTAL_URL}\n\nSalam,\nLPPM"
            ),
        }
    );
    checked += 1;

    // 5) Hasil ke-2: masih sisa 1 revisi, tanpa catatan admin.
    submit_result(&server, &ticket_id, 28, "").await;
    assert_eq!(
        next_mail(&server, checked).await,
        Mail {
            to: STUDENT_EMAIL.to_string(),
            subject: format!("[LPPM Turnitin] Hasil Cek #2 (Revisi - 28%) — {ticket_id}"),
            body: format!(
                "Halo Rina Mahasiswi,\n\nHasil cek Turnitin ke-2 untuk tiket {ticket_id} (Analisis data) telah tersedia:\n\
                 - Skor Similarity: 28%\n- Status: Revisi\n\n\
                 Skor similarity melebihi batas kelulusan (25%). Anda masih memiliki 1x kesempatan revisi (putaran 2/3) TANPA membayar ulang. \
                 Silakan unduh PDF hasil untuk meninjau bagian yang perlu direvisi, lalu klik \"Kirim revisi\" pada tiket yang sama di portal.\n\n\
                 Portal LPPM: {PORTAL_URL}\n\nSalam,\nLPPM"
            ),
        }
    );
    checked += 1;

    // 6) Hasil ke-3: kuota habis.
    submit_revision(&server, &ticket_id).await;
    wait_mails(&server, checked + 1).await; // email revisi
    checked += 1;
    submit_result(&server, &ticket_id, 28, "").await;
    assert_eq!(
        next_mail(&server, checked).await,
        Mail {
            to: STUDENT_EMAIL.to_string(),
            subject: format!("[LPPM Turnitin] Hasil Cek #3 (Revisi - 28%) — {ticket_id}"),
            body: format!(
                "Halo Rina Mahasiswi,\n\nHasil cek Turnitin ke-3 untuk tiket {ticket_id} (Analisis data) telah tersedia:\n\
                 - Skor Similarity: 28%\n- Status: Revisi\n\n\
                 Skor similarity melebihi batas kelulusan (25%) dan kuota pengecekan untuk tiket ini (3x cek) telah habis. \
                 Silakan unduh PDF hasil melalui portal, lalu gunakan menu \"Ajukan Baru\" apabila ingin melakukan pengecekan ulang.\n\n\
                 Portal LPPM: {PORTAL_URL}\n\nSalam,\nLPPM"
            ),
        }
    );
    checked += 1;

    // 7) Hasil Lulus.
    let pass_id = id(&submit(&server, TOKEN_STUDENT, "Skripsi bersih").await);
    wait_mails(&server, checked + 1).await; // email konfirmasi pengajuan
    checked += 1;
    submit_result(&server, &pass_id, 12, "").await;
    assert_eq!(
        next_mail(&server, checked).await,
        Mail {
            to: STUDENT_EMAIL.to_string(),
            subject: format!("[LPPM Turnitin] Hasil Cek #1 (Lulus - 12%) — {pass_id}"),
            body: format!(
                "Halo Rina Mahasiswi,\n\nHasil cek Turnitin ke-1 untuk tiket {pass_id} (Skripsi bersih) telah tersedia:\n\
                 - Skor Similarity: 12%\n- Status: Lulus\n\n\
                 Selamat, skor similarity memenuhi syarat kelulusan (<= 25%). Silakan unduh PDF hasil melalui portal.\n\n\
                 Portal LPPM: {PORTAL_URL}\n\nSalam,\nLPPM"
            ),
        }
    );
    checked += 1;

    // 8) Pembatalan.
    let cancel_id = id(&submit(&server, TOKEN_STUDENT, "Dibatalkan").await);
    wait_mails(&server, checked + 1).await; // email konfirmasi pengajuan
    checked += 1;
    ok(server
        .call(
            TOKEN_STAFF,
            "cancelTicket",
            json!({ "ticketId": cancel_id, "alasan": "Surat lampiran palsu atau hasil rekayasa" }),
        )
        .await)
    .await;
    assert_eq!(
        next_mail(&server, checked).await,
        Mail {
            to: STUDENT_EMAIL.to_string(),
            subject: format!("[LPPM Turnitin] Tiket Dibatalkan — {cancel_id}"),
            body: format!(
                "Halo Rina Mahasiswi,\n\nPengajuan cek Turnitin {cancel_id} (Dibatalkan) dibatalkan secara permanen.\n\
                 Alasan: Surat lampiran palsu atau hasil rekayasa\n\n\
                 Jika Anda ingin melakukan pengajuan baru yang sah, silakan akses portal:\n\
                 {PORTAL_URL}\n\nSalam,\nLPPM"
            ),
        }
    );
}
