import { mockRequest } from '#lib/api/mockBackend';
import type { ApiErrorInfo } from '#lib/types';

/** Batas waktu permintaan yang bukan unggah. Dihitung ulang setiap kali data respons datang, jadi
 *  unduhan besar tetap selesai di koneksi lambat selama datanya tidak berhenti mengalir. */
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
const NETWORK_ERROR_MESSAGE =
	'Gagal terhubung ke server LPPM. Periksa koneksi internet Anda.';
const INVALID_RESPONSE_MESSAGE = 'Respons server LPPM tidak valid. Silakan coba beberapa saat lagi.';
const UPLOAD_TIMEOUT_MESSAGE =
	'Unggah terlalu lama; koneksi mungkin lambat atau terputus. Berkas masih terpilih. ' +
	'Untuk file besar, gunakan Wi-Fi. Sebelum mencoba lagi, periksa dulu apakah data sudah masuk.';
/** Galat untuk permintaan yang dibatalkan pemakai lewat `ApiCallOptions.signal`. */
const CANCELLED_MESSAGE = 'Unggah dibatalkan.';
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

export interface ApiCallOptions {
	/** Fraksi 0–1 body yang sudah terkirim; hanya bermakna untuk unggahan berkas. */
	onUploadProgress?: (fraction: number) => void;
	/** Byte yang sudah diterima (dan totalnya bila diketahui server) saat respons diunduh. */
	onDownloadProgress?: (loadedBytes: number, totalBytes: number) => void;
	/** Sinyal untuk membatalkan permintaan; hasilnya galat berkode `CANCELLED`. */
	signal?: AbortSignal;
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

export function isCancelledError(err: unknown): boolean {
	return err instanceof ApiClientError && err.code === 'CANCELLED';
}

/** Galat yang tidak memastikan apakah server sudah menerima permintaan: unggahan boleh jadi
 *  sudah sampai padahal jawabannya tidak terdengar. */
export function isOutcomeUncertain(err: unknown): boolean {
	if (!(err instanceof ApiClientError)) return false;
	if (['TIMEOUT', 'NETWORK_ERROR', 'INVALID_RESPONSE', 'CANCELLED'].includes(err.code)) return true;
	return err.code === 'HTTP_ERROR' && (!err.status || err.status >= 500);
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

interface ApiResponse<T> {
	ok: boolean;
	data?: T;
	error?: ApiErrorInfo;
}

interface HttpResult<T> {
	status: number;
	body: ApiResponse<T>;
}

/** Satu permintaan POST lewat XMLHttpRequest, satu-satunya API browser yang melaporkan kemajuan
 *  unggah. Sinyal yang dibatalkan menghentikan permintaan lewat `abort()`: sifat `signal` bawaan XHR
 *  belum ada di Chromium. Hasilnya galat `ABORTED`; pemanggil menentukan sebabnya. */
function requestJson<T>(
	apiUrl: string,
	body: string,
	signal: AbortSignal,
	action: string,
	options: ApiCallOptions
): Promise<HttpResult<T>> {
	return new Promise((resolve, reject) => {
		// Setelah abort, event lain bisa saja masih datang: selesai tepat sekali.
		let settled = false;
		const rejectOnce = (err: ApiClientError) => {
			if (settled) return;
			settled = true;
			reject(err);
		};

		if (signal.aborted) {
			rejectOnce(new ApiClientError('ABORTED', 'Aborted', action));
			return;
		}

		const xhr = new XMLHttpRequest();
		xhr.onload = () => {
			if (settled) return;
			const status = xhr.status;
			if (status < 200 || status >= 300) {
				rejectOnce(
					new ApiClientError(
						'HTTP_ERROR',
						`Server LPPM mengembalikan status HTTP ${status}.`,
						action,
						status
					)
				);
				return;
			}
			try {
				const parsed = JSON.parse(xhr.responseText) as ApiResponse<T>;
				settled = true;
				resolve({ status, body: parsed });
			} catch {
				rejectOnce(new ApiClientError('INVALID_RESPONSE', INVALID_RESPONSE_MESSAGE, action, status));
			}
		};
		xhr.onerror = () => rejectOnce(new ApiClientError('NETWORK_ERROR', NETWORK_ERROR_MESSAGE, action));
		xhr.onabort = () => rejectOnce(new ApiClientError('ABORTED', 'Aborted', action));
		if (options.onUploadProgress) {
			xhr.upload.onprogress = (e) => {
				if (e.lengthComputable && e.total > 0) {
					options.onUploadProgress?.(Math.min(1, e.loaded / e.total));
				}
			};
		}
		xhr.onprogress = (e) =>
			options.onDownloadProgress?.(e.loaded, e.lengthComputable ? e.total : 0);

		signal.addEventListener(
			'abort',
			() => {
				xhr.abort();
				// `abort()` memicu event `abort` pada permintaan yang sedang berjalan; baris ini
				// memastikan janji tetap selesai walaupun event itu tidak datang.
				rejectOnce(new ApiClientError('ABORTED', 'Aborted', action));
			},
			{ once: true }
		);

		try {
			xhr.open('POST', apiUrl, true);
			xhr.setRequestHeader('Content-Type', 'text/plain;charset=utf-8');
			xhr.send(body);
		} catch {
			rejectOnce(new ApiClientError('NETWORK_ERROR', NETWORK_ERROR_MESSAGE, action));
		}
	});
}

async function postApi<T>(
	apiUrl: string,
	action: string,
	idToken: string,
	payload: Record<string, unknown>,
	options: ApiCallOptions = {}
): Promise<T> {
	const isUpload = UPLOAD_ACTIONS.has(action);
	// Panjang string ≈ byte di jaringan: hampir seluruh body adalah base64 (ASCII).
	const body = JSON.stringify({ action, idToken, payload });
	const timeoutMs = isUpload ? uploadTimeoutMs(body.length) : REQUEST_TIMEOUT_MS;

	const controller = new AbortController();
	let cancelled = false;
	const abort = () => controller.abort();
	let timer = setTimeout(abort, timeoutMs);
	const onCancel = () => {
		cancelled = true;
		controller.abort();
	};
	const cancelSignal = options.signal;
	cancelSignal?.addEventListener('abort', onCancel);
	if (cancelSignal?.aborted) onCancel();

	try {
		let result: HttpResult<T>;
		try {
			result = await requestJson<T>(apiUrl, body, controller.signal, action, {
				...options,
				onDownloadProgress: (loaded, total) => {
					if (!isUpload) {
						clearTimeout(timer);
						timer = setTimeout(abort, timeoutMs);
					}
					options.onDownloadProgress?.(loaded, total);
				}
			});
		} catch (err) {
			if (cancelled) throw new ApiClientError('CANCELLED', CANCELLED_MESSAGE, action);
			if (err instanceof ApiClientError && err.code === 'ABORTED') {
				throw new ApiClientError(
					'TIMEOUT',
					isUpload ? UPLOAD_TIMEOUT_MESSAGE : REQUEST_TIMEOUT_MESSAGE,
					action
				);
			}
			throw err;
		}

		const { status, body: json } = result;
		if (!json.ok) {
			throw new ApiClientError(
				json.error?.code || 'API_ERROR',
				json.error?.message || 'Permintaan gagal diproses.',
				action,
				status
			);
		}

		return json.data as T;
	} finally {
		clearTimeout(timer);
		cancelSignal?.removeEventListener('abort', onCancel);
	}
}

export async function callPortalApi<T>(
	action: string,
	idToken: string,
	payload: Record<string, unknown> = {},
	options: ApiCallOptions = {}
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
		return await postApi<T>(apiUrl, action, idToken, payload, options);
	} catch (err) {
		// Server hanya mengembalikan BUSY sebelum ada data yang ditulis, jadi satu percobaan ulang aman dan tidak menduplikasi.
		if (err instanceof ApiClientError && err.code === 'BUSY') {
			await new Promise((r) => setTimeout(r, 900));
			return await postApi<T>(apiUrl, action, idToken, payload, options);
		}
		throw err;
	}
}
