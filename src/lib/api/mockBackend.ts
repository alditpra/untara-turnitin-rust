import type {
	BootstrapData,
	DemoPersona,
	FileBlobResponse,
	FilePayload,
	HistoryPageResponse,
	PortalSettings,
	StudentProfile,
	TargetPerbaikan,
	Ticket,
	TurnitinCheckRecord
} from '#lib/types';

import {
	isTicketClosed,
	normalizeWhatsapp,
	UPLOAD_RULES,
	validateFilePayload,
	validateWhatsapp
} from '#lib/utils/format';
import { toISODate } from '#lib/utils/periode';

function assertValidFilePayload(
	fileObj: FilePayload | undefined | null,
	rule: { exts: readonly string[]; maxBytes: number; pdfMaxBytes?: number },
	label: string
): FilePayload {
	const err = validateFilePayload(fileObj, rule.exts, rule.maxBytes, label, rule.pdfMaxBytes);
	if (err) {
		throw { code: 'VALIDATION_ERROR', message: err };
	}
	return fileObj as FilePayload;
}

const STORAGE_KEY = 'lppm_turnitin_demo_db_v7';
/** Awalan `STORAGE_KEY` di semua versi; versinya dinaikkan setiap kali bentuk data demo berubah. */
const STORAGE_KEY_PREFIX = 'lppm_turnitin_demo_db_';
const DOCX_MIME = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document';

function buildSampleDocxEntry(fileName: string, note: string): { fileName: string; mimeType: string; base64: string } {
	return {
		fileName,
		mimeType: DOCX_MIME,
		base64: encodeUtf8Base64(note)
	};
}

interface DemoDb {
	settings: PortalSettings;
	profiles: Record<string, StudentProfile>;
	staffEmails: Record<string, { name: string; staffRole: string }>;
	tickets: Ticket[];
	files: Record<string, { fileName: string; mimeType: string; base64: string }>;
	/** ID tiket yang sudah dihapus; nomornya tidak pernah dipakai ulang, seperti di server. */
	deletedTicketIds: string[];
}

function encodeUtf8Base64(str: string): string {
	const bytes = new TextEncoder().encode(str);
	let binary = '';
	for (let i = 0; i < bytes.length; i++) {
		binary += String.fromCharCode(bytes[i]);
	}
	return btoa(binary);
}

function buildMinimalPdfBase64(title: string, lines: string[]): string {
	const clean = (s: string) => s.replace(/[()\\]/g, '');
	const textCommands = [
		'BT',
		'/F1 16 Tf',
		'50 740 Td',
		`(${clean(title)}) Tj`,
		'/F1 11 Tf',
		'0 -28 Td',
		...lines.flatMap((line) => [`(${clean(line)}) Tj`, '0 -18 Td']),
		'ET'
	].join('\n');

	const obj1 = '1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n';
	const obj2 = '2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n';
	const obj3 =
		'3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>\nendobj\n';
	const obj4 = `4 0 obj\n<< /Length ${textCommands.length} >>\nstream\n${textCommands}\nendstream\nendobj\n`;
	const obj5 =
		'5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n';

	let pdf = '%PDF-1.4\n';
	const offsets = [0];
	for (const obj of [obj1, obj2, obj3, obj4, obj5]) {
		offsets.push(pdf.length);
		pdf += obj;
	}
	const xrefOffset = pdf.length;
	pdf += `xref\n0 6\n0000000000 65535 f \n`;
	for (let i = 1; i < offsets.length; i++) {
		pdf += `${String(offsets[i]).padStart(10, '0')} 00000 n \n`;
	}
	pdf += `trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n${xrefOffset}\n%%EOF`;
	return encodeUtf8Base64(pdf);
}

/** Surat lampiran contoh berupa gambar, seperti foto atau tangkapan layar surat. */
function buildSampleLetterSvgBase64(ticketId: string, nama: string, nim: string): string {
	const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="540" height="700" viewBox="0 0 540 700">
  <rect x="1" y="1" width="538" height="698" fill="#ffffff" stroke="#cbd5e1" stroke-width="2"/>
  <text x="270" y="66" text-anchor="middle" fill="#163a70" font-family="serif" font-size="19" font-weight="bold">SURAT LAMPIRAN PERMOHONAN CEK TURNITIN</text>
  <text x="270" y="92" text-anchor="middle" fill="#163a70" font-family="serif" font-size="13">Nomor: B-${ticketId}</text>
  <text x="48" y="150" fill="#0f172a" font-family="serif" font-size="14">Yang bertanda tangan di bawah ini:</text>
  <text x="48" y="186" fill="#475569" font-family="serif" font-size="14">Nama</text>
  <text x="200" y="186" fill="#0f172a" font-family="serif" font-size="14">: ${nama}</text>
  <text x="48" y="214" fill="#475569" font-family="serif" font-size="14">NIM</text>
  <text x="200" y="214" fill="#0f172a" font-family="monospace" font-size="14">: ${nim}</text>
  <text x="48" y="270" fill="#0f172a" font-family="serif" font-size="14">memohon pemeriksaan similarity naskah pada tiket ${ticketId} melalui</text>
  <text x="48" y="294" fill="#0f172a" font-family="serif" font-size="14">Layanan Cek Turnitin LPPM.</text>
  <text x="492" y="400" text-anchor="end" fill="#0f172a" font-family="serif" font-size="14">Tangerang, 01 Desember 2026</text>
  <text x="492" y="440" text-anchor="end" fill="#0f172a" font-family="serif" font-size="14">Mengetahui,</text>
  <text x="492" y="462" text-anchor="end" fill="#0f172a" font-family="serif" font-size="14">Dosen Pembimbing</text>
  <text x="492" y="580" text-anchor="end" fill="#0f172a" font-family="serif" font-size="14" font-weight="bold">(....................)</text>
</svg>`;
	return encodeUtf8Base64(svg);
}

/** Surat lampiran contoh berupa PDF, satu halaman. */
function buildSampleLetterPdfBase64(ticketId: string, nama: string, nim: string): string {
	return buildMinimalPdfBase64('Surat Lampiran Permohonan Cek Turnitin', [
		`Nomor: B-${ticketId}`,
		'',
		'Yang bertanda tangan di bawah ini:',
		`Nama : ${nama}`,
		`NIM  : ${nim}`,
		'',
		`memohon pemeriksaan similarity naskah pada tiket ${ticketId} melalui`,
		'Layanan Cek Turnitin LPPM.',
		'',
		'Tangerang, 01 Desember 2026',
		'Mengetahui, Dosen Pembimbing'
	]);
}

function createSeedDb(): DemoDb {
	const now = Date.now();
	const hoursAgo = (h: number) => new Date(now - h * 3600 * 1000).toISOString();

	const files: DemoDb['files'] = {
		'naskah-001': buildSampleDocxEntry(
			'TRN-20261201-001_2104010012_RinaMarlina_Skripsi.docx',
			'Dokumen contoh naskah DOCX - Rina Marlina (TRN-20261201-001).'
		),
		'bukti-001': {
			fileName: 'BUKTI_TRN-20261201-001_2104010012_RinaMarlina.pdf',
			mimeType: 'application/pdf',
			base64: buildSampleLetterPdfBase64('TRN-20261201-001', 'Rina Marlina', '2104010012')
		},
		'naskah-002': buildSampleDocxEntry(
			'TRN-20261201-002_2104020045_AhmadFauzi_ProposalSkripsi_FIX1.docx',
			'Dokumen contoh naskah DOCX - Ahmad Fauzi (TRN-20261201-002 FIX1).'
		),
		'bukti-002': {
			fileName: 'BUKTI_TRN-20261201-002_2104020045_AhmadFauzi.pdf',
			mimeType: 'application/pdf',
			base64: buildSampleLetterPdfBase64('TRN-20261201-002', 'Ahmad Fauzi', '2104020045')
		},
		'naskah-003': buildSampleDocxEntry(
			'TRN-20261201-003_2104010012_RinaMarlina_ArtikelJurnal.docx',
			'Dokumen contoh naskah DOCX - Rina Marlina (TRN-20261201-003).'
		),
		'bukti-003': {
			fileName: 'BUKTI_TRN-20261201-003_2104010012_RinaMarlina.svg',
			mimeType: 'image/svg+xml',
			base64: buildSampleLetterSvgBase64('TRN-20261201-003', 'Rina Marlina', '2104010012')
		},
		'naskah-004': buildSampleDocxEntry(
			'TRN-20261129-014_2104010012_RinaMarlina_ProposalSkripsi.docx',
			'Dokumen contoh naskah DOCX - Rina Marlina (TRN-20261129-014).'
		),
		'bukti-004': {
			fileName: 'BUKTI_TRN-20261129-014_2104010012_RinaMarlina.svg',
			mimeType: 'image/svg+xml',
			base64: buildSampleLetterSvgBase64('TRN-20261129-014', 'Rina Marlina', '2104010012')
		},
		'hasil-004': {
			fileName: 'HASIL_TRN-20261129-014_2104010012_RinaMarlina_Cek2_14%.pdf',
			mimeType: 'application/pdf',
			base64: buildMinimalPdfBase64('Turnitin Similarity Report - Cek #2: 14% (LULUS)', [
				'ID Tiket: TRN-20261129-014',
				'Nama: Rina Marlina (2104010012)',
				'Putaran Cek: 2 dari 3 (Revisi ke-1)',
				'Similarity Index: 14% (Memenuhi batas <= 25%)',
				'Internet Sources: 9% | Publications: 4% | Student Papers: 1%'
			])
		},
		'hasil-004-c1': {
			fileName: 'HASIL_TRN-20261129-014_2104010012_RinaMarlina_Cek1_31%.pdf',
			mimeType: 'application/pdf',
			base64: buildMinimalPdfBase64('Turnitin Similarity Report - Cek #1: 31% (REVISI)', [
				'ID Tiket: TRN-20261129-014',
				'Nama: Rina Marlina (2104010012)',
				'Putaran Cek: 1 dari 3 (Cek Awal)',
				'Similarity Index: 31% (Melebihi batas 25%)',
				'Catatan: Mohon parafrase pada Bab 2 sebelum kirim revisi.'
			])
		},
		'naskah-005': buildSampleDocxEntry(
			'TRN-20261127-008_2104010012_RinaMarlina_Skripsi.docx',
			'Dokumen contoh naskah DOCX - Rina Marlina (TRN-20261127-008).'
		),
		'bukti-005': {
			fileName: 'BUKTI_TRN-20261127-008_2104010012_RinaMarlina.svg',
			mimeType: 'image/svg+xml',
			base64: buildSampleLetterSvgBase64('TRN-20261127-008', 'Rina Marlina', '2104010012')
		},
		'hasil-005': {
			fileName: 'HASIL_TRN-20261127-008_2104010012_RinaMarlina_34%.pdf',
			mimeType: 'application/pdf',
			base64: buildMinimalPdfBase64('Turnitin Similarity Report - 34% (REVISI)', [
				'ID Tiket: TRN-20261127-008',
				'Nama: Rina Marlina (2104010012)',
				'Similarity Index: 34% (Melebihi batas 25%)',
				'Catatan: Mohon parafrase pada Bab 2 tinjauan pustaka sebelum ajukan cek ulang.'
			])
		},
		'naskah-006': buildSampleDocxEntry(
			'TRN-20261125-003_2003010099_DimasPratama_Skripsi.docx',
			'Dokumen contoh naskah DOCX - Dimas Pratama (TRN-20261125-003).'
		),
		'bukti-006': {
			fileName: 'BUKTI_TRN-20261125-003_2003010099_DimasPratama.svg',
			mimeType: 'image/svg+xml',
			base64: buildSampleLetterSvgBase64('TRN-20261125-003', 'Dimas Pratama', '2003010099')
		},
		'hasil-006': {
			fileName: 'HASIL_TRN-20261201-000_2003010099_DimasPratama_18%.pdf',
			mimeType: 'application/pdf',
			base64: buildMinimalPdfBase64('Turnitin Similarity Report - 18% (LULUS)', [
				'ID Tiket: TRN-20261125-003',
				'Nama: Dimas Pratama (2003010099)',
				'Similarity Index: 18%'
			])
		}
	};

	return {
		settings: {
			batasLulusSimilarity: 25,
			maksAntreanAktif: 3,
			maksCekPerTiket: 3,
			whatsappLppm: '081199887766',
			daftarProdi: [
				'Teknologi Informasi',
				'Teknik Industri',
				'Teknik Sipil',
				'Manajemen',
				'Akuntansi',
				'Bisnis Digital',
				'Hukum',
				'Pendidikan Bahasa & Sastra Indonesia',
				'Pendidikan Bahasa Inggris',
				'Pendidikan Biologi',
				'Pendidikan Fisika',
				'Pendidikan Matematika',
				'Pendidikan Guru Sekolah Dasar (PGSD)',
				'Pendidikan Guru Pendidikan Anak Usia Dini (PGPAUD)',
				'Pendidikan Kepelatihan Olahraga'
			],
			daftarJenisDokumen: [
				'Proposal Skripsi',
				'Skripsi / Tugas Akhir',
				'Artikel Jurnal',
				'Tesis / Disertasi',
				'Laporan Penelitian'
			],
			daftarAlasanPerbaikanNaskah: [
				'Daftar pustaka / lampiran masih terbawa',
				'File naskah korup / tidak bisa dibuka',
				'Format halaman / cover belum dihapus'
			],
			daftarAlasanPerbaikanBayar: [
				'Surat lampiran buram / terpotong / tidak terbaca',
				'Surat lampiran belum ditandatangani atau belum lengkap',
				'Surat lampiran tidak sesuai dengan naskah yang diajukan'
			],
			daftarAlasanTolakPermanen: [
				'Surat lampiran palsu atau hasil rekayasa',
				'Penggunaan ulang surat lampiran lama (duplikat)',
				'Pembatalan atas permintaan mahasiswa'
			]
		},
		profiles: {
			'rina.mahasiswi@kampus.ac.id': {
				email: 'rina.mahasiswi@kampus.ac.id',
				nim: '2104010012',
				namaLengkap: 'Rina Marlina',
				prodi: 'Teknologi Informasi',
				noWhatsapp: '081234567890'
			},
			'ahmad.fauzi@kampus.ac.id': {
				email: 'ahmad.fauzi@kampus.ac.id',
				nim: '2104020045',
				namaLengkap: 'Ahmad Fauzi',
				prodi: 'Bisnis Digital',
				noWhatsapp: '085211223344'
			},
			'dimas.pratama@kampus.ac.id': {
				email: 'dimas.pratama@kampus.ac.id',
				nim: '2003010099',
				namaLengkap: 'Dimas Pratama',
				prodi: 'Manajemen',
				noWhatsapp: '087899887766'
			}
		},
		staffEmails: {
			'staff.lppm@kampus.ac.id': {
				name: 'Siti Rahmawati (Admin LPPM)',
				staffRole: 'Admin'
			}
		},
		tickets: [
			{
				idTiket: 'TRN-20261201-001',
				timestamp: hoursAgo(6),
				waktuUpdate: hoursAgo(5),
				email: 'rina.mahasiswi@kampus.ac.id',
				nim: '2104010012',
				nama: 'Rina Marlina',
				prodi: 'Teknologi Informasi',
				jenisDokumen: 'Skripsi / Tugas Akhir',
				judulSingkat: 'Deteksi Dini Anomali Lalu Lintas Kampus Berbasis Edge AI',
				fileNaskahId: 'naskah-001',
				fileBuktiBayarId: 'bukti-001',
				status: 'Perlu Perbaikan',
				targetPerbaikan: 'Naskah',
				jumlahPerbaikan: 0,
				jumlahCek: 0,
				riwayatCek: [],
				skorSimilarity: null,
				fileHasilId: '',
				catatanStaff:
					'Daftar pustaka / lampiran masih terbawa — Mohon hapus halaman Cover dan Daftar Pustaka sebelum unggah ulang.',
				diprosesOleh: '',
				waktuSelesai: '',
				noWhatsapp: '081234567890'
			},
			{
				idTiket: 'TRN-20261201-002',
				timestamp: hoursAgo(4),
				waktuUpdate: hoursAgo(1.5),
				email: 'ahmad.fauzi@kampus.ac.id',
				nim: '2104020045',
				nama: 'Ahmad Fauzi',
				prodi: 'Bisnis Digital',
				jenisDokumen: 'Proposal Skripsi',
				judulSingkat: 'Audit Tata Kelola SPBE Menggunakan COBIT 2019',
				fileNaskahId: 'naskah-002',
				fileBuktiBayarId: 'bukti-002',
				status: 'Menunggu',
				targetPerbaikan: '',
				jumlahPerbaikan: 1,
				jumlahCek: 0,
				riwayatCek: [],
				skorSimilarity: null,
				fileHasilId: '',
				catatanStaff: '',
				diprosesOleh: '',
				waktuSelesai: '',
				noWhatsapp: '085211223344'
			},
			{
				idTiket: 'TRN-20261201-003',
				timestamp: hoursAgo(2),
				waktuUpdate: hoursAgo(0.5),
				email: 'rina.mahasiswi@kampus.ac.id',
				nim: '2104010012',
				nama: 'Rina Marlina',
				prodi: 'Teknologi Informasi',
				jenisDokumen: 'Artikel Jurnal',
				judulSingkat: 'Optimasi Inferensi Model Quantized pada Raspberry Pi 5',
				fileNaskahId: 'naskah-003',
				fileBuktiBayarId: 'bukti-003',
				status: 'Diproses',
				targetPerbaikan: '',
				jumlahPerbaikan: 0,
				jumlahCek: 0,
				riwayatCek: [],
				skorSimilarity: null,
				fileHasilId: '',
				catatanStaff: '',
				diprosesOleh: 'Siti Rahmawati (Admin LPPM)',
				waktuSelesai: '',
				noWhatsapp: '081234567890'
			},
			{
				idTiket: 'TRN-20261129-014',
				timestamp: hoursAgo(48),
				waktuUpdate: hoursAgo(3),
				email: 'rina.mahasiswi@kampus.ac.id',
				nim: '2104010012',
				nama: 'Rina Marlina',
				prodi: 'Teknologi Informasi',
				jenisDokumen: 'Proposal Skripsi',
				judulSingkat: 'Rancang Bangun Sistem Deteksi Kepadatan Parkir Berbasis Kamera',
				fileNaskahId: 'naskah-004',
				fileBuktiBayarId: 'bukti-004',
				status: 'Lulus',
				targetPerbaikan: '',
				jumlahPerbaikan: 0,
				jumlahCek: 2,
				riwayatCek: [
					{
						putaran: 1,
						waktuCek: hoursAgo(28),
						skorSimilarity: 31,
						status: 'Revisi',
						fileNaskahId: 'naskah-004',
						fileHasilId: 'hasil-004-c1',
						catatanStaff: 'Parafrase bagian metode penelitian.',
						diprosesOleh: 'Siti Rahmawati (Admin LPPM)'
					},
					{
						putaran: 2,
						waktuCek: hoursAgo(3),
						skorSimilarity: 14,
						status: 'Lulus',
						fileNaskahId: 'naskah-004',
						fileHasilId: 'hasil-004',
						catatanStaff: 'Lolos ambang batas similarity LPPM.',
						diprosesOleh: 'Siti Rahmawati (Admin LPPM)'
					}
				],
				skorSimilarity: 14,
				fileHasilId: 'hasil-004',
				catatanStaff: 'Lolos ambang batas similarity LPPM.',
				diprosesOleh: 'Siti Rahmawati (Admin LPPM)',
				waktuSelesai: hoursAgo(3),
				noWhatsapp: '081234567890'
			},
			{
				idTiket: 'TRN-20261127-008',
				timestamp: hoursAgo(96),
				waktuUpdate: hoursAgo(72),
				email: 'rina.mahasiswi@kampus.ac.id',
				nim: '2104010012',
				nama: 'Rina Marlina',
				prodi: 'Teknologi Informasi',
				jenisDokumen: 'Skripsi / Tugas Akhir',
				judulSingkat: 'Draft Awal Bab 1-3 Sistem Deteksi Parkir',
				fileNaskahId: 'naskah-005',
				fileBuktiBayarId: 'bukti-005',
				status: 'Revisi',
				targetPerbaikan: '',
				jumlahPerbaikan: 0,
				jumlahCek: 1,
				riwayatCek: [
					{
						putaran: 1,
						waktuCek: hoursAgo(72),
						skorSimilarity: 34,
						status: 'Revisi',
						fileNaskahId: 'naskah-005',
						fileHasilId: 'hasil-005',
						catatanStaff:
							'Tingginya kemiripan pada Bab 2 Tinjauan Pustaka. Silakan parafrase dan kirim revisi.',
						diprosesOleh: 'Siti Rahmawati (Admin LPPM)'
					}
				],
				skorSimilarity: 34,
				fileHasilId: 'hasil-005',
				catatanStaff:
					'Tingginya kemiripan pada Bab 2 Tinjauan Pustaka. Silakan parafrase dan kirim revisi.',
				diprosesOleh: 'Siti Rahmawati (Admin LPPM)',
				waktuSelesai: '',
				noWhatsapp: '081234567890'
			},
			{
				idTiket: 'TRN-20261125-003',
				timestamp: hoursAgo(120),
				waktuUpdate: hoursAgo(2),
				email: 'dimas.pratama@kampus.ac.id',
				nim: '2003010099',
				nama: 'Dimas Pratama',
				prodi: 'Manajemen',
				jenisDokumen: 'Skripsi / Tugas Akhir',
				judulSingkat: 'Pengaruh Literasi Keuangan Digital Terhadap Minat Investasi Gen-Z',
				fileNaskahId: 'naskah-006',
				fileBuktiBayarId: 'bukti-006',
				status: 'Lulus',
				targetPerbaikan: '',
				jumlahPerbaikan: 0,
				jumlahCek: 1,
				riwayatCek: [
					{
						putaran: 1,
						waktuCek: hoursAgo(2),
						skorSimilarity: 18,
						status: 'Lulus',
						fileNaskahId: 'naskah-006',
						fileHasilId: 'hasil-006',
						catatanStaff: '',
						diprosesOleh: 'Siti Rahmawati (Admin LPPM)'
					}
				],
				skorSimilarity: 18,
				fileHasilId: 'hasil-006',
				catatanStaff: '',
				diprosesOleh: 'Siti Rahmawati (Admin LPPM)',
				waktuSelesai: hoursAgo(2),
				noWhatsapp: '087899887766'
			}
		],
		deletedTicketIds: [],
		files
	};
}

/** Membuang data demo dari versi sebelumnya: sudah tidak terbaca, hanya memenuhi penyimpanan. */
function purgeStaleDemoData(): void {
	// Dari belakang, karena menghapus sebuah entri menggeser entri sesudahnya.
	for (let i = localStorage.length - 1; i >= 0; i--) {
		const key = localStorage.key(i);
		if (key && key !== STORAGE_KEY && key.startsWith(STORAGE_KEY_PREFIX)) {
			localStorage.removeItem(key);
		}
	}
}

function loadDb(): DemoDb {
	if (typeof localStorage === 'undefined') return createSeedDb();
	try {
		purgeStaleDemoData();
		const raw = localStorage.getItem(STORAGE_KEY);
		if (!raw) {
			const seeded = createSeedDb();
			localStorage.setItem(STORAGE_KEY, JSON.stringify(seeded));
			return seeded;
		}
		const db = JSON.parse(raw) as DemoDb;
		// Data yang disimpan sebelum suatu bidang ada tetap dipakai; bidangnya diisi nilai awal.
		db.deletedTicketIds ??= [];
		return db;
	} catch {
		return createSeedDb();
	}
}

function saveDb(db: DemoDb): void {
	if (typeof localStorage === 'undefined') return;
	try {
		localStorage.setItem(STORAGE_KEY, JSON.stringify(db));
	} catch {
		// Ignore quota errors in demo mode
	}
}

export function resetDemoDb(): void {
	if (typeof localStorage === 'undefined') return;
	localStorage.removeItem(STORAGE_KEY);
}

/** Tanggal kalender lokal `yyyy-MM-dd` dari waktu ISO; kosong atau tidak terbaca → null. */
function localDateOf(iso: string): string | null {
	if (!iso) return null;
	const date = new Date(iso);
	return Number.isNaN(date.getTime()) ? null : toISODate(date);
}

/** `yyyy-MM-dd` yang benar-benar tanggal kalender — aturan yang sama dengan server. */
function isValidYmd(value: string): boolean {
	if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
	const [year, month, day] = value.split('-').map(Number);
	const date = new Date(Date.UTC(year, month - 1, day));
	date.setUTCFullYear(year); // Date.UTC membaca tahun 0–99 sebagai 1900–1999
	return (
		date.getUTCFullYear() === year &&
		date.getUTCMonth() === month - 1 &&
		date.getUTCDate() === day
	);
}

/**
 * Filter `tanggalDari`/`tanggalSampai` getHistory; string kosong berarti batas itu terbuka.
 * Aturannya sama dengan server: bukan `yyyy-MM-dd` → `VALIDATION_ERROR`, begitu pula rentang
 * yang terbalik.
 */
function parseDateRange(payload: Record<string, unknown>): { dari: string; sampai: string } {
	const bound = (field: 'tanggalDari' | 'tanggalSampai'): string => {
		const value = String(payload[field] || '').trim();
		if (!value) return '';
		if (!isValidYmd(value)) {
			throw {
				code: 'VALIDATION_ERROR',
				message: `Format \`${field}\` tidak valid (gunakan YYYY-MM-DD).`
			};
		}
		return value;
	};
	const dari = bound('tanggalDari');
	const sampai = bound('tanggalSampai');
	if (dari && sampai && dari > sampai) {
		throw {
			code: 'VALIDATION_ERROR',
			message: 'Tanggal awal tidak boleh melebihi tanggal akhir.'
		};
	}
	return { dari, sampai };
}

export function buildDemoToken(persona: DemoPersona): string {
	return `DEMO_TOKEN:${persona}`;
}

function parseDemoUser(idToken: string): { email: string; name: string } {
	if (idToken === 'DEMO_TOKEN:staff') {
		return { email: 'staff.lppm@kampus.ac.id', name: 'Siti Rahmawati' };
	}
	if (idToken === 'DEMO_TOKEN:onboarding') {
		return { email: 'budi.baru@kampus.ac.id', name: 'Budi Santoso' };
	}
	return { email: 'rina.mahasiswi@kampus.ac.id', name: 'Rina Marlina' };
}

function delay(ms = 240): Promise<void> {
	return new Promise((r) => setTimeout(r, ms));
}

/** ID berkas yang dirujuk sebuah tiket: berkas yang sekarang, ditambah berkas tiap putaran cek. */
function ticketFileIds(t: Ticket): string[] {
	return [
		t.fileNaskahId,
		t.fileBuktiBayarId,
		t.fileHasilId,
		...(t.riwayatCek ?? []).flatMap((c) => [c.fileNaskahId, c.fileHasilId])
	].filter(Boolean);
}

/**
 * Menghapus berkas-berkas `ids` yang sudah tidak dirujuk tiket mana pun — aturan yang sama
 * dengan server. Mengembalikan banyaknya berkas yang terhapus dan ukuran totalnya (byte).
 */
function pruneFiles(db: DemoDb, ids: string[]): { files: number; bytes: number } {
	let files = 0;
	let bytes = 0;
	for (const id of new Set(ids)) {
		const stillUsed = db.tickets.some((t) => ticketFileIds(t).includes(id));
		if (!stillUsed && db.files[id]) {
			files += 1;
			bytes += base64Bytes(db.files[id].base64);
			delete db.files[id];
		}
	}
	return { files, bytes };
}

function nextTicketId(db: DemoDb): string {
	const d = new Date();
	const ymd = `${d.getFullYear()}${String(d.getMonth() + 1).padStart(2, '0')}${String(d.getDate()).padStart(2, '0')}`;
	const prefix = `TRN-${ymd}-`;
	let maxSeq = 0;
	// Tiket yang sudah dihapus ikut dihitung, jadi nomornya tidak dipakai ulang.
	for (const id of [...db.tickets.map((t) => t.idTiket), ...db.deletedTicketIds]) {
		if (id.startsWith(prefix)) {
			const n = parseInt(id.slice(prefix.length), 10);
			if (!Number.isNaN(n) && n > maxSeq) maxSeq = n;
		}
	}
	return `${prefix}${String(maxSeq + 1).padStart(3, '0')}`;
}

/**
 * Batas jumlah tiket sekali hapus, sama dengan server: penghapusannya menahan tulis ke database
 * selama berjalan, jadi yang lebih banyak dihapus dengan periode yang lebih sempit.
 */
const MAX_BULK_DELETE_TICKETS = 10_000;

/** Ukuran asli data yang disimpan sebagai base64 (4 karakter base64 = 3 byte, dikurangi isian). */
function base64Bytes(base64: string): number {
	const padding = base64.endsWith('==') ? 2 : base64.endsWith('=') ? 1 : 0;
	return Math.floor((base64.length * 3) / 4) - padding;
}

/**
 * Saringan riwayat dari payload `getHistory`, `previewDeleteHistory`, dan `deleteHistory`:
 * ketiganya membaca field yang sama, jadi yang dihapus pasti yang tampil di Riwayat.
 */
function historyFilters(payload: Record<string, unknown>) {
	return {
		q: String(payload.search || '')
			.trim()
			.toLowerCase(),
		status: String(payload.status || 'ALL').trim(),
		prodi: String(payload.prodi || 'ALL').trim(),
		...parseDateRange(payload)
	};
}

/** Tiket riwayat (tiket yang sudah selesai) yang lolos `filters`, terbaru lebih dulu. */
function matchingHistory(db: DemoDb, filters: ReturnType<typeof historyFilters>): Ticket[] {
	const maksCek = db.settings.maksCekPerTiket;
	return db.tickets
		.filter((t) => isTicketClosed(t, maksCek))
		.filter((t) => {
			if (filters.status !== 'ALL' && t.status !== filters.status) return false;
			if (filters.prodi !== 'ALL' && t.prodi !== filters.prodi) return false;
			if (filters.dari || filters.sampai) {
				// Tanggal selesai di kalender lokal, seperti yang tampil di daftar.
				const selesai = localDateOf(t.waktuSelesai || t.waktuUpdate || t.timestamp);
				if (
					!selesai ||
					(filters.dari && selesai < filters.dari) ||
					(filters.sampai && selesai > filters.sampai)
				) {
					return false;
				}
			}
			if (!filters.q) return true;
			return (
				t.idTiket.toLowerCase().includes(filters.q) ||
				t.nim.toLowerCase().includes(filters.q) ||
				t.nama.toLowerCase().includes(filters.q) ||
				t.email.toLowerCase().includes(filters.q) ||
				t.judulSingkat.toLowerCase().includes(filters.q)
			);
		})
		.sort(
			(a, b) =>
				new Date(b.waktuSelesai || b.waktuUpdate || b.timestamp).getTime() -
				new Date(a.waktuSelesai || a.waktuUpdate || a.timestamp).getTime()
		);
}

/**
 * Rencana hapus massal menurut saringan riwayat `filters`: tiket yang dihapus, dan berkas yang
 * ikut terhapus — hanya yang sesudahnya tidak lagi dipakai tiket lain. Lebih dari
 * `MAX_BULK_DELETE_TICKETS` ditolak, seperti di server.
 */
function planHistoryDeletion(db: DemoDb, filters: ReturnType<typeof historyFilters>) {
	const tickets = matchingHistory(db, filters);
	if (tickets.length > MAX_BULK_DELETE_TICKETS) {
		throw {
			code: 'VALIDATION_ERROR',
			message: `Terlalu banyak tiket untuk dihapus sekaligus (maksimal ${MAX_BULK_DELETE_TICKETS} tiket). Persempit periodenya.`
		};
	}
	const removed = new Set(tickets.map((t) => t.idTiket));
	const usedByOthers = new Set(
		db.tickets.filter((t) => !removed.has(t.idTiket)).flatMap(ticketFileIds)
	);
	const files = [...new Set(tickets.flatMap(ticketFileIds))].filter(
		(id) => db.files[id] && !usedByOthers.has(id)
	);
	const bytes = files.reduce((sum, id) => sum + base64Bytes(db.files[id].base64), 0);
	return { tickets, files, bytes };
}

export async function mockRequest<T>(
	action: string,
	idToken: string,
	payload: Record<string, unknown> = {}
): Promise<T> {
	await delay(220);
	const user = parseDemoUser(idToken);
	const db = loadDb();

	const makeBootstrap = (): BootstrapData => {
		const staff = db.staffEmails[user.email];
		if (staff) {
			const maksCek = db.settings.maksCekPerTiket;
			const activeTickets = db.tickets
				.filter((t) => !isTicketClosed(t, maksCek))
				.sort((a, b) => new Date(a.timestamp).getTime() - new Date(b.timestamp).getTime());
			return {
				role: 'staff',
				user: { email: user.email, name: staff.name, staffRole: staff.staffRole },
				profile: null,
				settings: db.settings,
				tickets: activeTickets,
				storageBytes: Object.values(db.files).reduce(
					(total, file) => total + base64Bytes(file.base64),
					0
				)
			};
		}

		const profile = db.profiles[user.email] ?? null;
		if (!profile) {
			return {
				role: 'onboarding',
				user: { email: user.email, name: user.name },
				profile: null,
				settings: db.settings,
				tickets: []
			};
		}

		const myTickets = db.tickets
			.filter((t) => t.email === user.email)
			.sort((a, b) => new Date(b.timestamp).getTime() - new Date(a.timestamp).getTime());

		return {
			role: 'student',
			user: { email: user.email, name: profile.namaLengkap },
			profile,
			settings: db.settings,
			tickets: myTickets
		};
	};

	switch (action) {
		case 'getBootstrap': {
			return makeBootstrap() as T;
		}
		case 'getHistory': {
			if (!db.staffEmails[user.email]) throw { code: 'FORBIDDEN', message: 'Khusus Admin LPPM.' };
			const pageSize = Math.min(100, Math.max(1, Number(payload.pageSize) || 20));
			const requestedPage = Math.max(1, Number(payload.page) || 1);
			const filtered = matchingHistory(db, historyFilters(payload));

			const totalItems = filtered.length;
			const totalPages = Math.max(1, Math.ceil(totalItems / pageSize));
			const page = Math.min(requestedPage, totalPages);
			const start = (page - 1) * pageSize;
			const items = filtered.slice(start, start + pageSize);

			return {
				items,
				page,
				pageSize,
				totalItems,
				totalPages
			} satisfies HistoryPageResponse as T;
		}
		case 'saveProfile': {
			const namaLengkap = String(payload.namaLengkap || '').trim();
			const nim = String(payload.nim || '').trim();
			const prodi = String(payload.prodi || '').trim();
			const rawWa = String(payload.noWhatsapp || '').trim();
			const waError = validateWhatsapp(rawWa);
			if (!namaLengkap || !nim || !prodi) {
				throw {
					code: 'VALIDATION_ERROR',
					message: 'Nama Lengkap, NIM, Program Studi, dan No. WhatsApp wajib diisi.'
				};
			}
			if (waError) {
				throw { code: 'VALIDATION_ERROR', message: waError };
			}
			const noWhatsapp = normalizeWhatsapp(rawWa);
			db.profiles[user.email] = { email: user.email, namaLengkap, nim, prodi, noWhatsapp };
			saveDb(db);
			return makeBootstrap() as T;
		}
		case 'submitTicket': {
			const profile = db.profiles[user.email];
			if (!profile) {
				throw { code: 'PROFILE_REQUIRED', message: 'Lengkapi profil terlebih dahulu.' };
			}
			const activeCount = db.tickets.filter(
				(t) => t.email === user.email && (t.status === 'Menunggu' || t.status === 'Diproses')
			).length;
			if (activeCount >= db.settings.maksAntreanAktif) {
				throw {
					code: 'QUEUE_LIMIT_REACHED',
					message: `Batas maksimal pengajuan aktif (${db.settings.maksAntreanAktif} tiket) tercapai.`
				};
			}

			const naskah = assertValidFilePayload(payload.naskah as FilePayload, UPLOAD_RULES.naskah, 'File Naskah');
			const buktiBayar = assertValidFilePayload(
				payload.buktiBayar as FilePayload,
				UPLOAD_RULES.buktiBayar,
				'Surat Lampiran'
			);
			const jenisDokumen = String(payload.jenisDokumen || '');
			const judulSingkat = String(payload.judulSingkat || '').trim();
			const idTiket = nextTicketId(db);
			const now = new Date().toISOString();

			const naskahId = `naskah-${Date.now()}`;
			const buktiId = `bukti-${Date.now()}`;
			db.files[naskahId] = {
				fileName: `${idTiket}_${profile.nim}_${profile.namaLengkap.replace(/\s+/g, '')}_${jenisDokumen.replace(/\s+/g, '')}.${naskah.fileName.split('.').pop()}`,
				mimeType: naskah.mimeType,
				base64: naskah.base64
			};
			db.files[buktiId] = {
				fileName: `BUKTI_${idTiket}_${profile.nim}_${profile.namaLengkap.replace(/\s+/g, '')}.${buktiBayar.fileName.split('.').pop()}`,
				mimeType: buktiBayar.mimeType,
				base64: buktiBayar.base64
			};

			const newTicket: Ticket = {
				idTiket,
				timestamp: now,
				waktuUpdate: now,
				email: user.email,
				nim: profile.nim,
				nama: profile.namaLengkap,
				prodi: profile.prodi,
				jenisDokumen,
				judulSingkat,
				fileNaskahId: naskahId,
				fileBuktiBayarId: buktiId,
				status: 'Menunggu',
				targetPerbaikan: '',
				jumlahPerbaikan: 0,
				jumlahCek: 0,
				riwayatCek: [],
				skorSimilarity: null,
				fileHasilId: '',
				catatanStaff: '',
				diprosesOleh: '',
				waktuSelesai: '',
				noWhatsapp: profile.noWhatsapp
			};

			db.tickets.push(newTicket);
			saveDb(db);
			return { ticket: newTicket } as T;
		}
		case 'submitFix': {
			const ticketId = String(payload.ticketId || '');
			const t = db.tickets.find((item) => item.idTiket === ticketId);
			if (!t) throw { code: 'NOT_FOUND', message: 'Tiket tidak ditemukan.' };
			if (t.email !== user.email) throw { code: 'FORBIDDEN', message: 'Akses ditolak.' };
			if (t.status !== 'Perlu Perbaikan') {
				throw { code: 'INVALID_STATE', message: 'Tiket tidak berstatus Perlu Perbaikan.' };
			}

			const needNaskah = t.targetPerbaikan === 'Naskah' || t.targetPerbaikan === 'Keduanya';
			const needBukti = t.targetPerbaikan === 'Bukti_Bayar' || t.targetPerbaikan === 'Keduanya';
			const nextFix = t.jumlahPerbaikan + 1;
			// Berkas lama yang diganti. Setelah tiket menunjuk berkas barunya, yang sudah tidak
			// dipakai tiket mana pun dihapus (aturan yang sama dengan server).
			const replaced: string[] = [];

			if (needNaskah) {
				const naskah = assertValidFilePayload(
					payload.naskah as FilePayload,
					UPLOAD_RULES.naskah,
					'File Naskah'
				);
				const naskahId = `naskah-fix-${Date.now()}`;
				db.files[naskahId] = {
					fileName: `${t.idTiket}_${t.nim}_${t.nama.replace(/\s+/g, '')}_FIX${nextFix}.${naskah.fileName.split('.').pop()}`,
					mimeType: naskah.mimeType,
					base64: naskah.base64
				};
				replaced.push(t.fileNaskahId);
				t.fileNaskahId = naskahId;
			}
			if (needBukti) {
				const bukti = assertValidFilePayload(
					payload.buktiBayar as FilePayload,
					UPLOAD_RULES.buktiBayar,
					'Surat Lampiran'
				);
				const buktiId = `bukti-fix-${Date.now()}`;
				db.files[buktiId] = {
					fileName: `BUKTI_${t.idTiket}_${t.nim}_${t.nama.replace(/\s+/g, '')}_FIX${nextFix}.${bukti.fileName.split('.').pop()}`,
					mimeType: bukti.mimeType,
					base64: bukti.base64
				};
				replaced.push(t.fileBuktiBayarId);
				t.fileBuktiBayarId = buktiId;
			}
			pruneFiles(db, replaced);

			t.jumlahPerbaikan = nextFix;
			t.status = 'Menunggu';
			t.targetPerbaikan = '';
			t.catatanStaff = '';
			t.diprosesOleh = '';
			t.waktuUpdate = new Date().toISOString();
			saveDb(db);
			return { ticket: t } as T;
		}
		case 'submitRevision': {
			const ticketId = String(payload.ticketId || '');
			const t = db.tickets.find((item) => item.idTiket === ticketId);
			if (!t) throw { code: 'NOT_FOUND', message: 'Tiket tidak ditemukan.' };
			if (t.email !== user.email) throw { code: 'FORBIDDEN', message: 'Akses ditolak.' };
			if (t.status !== 'Revisi') {
				throw { code: 'INVALID_STATE', message: 'Pengiriman revisi hanya untuk tiket berstatus Revisi.' };
			}
			const currentChecks = t.jumlahCek || t.riwayatCek.length;
			if (currentChecks >= db.settings.maksCekPerTiket) {
				throw {
					code: 'REVISION_LIMIT_REACHED',
					message: `Kuota pengecekan untuk tiket ini (${db.settings.maksCekPerTiket}x cek) sudah habis.`
				};
			}
			const naskah = assertValidFilePayload(
				payload.naskah as FilePayload,
				UPLOAD_RULES.naskah,
				'File Naskah Revisi'
			);
			const revNum = currentChecks;
			const naskahId = `naskah-rev-${Date.now()}-${revNum}`;
			db.files[naskahId] = {
				fileName: `${t.idTiket}_${t.nim}_${t.nama.replace(/\s+/g, '')}_REV${revNum}.${naskah.fileName.split('.').pop()}`,
				mimeType: naskah.mimeType,
				base64: naskah.base64
			};
			t.fileNaskahId = naskahId;
			t.status = 'Menunggu';
			t.targetPerbaikan = '';
			t.skorSimilarity = null;
			t.fileHasilId = '';
			t.catatanStaff = '';
			t.diprosesOleh = '';
			t.waktuSelesai = '';
			t.waktuUpdate = new Date().toISOString();
			saveDb(db);
			return { ticket: t } as T;
		}
		case 'claimTicket': {
			const staff = db.staffEmails[user.email];
			if (!staff) throw { code: 'FORBIDDEN', message: 'Khusus Admin LPPM.' };
			const t = db.tickets.find((item) => item.idTiket === String(payload.ticketId || ''));
			if (!t) throw { code: 'NOT_FOUND', message: 'Tiket tidak ditemukan.' };
			if (t.status !== 'Menunggu' && t.status !== 'Diproses') {
				throw { code: 'INVALID_STATE', message: 'Tiket tidak aktif.' };
			}
			if (t.status === 'Menunggu') {
				t.status = 'Diproses';
				t.diprosesOleh = staff.name;
				t.waktuUpdate = new Date().toISOString();
				saveDb(db);
			}
			const file = db.files[t.fileNaskahId] ?? {
				fileName: `${t.idTiket}.pdf`,
				mimeType: 'application/pdf',
				base64: buildMinimalPdfBase64(t.judulSingkat, [t.idTiket, t.nama])
			};
			return { ticket: t, file } as T;
		}
		case 'releaseTicket': {
			if (!db.staffEmails[user.email]) throw { code: 'FORBIDDEN', message: 'Khusus Admin LPPM.' };
			const t = db.tickets.find((item) => item.idTiket === String(payload.ticketId || ''));
			if (!t) throw { code: 'NOT_FOUND', message: 'Tiket tidak ditemukan.' };
			if (t.status !== 'Diproses') {
				throw { code: 'INVALID_STATE', message: 'Hanya tiket Diproses yang bisa dilepas.' };
			}
			t.status = 'Menunggu';
			t.diprosesOleh = '';
			t.waktuUpdate = new Date().toISOString();
			saveDb(db);
			return { ticket: t } as T;
		}
		case 'requestFix': {
			if (!db.staffEmails[user.email]) throw { code: 'FORBIDDEN', message: 'Khusus Admin LPPM.' };
			const t = db.tickets.find((item) => item.idTiket === String(payload.ticketId || ''));
			if (!t) throw { code: 'NOT_FOUND', message: 'Tiket tidak ditemukan.' };
			if (t.status !== 'Menunggu' && t.status !== 'Diproses') {
				throw { code: 'INVALID_STATE', message: 'Tiket tidak dalam antrean aktif.' };
			}
			const alasan = String(payload.alasan || '').trim();
			const catatanTambahan = String(payload.catatanTambahan || '').trim();
			t.status = 'Perlu Perbaikan';
			t.targetPerbaikan = payload.targetPerbaikan as TargetPerbaikan;
			t.catatanStaff = catatanTambahan ? (alasan ? `${alasan} — ${catatanTambahan}` : catatanTambahan) : alasan;
			t.diprosesOleh = '';
			t.waktuUpdate = new Date().toISOString();
			saveDb(db);
			return { ticket: t } as T;
		}
		case 'submitResult': {
			const staff = db.staffEmails[user.email];
			if (!staff) throw { code: 'FORBIDDEN', message: 'Khusus Admin LPPM.' };
			const t = db.tickets.find((item) => item.idTiket === String(payload.ticketId || ''));
			if (!t) throw { code: 'NOT_FOUND', message: 'Tiket tidak ditemukan.' };
			if (t.status !== 'Menunggu' && t.status !== 'Diproses') {
				throw { code: 'INVALID_STATE', message: 'Tiket sudah tidak berada dalam status aktif.' };
			}
			const currentChecks = t.jumlahCek || t.riwayatCek.length;
			if (currentChecks >= db.settings.maksCekPerTiket) {
				throw { code: 'INVALID_STATE', message: 'Kuota pengecekan untuk tiket ini sudah habis.' };
			}

			const nextCheck = currentChecks + 1;
			const skor = Math.round(Number(payload.skorSimilarity));
			const statusHasil: 'Lulus' | 'Revisi' =
				skor <= db.settings.batasLulusSimilarity ? 'Lulus' : 'Revisi';
			const fileHasil = assertValidFilePayload(
				payload.fileHasil as FilePayload,
				UPLOAD_RULES.hasilTurnitin,
				'PDF Hasil Turnitin'
			);
			const hasilId = `hasil-${Date.now()}-${nextCheck}`;
			db.files[hasilId] = {
				fileName: `HASIL_${t.idTiket}_${t.nim}_${t.nama.replace(/\s+/g, '')}_Cek${nextCheck}_${skor}%.pdf`,
				mimeType: 'application/pdf',
				base64: fileHasil.base64
			};
			const now = new Date().toISOString();
			const catatan = String(payload.catatanStaff || '').trim();
			const record: TurnitinCheckRecord = {
				putaran: nextCheck,
				waktuCek: now,
				skorSimilarity: skor,
				status: statusHasil,
				fileNaskahId: t.fileNaskahId,
				fileHasilId: hasilId,
				catatanStaff: catatan,
				diprosesOleh: staff.name
			};
			t.riwayatCek = [...(t.riwayatCek || []), record];
			t.jumlahCek = nextCheck;
			t.skorSimilarity = skor;
			t.status = statusHasil;
			t.fileHasilId = hasilId;
			t.catatanStaff = catatan;
			t.diprosesOleh = staff.name;
			t.waktuUpdate = now;
			const isClosed = statusHasil === 'Lulus' || nextCheck >= db.settings.maksCekPerTiket;
			t.waktuSelesai = isClosed ? now : '';
			saveDb(db);
			return { ticket: t } as T;
		}
		case 'cancelTicket': {
			const staff = db.staffEmails[user.email];
			if (!staff) throw { code: 'FORBIDDEN', message: 'Khusus Admin LPPM.' };
			const t = db.tickets.find((item) => item.idTiket === String(payload.ticketId || ''));
			if (!t) throw { code: 'NOT_FOUND', message: 'Tiket tidak ditemukan.' };
			const canCancelRevisi =
				t.status === 'Revisi' && (t.jumlahCek || t.riwayatCek.length) < db.settings.maksCekPerTiket;
			if (
				t.status !== 'Menunggu' &&
				t.status !== 'Diproses' &&
				t.status !== 'Perlu Perbaikan' &&
				!canCancelRevisi
			) {
				throw { code: 'INVALID_STATE', message: 'Tiket yang sudah selesai tidak dapat dibatalkan.' };
			}
			const now = new Date().toISOString();
			t.status = 'Ditolak';
			t.targetPerbaikan = '';
			t.catatanStaff = String(payload.alasan || '').trim();
			t.diprosesOleh = staff.name;
			t.waktuUpdate = now;
			t.waktuSelesai = now;
			saveDb(db);
			return { ticket: t } as T;
		}
		case 'deleteTicket': {
			if (!db.staffEmails[user.email]) throw { code: 'FORBIDDEN', message: 'Khusus Admin LPPM.' };
			const index = db.tickets.findIndex((item) => item.idTiket === String(payload.ticketId || ''));
			if (index < 0) throw { code: 'NOT_FOUND', message: 'Tiket tidak ditemukan.' };
			const [t] = db.tickets.splice(index, 1);
			// Boleh untuk status apa pun. Nomornya tidak dipakai ulang, seperti di server.
			db.deletedTicketIds = [...db.deletedTicketIds.filter((id) => id !== t.idTiket), t.idTiket];
			const pruned = pruneFiles(db, ticketFileIds(t));
			saveDb(db);
			return {
				ticketId: t.idTiket,
				deletedFiles: pruned.files,
				deletedBytes: pruned.bytes
			} as T;
		}
		case 'previewDeleteHistory': {
			if (!db.staffEmails[user.email]) throw { code: 'FORBIDDEN', message: 'Khusus Admin LPPM.' };
			const plan = planHistoryDeletion(db, historyFilters(payload));
			return { tickets: plan.tickets.length, files: plan.files.length, bytes: plan.bytes } as T;
		}
		case 'deleteHistory': {
			if (!db.staffEmails[user.email]) throw { code: 'FORBIDDEN', message: 'Khusus Admin LPPM.' };
			const filters = historyFilters(payload);
			// Yang dikonfirmasi admin adalah jumlah pada pratinjau: bila daftarnya sudah berubah,
			// tidak ada yang dihapus.
			const expected = payload.expectedTickets;
			const expectedCount =
				expected === undefined || expected === null
					? null
					: typeof expected === 'number'
						? Math.trunc(expected)
						: parseInt(String(expected), 10);
			if (expectedCount !== null && (!Number.isInteger(expectedCount) || expectedCount < 0)) {
				throw {
					code: 'VALIDATION_ERROR',
					message: '`expectedTickets` harus berupa bilangan bulat yang tidak negatif.'
				};
			}
			const plan = planHistoryDeletion(db, filters);
			if (expectedCount !== null && expectedCount !== plan.tickets.length) {
				throw {
					code: 'VALIDATION_ERROR',
					message: `Jumlah tiket berubah sejak dihitung (pratinjau ${expectedCount}, sekarang ${plan.tickets.length}). Hitung ulang, lalu hapus lagi.`
				};
			}
			const removed = new Set(plan.tickets.map((t) => t.idTiket));
			db.tickets = db.tickets.filter((t) => !removed.has(t.idTiket));
			// Nomornya tidak dipakai ulang, seperti di server.
			db.deletedTicketIds = [...db.deletedTicketIds.filter((id) => !removed.has(id)), ...removed];
			for (const id of plan.files) delete db.files[id];
			saveDb(db);
			return {
				deletedTickets: plan.tickets.length,
				deletedFiles: plan.files.length,
				bytes: plan.bytes
			} as T;
		}
		case 'getFileBlob': {
			const t = db.tickets.find((item) => item.idTiket === String(payload.ticketId || ''));
			if (!t) throw { code: 'NOT_FOUND', message: 'Tiket tidak ditemukan.' };
			const fileType = String(payload.fileType || '');
			const putaran = payload.putaran !== undefined ? Number(payload.putaran) : 0;
			let fileId = '';
			if (putaran >= 1 && (fileType === 'hasil' || fileType === 'naskah')) {
				const rec = (t.riwayatCek || []).find((c) => c.putaran === putaran);
				fileId = rec ? (fileType === 'hasil' ? rec.fileHasilId : rec.fileNaskahId) : '';
			} else {
				fileId =
					fileType === 'naskah'
						? t.fileNaskahId
						: fileType === 'bukti'
							? t.fileBuktiBayarId
							: t.fileHasilId;
			}
			const f = db.files[fileId];
			if (!f) throw { code: 'NOT_FOUND', message: 'Berkas belum tersedia.' };
			return f as FileBlobResponse as T;
		}
		default:
			throw { code: 'UNKNOWN_ACTION', message: `Aksi tidak dikenali: ${action}` };
	}
}
