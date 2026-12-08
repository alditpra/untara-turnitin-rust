import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
	ApiClientError,
	callPortalApi,
	isCancelledError,
	isOutcomeUncertain,
	uploadTimeoutMs
} from '#lib/api/client';

interface ProgressEventLike {
	lengthComputable: boolean;
	loaded: number;
	total: number;
}
type ProgressHandler = ((event: ProgressEventLike) => void) | null;

/** `XMLHttpRequest` palsu: mencatat permintaan dan meniru perilaku browser. Seperti di Chromium, ia
 *  tidak mengenal sifat `signal`: permintaan hanya berhenti lewat `abort()`. */
class FakeXHR {
	static requests: FakeXHR[] = [];

	method = '';
	url = '';
	headers: Record<string, string> = {};
	body = '';
	status = 0;
	responseText = '';
	upload: { onprogress: ProgressHandler } = { onprogress: null };
	onprogress: ProgressHandler = null;
	onload: (() => void) | null = null;
	onerror: (() => void) | null = null;
	onabort: (() => void) | null = null;
	/** `abort()` sudah dipanggil untuk permintaan yang belum dijawab. */
	aborted = false;
	private sent = false;
	private done = false;

	constructor() {
		FakeXHR.requests.push(this);
	}

	open(method: string, url: string) {
		this.method = method;
		this.url = url;
	}

	setRequestHeader(name: string, value: string) {
		this.headers[name] = value;
	}

	send(body: string) {
		this.body = body;
		this.sent = true;
	}

	/** Seperti di browser: hanya berdampak pada permintaan yang sudah dikirim dan belum selesai. */
	abort() {
		if (!this.sent || this.done) return;
		this.aborted = true;
		this.done = true;
		this.onabort?.();
	}

	/** Jawaban server. */
	respond(status: number, text: string) {
		if (this.done) return;
		this.done = true;
		this.status = status;
		this.responseText = text;
		this.onload?.();
	}
}

type Outcome = { ok: true; value: unknown } | { ok: false; err: unknown };

/** Menangkap hasil sekarang, supaya penolakan tidak sempat jadi "unhandled rejection". */
function capture(pending: Promise<unknown>): Promise<Outcome> {
	return pending.then(
		(value) => ({ ok: true as const, value }),
		(err: unknown) => ({ ok: false as const, err })
	);
}

async function failureOf(outcome: Promise<Outcome>): Promise<ApiClientError> {
	const result = await outcome;
	if (result.ok) throw new Error('Permintaan seharusnya gagal');
	expect(result.err).toBeInstanceOf(ApiClientError);
	return result.err as ApiClientError;
}

const lastRequest = () => {
	const req = FakeXHR.requests.at(-1);
	if (!req) throw new Error('Belum ada permintaan');
	return req;
};

const TEN_MIB_AS_BASE64 = 13_981_016;

describe('uploadTimeoutMs', () => {
	it('keeps 45 seconds for small uploads', () => {
		expect(uploadTimeoutMs(0)).toBe(45_000);
		// File 1 MiB (±1,4 MB sebagai base64) masih di bawah batas dasar.
		expect(uploadTimeoutMs(4 * Math.ceil(1024 ** 2 / 3))).toBe(45_000);
	});

	it('grows with the body so a 35 KB/s upload still finishes', () => {
		// 35 KB/s × 45 detik: waktu unggah sama persis dengan batas dasar.
		expect(uploadTimeoutMs(35 * 1024 * 45)).toBe(45_000);
		expect(uploadTimeoutMs(35 * 1024 * 46)).toBe(46_000);

		// File 10 MiB (±14 MB sebagai base64): ±6,5 menit, selama unggahan yang terukur.
		const tenMiBAsBase64 = 4 * Math.ceil((10 * 1024 ** 2) / 3);
		expect(uploadTimeoutMs(tenMiBAsBase64)).toBeGreaterThan(390_000);
		expect(uploadTimeoutMs(tenMiBAsBase64)).toBeLessThan(391_000);
	});
});

describe('callPortalApi', () => {
	beforeEach(() => {
		FakeXHR.requests = [];
		vi.stubGlobal('XMLHttpRequest', FakeXHR);
		vi.stubEnv('VITE_API_URL', 'https://api.example.test/api');
		vi.useFakeTimers();
	});

	afterEach(() => {
		vi.useRealTimers();
		vi.unstubAllGlobals();
		vi.unstubAllEnvs();
	});

	it('sends one POST with the JSON body and reports upload progress', async () => {
		const progress: number[] = [];
		const outcome = capture(
			callPortalApi(
				'submitTicket',
				'token',
				{ naskah: { base64: 'AAAA' } },
				{
					onUploadProgress: (fraction) => progress.push(fraction)
				}
			)
		);

		const req = lastRequest();
		expect(req.method).toBe('POST');
		expect(req.url).toBe('https://api.example.test/api');
		expect(req.headers['Content-Type']).toBe('text/plain;charset=utf-8');
		expect(JSON.parse(req.body)).toEqual({
			action: 'submitTicket',
			idToken: 'token',
			payload: { naskah: { base64: 'AAAA' } }
		});

		req.upload.onprogress?.({ lengthComputable: true, loaded: 250, total: 1000 });
		// Melebihi total tidak boleh menghasilkan lebih dari 1.
		req.upload.onprogress?.({ lengthComputable: true, loaded: 1200, total: 1000 });
		req.respond(200, JSON.stringify({ ok: true, data: { ticket: { idTiket: 'T-1' } } }));

		expect(await outcome).toEqual({ ok: true, value: { ticket: { idTiket: 'T-1' } } });
		expect(progress).toEqual([0.25, 1]);
	});

	it('reports download progress', async () => {
		const received: Array<[number, number]> = [];
		const outcome = capture(
			callPortalApi(
				'getFileBlob',
				'token',
				{ ticketId: 'T-1' },
				{
					onDownloadProgress: (loaded, total) => received.push([loaded, total])
				}
			)
		);

		lastRequest().onprogress?.({ lengthComputable: false, loaded: 4096, total: 0 });
		lastRequest().onprogress?.({ lengthComputable: true, loaded: 8192, total: 8192 });
		lastRequest().respond(200, JSON.stringify({ ok: true, data: { base64: 'QUJD' } }));

		expect(await outcome).toEqual({ ok: true, value: { base64: 'QUJD' } });
		expect(received).toEqual([
			[4096, 0],
			[8192, 8192]
		]);
	});

	it('rejects with CANCELLED as soon as the caller aborts, before any timeout', async () => {
		const controller = new AbortController();
		const outcome = capture(
			callPortalApi(
				'submitTicket',
				'token',
				{ naskah: { base64: 'A'.repeat(TEN_MIB_AS_BASE64) } },
				{ signal: controller.signal }
			)
		);

		await vi.advanceTimersByTimeAsync(60_000);
		controller.abort();
		const err = await failureOf(outcome);

		expect(err.code).toBe('CANCELLED');
		expect(isCancelledError(err)).toBe(true);
		expect(lastRequest().aborted).toBe(true);
	});

	it('waits for a large upload on a slow connection', async () => {
		const outcome = capture(
			callPortalApi('submitTicket', 'token', { naskah: { base64: 'A'.repeat(TEN_MIB_AS_BASE64) } })
		);

		await vi.advanceTimersByTimeAsync(60_000);
		expect(lastRequest().aborted).toBe(false);

		await vi.advanceTimersByTimeAsync(330_000);
		expect(lastRequest().aborted).toBe(false);

		await vi.advanceTimersByTimeAsync(1_000);
		const err = await failureOf(outcome);
		expect(err.code).toBe('TIMEOUT');
		expect(err.message).toContain('Berkas masih terpilih');
	});

	it('still stops a small upload at 45 seconds, with the upload message', async () => {
		const outcome = capture(callPortalApi('submitFix', 'token', { ticketId: 'T-1' }));

		await vi.advanceTimersByTimeAsync(44_999);
		expect(lastRequest().aborted).toBe(false);

		await vi.advanceTimersByTimeAsync(1);
		const err = await failureOf(outcome);
		expect(err.code).toBe('TIMEOUT');
		expect(err.message).toContain('Berkas masih terpilih');
	});

	it('still fails other requests fast at 28 seconds', async () => {
		const outcome = capture(callPortalApi('bootstrap', 'token'));

		await vi.advanceTimersByTimeAsync(27_999);
		expect(lastRequest().aborted).toBe(false);

		await vi.advanceTimersByTimeAsync(1);
		const err = await failureOf(outcome);
		expect(err.code).toBe('TIMEOUT');
		expect(err.message).toBe('Koneksi ke server LPPM terlalu lama merespons. Coba beberapa saat lagi.');
	});

	it('keeps a slow download alive as long as data keeps arriving', async () => {
		const received: number[] = [];
		const outcome = capture(
			callPortalApi(
				'getFileBlob',
				'token',
				{ ticketId: 'T-1' },
				{
					onDownloadProgress: (loaded) => received.push(loaded)
				}
			)
		);
		const req = lastRequest();

		// Totalnya jauh melebihi 28 detik, tetapi tidak pernah diam selama itu.
		for (let round = 1; round <= 3; round++) {
			await vi.advanceTimersByTimeAsync(20_000);
			req.onprogress?.({ lengthComputable: true, loaded: 1024 * round, total: 4096 });
		}
		expect(req.aborted).toBe(false);

		await vi.advanceTimersByTimeAsync(20_000);
		req.respond(200, JSON.stringify({ ok: true, data: { base64: 'QUJD' } }));

		expect(await outcome).toEqual({ ok: true, value: { base64: 'QUJD' } });
		expect(received).toEqual([1024, 2048, 3072]);
	});

	it('still stops a download that goes silent for 28 seconds', async () => {
		const outcome = capture(callPortalApi('getFileBlob', 'token', { ticketId: 'T-1' }));
		const req = lastRequest();
		req.onprogress?.({ lengthComputable: true, loaded: 1024, total: 4096 });

		await vi.advanceTimersByTimeAsync(27_999);
		expect(req.aborted).toBe(false);

		await vi.advanceTimersByTimeAsync(1);
		const err = await failureOf(outcome);
		expect(err.code).toBe('TIMEOUT');
	});

	it('maps server and network failures', async () => {
		const http500 = capture(callPortalApi('bootstrap', 'token'));
		lastRequest().respond(500, 'internal error');
		const err500 = await failureOf(http500);
		expect(err500.code).toBe('HTTP_ERROR');
		expect(err500.status).toBe(500);
		expect(err500.message).toContain('HTTP 500');
		// Server boleh jadi sudah memproses sebelum gagal menjawab.
		expect(isOutcomeUncertain(err500)).toBe(true);

		const http403 = capture(callPortalApi('bootstrap', 'token'));
		lastRequest().respond(403, 'forbidden');
		const err403 = await failureOf(http403);
		expect(err403.code).toBe('HTTP_ERROR');
		expect(err403.status).toBe(403);
		// Ditolak jelas-jelas: pasti tidak diproses.
		expect(isOutcomeUncertain(err403)).toBe(false);

		const network = capture(callPortalApi('bootstrap', 'token'));
		lastRequest().onerror?.();
		const errNetwork = await failureOf(network);
		expect(errNetwork.code).toBe('NETWORK_ERROR');
		expect(errNetwork.message).toBe('Gagal terhubung ke server LPPM. Periksa koneksi internet Anda.');
		expect(isOutcomeUncertain(errNetwork)).toBe(true);

		const invalid = capture(callPortalApi('bootstrap', 'token'));
		lastRequest().respond(200, '<html>bukan JSON</html>');
		const errInvalid = await failureOf(invalid);
		expect(errInvalid.code).toBe('INVALID_RESPONSE');
		expect(isOutcomeUncertain(errInvalid)).toBe(true);
	});

	it('carries the API error from the body, with the HTTP status', async () => {
		const outcome = capture(callPortalApi('submitTicket', 'token', {}));
		lastRequest().respond(
			200,
			JSON.stringify({ ok: false, error: { code: 'QUEUE_LIMIT_REACHED', message: 'Antrean penuh.' } })
		);

		const err = await failureOf(outcome);
		expect(err.code).toBe('QUEUE_LIMIT_REACHED');
		expect(err.message).toBe('Antrean penuh.');
		expect(err.status).toBe(200);
		expect(err.diagnosticCode).toBe('QUEUE_LIMIT_REACHED · HTTP 200 · submitTicket');
		expect(isOutcomeUncertain(err)).toBe(false);
	});

	it('retries once on BUSY', async () => {
		const outcome = capture(callPortalApi('submitTicket', 'token', {}));
		lastRequest().respond(200, JSON.stringify({ ok: false, error: { code: 'BUSY', message: 'Sibuk.' } }));

		await vi.advanceTimersByTimeAsync(899);
		expect(FakeXHR.requests).toHaveLength(1);

		await vi.advanceTimersByTimeAsync(1);
		expect(FakeXHR.requests).toHaveLength(2);
		lastRequest().respond(200, JSON.stringify({ ok: true, data: { ticket: { idTiket: 'T-2' } } }));

		expect(await outcome).toEqual({ ok: true, value: { ticket: { idTiket: 'T-2' } } });
	});

	it('ignores a late answer that arrives after the request timed out', async () => {
		const outcome = capture(callPortalApi('bootstrap', 'token'));
		await vi.advanceTimersByTimeAsync(28_000);
		const err = await failureOf(outcome);
		expect(err.code).toBe('TIMEOUT');

		// Event terlambat tidak boleh melempar galat maupun mengubah hasil.
		expect(() => lastRequest().respond(200, JSON.stringify({ ok: true, data: {} }))).not.toThrow();
		const again = await outcome;
		expect(again.ok).toBe(false);
	});
});
