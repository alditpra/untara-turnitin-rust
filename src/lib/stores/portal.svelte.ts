import { ApiClientError, callPortalApi, isTechnicalErrorCode } from '#lib/api/client';
import { buildDemoToken, resetDemoDb } from '#lib/api/mockBackend';
import { toast } from '#lib/stores/toast.svelte';
	import type {
	AppRole,
	AuthUser,
	BootstrapData,
	DeleteHistoryPreview,
	DeleteHistoryResult,
	DeleteTicketResponse,
	DemoPersona,
	FileBlobResponse,
	FilePayload,
	HistoryFilterParams,
	HistoryPageResponse,
	PortalSettings,
	StaffTab,
	StudentProfile,
	StudentTab,
	TargetPerbaikan,
	Ticket
} from '#lib/types';
import { isTicketClosed, triggerBlobDownload } from '#lib/utils/format';

const SESSION_TOKEN_KEY = 'lppm_turnitin_session_token_v1';

class PortalStore {
	idToken = $state<string | null>(null);
	isBootstrapping = $state(false);
	isRefreshing = $state(false);
	busyActionKey = $state<string | null>(null);
	tokenExpired = $state(false);
	authError = $state<string | null>(null);
	authErrorCode = $state<string | null>(null);
	lastRefreshedAt = $state<string | null>(null);
	refreshError = $state<{ message: string; code?: string } | null>(null);

	role = $state<AppRole | null>(null);
	user = $state<AuthUser | null>(null);
	profile = $state<StudentProfile | null>(null);
	settings = $state<PortalSettings | null>(null);
	tickets = $state<Ticket[]>([]);
	/** Total ukuran semua berkas di server (byte); hanya diisi untuk staf. */
	storageBytes = $state(0);

	historyPage = $state<HistoryPageResponse | null>(null);
	historyLoading = $state(false);
	historyError = $state<string | null>(null);
	historyVersion = $state(0);
	private historyReqSeq = 0;
	private authReqSeq = 0;
	private lastHistoryParams = {
		page: 1,
		pageSize: 20,
		search: '',
		status: 'ALL',
		prodi: 'ALL',
		tanggalDari: '',
		tanggalSampai: ''
	};

	studentTab = $state<StudentTab>('dokumen');
	staffTab = $state<StaffTab>('antrean');
	profileSheetOpen = $state(false);

	get isAuthenticated(): boolean {
		return Boolean(this.idToken && this.role && this.user);
	}

	get activeStudentQueueCount(): number {
		return this.tickets.filter((t) => t.status === 'Menunggu' || t.status === 'Diproses').length;
	}

	restoreSession(): void {
		if (typeof sessionStorage === 'undefined') return;
		const saved = sessionStorage.getItem(SESSION_TOKEN_KEY);
		if (saved) {
			void this.loginWithToken(saved, { silent: true });
		}
	}

	private persistToken(token: string | null) {
		if (typeof sessionStorage === 'undefined') return;
		if (token) {
			sessionStorage.setItem(SESSION_TOKEN_KEY, token);
		} else {
			sessionStorage.removeItem(SESSION_TOKEN_KEY);
		}
	}

	private applyBootstrap(data: BootstrapData) {
		this.role = data.role;
		this.user = data.user;
		this.profile = data.profile;
		this.settings = data.settings;
		this.tickets = data.tickets;
		this.storageBytes = data.storageBytes ?? 0;
		this.lastRefreshedAt = new Date().toISOString();
		this.refreshError = null;
		this.tokenExpired = false;
		this.authError = null;
		this.authErrorCode = null;
	}

	private notifyApiError(err: unknown, fallbackMsg: string): void {
		if (err instanceof ApiClientError) {
			if (err.code === 'TOKEN_EXPIRED') {
				this.tokenExpired = true;
				toast.warning('Sesi Google kedaluwarsa', 'Silakan masuk ulang 1 klik untuk melanjutkan.');
				return;
			}
			const detailCode = isTechnicalErrorCode(err.code) ? err.diagnosticCode : undefined;
			toast.error(fallbackMsg, err.message, detailCode);
			return;
		}
		const message = err instanceof Error ? err.message : fallbackMsg;
		toast.error(fallbackMsg, message);
	}

	private handleApiError(err: unknown, fallbackMsg: string): never {
		this.notifyApiError(err, fallbackMsg);
		throw err;
	}

	async loginWithToken(token: string, options: { silent?: boolean } = {}): Promise<void> {
		const seq = ++this.authReqSeq;
		this.isBootstrapping = !this.isAuthenticated;
		this.authError = null;
		this.authErrorCode = null;
		try {
			const data = await callPortalApi<BootstrapData>('getBootstrap', token);
			if (seq !== this.authReqSeq) return;
			this.idToken = token;
			this.persistToken(token);
			const wasExpired = this.tokenExpired;
			this.applyBootstrap(data);
			if (wasExpired) {
				if (data.role === 'staff') {
					this.historyVersion += 1;
				}
				toast.success('Sesi diperbarui', 'Anda dapat melanjutkan pekerjaan.');
			} else if (!options.silent) {
				toast.success('Berhasil masuk', `Selamat datang, ${data.user.name}`);
			}
		} catch (err) {
			if (seq !== this.authReqSeq) return;
			const msg = err instanceof Error ? err.message : 'Gagal masuk ke portal.';
			const detailCode =
				err instanceof ApiClientError && isTechnicalErrorCode(err.code) ? err.diagnosticCode : null;
			if (err instanceof ApiClientError && err.code === 'TOKEN_EXPIRED' && this.isAuthenticated) {
				this.tokenExpired = true;
			} else {
				this.idToken = null;
				this.persistToken(null);
				this.authError = msg;
				this.authErrorCode = detailCode;
				if (!options.silent) {
					toast.error('Autentikasi gagal', msg, detailCode ?? undefined);
				}
			}
		} finally {
			if (seq === this.authReqSeq) {
				this.isBootstrapping = false;
			}
		}
	}

	async loginDemo(persona: DemoPersona): Promise<void> {
		const token = buildDemoToken(persona);
		this.studentTab = 'dokumen';
		this.staffTab = 'antrean';
		this.profileSheetOpen = false;
		await this.loginWithToken(token);
	}

	resetDemo(): void {
		resetDemoDb();
		this.logout();
		toast.info('Data demo direset', 'Database simulasi dikembalikan ke kondisi awal.');
	}

	logout(): void {
		this.authReqSeq++;
		this.isBootstrapping = false;
		this.idToken = null;
		this.role = null;
		this.user = null;
		this.profile = null;
		this.settings = null;
		this.tickets = [];
		this.storageBytes = 0;
		this.historyPage = null;
		this.historyLoading = false;
		this.historyError = null;
		this.tokenExpired = false;
		this.authError = null;
		this.authErrorCode = null;
		this.lastRefreshedAt = null;
		this.refreshError = null;
		this.studentTab = 'dokumen';
		this.staffTab = 'antrean';
		this.profileSheetOpen = false;
		this.persistToken(null);
		if (typeof window !== 'undefined' && window.google?.accounts?.id) {
			window.google.accounts.id.disableAutoSelect();
		}
	}

	async refresh(): Promise<void> {
		if (!this.idToken || this.isRefreshing) return;
		this.isRefreshing = true;
		this.refreshError = null;
		try {
			const data = await callPortalApi<BootstrapData>('getBootstrap', this.idToken);
			this.applyBootstrap(data);
			if (this.role === 'staff' && this.staffTab === 'riwayat') {
				await this.loadHistory(this.lastHistoryParams);
			} else {
				this.historyPage = null;
			}
		} catch (err) {
			const msg = err instanceof Error ? err.message : 'Gagal memuat ulang data dari server LPPM.';
			const code =
				err instanceof ApiClientError && isTechnicalErrorCode(err.code) ? err.diagnosticCode : undefined;
			this.refreshError = { message: msg, code };
			this.notifyApiError(err, 'Gagal memuat ulang data');
		} finally {
			this.isRefreshing = false;
		}
	}

	async loadHistory(
		params: Partial<{
			page: number;
			pageSize: number;
			search: string;
			status: string;
			prodi: string;
			tanggalDari: string;
			tanggalSampai: string;
		}> = {}
	): Promise<void> {
		if (!this.idToken || this.role !== 'staff') return;
		const query = {
			page: params.page ?? 1,
			pageSize: params.pageSize ?? 20,
			search: params.search ?? '',
			status: params.status ?? 'ALL',
			prodi: params.prodi ?? 'ALL',
			tanggalDari: params.tanggalDari ?? '',
			tanggalSampai: params.tanggalSampai ?? ''
		};
		this.lastHistoryParams = query;
		const seq = ++this.historyReqSeq;
		this.historyLoading = true;
		this.historyError = null;

		try {
			const res = await callPortalApi<HistoryPageResponse>('getHistory', this.idToken, query);
			if (seq === this.historyReqSeq) {
				this.historyPage = res;
			}
		} catch (err) {
			if (seq !== this.historyReqSeq) return;
			if (err instanceof ApiClientError && err.code === 'TOKEN_EXPIRED') {
				this.tokenExpired = true;
				toast.warning('Sesi Google kedaluwarsa', 'Silakan masuk ulang 1 klik untuk melanjutkan.');
				return;
			}
			const msg = err instanceof Error ? err.message : 'Gagal memuat riwayat.';
			const detail =
				err instanceof ApiClientError && isTechnicalErrorCode(err.code)
					? ` [${err.diagnosticCode}]`
					: '';
			this.historyError = `${msg}${detail}`;
		} finally {
			if (seq === this.historyReqSeq) {
				this.historyLoading = false;
			}
		}
	}

	async saveProfile(payload: {
		namaLengkap: string;
		nim: string;
		prodi: string;
		noWhatsapp: string;
	}): Promise<void> {
		if (!this.idToken) return;
		const isUpdate = this.role === 'student';
		this.busyActionKey = 'saveProfile';
		try {
			const data = await callPortalApi<BootstrapData>('saveProfile', this.idToken, payload);
			this.applyBootstrap(data);
			toast.success(
				isUpdate ? 'Profil diperbarui' : 'Profil tersimpan',
				isUpdate
					? 'Perubahan data akademik dan WhatsApp berhasil disimpan.'
					: 'Selamat datang di Portal Cek Turnitin LPPM.'
			);
		} catch (err) {
			this.handleApiError(err, 'Gagal menyimpan profil');
		} finally {
			this.busyActionKey = null;
		}
	}

	async submitTicket(payload: {
		jenisDokumen: string;
		judulSingkat: string;
		naskah: FilePayload;
		buktiBayar: FilePayload;
	}): Promise<Ticket> {
		if (!this.idToken) throw new Error('Belum login');
		this.busyActionKey = 'submitTicket';
		try {
			const res = await callPortalApi<{ ticket: Ticket }>('submitTicket', this.idToken, payload);
			this.tickets = [res.ticket, ...this.tickets];
			this.studentTab = 'dokumen';
			toast.success('Pengajuan terkirim', `Tiket ${res.ticket.idTiket} masuk ke antrean.`);
			return res.ticket;
		} catch (err) {
			this.handleApiError(err, 'Gagal mengirim pengajuan');
		} finally {
			this.busyActionKey = null;
		}
	}

	async submitFix(payload: {
		ticketId: string;
		naskah?: FilePayload;
		buktiBayar?: FilePayload;
	}): Promise<Ticket> {
		if (!this.idToken) throw new Error('Belum login');
		this.busyActionKey = `submitFix:${payload.ticketId}`;
		try {
			const res = await callPortalApi<{ ticket: Ticket }>('submitFix', this.idToken, payload);
			this.upsertTicket(res.ticket);
			toast.success(
				'Perbaikan dikirim',
				`Tiket ${res.ticket.idTiket} kembali ke antrean tanpa bayar ulang.`
			);
			return res.ticket;
		} catch (err) {
			this.handleApiError(err, 'Gagal mengirim perbaikan berkas');
		} finally {
			this.busyActionKey = null;
		}
	}

	async submitRevision(payload: { ticketId: string; naskah: FilePayload }): Promise<Ticket> {
		if (!this.idToken) throw new Error('Belum login');
		this.busyActionKey = `submitRevision:${payload.ticketId}`;
		try {
			const res = await callPortalApi<{ ticket: Ticket }>('submitRevision', this.idToken, payload);
			this.upsertTicket(res.ticket);
			const maks = this.settings?.maksCekPerTiket ?? 3;
			toast.success(
				'Revisi dikirim',
				`Tiket ${res.ticket.idTiket} masuk antrean untuk cek ke-${res.ticket.jumlahCek + 1} dari ${maks}.`
			);
			return res.ticket;
		} catch (err) {
			this.handleApiError(err, 'Gagal mengirim naskah revisi');
		} finally {
			this.busyActionKey = null;
		}
	}

	async claimAndDownloadNaskah(ticketId: string): Promise<void> {
		if (!this.idToken) return;
		this.busyActionKey = `claim:${ticketId}`;
		try {
			const res = await callPortalApi<{ ticket: Ticket; file: FileBlobResponse }>(
				'claimTicket',
				this.idToken,
				{ ticketId }
			);
			this.upsertTicket(res.ticket, 'asc');
			triggerBlobDownload(res.file.base64, res.file.mimeType, res.file.fileName);
			toast.success('Naskah diunduh', `Tiket ${ticketId} berstatus Diproses.`);
		} catch (err) {
			this.notifyApiError(err, 'Gagal mengunduh naskah');
		} finally {
			this.busyActionKey = null;
		}
	}

	async releaseTicket(ticketId: string): Promise<void> {
		if (!this.idToken) return;
		this.busyActionKey = `release:${ticketId}`;
		try {
			const res = await callPortalApi<{ ticket: Ticket }>('releaseTicket', this.idToken, {
				ticketId
			});
			this.upsertTicket(res.ticket, 'asc');
			toast.info('Kunci dilepas', `Tiket ${ticketId} dikembalikan ke antrean Menunggu.`);
		} catch (err) {
			this.notifyApiError(err, 'Gagal melepas kunci tiket');
		} finally {
			this.busyActionKey = null;
		}
	}

	async requestFix(payload: {
		ticketId: string;
		targetPerbaikan: Exclude<TargetPerbaikan, ''>;
		alasan: string;
		catatanTambahan: string;
	}): Promise<void> {
		if (!this.idToken) return;
		this.busyActionKey = `requestFix:${payload.ticketId}`;
		try {
			const res = await callPortalApi<{ ticket: Ticket }>('requestFix', this.idToken, payload);
			this.upsertTicket(res.ticket, 'asc');
			toast.warning(
				'Permintaan perbaikan terkirim',
				`Tiket ${payload.ticketId} dipindahkan ke tab Menunggu Perbaikan.`
			);
		} catch (err) {
			this.handleApiError(err, 'Gagal meminta perbaikan berkas');
		} finally {
			this.busyActionKey = null;
		}
	}

	async submitResult(payload: {
		ticketId: string;
		skorSimilarity: number;
		catatanStaff: string;
		fileHasil: FilePayload;
	}): Promise<Ticket | undefined> {
		if (!this.idToken) return undefined;
		this.busyActionKey = `submitResult:${payload.ticketId}`;
		try {
			const res = await callPortalApi<{ ticket: Ticket }>('submitResult', this.idToken, payload);
			const maks = this.settings?.maksCekPerTiket ?? 3;

			// PDF hasil yang baru tersimpan menambah ukuran penyimpanan sebesar ukuran berkasnya;
			// totalnya diambil ulang dari server setiap kali data dimuat ulang.
			this.storageBytes += payload.fileHasil.sizeBytes;
			if (isTicketClosed(res.ticket, maks)) {
				this.tickets = this.tickets.filter((t) => t.idTiket !== res.ticket.idTiket);
				this.historyPage = null;
				this.historyVersion += 1;
			} else {
				this.upsertTicket(res.ticket, 'asc');
			}
			toast.success(
				`Hasil disimpan (${res.ticket.status})`,
				`Skor ${res.ticket.skorSimilarity}% untuk ${payload.ticketId} telah dikirim ke mahasiswa.`
			);
			return res.ticket;
		} catch (err) {
			this.handleApiError(err, 'Gagal menyimpan hasil Turnitin');
		} finally {
			this.busyActionKey = null;
		}
	}

	async cancelTicket(payload: { ticketId: string; alasan: string }): Promise<Ticket | undefined> {
		if (!this.idToken) return undefined;
		this.busyActionKey = `cancel:${payload.ticketId}`;
		try {
			const res = await callPortalApi<{ ticket: Ticket }>('cancelTicket', this.idToken, payload);
			this.tickets = this.tickets.filter((t) => t.idTiket !== res.ticket.idTiket);
			this.historyPage = null;
			this.historyVersion += 1;
			toast.error('Tiket dibatalkan', `Tiket ${payload.ticketId} ditolak secara permanen.`);
			return res.ticket;
		} catch (err) {
			this.handleApiError(err, 'Gagal membatalkan tiket');
		} finally {
			this.busyActionKey = null;
		}
	}

	async deleteTicket(ticketId: string): Promise<void> {
		if (!this.idToken) return;
		this.busyActionKey = `delete:${ticketId}`;
		try {
			const res = await callPortalApi<DeleteTicketResponse>('deleteTicket', this.idToken, { ticketId });
			this.tickets = this.tickets.filter((t) => t.idTiket !== ticketId);
			// Berkas tiket ikut terhapus. Ukurannya dilaporkan server, jadi kartu ukuran berkas
			// tetap tepat tanpa memuat ulang semuanya.
			this.storageBytes -= res.deletedBytes;
			this.historyPage = null;
			this.historyVersion += 1;
			toast.success('Tiket dihapus', `Tiket ${ticketId} beserta berkasnya dihapus permanen.`);
		} catch (err) {
			this.handleApiError(err, 'Gagal menghapus tiket');
		} finally {
			this.busyActionKey = null;
		}
	}

	/** Pratinjau hapus massal riwayat. Galatnya dilempar apa adanya: dialog yang menampilkannya. */
	async previewDeleteHistory(params: HistoryFilterParams): Promise<DeleteHistoryPreview> {
		if (!this.idToken) throw new Error('Belum login');
		this.busyActionKey = 'deleteHistory:preview';
		try {
			return await callPortalApi<DeleteHistoryPreview>(
				'previewDeleteHistory',
				this.idToken,
				{ ...params }
			);
		} finally {
			this.busyActionKey = null;
		}
	}

	/**
	 * Menghapus semua tiket riwayat yang lolos `params` — saringan Riwayat yang sedang dipakai.
	 * `expectedTickets` adalah jumlah pada pratinjau yang dikonfirmasi admin; server menolak bila
	 * daftarnya sudah berubah sejak itu.
	 */
	async deleteHistory(
		params: HistoryFilterParams,
		expectedTickets: number
	): Promise<DeleteHistoryResult | undefined> {
		if (!this.idToken) return undefined;
		this.busyActionKey = 'deleteHistory';
		try {
			const res = await callPortalApi<DeleteHistoryResult>('deleteHistory', this.idToken, {
				...params,
				expectedTickets
			});
			this.historyPage = null;
			this.historyVersion += 1;
			// Server melaporkan ukuran berkas yang terhapus, jadi kartu ukuran berkas tetap tepat
			// tanpa memuat ulang semuanya.
			this.storageBytes -= res.bytes;
			toast.success(
				'Riwayat dihapus',
				`${res.deletedTickets} tiket dan ${res.deletedFiles} berkas dihapus permanen.`
			);
			return res;
		} catch (err) {
			this.handleApiError(err, 'Gagal menghapus riwayat');
		} finally {
			this.busyActionKey = null;
		}
	}

	async fetchFileBlob(
		ticketId: string,
		fileType: 'naskah' | 'bukti' | 'hasil',
		putaran?: number
	): Promise<FileBlobResponse> {
		if (!this.idToken) throw new Error('Belum login');
		this.busyActionKey = `blob:${ticketId}:${fileType}${putaran ? `:r${putaran}` : ''}`;
		try {
			return await callPortalApi<FileBlobResponse>('getFileBlob', this.idToken, {
				ticketId,
				fileType,
				...(putaran ? { putaran } : {})
			});
		} catch (err) {
			this.handleApiError(err, 'Gagal memuat berkas');
		} finally {
			this.busyActionKey = null;
		}
	}

	async downloadFile(
		ticketId: string,
		fileType: 'naskah' | 'bukti' | 'hasil',
		putaran?: number
	): Promise<void> {
		try {
			const file = await this.fetchFileBlob(ticketId, fileType, putaran);
			triggerBlobDownload(file.base64, file.mimeType, file.fileName);
			toast.success('Berkas diunduh', file.fileName);
		} catch {
			// Error toast & diagnostics are already shown by fetchFileBlob -> handleApiError.
		}
	}

	private upsertTicket(updated: Ticket, order: 'asc' | 'desc' = 'desc') {
		const idx = this.tickets.findIndex((t) => t.idTiket === updated.idTiket);
		if (idx >= 0) {
			this.tickets = this.tickets.map((t) => (t.idTiket === updated.idTiket ? updated : t));
		} else {
			this.tickets = order === 'desc' ? [updated, ...this.tickets] : [...this.tickets, updated];
		}
	}
}

export const portal = new PortalStore();
