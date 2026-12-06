-- Skema awal.
-- Nilai default pengaturan diisi oleh `settings::seed_defaults` saat aplikasi start.

CREATE TABLE profiles (
    email         TEXT PRIMARY KEY,
    nim           TEXT NOT NULL DEFAULT '',
    full_name     TEXT NOT NULL DEFAULT '',
    prodi         TEXT NOT NULL DEFAULT '',
    whatsapp      TEXT NOT NULL DEFAULT '',
    created_at    TEXT NOT NULL,
    last_login_at TEXT NOT NULL
);

CREATE TABLE staff (
    email        TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    role         TEXT NOT NULL DEFAULT 'Admin',
    is_active    INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE settings (
    name  TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- Registri berkas di disk. `path` relatif terhadap folder files (DATA_DIR/files).
CREATE TABLE files (
    id         TEXT PRIMARY KEY,
    kind       TEXT NOT NULL,
    path       TEXT NOT NULL,
    file_name  TEXT NOT NULL,
    mime_type  TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    created_at TEXT NOT NULL
);

-- `search_text`: kelima kolom yang dicari admin di riwayat (ID tiket, NIM, nama, email, judul)
-- dalam huruf kecil, dipisah U+001F yang tidak mungkin ada di dalam kolom mana pun. Diisi
-- `Ticket::insert` sekali saat tiket dibuat, karena kolom-kolom itu tidak berubah setelah itu.
-- `history_key`: waktu selesai untuk urutan riwayat — waktu selesai, kalau kosong waktu ubah,
-- kalau kosong waktu ajukan.
CREATE TABLE tickets (
    id              TEXT PRIMARY KEY,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    email           TEXT NOT NULL,
    nim             TEXT NOT NULL DEFAULT '',
    name            TEXT NOT NULL DEFAULT '',
    prodi           TEXT NOT NULL DEFAULT '',
    doc_type        TEXT NOT NULL DEFAULT '',
    title           TEXT NOT NULL DEFAULT '',
    naskah_file_id  TEXT NOT NULL DEFAULT '',
    proof_file_id   TEXT NOT NULL DEFAULT '',
    status          TEXT NOT NULL,
    fix_target      TEXT NOT NULL DEFAULT '',
    fix_count       INTEGER NOT NULL DEFAULT 0,
    score           INTEGER,
    result_file_id  TEXT NOT NULL DEFAULT '',
    staff_note      TEXT NOT NULL DEFAULT '',
    processed_by    TEXT NOT NULL DEFAULT '',
    finished_at     TEXT NOT NULL DEFAULT '',
    whatsapp        TEXT NOT NULL DEFAULT '',
    check_count     INTEGER NOT NULL DEFAULT 0,
    check_history   TEXT NOT NULL DEFAULT '[]',
    search_text     TEXT NOT NULL,
    history_key     TEXT GENERATED ALWAYS AS (
                        COALESCE(NULLIF(finished_at, ''), NULLIF(updated_at, ''), created_at)
                    ) VIRTUAL
);

CREATE INDEX tickets_email_idx ON tickets (email);
CREATE INDEX tickets_status_idx ON tickets (status);
-- Satu halaman riwayat admin dibaca langsung dari indeks ini, terbaru lebih dulu.
CREATE INDEX tickets_history_idx ON tickets (history_key DESC);

-- ID tiket yang sudah pernah dipakai. Tiket yang dihapus (`deleteTicket`) meninggalkan baris di
-- sini, supaya nomornya tidak pernah dipakai tiket lain: email dan surat keterangan yang sudah
-- terbit masih menyebut nomor itu.
CREATE TABLE deleted_tickets (
    id         TEXT PRIMARY KEY,
    deleted_at TEXT NOT NULL,
    deleted_by TEXT NOT NULL
);
