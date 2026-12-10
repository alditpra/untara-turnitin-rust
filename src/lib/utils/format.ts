import type { FilePayload, TargetPerbaikan, Ticket, TicketStatus } from '#lib/types';

export interface StatusMeta {
	label: TicketStatus;
	badgeClass: string;
	description: string;
}

const STATUS_META_MAP: Record<TicketStatus, StatusMeta> = {
	Menunggu: {
		label: 'Menunggu',
		badgeClass: 'badge-waiting',
		description: 'Dalam antrean verifikasi Admin LPPM'
	},
	Diproses: {
		label: 'Diproses',
		badgeClass: 'badge-processing',
		description: 'Sedang diperiksa oleh Admin LPPM'
	},
	'Perlu Perbaikan': {
		label: 'Perlu Perbaikan',
		badgeClass: 'badge-fix',
		description: 'Perbaiki berkas tanpa membayar ulang'
	},
	Lulus: {
		label: 'Lulus',
		badgeClass: 'badge-pass',
		description: 'Memenuhi batas kelulusan similarity'
	},
	Revisi: {
		label: 'Revisi',
		badgeClass: 'badge-revisi',
		description: 'Melebihi batas similarity'
	},
	Ditolak: {
		label: 'Ditolak',
		badgeClass: 'badge-rejected',
		description: 'Dibatalkan permanen'
	}
};

export function getStatusMeta(status: TicketStatus): StatusMeta {
	return STATUS_META_MAP[status] ?? STATUS_META_MAP.Menunggu;
}

export function getTargetPerbaikanLabel(target: TargetPerbaikan): string {
	switch (target) {
		case 'Naskah':
			return 'File Naskah';
		case 'Bukti_Bayar':
			return 'Surat Lampiran';
		case 'Keduanya':
			return 'File Naskah & Surat Lampiran';
		default:
			return '-';
	}
}

/**
 * Mengembalikan jumlah sisa kesempatan cek (revisi) pada tiket yang sudah dibayar.
 */
export function getRemainingChecks(ticket: Ticket, maksCekPerTiket = 3): number {
	return Math.max(0, maksCekPerTiket - (ticket.jumlahCek || 0));
}

/**
 * Memeriksa apakah tiket berstatus Revisi dan masih memiliki kuota kirim ulang tanpa bayar.
 */
export function canReviseTicket(ticket: Ticket, maksCekPerTiket = 3): boolean {
	return ticket.status === 'Revisi' && getRemainingChecks(ticket, maksCekPerTiket) > 0;
}

/**
 * Memeriksa apakah tiket sedang menunggu tindakan mahasiswa (Perlu Perbaikan atau Revisi berkuota).
 */
export function isTicketWaitingStudent(ticket: Ticket, maksCekPerTiket = 3): boolean {
	return ticket.status === 'Perlu Perbaikan' || canReviseTicket(ticket, maksCekPerTiket);
}

/**
 * Memeriksa apakah siklus hidup tiket sudah selesai permanen (Lulus, Ditolak, atau kuota cek habis).
 */
export function isTicketClosed(ticket: Ticket, maksCekPerTiket = 3): boolean {
	return (
		ticket.status === 'Lulus' ||
		ticket.status === 'Ditolak' ||
		(ticket.status === 'Revisi' && !canReviseTicket(ticket, maksCekPerTiket))
	);
}

export function formatDateTime(iso: string): string {
	if (!iso) return '-';
	const date = new Date(iso);
	if (Number.isNaN(date.getTime())) return iso;
	return new Intl.DateTimeFormat('id-ID', {
		day: '2-digit',
		month: 'short',
		year: 'numeric',
		hour: '2-digit',
		minute: '2-digit'
	}).format(date);
}

export function formatFileSize(bytes: number): string {
	if (bytes < 1024) return `${bytes} B`;
	if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
	return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

/**
 * Ukuran total berkas — ringkasan staf dan pratinjau hapus massal — dengan satu angka
 * desimal bergaya Indonesia. Satuannya naik sampai TB (total seluruh berkas bisa jauh melebihi 1 MB), dan
 * pindah satuan begitu nilainya yang dibulatkan mencapai 1000.
 */
export function formatTotalSize(bytes: number): string {
	if (bytes < 1024) return `${bytes} B`;
	const units = ['KB', 'MB', 'GB', 'TB'];
	let value = bytes / 1024;
	let unit = 0;
	while (unit < units.length - 1 && Math.round(value) >= 1000) {
		value /= 1024;
		unit += 1;
	}
	return `${value.toLocaleString('id-ID', { maximumFractionDigits: 1 })} ${units[unit]}`;
}

export type UploadPhase = 'idle' | 'reading' | 'uploading' | 'slow';

/** Label tombol kirim. Bila kemajuan unggah diketahui, persentase lebih informatif daripada
 *  "menyimpan", karena menunjukkan bahwa prosesnya masih berjalan. */
export function uploadButtonLabel(
	phase: UploadPhase,
	idleLabel: string,
	progress?: number | null
): string {
	if (phase === 'idle') return idleLabel;
	if (phase === 'reading') return 'Membaca berkas…';
	if (typeof progress === 'number') {
		if (progress >= 1) return 'Menyimpan ke server…';
		return `Mengunggah… ${Math.round(progress * 100)}%`;
	}
	return phase === 'uploading' ? 'Mengunggah berkas…' : 'Menyimpan ke server…';
}

/** Label tombol unduh. Jumlah data baru ditampilkan setelah cukup besar, supaya unduhan cepat
 *  tidak berkedip angka. */
export function downloadButtonLabel(loadedBytes?: number | null): string {
	if (!loadedBytes || loadedBytes < 256 * 1024) return 'Mengunduh…';
	return `Mengunduh… ${formatTotalSize(loadedBytes)}`;
}

export async function runWithSlowHint<T>(
	setPhase: (phase: UploadPhase) => void,
	work: () => Promise<T>,
	slowAfterMs = 4000
): Promise<T> {
	setPhase('uploading');
	const timer =
		typeof window !== 'undefined' ? window.setTimeout(() => setPhase('slow'), slowAfterMs) : 0;
	try {
		return await work();
	} finally {
		if (timer) window.clearTimeout(timer);
		setPhase('idle');
	}
}

export function formatRefreshClock(iso: string | null): string {
	if (!iso) return '';
	const date = new Date(iso);
	if (Number.isNaN(date.getTime())) return '';
	return new Intl.DateTimeFormat('id-ID', {
		hour: '2-digit',
		minute: '2-digit'
	}).format(date);
}

export function getErrorMessage(
	err: unknown,
	fallback = 'Terjadi kesalahan. Silakan coba lagi.'
): string {
	if (err instanceof Error && err.message) return err.message;
	if (typeof err === 'object' && err !== null && 'message' in err) {
		const msg = String((err as { message?: unknown }).message || '').trim();
		if (msg) return msg;
	}
	return fallback;
}

export const UPLOAD_RULES = {
	naskah: {
		accept: '.docx,application/vnd.openxmlformats-officedocument.wordprocessingml.document',
		exts: ['docx'],
		maxBytes: 10 * 1024 * 1024,
		helper: 'DOCX · maks 10 MB'
	},
	buktiBayar: {
		accept: '.jpg,.jpeg,.png,.pdf,image/jpeg,image/png,application/pdf',
		exts: ['jpg', 'jpeg', 'png', 'pdf'],
		maxBytes: 600 * 1024,
		rawMaxBytes: 10 * 1024 * 1024,
		// PDF tidak diperkecil di browser, jadi batasnya lebih besar daripada gambar.
		pdfMaxBytes: 5 * 1024 * 1024,
		helper: 'JPG / JPEG / PNG maks 10 MB (diperkecil otomatis), atau PDF maks 5 MB'
	},
	hasilTurnitin: {
		accept: '.pdf,application/pdf',
		exts: ['pdf'],
		maxBytes: 10 * 1024 * 1024,
		helper: 'PDF · maks 10 MB'
	}
} as const;

function formatSizeLimit(bytes: number): string {
	if (bytes >= 1024 * 1024) {
		const mb = bytes / (1024 * 1024);
		return `${Number.isInteger(mb) ? mb : mb.toFixed(1)} MB`;
	}
	return `${Math.round(bytes / 1024)} KB`;
}

export function getFileExtension(fileName: string): string {
	const parts = fileName.split('.');
	return parts.length > 1 ? parts.pop()!.toLowerCase() : '';
}

/** Batas ukuran yang berlaku untuk sebuah berkas: PDF memakai `pdfMaxBytes` bila aturannya
 *  membedakannya (PDF tidak bisa diperkecil di browser). */
function sizeLimitFor(
	file: { name: string },
	maxBytes: number,
	pdfMaxBytes: number | undefined
): number {
	return pdfMaxBytes !== undefined && getFileExtension(file.name) === 'pdf' ? pdfMaxBytes : maxBytes;
}

export function validateUploadFile(
	file: { name: string; size: number },
	allowedExts: readonly string[],
	maxBytes: number,
	label: string,
	pdfMaxBytes?: number
): string | null {
	const ext = getFileExtension(file.name);
	if (!allowedExts.includes(ext)) {
		return `${label} harus berformat ${allowedExts.map((e) => '.' + e).join(', ')}`;
	}
	const limit = sizeLimitFor(file, maxBytes, pdfMaxBytes);
	if (file.size > limit) {
		return `${label} melebihi batas maksimal ${formatSizeLimit(limit)}`;
	}
	return null;
}

/** Validate serialized FilePayload using the same rules as FileDropzone. */
export function validateFilePayload(
	fileObj: Pick<FilePayload, 'fileName' | 'base64' | 'sizeBytes'> | undefined | null,
	allowedExts: readonly string[],
	maxBytes: number,
	label: string,
	pdfMaxBytes?: number
): string | null {
	if (!fileObj || !fileObj.fileName || !fileObj.base64) {
		return `${label} wajib diunggah.`;
	}
	const size = fileObj.sizeBytes || Math.ceil((fileObj.base64.length * 3) / 4);
	return validateUploadFile(
		{ name: fileObj.fileName, size },
		allowedExts,
		maxBytes,
		label,
		pdfMaxBytes
	);
}

export function fileToPayload(file: File): Promise<FilePayload> {
	return new Promise((resolve, reject) => {
		const reader = new FileReader();
		reader.onload = () => {
			const result = String(reader.result || '');
			const commaIndex = result.indexOf(',');
			const base64 = commaIndex >= 0 ? result.slice(commaIndex + 1) : result;
			resolve({
				fileName: file.name,
				mimeType: file.type || 'application/octet-stream',
				base64,
				sizeBytes: file.size
			});
		};
		reader.onerror = () => reject(new Error(`Gagal membaca file ${file.name}`));
		reader.readAsDataURL(file);
	});
}

function base64ToBlob(base64: string, mimeType: string): Blob {
	const binary = atob(base64);
	const len = binary.length;
	const bytes = new Uint8Array(len);
	for (let i = 0; i < len; i++) {
		bytes[i] = binary.charCodeAt(i);
	}
	return new Blob([bytes], { type: mimeType || 'application/octet-stream' });
}

export function base64ToBlobUrl(base64: string, mimeType: string): string {
	return URL.createObjectURL(base64ToBlob(base64, mimeType));
}

export function downloadBlob(blob: Blob, fileName: string): void {
	const url = URL.createObjectURL(blob);
	const anchor = document.createElement('a');
	anchor.href = url;
	anchor.download = fileName;
	document.body.appendChild(anchor);
	anchor.click();
	document.body.removeChild(anchor);
	setTimeout(() => URL.revokeObjectURL(url), 5000);
}

export function triggerBlobDownload(base64: string, mimeType: string, fileName: string): void {
	downloadBlob(base64ToBlob(base64, mimeType), fileName);
}

export interface FacultyGroup {
	faculty: string;
	prodi: string[];
}

export const UNTARA_FACULTIES: FacultyGroup[] = [
	{
		faculty: 'Fakultas Teknik',
		prodi: ['Teknologi Informasi', 'Teknik Industri', 'Teknik Sipil']
	},
	{
		faculty: 'Fakultas Ekonomi dan Bisnis',
		prodi: ['Manajemen', 'Akuntansi', 'Bisnis Digital']
	},
	{
		faculty: 'Fakultas Hukum',
		prodi: ['Hukum']
	},
	{
		faculty: 'Fakultas Keguruan dan Ilmu Pendidikan (FKIP)',
		prodi: [
			'Pendidikan Bahasa & Sastra Indonesia',
			'Pendidikan Bahasa Inggris',
			'Pendidikan Biologi',
			'Pendidikan Fisika',
			'Pendidikan Matematika',
			'Pendidikan Guru Sekolah Dasar (PGSD)',
			'Pendidikan Guru Pendidikan Anak Usia Dini (PGPAUD)',
			'Pendidikan Kepelatihan Olahraga'
		]
	}
];

export function groupProdiByFaculty(prodiList: string[]): FacultyGroup[] {
	const available = new Set(prodiList);
	const matched = new Set<string>();
	const groups: FacultyGroup[] = [];

	for (const group of UNTARA_FACULTIES) {
		const items = group.prodi.filter((p) => available.has(p));
		if (items.length > 0) {
			items.forEach((p) => matched.add(p));
			groups.push({ faculty: group.faculty, prodi: items });
		}
	}

	const others = prodiList.filter((p) => !matched.has(p));
	if (others.length > 0) {
		groups.push({ faculty: 'Program Studi Lainnya', prodi: others });
	}

	return groups;
}

export function normalizeWhatsapp(raw: string): string {
	let cleaned = String(raw || '').replace(/[^\d+]/g, '');
	if (cleaned.startsWith('+62')) {
		cleaned = '0' + cleaned.slice(3);
	} else if (cleaned.startsWith('62')) {
		cleaned = '0' + cleaned.slice(2);
	}
	return cleaned.replace(/\D/g, '');
}

export function validateWhatsapp(raw: string): string | null {
	const normalized = normalizeWhatsapp(raw);
	if (!normalized) {
		return 'Nomor WhatsApp wajib diisi.';
	}
	if (!/^08\d{7,13}$/.test(normalized)) {
		return 'Masukkan nomor WhatsApp aktif Indonesia (contoh: 081234567890).';
	}
	return null;
}

export function getWhatsappUrl(raw: string, message?: string): string | null {
	const normalized = normalizeWhatsapp(raw);
	if (!/^08\d{7,13}$/.test(normalized)) return null;
	const base = `https://wa.me/62${normalized.slice(1)}`;
	if (!message) return base;
	return `${base}?text=${encodeURIComponent(message)}`;
}

export function buildTicketWhatsappMessage(
	ticket: Ticket,
	portalUrl = '',
	maksCekPerTiket = 3
): string {
	const email = ticket.email?.trim() || '';
	const linkSuffix =
		email && portalUrl
			? `\n\nSilakan login dengan email *${email}* di ${portalUrl}`
			: email
				? `\n\nSilakan login ke portal dengan email *${email}*.`
				: portalUrl
					? `\n\nPortal LPPM UNTARA: ${portalUrl}`
					: '';
	const base = `Halo *${ticket.nama}* (${ticket.nim}), terkait pengajuan cek Turnitin *${ticket.idTiket}* (_${ticket.judulSingkat}_) di LPPM UNTARA:`;

	switch (ticket.status) {
		case 'Menunggu':
			return `${base}\n\n- Status: *Menunggu Antrean*\n\nPengajuan Anda sudah tercatat dalam antrean verifikasi Admin LPPM dan akan diproses sesuai urutan masuk.${linkSuffix}`;
		case 'Diproses':
			return `${base}\n\n- Status: *Sedang Diproses*${ticket.diprosesOleh ? ` oleh ${ticket.diprosesOleh}` : ''}\n\nNaskah Anda sedang dicek pada Turnitin. Mohon ditunggu hingga hasil PDF tersedia di portal.${linkSuffix}`;
		case 'Perlu Perbaikan':
			return `${base}\n\n- Status: *Perlu Perbaikan (${getTargetPerbaikanLabel(ticket.targetPerbaikan)})*${ticket.catatanStaff ? `\n- Catatan admin: _${ticket.catatanStaff}_` : ''}\n\n*Penting:* Anda *TIDAK PERLU membayar ulang*. Silakan unggah ulang berkas perbaikan melalui menu *Dokumen -> Perbaiki berkas* di portal.${linkSuffix}`;
		case 'Lulus':
			return `${base}\n\nHasil cek Turnitin telah tersedia:\n- Skor Similarity: *${ticket.skorSimilarity ?? '-'}%*\n- Status: *LULUS*${ticket.catatanStaff ? `\n- Catatan admin: _${ticket.catatanStaff}_` : ''}\n\nSilakan unduh file PDF hasil melalui portal.${linkSuffix}`;
		case 'Revisi': {
			const sisa = getRemainingChecks(ticket, maksCekPerTiket);
			const instruksiRevisi =
				sisa > 0
					? `Anda masih memiliki *${sisa}x kesempatan revisi* (putaran ${ticket.jumlahCek}/${maksCekPerTiket}) *TANPA membayar ulang*. Silakan unduh file PDF hasil melalui portal, perbaiki naskah, lalu klik *Kirim revisi* pada tiket ini.`
					: `Kuota pengecekan untuk tiket ini (${maksCekPerTiket}x cek) telah habis. Silakan unduh file PDF hasil melalui portal, lalu gunakan menu *Ajukan baru* apabila ingin melakukan pengecekan ulang.`;
			return `${base}\n\nHasil cek Turnitin telah tersedia:\n- Skor Similarity: *${ticket.skorSimilarity ?? '-'}%*\n- Status: *REVISI*${ticket.catatanStaff ? `\n- Catatan admin: _${ticket.catatanStaff}_` : ''}\n\n${instruksiRevisi}${linkSuffix}`;
		}
		case 'Ditolak':
			return `${base}\n\n- Status: *Ditolak / Dibatalkan Permanen*${ticket.catatanStaff ? `\n- Alasan: _${ticket.catatanStaff}_` : ''}\n\nJika ingin melakukan pengajuan baru yang sah, silakan akses portal.${linkSuffix}`;
		default:
			return `${base}${linkSuffix}`;
	}
}

export type StudentWhatsappKind = 'baru' | 'perbaikan' | 'revisi' | 'tanya';

export function buildLppmWhatsappMessage(
	ticket: Ticket,
	kind: StudentWhatsappKind,
	portalUrl = ''
): string {
	const intro =
		kind === 'baru'
			? 'saya telah mengajukan cek Turnitin baru'
			: kind === 'perbaikan'
				? 'saya telah mengunggah *perbaikan berkas*'
				: kind === 'revisi'
					? `saya telah mengirim *naskah revisi* (cek ke-${ticket.jumlahCek + 1})`
					: `saya ingin menanyakan perkembangan pengajuan cek Turnitin (status saat ini: *${ticket.status}*)`;
	const closing =
		kind === 'perbaikan'
			? 'Mohon berkenan untuk dicek kembali.'
			: kind === 'revisi'
				? 'Mohon berkenan untuk dicek ulang pada Turnitin.'
				: kind === 'tanya'
					? 'Mohon informasinya. Terima kasih.'
					: 'Mohon berkenan untuk diproses sesuai antrean.';
	const portalLine = portalUrl ? `\n\nPortal: ${portalUrl}` : '';

	return (
		`Halo Admin LPPM UNTARA, ${intro}:\n\n` +
		`- ID Tiket: *${ticket.idTiket}*\n` +
		`- Nama / NIM: *${ticket.nama}* (${ticket.nim} · ${ticket.prodi})\n` +
		`- Dokumen: ${ticket.jenisDokumen} — _${ticket.judulSingkat}_\n\n` +
		`${closing}${kind === 'tanya' ? '' : ' Terima kasih.'}${portalLine}`
	);
}
