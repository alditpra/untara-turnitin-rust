//! Backend API Portal Layanan Cek Turnitin LPPM UNTARA.
//!
//! Frontend (SvelteKit, dihosting terpisah) memanggil `POST /api`. Kontraknya, daftar aksi,
//! perilaku, dan keputusan desain dijelaskan di `API.md`; panduan menjalankan dan deploy ada
//! di `README.md`.
//!
//! Layout: [`http`] (endpoint), [`actions`] (satu modul per kelompok handler), [`auth`] (token
//! Google), [`db`]/[`settings`]/[`files`]/[`mail`] (data & efek samping), [`cli`] (perintah).
//!
//! # Error dan log
//!
//! Fungsi-fungsi di crate ini mengembalikan `anyhow::Result`. Error yang sampai ke klien hanya
//! [`error::AppError`] (kode dan pesan yang dibaca frontend); error lain menjadi
//! `INTERNAL_ERROR` generik dan rantai penyebabnya hanya ditulis ke log oleh [`http`]. Karena
//! rantai itu bisa memuat data pribadi, jangan pernah memasukkan token, isi permintaan, atau
//! email mahasiswa ke dalam pesan error atau event log.

pub mod actions;
pub mod app;
pub mod auth;
pub mod cli;
pub mod config;
pub mod db;
pub mod error;
pub mod files;
pub mod http;
pub mod mail;
pub mod models;
pub mod settings;
pub mod time;
pub mod util;

#[cfg(any(test, feature = "test-util"))]
pub mod test_util;
