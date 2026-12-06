import { mockRequest } from '#lib/api/mockBackend';
import type { ApiErrorInfo } from '#lib/types';

const REQUEST_TIMEOUT_MS = 28_000;
const UPLOAD_ACTIONS = new Set(['submitTicket', 'submitFix', 'submitRevision', 'submitResult']);
/** Batas unggah untuk request kecil. */
const UPLOAD_BASE_TIMEOUT_MS = 45_000;
/** Kecepatan unggah terendah (±285 kbit/s) yang masih diberi kesempatan selesai. Jalur Worker →
 *  tunnel → VPS terukur membiarkan unggahan 10 MB berjalan 6,5 menit, jadi satu-satunya pemotong
 *  unggahan lambat adalah batas waktu di sini. */
const MIN_UPLOAD_BYTES_PER_SEC = 35 * 1024;
const REQUEST_TIMEOUT_MESSAGE =
	'Koneksi ke server LPPM terlalu lama merespons. Coba beberapa saat lagi.';
const UPLOAD_TIMEOUT_MESSAGE =
	'Unggah terlalu lama; koneksi mungkin lambat atau terputus. Berkas masih terpilih. ' +
	'Untuk file besar, gunakan Wi-Fi. Sebelum mencoba lagi, periksa dulu apakah data sudah masuk.';
const TECHNICAL_ERROR_CODES = new Set([
	'TIMEOUT',
	'NETWORK_ERROR',
	'HTTP_ERROR',
	'INVALID_RESPONSE',
	'INTERNAL_ERROR',
	'CONFIG_ERROR',
	'BUSY'
]);

export function isTechnicalErrorCode(code: string): boolean {
	return TECHNICAL_ERROR_CODES.has(code);
}

/** Batas waktu unggah mengikuti ukuran body: file besar di koneksi lambat butuh beberapa menit,
 *  sedangkan request kecil tetap cepat gagal saat koneksi mati. */
export function uploadTimeoutMs(bodyBytes: number): number {
	return Math.max(UPLOAD_BASE_TIMEOUT_MS, Math.ceil((bodyBytes / MIN_UPLOAD_BYTES_PER_SEC) * 1000));
}

export class ApiClientError extends Error {
	code: string;
	action?: string;
	status?: number;

	constructor(code: string, message: string, action?: string, status?: number) {
		super(message);
		this.code = code;
		this.action = action;
		this.status = status;
		this.name = 'ApiClientError';
	}

	get diagnosticCode(): string {
		const parts = [this.code];
		if (this.status) parts.push(`HTTP ${this.status}`);
		if (this.action) parts.push(this.action);
		return parts.join(' · ');
	}
}

export function getPortalConfig() {
	const apiUrl = String(import.meta.env.VITE_API_URL || '').trim();
	const googleClientId = String(import.meta.env.VITE_GOOGLE_CLIENT_ID || '').trim();
	const forceDemo = String(import.meta.env.VITE_DEMO_MODE || '').trim().toLowerCase() === 'true';
	const hasLiveConfig = Boolean(apiUrl && googleClientId) && !forceDemo;

	return {
		apiUrl,
		googleClientId,
		hasLiveConfig,
		demoAvailable: !hasLiveConfig || forceDemo
	};
}

async function postApi<T>(
	apiUrl: string,
	action: string,
	idToken: string,
	payload: Record<string, unknown>
): Promise<T> {
	// Panjang string ≈ byte di jaringan: hampir seluruh body adalah base64 (ASCII).
	const isUpload = UPLOAD_ACTIONS.has(action);
	const body = JSON.stringify({ action, idToken, payload });
	const timeoutMs = isUpload ? uploadTimeoutMs(body.length) : REQUEST_TIMEOUT_MS;
	const controller = new AbortController();
	const timer = setTimeout(() => controller.abort(), timeoutMs);

	let response: Response;
	try {
		response = await fetch(apiUrl, {
			method: 'POST',
			headers: {
				'Content-Type': 'text/plain;charset=utf-8'
			},
			body,
			signal: controller.signal
		});
	} catch (err) {
		if (err instanceof DOMException && err.name === 'AbortError') {
			throw new ApiClientError(
				'TIMEOUT',
				isUpload ? UPLOAD_TIMEOUT_MESSAGE : REQUEST_TIMEOUT_MESSAGE,
				action
			);
		}
		throw new ApiClientError(
			'NETWORK_ERROR',
			'Gagal terhubung ke server LPPM. Periksa koneksi internet Anda.',
			action
		);
	} finally {
		clearTimeout(timer);
	}

	if (!response.ok) {
		throw new ApiClientError(
			'HTTP_ERROR',
			`Server LPPM mengembalikan status HTTP ${response.status}.`,
			action,
			response.status
		);
	}

	let json: { ok: boolean; data?: T; error?: ApiErrorInfo };
	try {
		json = (await response.json()) as { ok: boolean; data?: T; error?: ApiErrorInfo };
	} catch {
		throw new ApiClientError(
			'INVALID_RESPONSE',
			'Respons server LPPM tidak valid. Silakan coba beberapa saat lagi.',
			action,
			response.status
		);
	}

	if (!json.ok) {
		throw new ApiClientError(
			json.error?.code || 'API_ERROR',
			json.error?.message || 'Permintaan gagal diproses.',
			action,
			response.status
		);
	}

	return json.data as T;
}

export async function callPortalApi<T>(
	action: string,
	idToken: string,
	payload: Record<string, unknown> = {}
): Promise<T> {
	const isDemoToken = idToken.startsWith('DEMO_TOKEN:');
	const { apiUrl } = getPortalConfig();

	if (isDemoToken || !apiUrl) {
		try {
			return await mockRequest<T>(action, idToken, payload);
		} catch (err) {
			const e = err as Partial<ApiErrorInfo>;
			throw new ApiClientError(e.code || 'DEMO_ERROR', e.message || 'Gagal memproses permintaan.', action);
		}
	}

	try {
		return await postApi<T>(apiUrl, action, idToken, payload);
	} catch (err) {
		// Server hanya mengembalikan BUSY sebelum ada data yang ditulis, jadi satu percobaan ulang aman dan tidak menduplikasi.
		if (err instanceof ApiClientError && err.code === 'BUSY') {
			await new Promise((r) => setTimeout(r, 900));
			return await postApi<T>(apiUrl, action, idToken, payload);
		}
		throw err;
	}
}
