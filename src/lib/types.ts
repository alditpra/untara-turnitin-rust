export type AppRole = 'student' | 'onboarding' | 'staff';

export type TicketStatus =
	| 'Menunggu'
	| 'Diproses'
	| 'Perlu Perbaikan'
	| 'Lulus'
	| 'Revisi'
	| 'Ditolak';

export type TargetPerbaikan = '' | 'Naskah' | 'Bukti_Bayar' | 'Keduanya';

export interface AuthUser {
	email: string;
	name: string;
	picture?: string;
	staffRole?: string;
}

export interface StudentProfile {
	email: string;
	nim: string;
	namaLengkap: string;
	prodi: string;
	noWhatsapp: string;
}

export interface PortalSettings {
	batasLulusSimilarity: number;
	maksAntreanAktif: number;
	maksCekPerTiket: number;
	whatsappLppm: string;
	daftarProdi: string[];
	daftarJenisDokumen: string[];
	daftarAlasanPerbaikanNaskah: string[];
	daftarAlasanPerbaikanBayar: string[];
	daftarAlasanTolakPermanen: string[];
}

export interface TurnitinCheckRecord {
	putaran: number;
	waktuCek: string;
	skorSimilarity: number;
	status: 'Lulus' | 'Revisi';
	fileNaskahId: string;
	fileHasilId: string;
	catatanStaff: string;
	diprosesOleh: string;
}

export interface Ticket {
	idTiket: string;
	timestamp: string;
	waktuUpdate: string;
	email: string;
	nim: string;
	nama: string;
	prodi: string;
	jenisDokumen: string;
	judulSingkat: string;
	fileNaskahId: string;
	fileBuktiBayarId: string;
	status: TicketStatus;
	targetPerbaikan: TargetPerbaikan;
	jumlahPerbaikan: number;
	jumlahCek: number;
	riwayatCek: TurnitinCheckRecord[];
	skorSimilarity: number | null;
	fileHasilId: string;
	catatanStaff: string;
	diprosesOleh: string;
	waktuSelesai: string;
	noWhatsapp: string;
}

export interface BootstrapData {
	role: AppRole;
	user: AuthUser;
	profile: StudentProfile | null;
	settings: PortalSettings;
	tickets: Ticket[];
	/** Hanya untuk staf: total ukuran semua berkas yang tersimpan di server, dalam byte. */
	storageBytes?: number;
}

export interface HistoryPageResponse {
	items: Ticket[];
	page: number;
	pageSize: number;
	totalItems: number;
	totalPages: number;
}

export interface FilePayload {
	fileName: string;
	mimeType: string;
	base64: string;
	sizeBytes: number;
}

export interface FileBlobResponse {
	base64: string;
	mimeType: string;
	fileName: string;
}

export interface DeleteTicketResponse {
	ticketId: string;
	deletedFiles: number;
	deletedBytes: number;
}

/** Saringan riwayat admin; field-nya sama dengan yang dikirim ke `getHistory`. */
export interface HistoryFilterParams {
	search?: string;
	status?: string;
	prodi?: string;
	tanggalDari?: string;
	tanggalSampai?: string;
}

/** Hasil `previewDeleteHistory`: apa yang akan terhapus menurut saringan riwayat. */
export interface DeleteHistoryPreview {
	tickets: number;
	files: number;
	bytes: number;
}

/** Hasil `deleteHistory`: apa yang terhapus. */
export interface DeleteHistoryResult {
	deletedTickets: number;
	deletedFiles: number;
	bytes: number;
}

export interface ApiErrorInfo {
	code: string;
	message: string;
}

export type StudentTab = 'dokumen' | 'ajukan';
export type StaffTab = 'antrean' | 'perbaikan' | 'riwayat';
export type DemoPersona = 'student' | 'onboarding' | 'staff';
