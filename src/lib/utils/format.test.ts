import { describe, expect, it } from 'vitest';
import {
	buildLppmWhatsappMessage,
	buildTicketWhatsappMessage,
	canReviseTicket,
	downloadButtonLabel,
	formatFileSize,
	formatTotalSize,
	getErrorMessage,
	getFileExtension,
	getRemainingChecks,
	getStatusMeta,
	getTargetPerbaikanLabel,
	getWhatsappUrl,
	groupProdiByFaculty,
	isTicketClosed,
	isTicketWaitingStudent,
	normalizeWhatsapp,
	UNTARA_FACULTIES,
	uploadButtonLabel,
	UPLOAD_RULES,
	validateUploadFile,
	validateWhatsapp
} from '#lib/utils/format';
import { ApiClientError, isTechnicalErrorCode } from '#lib/api/client';
import { computeScaledDimensions } from '#lib/utils/image';
import type { Ticket } from '#lib/types';

describe('format and validation utilities', () => {
	it('formats file sizes cleanly', () => {
		expect(formatFileSize(500)).toBe('500 B');
		expect(formatFileSize(2048)).toBe('2.0 KB');
		expect(formatFileSize(2.5 * 1024 * 1024)).toBe('2.50 MB');
	});

	it('formats total sizes up to TB with Indonesian decimals, never reaching 1000 in a unit', () => {
		expect(formatTotalSize(0)).toBe('0 B');
		expect(formatTotalSize(1023)).toBe('1023 B');
		expect(formatTotalSize(1024)).toBe('1 KB');
		expect(formatTotalSize(18_900)).toBe('18,5 KB');
		// 999,96 KB dibulatkan menjadi 1000: pindah ke MB, bukan "1.000 KB".
		expect(formatTotalSize(999.96 * 1024)).toBe('1 MB');
		expect(formatTotalSize(1.5 * 1024 ** 2)).toBe('1,5 MB');
		expect(formatTotalSize(1.5 * 1024 ** 3)).toBe('1,5 GB');
		expect(formatTotalSize(2 * 1024 ** 4)).toBe('2 TB');
		expect(formatTotalSize(1500 * 1024 ** 4)).toBe('1.500 TB');
	});

	it('extracts lowercase extensions', () => {
		expect(getFileExtension('Naskah.PDF')).toBe('pdf');
		expect(getFileExtension('Skripsi.Final.docx')).toBe('docx');
		expect(getFileExtension('tanpaekstensi')).toBe('');
	});

	it('validates allowed extension and max size', () => {
		const bigDocx = new File([new Uint8Array(10 * 1024 * 1024 + 1024)], 'skripsi.docx', {
			type: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document'
		});
		expect(
			validateUploadFile(bigDocx, UPLOAD_RULES.naskah.exts, UPLOAD_RULES.naskah.maxBytes, 'File Naskah')
		).toContain('10 MB');

		const pdfNaskah = new File(['%PDF'], 'naskah.pdf', { type: 'application/pdf' });
		expect(
			validateUploadFile(pdfNaskah, UPLOAD_RULES.naskah.exts, UPLOAD_RULES.naskah.maxBytes, 'File Naskah')
		).toContain('.docx');

		// Surat lampiran: gambar atau PDF, dengan batas ukuran yang berbeda.
		const lampiran = UPLOAD_RULES.buktiBayar;
		const docxLampiran = new File(['x'], 'lampiran.docx');
		expect(
			validateUploadFile(docxLampiran, lampiran.exts, lampiran.maxBytes, 'Surat Lampiran')
		).toContain('.jpg, .jpeg, .png, .pdf');

		const overProof = new File([new Uint8Array(650 * 1024)], 'struk.jpeg', {
			type: 'image/jpeg'
		});
		expect(
			validateUploadFile(
				overProof,
				lampiran.exts,
				lampiran.maxBytes,
				'Surat Lampiran',
				lampiran.pdfMaxBytes
			)
		).toContain('600 KB');

		const smallPdf = new File(['%PDF'], 'lampiran.pdf', { type: 'application/pdf' });
		expect(
			validateUploadFile(
				smallPdf,
				lampiran.exts,
				lampiran.maxBytes,
				'Surat Lampiran',
				lampiran.pdfMaxBytes
			)
		).toBeNull();
		const bigPdf = new File([new Uint8Array(5 * 1024 * 1024 + 1)], 'lampiran.pdf', {
			type: 'application/pdf'
		});
		expect(
			validateUploadFile(
				bigPdf,
				lampiran.exts,
				lampiran.maxBytes,
				'Surat Lampiran',
				lampiran.pdfMaxBytes
			)
		).toContain('5 MB');

		const validDocx = new File([new Uint8Array(1024)], 'bab1.docx', {
			type: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document'
		});
		expect(
			validateUploadFile(validDocx, UPLOAD_RULES.naskah.exts, UPLOAD_RULES.naskah.maxBytes, 'File Naskah')
		).toBeNull();

		const validJpg = new File([new Uint8Array(500 * 1024)], 'struk.jpg', { type: 'image/jpeg' });
		expect(
			validateUploadFile(
				validJpg,
				UPLOAD_RULES.buktiBayar.exts,
				UPLOAD_RULES.buktiBayar.maxBytes,
				'Surat Lampiran',
				UPLOAD_RULES.buktiBayar.pdfMaxBytes
			)
		).toBeNull();

		expect(computeScaledDimensions(4000, 3000, 1600)).toEqual({ width: 1600, height: 1200 });
		expect(computeScaledDimensions(1200, 900, 1600)).toEqual({ width: 1200, height: 900 });
	});

	it('returns semantic status metadata and target labels', () => {
		expect(getStatusMeta('Perlu Perbaikan').badgeClass).toBe('badge-fix');
		expect(getStatusMeta('Lulus').badgeClass).toBe('badge-pass');
		expect(getTargetPerbaikanLabel('Bukti_Bayar')).toBe('Surat Lampiran');
		expect(getTargetPerbaikanLabel('Keduanya')).toBe('File Naskah & Surat Lampiran');
	});

	it('groups all 15 UNTARA S1 programs into 4 faculties', () => {
		const allProdi = UNTARA_FACULTIES.flatMap((f) => f.prodi);
		expect(allProdi).toHaveLength(15);

		const grouped = groupProdiByFaculty([...allProdi, 'Prodi Tambahan']);
		expect(grouped).toHaveLength(5);
		expect(grouped[0].faculty).toBe('Fakultas Teknik');
		expect(grouped[0].prodi).toEqual(['Teknologi Informasi', 'Teknik Industri', 'Teknik Sipil']);
		expect(grouped[1].faculty).toBe('Fakultas Ekonomi dan Bisnis');
		expect(grouped[2].faculty).toBe('Fakultas Hukum');
		expect(grouped[3].faculty).toBe('Fakultas Keguruan dan Ilmu Pendidikan (FKIP)');
		expect(grouped[3].prodi).toHaveLength(8);
		expect(grouped[4].faculty).toBe('Program Studi Lainnya');
	});

	it('normalizes, validates, and builds WhatsApp links with contextual message', () => {
		expect(normalizeWhatsapp('+62 812-3456-7890')).toBe('081234567890');
		expect(normalizeWhatsapp('6285211223344')).toBe('085211223344');
		expect(validateWhatsapp('081234567890')).toBeNull();
		expect(validateWhatsapp('12345')).toContain('Indonesia');
		expect(getWhatsappUrl('+62 812-3456-7890')).toBe('https://wa.me/6281234567890');

		const sampleTicket: Ticket = {
			idTiket: 'TRN-20261201-001',
			timestamp: '',
			waktuUpdate: '',
			email: 'mhs@kampus.ac.id',
			nim: '2104010012',
			nama: 'Rina Marlina',
			prodi: 'Teknologi Informasi',
			jenisDokumen: 'Skripsi / Tugas Akhir',
			judulSingkat: 'Edge AI',
			fileNaskahId: '',
			fileBuktiBayarId: '',
			status: 'Perlu Perbaikan',
			targetPerbaikan: 'Naskah',
			jumlahPerbaikan: 0,
			jumlahCek: 0,
			riwayatCek: [],
			skorSimilarity: null,
			fileHasilId: '',
			catatanStaff: 'Cover belum dihapus',
			diprosesOleh: '',
			waktuSelesai: '',
			noWhatsapp: '081234567890'
		};

		const msg = buildTicketWhatsappMessage(sampleTicket, 'https://turnitin.untara.ac.id');
		expect(msg).toContain('TRN-20261201-001');
		expect(msg).toContain('Perlu Perbaikan (File Naskah)');
		expect(msg).toContain('TIDAK PERLU membayar ulang');
		expect(msg).toContain(
			`\n\nSilakan login dengan email *${sampleTicket.email}* di https://turnitin.untara.ac.id`
		);

		const waitingMsg = buildTicketWhatsappMessage({
			...sampleTicket,
			status: 'Menunggu'
		});
		expect(waitingMsg).toContain('Menunggu Antrean');
		expect(waitingMsg).toContain(`\n\nSilakan login ke portal dengan email *${sampleTicket.email}*.`);

		const passMsg = buildTicketWhatsappMessage({
			...sampleTicket,
			status: 'Lulus',
			skorSimilarity: 14
		});
		expect(passMsg).toContain('14%');
		expect(passMsg).toContain('LULUS');

		const revisiOpenTicket: Ticket = {
			...sampleTicket,
			status: 'Revisi',
			jumlahCek: 1,
			skorSimilarity: 32
		};
		expect(canReviseTicket(revisiOpenTicket, 3)).toBe(true);
		expect(getRemainingChecks(revisiOpenTicket, 3)).toBe(2);
		expect(isTicketWaitingStudent(revisiOpenTicket, 3)).toBe(true);
		expect(isTicketClosed(revisiOpenTicket, 3)).toBe(false);
		const revisiOpenMsg = buildTicketWhatsappMessage(revisiOpenTicket, '', 3);
		expect(revisiOpenMsg).toContain('2x kesempatan revisi');
		expect(revisiOpenMsg).toContain('Kirim revisi');

		const revisiExhaustedTicket: Ticket = {
			...sampleTicket,
			status: 'Revisi',
			jumlahCek: 3,
			skorSimilarity: 29
		};
		expect(canReviseTicket(revisiExhaustedTicket, 3)).toBe(false);
		expect(isTicketClosed(revisiExhaustedTicket, 3)).toBe(true);
		const revisiExhaustedMsg = buildTicketWhatsappMessage(revisiExhaustedTicket, '', 3);
		expect(revisiExhaustedMsg).toContain('Ajukan baru');

		const urlWithMsg = getWhatsappUrl(sampleTicket.noWhatsapp, msg);
		expect(urlWithMsg).toContain('https://wa.me/6281234567890?text=');

		const lppmBaru = buildLppmWhatsappMessage(sampleTicket, 'baru', 'https://turnitin.untara.ac.id');
		expect(lppmBaru).toContain('mengajukan cek Turnitin baru');
		expect(lppmBaru).toContain('TRN-20261201-001');
		expect(buildLppmWhatsappMessage(sampleTicket, 'perbaikan')).toContain('perbaikan berkas');
		expect(buildLppmWhatsappMessage(sampleTicket, 'revisi')).toContain('naskah revisi');
		expect(buildLppmWhatsappMessage(sampleTicket, 'tanya')).toContain('menanyakan perkembangan');
	});

	it('formats diagnostic error details and upload progress labels cleanly', () => {
		const err = new ApiClientError('HTTP_ERROR', 'Server error', 'submitTicket', 502);
		expect(err.diagnosticCode).toBe('HTTP_ERROR · HTTP 502 · submitTicket');
		expect(isTechnicalErrorCode('TIMEOUT')).toBe(true);
		expect(isTechnicalErrorCode('VALIDATION_ERROR')).toBe(false);
		expect(getErrorMessage(err)).toBe('Server error');
		expect(getErrorMessage(null, 'Fallback')).toBe('Fallback');
		// Tanpa kemajuan (mode demo): label seperti sebelumnya.
		expect(uploadButtonLabel('reading', 'Kirim')).toBe('Membaca berkas…');
		expect(uploadButtonLabel('uploading', 'Kirim')).toBe('Mengunggah berkas…');
		expect(uploadButtonLabel('slow', 'Kirim')).toBe('Menyimpan ke server…');
		expect(uploadButtonLabel('idle', 'Kirim')).toBe('Kirim');
		// Dengan kemajuan: persentase menunjukkan bahwa prosesnya masih berjalan.
		expect(uploadButtonLabel('uploading', 'Kirim', 0.42)).toBe('Mengunggah… 42%');
		expect(uploadButtonLabel('slow', 'Kirim', 0.4249)).toBe('Mengunggah… 42%');
		expect(uploadButtonLabel('uploading', 'Kirim', 0)).toBe('Mengunggah… 0%');
		expect(uploadButtonLabel('uploading', 'Kirim', 1)).toBe('Menyimpan ke server…');
		expect(uploadButtonLabel('slow', 'Kirim', 1)).toBe('Menyimpan ke server…');
		expect(uploadButtonLabel('idle', 'Kirim', 0.5)).toBe('Kirim');

		// Unduhan cepat tidak berkedip angka; unduhan besar menampilkan data yang sudah diterima.
		expect(downloadButtonLabel(null)).toBe('Mengunduh…');
		expect(downloadButtonLabel(0)).toBe('Mengunduh…');
		expect(downloadButtonLabel(200 * 1024)).toBe('Mengunduh…');
		expect(downloadButtonLabel(4.1 * 1024 * 1024)).toBe('Mengunduh… 4,1 MB');
	});
});
