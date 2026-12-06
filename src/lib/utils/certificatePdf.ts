import { PDFDocument, StandardFonts, rgb, type PDFFont, type PDFImage, type PDFPage } from 'pdf-lib';
import logoUrl from '#lib/assets/Logo_universitas_tangerang_raya.png';
import type { Ticket } from '#lib/types';

const A4_WIDTH = 595.28;
const A4_HEIGHT = 841.89;
const MARGIN_X = 56;
const CONTENT_WIDTH = A4_WIDTH - MARGIN_X * 2;

const ROMAN_MONTHS = [
	'I',
	'II',
	'III',
	'IV',
	'V',
	'VI',
	'VII',
	'VIII',
	'IX',
	'X',
	'XI',
	'XII'
] as const;

const ID_MONTHS = [
	'Januari',
	'Februari',
	'Maret',
	'April',
	'Mei',
	'Juni',
	'Juli',
	'Agustus',
	'September',
	'Oktober',
	'November',
	'Desember'
] as const;

const DEFAULT_SIGNER_NAME = 'Siffa A F Ramadhani';
const DEFAULT_SIGNER_TITLE = 'Admin LPPM';

export interface CertificatePdfOptions {
	batasLulusSimilarity?: number;
	logoBytes?: Uint8Array | ArrayBuffer;
	issuedAt?: Date;
	signerName?: string;
	signerTitle?: string;
}

/**
 * Standard PDF Type-1 fonts use WinAnsi encoding; normalize curly quotes, dashes,
 * and non-WinAnsi characters so unexpected student input never breaks PDF generation.
 */
export function sanitizeForWinAnsi(input: string): string {
	return String(input || '')
		.replace(/[\u2018\u2019\u201A]/g, "'")
		.replace(/[\u201C\u201D\u201E]/g, '"')
		.replace(/[\u2013\u2014\u2212]/g, '-')
		.replace(/\u2026/g, '...')
		.replace(/\u2264/g, '<=')
		.replace(/\u2265/g, '>=')
		.replace(/[\u00A0\u200B-\u200D\uFEFF]/g, ' ')
		.replace(/[^\x20-\x7E\xA1-\xFF]/g, '')
		.replace(/\s+/g, ' ')
		.trim();
}

function getTicketCompletionDate(ticket: Ticket, fallback = new Date()): Date {
	const raw = ticket.waktuSelesai || ticket.waktuUpdate || ticket.timestamp;
	if (raw) {
		const parsed = new Date(raw);
		if (!Number.isNaN(parsed.getTime())) return parsed;
	}
	return fallback;
}

function getJakartaDateParts(date: Date): { day: number; month: number; year: number } {
	const parts = new Intl.DateTimeFormat('en-US', {
		timeZone: 'Asia/Jakarta',
		year: 'numeric',
		month: 'numeric',
		day: 'numeric'
	}).formatToParts(date);

	const lookup = (type: Intl.DateTimeFormatPartTypes) =>
		Number(parts.find((p) => p.type === type)?.value ?? 0);

	return {
		day: lookup('day') || date.getDate(),
		month: lookup('month') || date.getMonth() + 1,
		year: lookup('year') || date.getFullYear()
	};
}

export function formatIndonesianLongDate(date: Date): string {
	const { day, month, year } = getJakartaDateParts(date);
	const monthName = ID_MONTHS[month - 1] ?? '';
	return `${day} ${monthName} ${year}`;
}

export function buildCertificateNumber(ticket: Ticket, fallbackDate = new Date()): string {
	const date = getTicketCompletionDate(ticket, fallbackDate);
	const { month, year } = getJakartaDateParts(date);
	const romanMonth = ROMAN_MONTHS[month - 1] ?? 'I';
	const match = ticket.idTiket.match(/(\d+)$/);
	const seq = match ? match[1] : sanitizeForWinAnsi(ticket.idTiket) || '001';
	return `${seq}/SKT-LPPM/UNTARA/${romanMonth}/${year}`;
}

export function buildCertificateFileName(ticket: Ticket): string {
	const safeName = sanitizeForWinAnsi(ticket.nama)
		.replace(/[^a-zA-Z0-9]+/g, '_')
		.replace(/^_+|_+$/g, '')
		.slice(0, 32);
	const safeNim = sanitizeForWinAnsi(ticket.nim).replace(/[^a-zA-Z0-9-]+/g, '');
	const safeId = sanitizeForWinAnsi(ticket.idTiket).replace(/[^a-zA-Z0-9-]+/g, '');
	return `SURAT_KETERANGAN_TURNITIN_${safeNim || 'MHS'}_${safeName || 'MAHASISWA'}_${safeId || 'TIKET'}.pdf`;
}

function wrapText(text: string, font: PDFFont, fontSize: number, maxWidth: number): string[] {
	const clean = sanitizeForWinAnsi(text);
	if (!clean) return ['-'];

	const words = clean.split(' ');
	const lines: string[] = [];
	let current = '';

	for (const word of words) {
		const candidate = current ? `${current} ${word}` : word;
		if (font.widthOfTextAtSize(candidate, fontSize) <= maxWidth) {
			current = candidate;
			continue;
		}
		if (current) {
			lines.push(current);
			current = '';
		}
		if (font.widthOfTextAtSize(word, fontSize) <= maxWidth) {
			current = word;
			continue;
		}
		// Break exceptionally long unbroken tokens (e.g. URLs or long codes)
		let chunk = '';
		for (const ch of word) {
			if (font.widthOfTextAtSize(chunk + ch, fontSize) <= maxWidth) {
				chunk += ch;
			} else {
				if (chunk) lines.push(chunk);
				chunk = ch;
			}
		}
		current = chunk;
	}

	if (current) lines.push(current);
	return lines.length > 0 ? lines : ['-'];
}

function drawCenteredText(
	page: PDFPage,
	text: string,
	font: PDFFont,
	size: number,
	y: number,
	centerX: number,
	color = rgb(0.08, 0.09, 0.12)
): number {
	const clean = sanitizeForWinAnsi(text);
	const width = font.widthOfTextAtSize(clean, size);
	page.drawText(clean, {
		x: centerX - width / 2,
		y,
		size,
		font,
		color
	});
	return width;
}

async function resolveLogoImage(
	pdfDoc: PDFDocument,
	providedBytes?: Uint8Array | ArrayBuffer
): Promise<PDFImage | null> {
	try {
		if (providedBytes) {
			return await pdfDoc.embedPng(providedBytes);
		}
		if (typeof fetch !== 'function' || typeof window === 'undefined') {
			return null;
		}
		const res = await fetch(logoUrl);
		if (!res.ok) return null;
		const buf = await res.arrayBuffer();
		return await pdfDoc.embedPng(buf);
	} catch {
		return null;
	}
}

export async function generateCertificatePdf(
	ticket: Ticket,
	options: CertificatePdfOptions = {}
): Promise<Uint8Array> {
	const pdfDoc = await PDFDocument.create();
	const completionDate = getTicketCompletionDate(ticket, options.issuedAt ?? new Date());
	const formattedDate = formatIndonesianLongDate(completionDate);
	const nomorSurat = buildCertificateNumber(ticket, completionDate);
	const batasLulus = options.batasLulusSimilarity ?? 25;
	const skorText = ticket.skorSimilarity !== null ? `${ticket.skorSimilarity}%` : '-';

	pdfDoc.setTitle(`Surat Keterangan Hasil Uji Turnitin - ${sanitizeForWinAnsi(ticket.nama)}`);
	pdfDoc.setSubject(`Surat Keterangan Lulus Cek Similaritas (${ticket.idTiket})`);
	pdfDoc.setCreator('Portal Layanan Cek Turnitin LPPM UNTARA');

	const page = pdfDoc.addPage([A4_WIDTH, A4_HEIGHT]);
	const fontRegular = await pdfDoc.embedFont(StandardFonts.TimesRoman);
	const fontBold = await pdfDoc.embedFont(StandardFonts.TimesRomanBold);
	const fontItalic = await pdfDoc.embedFont(StandardFonts.TimesRomanItalic);
	const fontSans = await pdfDoc.embedFont(StandardFonts.Helvetica);

	const inkPrimary = rgb(0.07, 0.09, 0.13);
	const inkSecondary = rgb(0.24, 0.28, 0.35);
	const inkMuted = rgb(0.42, 0.46, 0.53);
	const passColor = rgb(0.08, 0.45, 0.24);
	const ruleColor = rgb(0.12, 0.16, 0.24);

	// 1. Kop Surat (Logo + Header Institusi)
	const topY = A4_HEIGHT - 46;
	const logoImage = await resolveLogoImage(pdfDoc, options.logoBytes);
	const logoSlotWidth = logoImage ? 72 : 0;

	if (logoImage) {
		const logoHeight = 68;
		const logoWidth = (logoImage.width / logoImage.height) * logoHeight;
		page.drawImage(logoImage, {
			x: MARGIN_X,
			y: topY - logoHeight + 4,
			width: logoWidth,
			height: logoHeight
		});
	}

	const headerCenterX = logoImage
		? MARGIN_X + logoSlotWidth + (CONTENT_WIDTH - logoSlotWidth) / 2
		: A4_WIDTH / 2;

	drawCenteredText(page, 'UNIVERSITAS TANGERANG RAYA (UNTARA)', fontBold, 13.5, topY - 12, headerCenterX, inkPrimary);
	drawCenteredText(
		page,
		'LEMBAGA PENELITIAN DAN PENGABDIAN KEPADA MASYARAKAT (LPPM)',
		fontBold,
		10,
		topY - 29,
		headerCenterX,
		inkPrimary
	);
	drawCenteredText(
		page,
		'Layanan Pemeriksaan Kemiripan Naskah Karya Ilmiah (Turnitin)',
		fontItalic,
		9.5,
		topY - 45,
		headerCenterX,
		inkSecondary
	);

	// Double rule kop surat
	const kopLineY = topY - 70;
	page.drawLine({
		start: { x: MARGIN_X, y: kopLineY },
		end: { x: A4_WIDTH - MARGIN_X, y: kopLineY },
		thickness: 2,
		color: ruleColor
	});
	page.drawLine({
		start: { x: MARGIN_X, y: kopLineY - 3 },
		end: { x: A4_WIDTH - MARGIN_X, y: kopLineY - 3 },
		thickness: 0.75,
		color: ruleColor
	});

	// 2. Judul & Nomor Surat
	let y = kopLineY - 32;
	const titleText = 'SURAT KETERANGAN HASIL UJI SIMILARITAS';
	const titleWidth = drawCenteredText(page, titleText, fontBold, 12.5, y, A4_WIDTH / 2, inkPrimary);
	page.drawLine({
		start: { x: A4_WIDTH / 2 - titleWidth / 2, y: y - 2.5 },
		end: { x: A4_WIDTH / 2 + titleWidth / 2, y: y - 2.5 },
		thickness: 0.9,
		color: inkPrimary
	});

	y -= 17;
	drawCenteredText(page, `Nomor: ${nomorSurat}`, fontRegular, 10.5, y, A4_WIDTH / 2, inkSecondary);

	// 3. Paragraf Pembuka
	y -= 32;
	const bodySize = 11;
	const bodyLineHeight = 16.5;
	const introParagraph =
		'Yang bertanda tangan di bawah ini, Lembaga Penelitian dan Pengabdian kepada Masyarakat (LPPM) Universitas Tangerang Raya, dengan ini menerangkan bahwa naskah karya ilmiah berikut:';

	for (const line of wrapText(introParagraph, fontRegular, bodySize, CONTENT_WIDTH)) {
		page.drawText(line, { x: MARGIN_X, y, size: bodySize, font: fontRegular, color: inkPrimary });
		y -= bodyLineHeight;
	}

	// 4. Data Mahasiswa & Naskah
	y -= 8;
	const labelX = MARGIN_X + 10;
	const colonX = MARGIN_X + 132;
	const valueX = MARGIN_X + 144;
	const valueMaxWidth = A4_WIDTH - MARGIN_X - valueX;

	const fields: Array<{ label: string; value: string; bold?: boolean }> = [
		{ label: 'Nama Lengkap', value: ticket.nama, bold: true },
		{ label: 'NIM', value: ticket.nim },
		{ label: 'Program Studi', value: ticket.prodi },
		{ label: 'Jenis Dokumen', value: ticket.jenisDokumen },
		{ label: 'Judul Naskah', value: ticket.judulSingkat },
		{ label: 'ID Tiket Layanan', value: ticket.idTiket },
		{ label: 'Tanggal Pemeriksaan', value: formattedDate }
	];

	for (const field of fields) {
		page.drawText(field.label, {
			x: labelX,
			y,
			size: bodySize,
			font: fontRegular,
			color: inkSecondary
		});
		page.drawText(':', {
			x: colonX,
			y,
			size: bodySize,
			font: fontRegular,
			color: inkSecondary
		});

		const valueFont = field.bold ? fontBold : fontRegular;
		const valueLines = wrapText(field.value, valueFont, bodySize, valueMaxWidth);
		for (const line of valueLines) {
			page.drawText(line, {
				x: valueX,
				y,
				size: bodySize,
				font: valueFont,
				color: inkPrimary
			});
			y -= bodyLineHeight;
		}
		y -= 2;
	}

	// 5. Kalimat Pengantar Hasil + Kotak Ringkasan
	y -= 8;
	const resultIntro =
		'Telah dilakukan pemeriksaan tingkat kemiripan naskah (similarity check) menggunakan perangkat lunak Turnitin dengan hasil sebagai berikut:';
	for (const line of wrapText(resultIntro, fontRegular, bodySize, CONTENT_WIDTH)) {
		page.drawText(line, { x: MARGIN_X, y, size: bodySize, font: fontRegular, color: inkPrimary });
		y -= bodyLineHeight;
	}

	y -= 8;
	const boxHeight = 65;
	const boxY = y - boxHeight + 12;
	page.drawRectangle({
		x: MARGIN_X,
		y: boxY,
		width: CONTENT_WIDTH,
		height: boxHeight,
		color: rgb(0.97, 0.98, 0.99),
		borderColor: rgb(0.78, 0.83, 0.88),
		borderWidth: 1
	});
	// Accent bar on the left edge of the result box
	page.drawRectangle({
		x: MARGIN_X,
		y: boxY,
		width: 4,
		height: boxHeight,
		color: passColor
	});

	const boxRows: Array<{ label: string; value: string; highlight?: boolean }> = [
		{ label: 'Skor Similarity', value: skorText, highlight: true },
		{ label: 'Batas Maksimal Kelulusan', value: `${batasLulus}%` },
		{ label: 'Status Kelayakan', value: 'LULUS (MEMENUHI SYARAT)', highlight: true }
	];

	let boxTextY = boxY + boxHeight - 20;
	for (const row of boxRows) {
		page.drawText(row.label, {
			x: MARGIN_X + 16,
			y: boxTextY,
			size: 10.5,
			font: fontRegular,
			color: inkSecondary
		});
		page.drawText(':', {
			x: MARGIN_X + 160,
			y: boxTextY,
			size: 10.5,
			font: fontRegular,
			color: inkSecondary
		});
		page.drawText(sanitizeForWinAnsi(row.value), {
			x: MARGIN_X + 172,
			y: boxTextY,
			size: 10.5,
			font: row.highlight ? fontBold : fontRegular,
			color: row.highlight ? passColor : inkPrimary
		});
		boxTextY -= 17;
	}

	// 6. Paragraf Penutup
	y = boxY - 24;
	const closingParagraphs = [
		'Berdasarkan hasil pemeriksaan tersebut, naskah karya ilmiah yang bersangkutan dinyatakan telah memenuhi standar ambang batas tingkat kemiripan yang ditetapkan oleh LPPM Universitas Tangerang Raya.',
		'Demikian surat keterangan ini dibuat dengan sebenarnya untuk dapat dipergunakan sebagaimana mestinya.'
	];

	for (const paragraph of closingParagraphs) {
		for (const line of wrapText(paragraph, fontRegular, bodySize, CONTENT_WIDTH)) {
			page.drawText(line, { x: MARGIN_X, y, size: bodySize, font: fontRegular, color: inkPrimary });
			y -= bodyLineHeight;
		}
		y -= 8;
	}

	// 7. Blok Tanda Tangan (kanan bawah, selalu di bawah paragraf penutup & di atas footer)
	const sigX = A4_WIDTH - MARGIN_X - 210;
	const sigY = Math.max(134, Math.min(y - 12, 220));
	const sigGap = sigY < 158 ? 56 : 76;

	const signerName = sanitizeForWinAnsi(options.signerName || DEFAULT_SIGNER_NAME);
	const signerTitle = sanitizeForWinAnsi(options.signerTitle || DEFAULT_SIGNER_TITLE);

	page.drawText(`Tangerang, ${formattedDate}`, {
		x: sigX,
		y: sigY,
		size: 10.5,
		font: fontRegular,
		color: inkPrimary
	});
	page.drawText(`${signerTitle} Universitas Tangerang Raya,`, {
		x: sigX,
		y: sigY - 15,
		size: 10.5,
		font: fontRegular,
		color: inkPrimary
	});

	const nameY = Math.max(76, sigY - sigGap);
	page.drawText(signerName, {
		x: sigX,
		y: nameY,
		size: 10.5,
		font: fontBold,
		color: inkPrimary
	});
	const nameWidth = Math.max(140, fontBold.widthOfTextAtSize(signerName, 10.5));
	page.drawLine({
		start: { x: sigX, y: nameY - 2.5 },
		end: { x: sigX + nameWidth, y: nameY - 2.5 },
		thickness: 0.75,
		color: inkPrimary
	});
	page.drawText('Lembaga Penelitian dan Pengabdian kepada Masyarakat', {
		x: sigX,
		y: nameY - 14,
		size: 8.5,
		font: fontItalic,
		color: inkMuted
	});

	// 8. Footer verifikasi portal
	page.drawLine({
		start: { x: MARGIN_X, y: 54 },
		end: { x: A4_WIDTH - MARGIN_X, y: 54 },
		thickness: 0.5,
		color: rgb(0.84, 0.87, 0.91)
	});
	page.drawText(
		sanitizeForWinAnsi(
			`Dicetak melalui Portal Layanan Cek Turnitin LPPM UNTARA · Tiket ${ticket.idTiket} · Skor Similarity ${skorText}`
		),
		{
			x: MARGIN_X,
			y: 40,
			size: 8,
			font: fontSans,
			color: inkMuted
		}
	);

	return await pdfDoc.save();
}
