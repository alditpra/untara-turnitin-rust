//! Email notifikasi teks, dikirim lewat SMTP.

use std::fmt;

use anyhow::Context;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{Message, SmtpTransport, Transport};

/// Port SMTPS (TLS implisit).
pub const SMTPS_PORT: u16 = 465;

/// Satu email notifikasi (teks biasa).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mail {
    /// Alamat tujuan.
    pub to: String,
    /// Subjek email.
    pub subject: String,
    /// Isi email (teks biasa).
    pub body: String,
}

/// Pengirim email. Implementasi produksi: [`SmtpMailer`]; tes memakai perekam.
pub trait Mailer: Send + Sync {
    /// Mengirim satu email. Kegagalan dilaporkan ke pemanggil, yang mencatatnya di log;
    /// aksi portal tetap berhasil (fail-soft).
    fn send(&self, mail: &Mail) -> anyhow::Result<()>;
}

/// Konfigurasi SMTP dari environment: `SMTP_HOST`, `SMTP_PORT`, `SMTP_USERNAME`,
/// `SMTP_PASSWORD`, `SMTP_FROM`.
#[derive(Clone)]
pub struct SmtpConfig {
    /// Host server SMTP.
    pub host: String,
    /// Port; 465 memakai TLS implisit, lainnya STARTTLS.
    pub port: u16,
    /// Username untuk login.
    pub username: String,
    /// Password atau app password.
    pub password: String,
    /// Alamat pengirim; default sama dengan username.
    pub from: String,
}

impl SmtpConfig {
    /// Membaca konfigurasi SMTP; `None` bila `SMTP_HOST` kosong (email tidak dikirim).
    pub fn from_env() -> anyhow::Result<Option<Self>> {
        let Some(host) = crate::config::env("SMTP_HOST") else {
            return Ok(None);
        };
        let username = crate::config::env("SMTP_USERNAME")
            .context("SMTP_HOST terisi, tapi SMTP_USERNAME kosong")?;
        let password = crate::config::env("SMTP_PASSWORD")
            .context("SMTP_HOST terisi, tapi SMTP_PASSWORD kosong")?;
        let port = match crate::config::env("SMTP_PORT") {
            Some(raw) => raw.parse().context("SMTP_PORT tidak valid")?,
            None => SMTPS_PORT,
        };
        let from = crate::config::env("SMTP_FROM").unwrap_or_else(|| username.clone());
        Ok(Some(Self {
            host,
            port,
            username,
            password,
            from,
        }))
    }
}

// Debug manual agar password tidak ikut tercetak di log.
impl fmt::Debug for SmtpConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SmtpConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &"[redacted]")
            .field("from", &self.from)
            .finish()
    }
}

/// Pengirim lewat SMTP. Transport-nya blocking, jadi panggil dari [`crate::util::run_blocking`].
pub struct SmtpMailer {
    transport: SmtpTransport,
    from: String,
}

impl SmtpMailer {
    /// Membangun transport sesuai port: 465 = TLS implisit, lainnya STARTTLS wajib.
    pub fn new(config: &SmtpConfig) -> anyhow::Result<Self> {
        let tls = TlsParameters::new(config.host.clone()).context("menyiapkan TLS untuk SMTP")?;
        let builder = if config.port == SMTPS_PORT {
            SmtpTransport::builder_dangerous(&config.host)
                .port(config.port)
                .tls(Tls::Wrapper(tls))
        } else {
            SmtpTransport::relay(&config.host)
                .context("host SMTP tidak valid")?
                .port(config.port)
                .tls(Tls::Required(tls))
        };
        let transport = builder
            .credentials(Credentials::new(
                config.username.clone(),
                config.password.clone(),
            ))
            .build();
        Ok(Self {
            transport,
            from: config.from.clone(),
        })
    }
}

impl Mailer for SmtpMailer {
    fn send(&self, mail: &Mail) -> anyhow::Result<()> {
        deliver(&self.transport, &self.from, mail)
    }
}

/// Menyusun pesan dari `from`/`to`/subjek/isi lalu mengirimnya lewat `transport`.
fn deliver<T>(transport: &T, from: &str, mail: &Mail) -> anyhow::Result<()>
where
    T: Transport,
    T::Error: std::error::Error + Send + Sync + 'static,
{
    let from = from
        .parse()
        .with_context(|| format!("alamat pengirim SMTP tidak valid: {from:?}"))?;
    // Alamat tujuan tidak dimasukkan ke pesan error: pesan itu masuk log, dan alamatnya
    // adalah email pribadi mahasiswa.
    let to = mail.to.parse().context("alamat tujuan email tidak valid")?;
    let email = Message::builder()
        .from(from)
        .to(to)
        .subject(&mail.subject)
        .body(mail.body.clone())
        .context("menyusun email")?;
    transport
        .send(&email)
        .context("mengirim email lewat SMTP")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use lettre::transport::stub::StubTransport;

    use super::*;

    fn mail() -> Mail {
        Mail {
            to: "mhs@kampus.ac.id".to_string(),
            subject: "[LPPM Turnitin] Konfirmasi".to_string(),
            body: "Halo Rina,\n\nPengajuan Anda masuk.".to_string(),
        }
    }

    #[test]
    fn deliver_builds_message_from_subject_and_body() {
        let transport = StubTransport::new_ok();
        deliver(&transport, "lppm@kampus.ac.id", &mail()).expect("stub selalu berhasil");

        let messages = transport.messages();
        assert_eq!(messages.len(), 1);
        let (_, raw) = &messages[0];
        let rendered = raw.as_str();
        assert!(rendered.contains("From: lppm@kampus.ac.id"), "{rendered}");
        assert!(rendered.contains("To: mhs@kampus.ac.id"), "{rendered}");
        assert!(
            rendered.contains("Subject: [LPPM Turnitin] Konfirmasi"),
            "{rendered}"
        );
        assert!(rendered.contains("Halo Rina,"), "{rendered}");
    }

    #[test]
    fn deliver_reports_smtp_failure_to_caller() {
        let transport = StubTransport::new_error();
        assert!(deliver(&transport, "lppm@kampus.ac.id", &mail()).is_err());
    }

    #[test]
    fn deliver_rejects_invalid_addresses_without_leaking_the_recipient() {
        let transport = StubTransport::new_ok();
        assert!(deliver(&transport, "bukan-alamat", &mail()).is_err());

        // Alamat penerima adalah email pribadi; pesan error masuk log, jadi tidak boleh
        // memuatnya.
        let invalid_recipient = Mail {
            to: "lena.rahasia di example dot com".to_string(),
            ..mail()
        };
        let err = deliver(&transport, "lppm@kampus.ac.id", &invalid_recipient)
            .expect_err("penerima tidak valid ditolak");
        let rendered = format!("{err:#}");
        assert!(
            !rendered.contains("lena.rahasia"),
            "alamat penerima bocor ke pesan error: {rendered}"
        );
    }

    #[test]
    fn non_ascii_subject_is_encoded_not_sent_raw() {
        let transport = StubTransport::new_ok();
        let mail = Mail {
            subject: "[LPPM Turnitin] Perlu Perbaikan Berkas — TRN-20261204-001".to_string(),
            ..mail()
        };
        deliver(&transport, "lppm@kampus.ac.id", &mail).expect("stub selalu berhasil");
        let (_, raw) = &transport.messages()[0];
        let rendered = raw.as_str();

        // Karakter non-ASCII tidak boleh berada mentah di baris header subjek: sebagian
        // server mail menolak atau merusaknya. lettre mengenkodenya (RFC 2047).
        let subject_line = rendered
            .lines()
            .find(|line| line.starts_with("Subject:"))
            .expect("ada header Subject");
        assert!(
            subject_line.is_ascii(),
            "header subjek masih memuat non-ASCII mentah: {subject_line}"
        );
    }

    /// Membangun transport tidak boleh gagal untuk kedua jenis port yang didokumentasikan
    /// (465 = TLS implisit, 587 = STARTTLS). Tidak ada koneksi jaringan di sini.
    #[test]
    fn smtp_mailer_builds_for_smtps_and_starttls_ports() {
        for port in [SMTPS_PORT, 587] {
            let config = SmtpConfig {
                host: "smtp.example.ac.id".into(),
                port,
                username: "lppm@example.ac.id".into(),
                password: "rahasia-123".into(),
                from: "lppm@example.ac.id".into(),
            };
            let mailer = SmtpMailer::new(&config)
                .unwrap_or_else(|e| panic!("port {port}: konfigurasi SMTP harus valid: {e:#}"));
            assert_eq!(mailer.from, config.from);
        }
    }

    #[test]
    fn smtp_config_debug_redacts_password() {
        let config = SmtpConfig {
            host: "smtp.example.ac.id".into(),
            port: 587,
            username: "lppm@example.ac.id".into(),
            password: "rahasia-123".into(),
            from: "lppm@example.ac.id".into(),
        };
        let rendered = format!("{config:?}");
        assert!(rendered.contains("[redacted]"), "{rendered}");
        assert!(!rendered.contains("rahasia-123"), "{rendered}");
    }
}
