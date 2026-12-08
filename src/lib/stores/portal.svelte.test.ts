import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { portal } from '#lib/stores/portal.svelte';
import { toast } from '#lib/stores/toast.svelte';
import type { BootstrapData, FilePayload, PortalSettings, Ticket } from '#lib/types';

interface ProgressEventLike {
	lengthComputable: boolean;
	loaded: number;
	total: number;
}
type ProgressHandler = ((event: ProgressEventLike) => void) | null;

/** `XMLHttpRequest` palsu yang sama dengan tes klien: server "tidak menjawab" sampai tes
 *  memintanya, dan `abort()` menyala saat sinyalnya dibatalkan. */
class FakeXHR {
	static requests: FakeXHR[] = [];

	body = '';
	status = 0;
	responseText = '';
	upload: { onprogress: ProgressHandler } = { onprogress: null };
	onprogress: ProgressHandler = null;
	onload: (() => void) | null = null;
	onerror: (() => void) | null = null;
	onabort: (() => void) | null = null;
	private sent = false;
	private done = false;

	constructor() {
		FakeXHR.requests.push(this);
	}

	open() {}
	setRequestHeader() {}
	send(body: string) {
		this.body = body;
		this.sent = true;
	}

	abort() {
		if (!this.sent || this.done) return;
		this.done = true;
		this.onabort?.();
	}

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

const lastRequest = () => {
	const req = FakeXHR.requests.at(-1);
	if (!req) throw new Error('Belum ada permintaan');
	return req;
};

function makeTicket(overrides: Partial<Ticket> = {}): Ticket {
	return {
		idTiket: 'TRN-20261207-001',
		timestamp: '2026-12-07T03:00:00.000Z',
		waktuUpdate: '2026-12-07T03:00:00.000Z',
		email: 'rina.marlina@student.untara.ac.id',
		nim: '2104010012',
		nama: 'Rina Marlina',
		prodi: 'Teknologi Informasi',
		jenisDokumen: 'Skripsi / Tugas Akhir',
		judulSingkat: 'Sistem Deteksi Kepadatan Parkir',
		fileNaskahId: '',
		fileBuktiBayarId: '',
		status: 'Menunggu',
		targetPerbaikan: '',
		jumlahPerbaikan: 0,
		jumlahCek: 0,
		riwayatCek: [],
		skorSimilarity: null,
		fileHasilId: '',
		catatanStaff: '',
		diprosesOleh: '',
		waktuSelesai: '',
		noWhatsapp: '',
		...overrides
	};
}

const SETTINGS: PortalSettings = {
	batasLulusSimilarity: 25,
	maksAntreanAktif: 3,
	maksCekPerTiket: 3,
	whatsappLppm: '',
	daftarProdi: ['Teknologi Informasi'],
	daftarJenisDokumen: ['Skripsi / Tugas Akhir'],
	daftarAlasanPerbaikanNaskah: [],
	daftarAlasanPerbaikanBayar: [],
	daftarAlasanTolakPermanen: []
};

function bootstrapData(tickets: Ticket[], storageBytes = 0): BootstrapData {
	return {
		role: 'student',
		user: { email: 'rina.marlina@student.untara.ac.id', name: 'Rina Marlina' },
		profile: {
			email: 'rina.marlina@student.untara.ac.id',
			nim: '2104010012',
			namaLengkap: 'Rina Marlina',
			prodi: 'Teknologi Informasi',
			noWhatsapp: ''
		},
		settings: SETTINGS,
		tickets,
		storageBytes
	};
}

const ok = (data: unknown) => JSON.stringify({ ok: true, data });
const FILE: FilePayload = { fileName: 'a.docx', mimeType: 'application/octet-stream', base64: 'QUJD', sizeBytes: 3 };
const NEW_SUBMISSION = {
	jenisDokumen: 'Skripsi / Tugas Akhir',
	judulSingkat: 'Sistem Deteksi Kepadatan Parkir',
	naskah: FILE,
	buktiBayar: FILE
};

describe('portal uploads', () => {
	beforeEach(() => {
		FakeXHR.requests = [];
		vi.stubGlobal('XMLHttpRequest', FakeXHR);
		vi.stubEnv('VITE_API_URL', 'https://api.example.test/api');
		vi.useFakeTimers();
		portal.idToken = 'token';
		portal.role = 'student';
		portal.tickets = [];
		portal.busyActionKey = null;
		portal.uploadProgress = null;
		portal.downloadProgress = null;
		portal.storageBytes = 0;
		toast.items = [];
	});

	afterEach(() => {
		vi.useRealTimers();
		vi.unstubAllGlobals();
		vi.unstubAllEnvs();
	});

	it('reports upload progress while the upload runs, then clears it', async () => {
		const created = makeTicket({ idTiket: 'TRN-20261207-009' });
		const outcome = capture(portal.submitTicket(NEW_SUBMISSION));

		expect(portal.busyActionKey).toBe('submitTicket');
		expect(portal.uploadProgress).toBeNull();
		lastRequest().upload.onprogress?.({ lengthComputable: true, loaded: 300, total: 1000 });
		expect(portal.uploadProgress).toBe(0.3);

		lastRequest().respond(200, ok({ ticket: created }));
		expect(await outcome).toEqual({ ok: true, value: created });
		expect(portal.tickets[0].idTiket).toBe('TRN-20261207-009');
		expect(portal.uploadProgress).toBeNull();
		expect(portal.busyActionKey).toBeNull();
	});

	it('stops the upload when cancelled, without reporting a failure', async () => {
		const existing = makeTicket();
		portal.tickets = [existing];
		const outcome = capture(portal.submitTicket(NEW_SUBMISSION));

		portal.cancelActiveUpload();
		await vi.advanceTimersByTimeAsync(0);
		// Setelah pembatalan, data tetap dimuat ulang diam-diam untuk memastikan tiket tidak masuk.
		expect(JSON.parse(lastRequest().body).action).toBe('getBootstrap');
		lastRequest().respond(200, ok(bootstrapData([existing])));

		const result = await outcome;
		expect(result.ok).toBe(false);
		if (result.ok) throw new Error('Unggah seharusnya dibatalkan');
		expect(result.err).toMatchObject({ code: 'CANCELLED' });
		expect(portal.tickets).toEqual([existing]);
		expect(portal.busyActionKey).toBeNull();
		expect(toast.items.map((t) => t.title)).toEqual(['Unggah dibatalkan']);
	});

	it('reports a timed-out upload as sent when the ticket actually arrived', async () => {
		const existing = makeTicket();
		portal.tickets = [existing];
		const outcome = capture(portal.submitTicket(NEW_SUBMISSION));

		// Server tidak menjawab; klien berhenti menunggu setelah 45 detik lalu memeriksa.
		await vi.advanceTimersByTimeAsync(45_000);
		expect(JSON.parse(lastRequest().body).action).toBe('getBootstrap');
		const created = makeTicket({ idTiket: 'TRN-20261207-009' });
		lastRequest().respond(200, ok(bootstrapData([existing, created])));

		expect(await outcome).toEqual({ ok: true, value: created });
		// Tiket yang baru dibuat tampil paling atas, tanpa salinan.
		expect(portal.tickets.map((t) => t.idTiket)).toEqual(['TRN-20261207-009', existing.idTiket]);
		expect(toast.items.map((t) => `${t.variant}: ${t.title}`)).toEqual(['success: Pengajuan terkirim']);
	});

	it('still fails with the timeout when the ticket did not arrive', async () => {
		const existing = makeTicket();
		portal.tickets = [existing];
		const outcome = capture(portal.submitTicket(NEW_SUBMISSION));

		await vi.advanceTimersByTimeAsync(45_000);
		lastRequest().respond(200, ok(bootstrapData([existing])));

		const result = await outcome;
		expect(result.ok).toBe(false);
		if (result.ok) throw new Error('Unggah seharusnya gagal');
		expect(result.err).toMatchObject({ code: 'TIMEOUT' });
		expect(portal.tickets).toEqual([existing]);
		expect(toast.items.map((t) => `${t.variant}: ${t.title}`)).toEqual(['error: Gagal mengirim pengajuan']);
	});

	it('still fails when the server cannot be reached for the check either', async () => {
		portal.tickets = [makeTicket()];
		const outcome = capture(portal.submitTicket(NEW_SUBMISSION));

		await vi.advanceTimersByTimeAsync(45_000);
		lastRequest().onerror?.();

		const result = await outcome;
		expect(result.ok).toBe(false);
		if (result.ok) throw new Error('Unggah seharusnya gagal');
		// Galat asli yang dilaporkan, bukan kegagalan pemeriksaan.
		expect(result.err).toMatchObject({ code: 'TIMEOUT' });
		expect(toast.items.map((t) => t.title)).toEqual(['Gagal mengirim pengajuan']);
	});

	it('does not reload data for a rejection that is certain', async () => {
		const outcome = capture(portal.submitTicket(NEW_SUBMISSION));
		lastRequest().respond(
			200,
			JSON.stringify({ ok: false, error: { code: 'QUEUE_LIMIT_REACHED', message: 'Antrean penuh.' } })
		);

		const result = await outcome;
		expect(result.ok).toBe(false);
		if (result.ok) throw new Error('Unggah seharusnya gagal');
		expect(result.err).toMatchObject({ code: 'QUEUE_LIMIT_REACHED' });
		expect(FakeXHR.requests).toHaveLength(1);
		expect(portal.busyActionKey).toBeNull();
	});

	it('recognises a fix that arrived even though its answer was lost', async () => {
		const before = makeTicket({ status: 'Perlu Perbaikan', targetPerbaikan: 'Naskah' });
		portal.tickets = [before];
		const outcome = capture(portal.submitFix({ ticketId: before.idTiket, naskah: FILE }));

		await vi.advanceTimersByTimeAsync(45_000);
		const applied = makeTicket({
			status: 'Menunggu',
			waktuUpdate: '2026-12-07T03:05:00.000Z'
		});
		lastRequest().respond(200, ok(bootstrapData([applied])));

		expect(await outcome).toEqual({ ok: true, value: applied });
		expect(portal.tickets).toEqual([applied]);
		expect(toast.items.map((t) => t.title)).toEqual(['Perbaikan dikirim']);
	});

	it('does not mistake an unchanged ticket for an applied fix', async () => {
		const before = makeTicket({ status: 'Perlu Perbaikan', targetPerbaikan: 'Naskah' });
		portal.tickets = [before];
		const outcome = capture(portal.submitFix({ ticketId: before.idTiket, naskah: FILE }));

		await vi.advanceTimersByTimeAsync(45_000);
		lastRequest().respond(200, ok(bootstrapData([before])));

		const result = await outcome;
		expect(result.ok).toBe(false);
		if (result.ok) throw new Error('Perbaikan seharusnya gagal');
		expect(result.err).toMatchObject({ code: 'TIMEOUT' });
		expect(toast.items.map((t) => t.title)).toEqual(['Gagal mengirim perbaikan berkas']);
	});

	it('keeps the storage total from the server when a result is found by the check', async () => {
		portal.role = 'staff';
		const before = makeTicket({ status: 'Diproses', diprosesOleh: 'Admin' });
		portal.tickets = [before];
		portal.storageBytes = 1000;
		const outcome = capture(
			portal.submitResult({
				ticketId: before.idTiket,
				skorSimilarity: 40,
				catatanStaff: '',
				fileHasil: { ...FILE, sizeBytes: 500 }
			})
		);

		await vi.advanceTimersByTimeAsync(45_000);
		const applied = makeTicket({
			status: 'Revisi',
			jumlahCek: 1,
			skorSimilarity: 40,
			waktuUpdate: '2026-12-07T03:05:00.000Z'
		});
		lastRequest().respond(200, ok(bootstrapData([applied], 1500)));

		expect(await outcome).toEqual({ ok: true, value: applied });
		// 500 byte hasil sudah terhitung di angka server; tidak ditambahkan dua kali.
		expect(portal.storageBytes).toBe(1500);
	});

	it('tracks download progress by action key and clears it afterwards', async () => {
		const file = { base64: 'QUJD', mimeType: 'application/pdf', fileName: 'hasil.pdf' };
		const outcome = capture(portal.downloadFile('TRN-20261207-001', 'hasil'));

		expect(portal.busyActionKey).toBe('blob:TRN-20261207-001:hasil');
		expect(portal.downloadProgress).toBeNull();
		lastRequest().onprogress?.({ lengthComputable: false, loaded: 300_000, total: 0 });
		expect(portal.downloadProgress).toEqual({ key: 'blob:TRN-20261207-001:hasil', loaded: 300_000 });

		lastRequest().respond(200, ok(file));
		expect((await outcome).ok).toBe(true);
		expect(portal.downloadProgress).toBeNull();
		expect(portal.busyActionKey).toBeNull();
	});
});
