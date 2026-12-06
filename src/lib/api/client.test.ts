import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiClientError, callPortalApi, uploadTimeoutMs } from '#lib/api/client';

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

describe('callPortalApi timeouts', () => {
	/** `fetch` yang tidak pernah menjawab; hanya berhenti saat sinyalnya dibatalkan. */
	function stubHangingFetch(): { aborted: () => boolean } {
		let lastSignal: AbortSignal | null = null;
		vi.stubGlobal(
			'fetch',
			vi.fn((_url: string, init: RequestInit) => {
				const signal = init.signal as AbortSignal;
				lastSignal = signal;
				return new Promise<Response>((_resolve, reject) => {
					signal.addEventListener('abort', () => reject(new DOMException('Aborted', 'AbortError')));
				});
			})
		);
		return { aborted: () => lastSignal?.aborted ?? false };
	}

	/** Menangkap hasil sekarang, supaya penolakan tidak sempat jadi "unhandled rejection". */
	function capture(pending: Promise<unknown>): Promise<unknown> {
		return pending.then(
			() => 'resolved',
			(err: unknown) => err
		);
	}

	afterEach(() => {
		vi.useRealTimers();
		vi.unstubAllGlobals();
		vi.unstubAllEnvs();
	});

	it('waits for a large upload on a slow connection', async () => {
		vi.stubEnv('VITE_API_URL', 'https://api.example.test/api');
		const hanging = stubHangingFetch();
		vi.useFakeTimers();

		const outcome = capture(
			callPortalApi('submitTicket', 'token', { naskah: { base64: 'A'.repeat(13_981_016) } })
		);

		await vi.advanceTimersByTimeAsync(60_000);
		expect(hanging.aborted()).toBe(false);

		await vi.advanceTimersByTimeAsync(330_000);
		expect(hanging.aborted()).toBe(false);

		await vi.advanceTimersByTimeAsync(1_000);
		const err = await outcome;
		expect(err).toBeInstanceOf(ApiClientError);
		expect((err as ApiClientError).code).toBe('TIMEOUT');
		expect((err as ApiClientError).message).toContain('Berkas masih terpilih');
	});

	it('still stops a small upload at 45 seconds, with the upload message', async () => {
		vi.stubEnv('VITE_API_URL', 'https://api.example.test/api');
		const hanging = stubHangingFetch();
		vi.useFakeTimers();

		const outcome = capture(callPortalApi('submitFix', 'token', { ticketId: 'T-1' }));

		await vi.advanceTimersByTimeAsync(44_999);
		expect(hanging.aborted()).toBe(false);

		await vi.advanceTimersByTimeAsync(1);
		const err = (await outcome) as ApiClientError;
		expect(err.code).toBe('TIMEOUT');
		expect(err.message).toContain('Berkas masih terpilih');
	});

	it('still fails other requests fast at 28 seconds', async () => {
		vi.stubEnv('VITE_API_URL', 'https://api.example.test/api');
		const hanging = stubHangingFetch();
		vi.useFakeTimers();

		const outcome = capture(callPortalApi('bootstrap', 'token'));

		await vi.advanceTimersByTimeAsync(27_999);
		expect(hanging.aborted()).toBe(false);

		await vi.advanceTimersByTimeAsync(1);
		const err = (await outcome) as ApiClientError;
		expect(err.code).toBe('TIMEOUT');
		expect(err.message).toBe('Koneksi ke server LPPM terlalu lama merespons. Coba beberapa saat lagi.');
	});
});
