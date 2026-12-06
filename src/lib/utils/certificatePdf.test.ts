import { PDFDocument } from 'pdf-lib';
import { describe, expect, it } from 'vitest';
import type { Ticket } from '#lib/types';
import {
	buildCertificateFileName,
	buildCertificateNumber,
	formatIndonesianLongDate,
	generateCertificatePdf,
	sanitizeForWinAnsi
} from '#lib/utils/certificatePdf';

// Minimal valid 1x1 transparent PNG so the test exercises embedPng without Node fs types
const SAMPLE_PNG_BYTES = Uint8Array.from(
	atob(
		'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII='
	),
	(c) => c.charCodeAt(0)
);

const BASE_TICKET: Ticket = {
	idTiket: 'TRN-20261129-014',
	timestamp: '2026-11-29T02:10:00.000Z',
	waktuUpdate: '2026-11-29T07:30:00.000Z',
	email: 'rina.marlina@student.untara.ac.id',
	nim: '2104010012',
	nama: 'Rina Marlina',
	prodi: 'Teknologi Informasi',
	jenisDokumen: 'Skripsi / Tugas Akhir',
	judulSingkat:
		'Implementasi Sistem Deteksi Dini Kualitas Air Berbasis IoT — Studi Kasus “Sungai Cisadane” ≤ 25%',
	fileNaskahId: 'file-naskah-1',
	fileBuktiBayarId: 'file-bukti-1',
	status: 'Lulus',
	targetPerbaikan: '',
	jumlahPerbaikan: 0,
	jumlahCek: 2,
	riwayatCek: [],
	skorSimilarity: 14,
	fileHasilId: 'file-hasil-1',
	catatanStaff: 'Lolos ambang batas similarity LPPM.',
	diprosesOleh: 'Siti Rahmawati (Admin LPPM)',
	waktuSelesai: '2026-11-29T07:30:00.000Z',
	noWhatsapp: '081234567890'
};

describe('certificatePdf generator', () => {
	it('normalizes unicode punctuation and strips unsupported characters for WinAnsi', () => {
		expect(sanitizeForWinAnsi('“Analisis” — Uji Coba ≤ 25% 🚀')).toBe(
			'"Analisis" - Uji Coba <= 25%'
		);
	});

	it('builds formal certificate number and filesystem-safe filename using Asia/Jakarta date', () => {
		expect(buildCertificateNumber(BASE_TICKET)).toBe('014/SKT-LPPM/UNTARA/XI/2026');
		// 2026-11-30T18:00:00.000Z is 2026-12-01 01:00 WIB -> month XII in Asia/Jakarta
		const wibNextMonth = new Date('2026-11-30T18:00:00.000Z');
		expect(formatIndonesianLongDate(wibNextMonth)).toBe('1 Desember 2026');
		expect(
			buildCertificateNumber({ ...BASE_TICKET, waktuSelesai: '2026-11-30T18:00:00.000Z' })
		).toBe('014/SKT-LPPM/UNTARA/XII/2026');
		expect(buildCertificateFileName(BASE_TICKET)).toBe(
			'SURAT_KETERANGAN_TURNITIN_2104010012_Rina_Marlina_TRN-20261129-014.pdf'
		);
	});

	it('generates a valid single-page A4 PDF with embedded PNG logo', async () => {
		const pdfBytes = await generateCertificatePdf(BASE_TICKET, {
			batasLulusSimilarity: 25,
			logoBytes: SAMPLE_PNG_BYTES
		});

		const header = new TextDecoder().decode(pdfBytes.slice(0, 5));
		expect(header).toBe('%PDF-');

		const parsed = await PDFDocument.load(pdfBytes);
		expect(parsed.getPageCount()).toBe(1);
		const page = parsed.getPage(0);
		expect(Math.round(page.getWidth())).toBe(595);
		expect(Math.round(page.getHeight())).toBe(842);
	});

	it('handles exceptionally long titles without throwing or adding extra pages', async () => {
		const longTitleTicket: Ticket = {
			...BASE_TICKET,
			judulSingkat:
				'Perancangan dan Implementasi Arsitektur Microservices Terdistribusi Berbasis Event-Driven untuk Optimalisasi Pemrosesan Data Akademik Skala Besar pada Perguruan Tinggi Swasta di Wilayah Tangerang Raya dengan Pendekatan Observability'
		};

		const pdfBytes = await generateCertificatePdf(longTitleTicket, {
			batasLulusSimilarity: 25
		});
		const parsed = await PDFDocument.load(pdfBytes);
		expect(parsed.getPageCount()).toBe(1);
	});
});
