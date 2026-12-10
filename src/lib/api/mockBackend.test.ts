import { beforeEach, describe, expect, it } from 'vitest';
import { buildDemoToken, mockRequest, resetDemoDb } from '#lib/api/mockBackend';
import type {
	BootstrapData,
	DeleteHistoryPreview,
	DeleteHistoryResult,
	FileBlobResponse,
	HistoryPageResponse,
	Ticket
} from '#lib/types';
import { toISODate } from '#lib/utils/periode';

function makeLocalStorageMock() {
	let store: Record<string, string> = {};
	return {
		getItem: (k: string) => store[k] ?? null,
		setItem: (k: string, v: string) => {
			store[k] = v;
		},
		removeItem: (k: string) => {
			delete store[k];
		},
		clear: () => {
			store = {};
		},
		get length() {
			return Object.keys(store).length;
		},
		key: (i: number) => Object.keys(store)[i] ?? null,
		keys: () => Object.keys(store)
	};
}

/**
 * Mengubah database demo langsung di penyimpanannya — seperti `UPDATE` langsung di tes API —
 * untuk hal yang tidak bisa diatur lewat API, mis. waktu selesai tiket.
 */
function editDemoDb(edit: (db: { tickets: Ticket[]; files: Record<string, unknown> }) => void) {
	const key = demoStore.keys().find((k) => k.startsWith('lppm_turnitin_demo_db'));
	if (!key) throw new Error('Database demo belum dibuat');
	const db = JSON.parse(demoStore.getItem(key) ?? 'null');
	edit(db);
	demoStore.setItem(key, JSON.stringify(db));
}

/** Penyimpanan tiruan di balik `localStorage`; `editDemoDb` membacanya langsung. */
let demoStore: ReturnType<typeof makeLocalStorageMock>;

describe('Portal Turnitin workflow & state guards', () => {
	beforeEach(() => {
		demoStore = makeLocalStorageMock();
		Object.defineProperty(globalThis, 'localStorage', {
			value: demoStore,
			configurable: true
		});
		resetDemoDb();
	});

	it('routes staff, existing student, and onboarding student properly', async () => {
		const staffBoot = await mockRequest<BootstrapData>('getBootstrap', buildDemoToken('staff'));
		expect(staffBoot.role).toBe('staff');
		expect(staffBoot.tickets.length).toBeGreaterThan(0);
		expect(staffBoot.tickets.every((t) => t.status !== 'Lulus' && t.status !== 'Ditolak')).toBe(
			true
		);
		expect(staffBoot.storageBytes).toBeGreaterThan(0);

		const studentBoot = await mockRequest<BootstrapData>('getBootstrap', buildDemoToken('student'));
		expect(studentBoot.role).toBe('student');
		expect(studentBoot.profile?.nim).toBe('2104010012');
		expect(studentBoot.tickets.every((t) => t.email === 'rina.mahasiswi@kampus.ac.id')).toBe(true);
		expect(studentBoot.storageBytes).toBeUndefined();

		const onbBoot = await mockRequest<BootstrapData>('getBootstrap', buildDemoToken('onboarding'));
		expect(onbBoot.role).toBe('onboarding');
		expect(onbBoot.profile).toBeNull();
	});

	it('drops demo data left under an older key and keeps everything else', async () => {
		const staffToken = buildDemoToken('staff');
		await mockRequest('getBootstrap', staffToken);
		const currentKey = demoStore.keys().find((k) => k.startsWith('lppm_turnitin_demo_db'));
		if (!currentKey) throw new Error('Database demo belum dibuat');
		const current = demoStore.getItem(currentKey);

		demoStore.setItem('lppm_turnitin_demo_db_v6', '{"tickets":[]}');
		demoStore.setItem('lppm_turnitin_theme_v1', 'dark');

		const boot = await mockRequest<BootstrapData>('getBootstrap', staffToken);

		expect(demoStore.keys().filter((k) => k.startsWith('lppm_turnitin_demo_db'))).toEqual([
			currentKey
		]);
		expect(demoStore.getItem(currentKey)).toBe(current);
		expect(demoStore.getItem('lppm_turnitin_theme_v1')).toBe('dark');
		expect(boot.tickets.length).toBeGreaterThan(0);
	});

	it('completes onboarding 1x and enforces active queue limit', async () => {
		const token = buildDemoToken('onboarding');
		const saved = await mockRequest<BootstrapData>('saveProfile', token, {
			namaLengkap: 'Budi Santoso',
			nim: '22010011',
			prodi: 'Teknologi Informasi',
			noWhatsapp: '+62 812-3456-7890'
		});
		expect(saved.role).toBe('student');
		expect(saved.profile?.nim).toBe('22010011');
		expect(saved.profile?.noWhatsapp).toBe('081234567890');
		expect(saved.settings.daftarProdi).toHaveLength(15);

		const edited = await mockRequest<BootstrapData>('saveProfile', token, {
			namaLengkap: 'Budi Santoso, S.Kom.',
			nim: '22010011',
			prodi: 'Bisnis Digital',
			noWhatsapp: '085299887766'
		});
		expect(edited.profile?.namaLengkap).toBe('Budi Santoso, S.Kom.');
		expect(edited.profile?.prodi).toBe('Bisnis Digital');
		expect(edited.profile?.noWhatsapp).toBe('085299887766');

		const sampleFile = {
			fileName: 'naskah.docx',
			mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
			base64: btoa('dummy-docx'),
			sizeBytes: 10
		};
		const sampleProof = {
			fileName: 'struk.png',
			mimeType: 'image/png',
			base64: btoa('dummy-png'),
			sizeBytes: 9
		};

		await expect(
			mockRequest('submitTicket', token, {
				jenisDokumen: 'Proposal Skripsi',
				judulSingkat: 'Tolak PDF Naskah',
				naskah: {
					fileName: 'naskah.pdf',
					mimeType: 'application/pdf',
					base64: btoa('dummy-pdf'),
					sizeBytes: 9
				},
				buktiBayar: sampleProof
			})
		).rejects.toMatchObject({ code: 'VALIDATION_ERROR' });

		// Surat lampiran boleh gambar atau PDF; format lain ditolak dengan daftar keduanya.
		await expect(
			mockRequest('submitTicket', token, {
				jenisDokumen: 'Proposal Skripsi',
				judulSingkat: 'Tolak Lampiran DOCX',
				naskah: sampleFile,
				buktiBayar: {
					fileName: 'lampiran.docx',
					mimeType: sampleFile.mimeType,
					base64: btoa('dummy-docx'),
					sizeBytes: 10
				}
			})
		).rejects.toMatchObject({
			code: 'VALIDATION_ERROR',
			message: 'Surat Lampiran harus berformat .jpg, .jpeg, .png, .pdf'
		});

		// Batas ukurannya berbeda: gambar maks 600 KB, PDF maks 5 MB.
		for (const [buktiBayar, batas] of [
			[
				{
					fileName: 'struk.jpg',
					mimeType: 'image/jpeg',
					base64: btoa('dummy-jpg'),
					sizeBytes: 650 * 1024
				},
				'600 KB'
			],
			[
				{
					fileName: 'lampiran.pdf',
					mimeType: 'application/pdf',
					base64: btoa('dummy-pdf'),
					sizeBytes: 5 * 1024 * 1024 + 1
				},
				'5 MB'
			]
		] as const) {
			await expect(
				mockRequest('submitTicket', token, {
					jenisDokumen: 'Proposal Skripsi',
					judulSingkat: 'Tolak Lampiran Terlalu Besar',
					naskah: sampleFile,
					buktiBayar
				})
			).rejects.toMatchObject({
				code: 'VALIDATION_ERROR',
				message: `Surat Lampiran melebihi batas maksimal ${batas}`
			});
		}

		// PDF diterima sebagai surat lampiran.
		const sampleLetterPdf = {
			fileName: 'lampiran.pdf',
			mimeType: 'application/pdf',
			base64: btoa('dummy-pdf'),
			sizeBytes: 9
		};
		for (let i = 1; i <= 3; i++) {
			const res = await mockRequest<{ ticket: Ticket }>('submitTicket', token, {
				jenisDokumen: 'Proposal Skripsi',
				judulSingkat: `Pengajuan ${i}`,
				naskah: sampleFile,
				buktiBayar: i === 2 ? sampleLetterPdf : sampleProof
			});
			expect(res.ticket.status).toBe('Menunggu');
		}

		await expect(
			mockRequest('submitTicket', token, {
				jenisDokumen: 'Proposal Skripsi',
				judulSingkat: 'Pengajuan Ke-4 (Harus Ditolak)',
				naskah: sampleFile,
				buktiBayar: sampleProof
			})
		).rejects.toMatchObject({ code: 'QUEUE_LIMIT_REACHED' });
	});

	it('preserves 1 ticket = 1 payment during Perlu Perbaikan -> submitFix -> Menunggu', async () => {
		const studentToken = buildDemoToken('student');
		const staffToken = buildDemoToken('staff');

		const fixed = await mockRequest<{ ticket: Ticket }>('submitFix', studentToken, {
			ticketId: 'TRN-20261201-001',
			naskah: {
				fileName: 'revisi_naskah.docx',
				mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
				base64: btoa('updated-naskah'),
				sizeBytes: 14
			}
		});
		expect(fixed.ticket.status).toBe('Menunggu');
		expect(fixed.ticket.jumlahPerbaikan).toBe(1);
		expect(fixed.ticket.targetPerbaikan).toBe('');

		await expect(
			mockRequest('submitFix', studentToken, {
				ticketId: 'TRN-20261201-001',
				naskah: {
					fileName: 'revisi_naskah2.docx',
					mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
					base64: btoa('again'),
					sizeBytes: 5
				}
			})
		).rejects.toMatchObject({ code: 'INVALID_STATE' });

		const claimed = await mockRequest<{ ticket: Ticket }>('claimTicket', staffToken, {
			ticketId: 'TRN-20261201-001'
		});
		expect(claimed.ticket.status).toBe('Diproses');

		const released = await mockRequest<{ ticket: Ticket }>('releaseTicket', staffToken, {
			ticketId: 'TRN-20261201-001'
		});
		expect(released.ticket.status).toBe('Menunggu');

		const result = await mockRequest<{ ticket: Ticket }>('submitResult', staffToken, {
			ticketId: 'TRN-20261201-001',
			skorSimilarity: 22,
			catatanStaff: 'Lolos cek',
			fileHasil: {
				fileName: 'hasil.pdf',
				mimeType: 'application/pdf',
				base64: btoa('hasil-pdf'),
				sizeBytes: 9
			}
		});
		expect(result.ticket.status).toBe('Lulus');
		expect(result.ticket.skorSimilarity).toBe(22);
		expect(result.ticket.jumlahPerbaikan).toBe(1);
		expect(result.ticket.jumlahCek).toBe(1);
		expect(result.ticket.riwayatCek).toHaveLength(1);
	});

	it('allows up to 3 total Turnitin checks (1 initial + 2 revisions) per paid ticket and preserves history', async () => {
		const studentToken = buildDemoToken('student');
		const staffToken = buildDemoToken('staff');

		// TRN-20261127-008 starts with 1/3 checks (Revisi 34%, waktuSelesai empty)
		const rev1 = await mockRequest<{ ticket: Ticket }>('submitRevision', studentToken, {
			ticketId: 'TRN-20261127-008',
			naskah: {
				fileName: 'skripsi_rev1.docx',
				mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
				base64: btoa('rev1-docx'),
				sizeBytes: 9
			}
		});
		expect(rev1.ticket.status).toBe('Menunggu');
		expect(rev1.ticket.jumlahCek).toBe(1);

		const res2 = await mockRequest<{ ticket: Ticket }>('submitResult', staffToken, {
			ticketId: 'TRN-20261127-008',
			skorSimilarity: 29,
			catatanStaff: 'Masih di atas 25%, sisa 1x revisi.',
			fileHasil: {
				fileName: 'hasil2.pdf',
				mimeType: 'application/pdf',
				base64: btoa('hasil-cek-2'),
				sizeBytes: 11
			}
		});
		expect(res2.ticket.status).toBe('Revisi');
		expect(res2.ticket.jumlahCek).toBe(2);
		expect(res2.ticket.waktuSelesai).toBe('');
		expect(res2.ticket.riwayatCek).toHaveLength(2);

		// Revision #2 (check 3 of 3)
		await mockRequest<{ ticket: Ticket }>('submitRevision', studentToken, {
			ticketId: 'TRN-20261127-008',
			naskah: {
				fileName: 'skripsi_rev2.docx',
				mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
				base64: btoa('rev2-docx'),
				sizeBytes: 9
			}
		});

		const res3 = await mockRequest<{ ticket: Ticket }>('submitResult', staffToken, {
			ticketId: 'TRN-20261127-008',
			skorSimilarity: 27,
			catatanStaff: 'Kuota 3x cek habis.',
			fileHasil: {
				fileName: 'hasil3.pdf',
				mimeType: 'application/pdf',
				base64: btoa('hasil-cek-3'),
				sizeBytes: 11
			}
		});
		expect(res3.ticket.status).toBe('Revisi');
		expect(res3.ticket.jumlahCek).toBe(3);
		expect(res3.ticket.waktuSelesai).not.toBe('');
		expect(res3.ticket.riwayatCek.map((c) => c.skorSimilarity)).toEqual([34, 29, 27]);

		// Revision #3 must be rejected because 3/3 checks are exhausted
		await expect(
			mockRequest('submitRevision', studentToken, {
				ticketId: 'TRN-20261127-008',
				naskah: {
					fileName: 'skripsi_rev3.docx',
					mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
					base64: btoa('rev3-docx'),
					sizeBytes: 9
				}
			})
		).rejects.toMatchObject({ code: 'REVISION_LIMIT_REACHED' });

		// All historical PDFs remain downloadable by putaran
		const pdfRound1 = await mockRequest<FileBlobResponse>('getFileBlob', studentToken, {
			ticketId: 'TRN-20261127-008',
			fileType: 'hasil',
			putaran: 1
		});
		expect(pdfRound1.fileName).toContain('34%');

		const pdfRound2 = await mockRequest<FileBlobResponse>('getFileBlob', studentToken, {
			ticketId: 'TRN-20261127-008',
			fileType: 'hasil',
			putaran: 2
		});
		expect(pdfRound2.fileName).toContain('Cek2_29%');
	});

	it('handles requestFix, Revisi threshold (>25%), cancelTicket, and getFileBlob', async () => {
		const staffToken = buildDemoToken('staff');

		// Staff requests fix on TRN-20261201-002 (Menunggu)
		const reqFix = await mockRequest<{ ticket: Ticket }>('requestFix', staffToken, {
			ticketId: 'TRN-20261201-002',
			targetPerbaikan: 'Bukti_Bayar',
			alasan: 'Surat lampiran buram / terpotong / tidak terbaca',
			catatanTambahan: 'Mohon foto ulang'
		});
		expect(reqFix.ticket.status).toBe('Perlu Perbaikan');
		expect(reqFix.ticket.targetPerbaikan).toBe('Bukti_Bayar');
		expect(reqFix.ticket.catatanStaff).toContain('Mohon foto ulang');

		// Staff submits > 25% similarity on TRN-20261201-003 (Diproses) -> Revisi
		const revisi = await mockRequest<{ ticket: Ticket }>('submitResult', staffToken, {
			ticketId: 'TRN-20261201-003',
			skorSimilarity: 31,
			catatanStaff: 'Perlu parafrase Bab 3',
			fileHasil: {
				fileName: 'hasil31.pdf',
				mimeType: 'application/pdf',
				base64: btoa('pdf-31'),
				sizeBytes: 6
			}
		});
		expect(revisi.ticket.status).toBe('Revisi');

		// Staff can cancel ticket in Perlu Perbaikan -> Ditolak
		const cancelled = await mockRequest<{ ticket: Ticket }>('cancelTicket', staffToken, {
			ticketId: 'TRN-20261201-002',
			alasan: 'Pembatalan atas permintaan mahasiswa'
		});
		expect(cancelled.ticket.status).toBe('Ditolak');

		// getFileBlob returns bukti & hasil
		const proofBlob = await mockRequest<FileBlobResponse>('getFileBlob', staffToken, {
			ticketId: 'TRN-20261201-003',
			fileType: 'bukti'
		});
		expect(proofBlob.base64.length).toBeGreaterThan(0);

		const hasilBlob = await mockRequest<FileBlobResponse>('getFileBlob', staffToken, {
			ticketId: 'TRN-20261201-003',
			fileType: 'hasil'
		});
		expect(hasilBlob.fileName).toContain('31%');
	});

	it('paginates and filters closed staff history via getHistory', async () => {
		const staffToken = buildDemoToken('staff');
		const studentToken = buildDemoToken('student');

		// Seed has 2 closed Lulus tickets (TRN-20261129-014 and TRN-20261125-003)
		const page1 = await mockRequest<HistoryPageResponse>('getHistory', staffToken, {
			page: 1,
			pageSize: 1,
			status: 'ALL',
			prodi: 'ALL',
			search: ''
		});
		expect(page1.totalItems).toBe(2);
		expect(page1.totalPages).toBe(2);
		expect(page1.page).toBe(1);
		expect(page1.items).toHaveLength(1);

		const page2 = await mockRequest<HistoryPageResponse>('getHistory', staffToken, {
			page: 2,
			pageSize: 1,
			status: 'ALL',
			prodi: 'ALL',
			search: ''
		});
		expect(page2.page).toBe(2);
		expect(page2.items).toHaveLength(1);
		expect(page2.items[0].idTiket).not.toBe(page1.items[0].idTiket);

		// Filter by prodi + search
		const filtered = await mockRequest<HistoryPageResponse>('getHistory', staffToken, {
			page: 99,
			pageSize: 20,
			status: 'Lulus',
			prodi: 'Manajemen',
			search: 'Dimas'
		});
		expect(filtered.totalItems).toBe(1);
		expect(filtered.page).toBe(1); // clamped
		expect(filtered.items[0].nim).toBe('2003010099');

		// Students are forbidden from getHistory
		await expect(
			mockRequest('getHistory', studentToken, { page: 1, pageSize: 20 })
		).rejects.toMatchObject({ code: 'FORBIDDEN' });
	});

	// Setiap permintaan demo menunggu 220 ms; tes ini memanggil banyak.
	it(
		'filters closed history by completion date range',
		async () => {
			const staffToken = buildDemoToken('staff');
			const studentToken = buildDemoToken('student');
			const naskah = {
				fileName: 'naskah.docx',
				mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
				base64: btoa('dummy-docx'),
				sizeBytes: 10
			};
			const bukti = { fileName: 'struk.png', mimeType: 'image/png', base64: btoa('dummy-png'), sizeBytes: 9 };
			const submitTicket = (judulSingkat: string) =>
				mockRequest<{ ticket: Ticket }>('submitTicket', studentToken, {
					jenisDokumen: 'Proposal Skripsi',
					judulSingkat,
					naskah,
					buktiBayar: bukti
				});

			// Dua tiket selesai barusan, ditambah satu yang belum (tidak boleh muncul).
			for (const judul of ['Rentang pertama', 'Rentang kedua']) {
				const { ticket } = await submitTicket(judul);
				await mockRequest('claimTicket', staffToken, { ticketId: ticket.idTiket });
				await mockRequest('submitResult', staffToken, {
					ticketId: ticket.idTiket,
					skorSimilarity: 10,
					catatanStaff: 'Lolos cek',
					fileHasil: {
						fileName: 'hasil.pdf',
						mimeType: 'application/pdf',
						base64: btoa('dummy-pdf'),
						sizeBytes: 9
					}
				});
			}
			await submitTicket('Rentang belum selesai');

			const query = (range: Record<string, unknown>) =>
				mockRequest<HistoryPageResponse>('getHistory', staffToken, { search: 'rentang', ...range });
			const all = await query({});
			expect(all.items.map((t) => t.judulSingkat)).toEqual(['Rentang kedua', 'Rentang pertama']);

			// Tanggal selesai dihitung tes sendiri, supaya tidak bergantung pada jam saat tes dijalankan.
			const done = new Date(all.items[0].waktuSelesai);
			const day = new Date(done.getFullYear(), done.getMonth(), done.getDate());
			const at = (offset: number) => toISODate(new Date(day.getFullYear(), day.getMonth(), day.getDate() + offset));
			const [yesterday, today, tomorrow] = [at(-1), at(0), at(1)];
			const range = (tanggalDari: string, tanggalSampai: string) => query({ tanggalDari, tanggalSampai });

			// Kedua batas inklusif.
			expect((await range(today, today)).totalItems).toBe(2);
			expect((await range(yesterday, yesterday)).totalItems).toBe(0);
			// Satu batas saja: terbuka di sisi lainnya.
			expect((await range(today, '')).totalItems).toBe(2);
			expect((await range(tomorrow, '')).totalItems).toBe(0);
			expect((await range('', today)).totalItems).toBe(2);
			expect((await range('', yesterday)).totalItems).toBe(0);

			// Format salah dan rentang terbalik ditolak, dengan pesan yang sama seperti server.
			await expect(query({ tanggalDari: '2026-13-01' })).rejects.toMatchObject({
				code: 'VALIDATION_ERROR',
				message: 'Format `tanggalDari` tidak valid (gunakan YYYY-MM-DD).'
			});
			await expect(query({ tanggalSampai: '05-12-2026' })).rejects.toMatchObject({
				code: 'VALIDATION_ERROR',
				message: 'Format `tanggalSampai` tidak valid (gunakan YYYY-MM-DD).'
			});
			await expect(range(tomorrow, today)).rejects.toMatchObject({
				code: 'VALIDATION_ERROR',
				message: 'Tanggal awal tidak boleh melebihi tanggal akhir.'
			});
			await expect(
				mockRequest('getHistory', studentToken, { tanggalDari: today, tanggalSampai: today })
			).rejects.toMatchObject({ code: 'FORBIDDEN' });
		},
		15_000
	);

	it('searches history case-insensitively across non-ASCII letters', async () => {
		const staffToken = buildDemoToken('staff');
		const studentToken = buildDemoToken('student');
		const { ticket } = await mockRequest<{ ticket: Ticket }>('submitTicket', studentToken, {
			jenisDokumen: 'Proposal Skripsi',
			judulSingkat: 'Étude sur le Système',
			naskah: {
				fileName: 'naskah.docx',
				mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
				base64: btoa('dummy-docx'),
				sizeBytes: 10
			},
			buktiBayar: {
				fileName: 'struk.png',
				mimeType: 'image/png',
				base64: btoa('dummy-png'),
				sizeBytes: 9
			}
		});
		await mockRequest('claimTicket', staffToken, { ticketId: ticket.idTiket });
		await mockRequest('submitResult', staffToken, {
			ticketId: ticket.idTiket,
			skorSimilarity: 10,
			catatanStaff: 'Lolos cek',
			fileHasil: {
				fileName: 'hasil.pdf',
				mimeType: 'application/pdf',
				base64: btoa('dummy-pdf'),
				sizeBytes: 9
			}
		});

		const search = (search: string) =>
			mockRequest<HistoryPageResponse>('getHistory', staffToken, { search });
		expect((await search('étude')).totalItems).toBe(1);
		expect((await search('LE SYSTÈME')).totalItems).toBe(1);
		// Aksen tidak dilipat menjadi huruf biasa.
		expect((await search('systeme')).totalItems).toBe(0);
	});

	// Setiap permintaan demo menunggu 220 ms; tes ini memanggil banyak.
	it(
		'deletes a ticket with its files and never reuses its number',
		async () => {
			const staffToken = buildDemoToken('staff');
			const studentToken = buildDemoToken('student');
			const submitTicket = (judulSingkat: string) =>
				mockRequest<{ ticket: Ticket }>('submitTicket', studentToken, {
					jenisDokumen: 'Proposal Skripsi',
					judulSingkat,
					naskah: {
						fileName: 'naskah.docx',
						mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
						base64: btoa('dummy-docx'),
						sizeBytes: 10
					},
					buktiBayar: {
						fileName: 'struk.png',
						mimeType: 'image/png',
						base64: btoa('dummy-png'),
						sizeBytes: 9
					}
				});
			const deleteTicket = (payload: Record<string, unknown>, token = staffToken) =>
				mockRequest<{ ticketId: string; deletedFiles: number; deletedBytes: number }>(
					'deleteTicket',
					token,
					payload
				);

			// Satu putaran cek: naskah, bukti, dan PDF hasil.
			const { ticket } = await submitTicket('Tiket yang akan dihapus');
			await mockRequest('claimTicket', staffToken, { ticketId: ticket.idTiket });
			await mockRequest('submitResult', staffToken, {
				ticketId: ticket.idTiket,
				skorSimilarity: 10,
				catatanStaff: '',
				fileHasil: {
					fileName: 'hasil.pdf',
					mimeType: 'application/pdf',
					base64: btoa('dummy-pdf'),
					sizeBytes: 9
				}
			});
			const storageBefore = (
				await mockRequest<BootstrapData>('getBootstrap', staffToken)
			).storageBytes!;

			await expect(
				deleteTicket({ ticketId: ticket.idTiket }, studentToken)
			).rejects.toMatchObject({ code: 'FORBIDDEN' });

			expect(await deleteTicket({ ticketId: ticket.idTiket })).toEqual({
				ticketId: ticket.idTiket,
				deletedFiles: 3,
				deletedBytes: 10 + 9 + 9
			});
			const history = await mockRequest<HistoryPageResponse>('getHistory', staffToken, {
				search: ticket.idTiket
			});
			expect(history.totalItems).toBe(0);
			const staffBoot = await mockRequest<BootstrapData>('getBootstrap', staffToken);
			expect(staffBoot.tickets.some((t) => t.idTiket === ticket.idTiket)).toBe(false);
			expect(staffBoot.storageBytes).toBe(storageBefore - (10 + 9 + 9));
			const studentBoot = await mockRequest<BootstrapData>('getBootstrap', studentToken);
			expect(studentBoot.tickets.some((t) => t.idTiket === ticket.idTiket)).toBe(false);
			await expect(
				mockRequest('getFileBlob', staffToken, { ticketId: ticket.idTiket, fileType: 'naskah' })
			).rejects.toMatchObject({ code: 'NOT_FOUND', message: 'Tiket tidak ditemukan.' });

			// Tiketnya sudah tidak ada: menghapus lagi tidak melakukan apa-apa.
			await expect(deleteTicket({ ticketId: ticket.idTiket })).rejects.toMatchObject({
				code: 'NOT_FOUND'
			});
			await expect(deleteTicket({})).rejects.toMatchObject({ code: 'NOT_FOUND' });

			// Nomor tiket yang sudah pernah dipakai tidak dikeluarkan lagi.
			const next = await submitTicket('Pengajuan baru');
			expect(next.ticket.idTiket).not.toBe(ticket.idTiket);
			const newest = await submitTicket('Pengajuan terbaru');
			await deleteTicket({ ticketId: newest.ticket.idTiket });
			const after = await submitTicket('Setelah yang terbaru dihapus');
			expect(after.ticket.idTiket).not.toBe(newest.ticket.idTiket);
		},
		15_000
	);

	// Padanan tests/api.rs: "previews and bulk-deletes history by period filter".
	// Setiap permintaan demo menunggu 220 ms; tes ini memanggil banyak.
	it(
		'previews and bulk-deletes history by period filter',
		async () => {
			const staffToken = buildDemoToken('staff');
			const studentToken = buildDemoToken('student');
			// Persona baru yang baru saja mengisi profil: belum punya tiket apa pun, jadi tes ini
			// tidak bergantung pada isi data contoh.
			const student = buildDemoToken('onboarding');
			await mockRequest('saveProfile', student, {
				namaLengkap: 'Budi Santoso',
				nim: '22010011',
				prodi: 'Teknologi Informasi',
				noWhatsapp: '081234567890'
			});
			const submitTicket = (judulSingkat: string) =>
				mockRequest<{ ticket: Ticket }>('submitTicket', student, {
					jenisDokumen: 'Proposal Skripsi',
					judulSingkat,
					naskah: {
						fileName: 'naskah.docx',
						mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
						base64: btoa('dummy-docx'),
						sizeBytes: 10
					},
					buktiBayar: {
						fileName: 'struk.png',
						mimeType: 'image/png',
						base64: btoa('dummy-png'),
						sizeBytes: 9
					}
				});
			const previewDelete = (payload: Record<string, unknown>, token = staffToken) =>
				mockRequest<DeleteHistoryPreview>('previewDeleteHistory', token, payload);
			const bulkDelete = (payload: Record<string, unknown>, token = staffToken) =>
				mockRequest<DeleteHistoryResult>('deleteHistory', token, payload);
			const fileCount = () => {
				let count = 0;
				editDemoDb((db) => {
					count = Object.keys(db.files).length;
				});
				return count;
			};

			const waiting = (await submitTicket('Masih di antrean')).ticket;
			const done: Ticket[] = [];
			const times = ['2025-05-10T02:00:00.000Z', '2025-07-20T02:00:00.000Z', '2025-09-05T02:00:00.000Z'];
			for (const [number, at] of times.entries()) {
				const { ticket } = await submitTicket(`Selesai ke-${number + 1}`);
				await mockRequest('claimTicket', staffToken, { ticketId: ticket.idTiket });
				await mockRequest('submitResult', staffToken, {
					ticketId: ticket.idTiket,
					skorSimilarity: 10,
					catatanStaff: '',
					fileHasil: {
						fileName: 'hasil.pdf',
						mimeType: 'application/pdf',
						base64: btoa('dummy-pdf'),
						sizeBytes: 9
					}
				});
				done.push(ticket);
			}
			// Waktu selesai tidak bisa diatur lewat API.
			editDemoDb((db) => {
				for (const [ticket, at] of done.map((t, i) => [t, times[i]] as const)) {
					db.tickets.find((t) => t.idTiket === ticket.idTiket)!.waktuSelesai = at;
				}
			});
			// Riwayat admin di Mode Demo juga memuat tiket contoh milik mahasiswa lain (server uji
			// mulai dari database kosong), jadi tes ini menyaring tiket mahasiswa tersebut saja.
			const mine = { search: 'budi.baru@kampus.ac.id' };
			const untilAugust = { ...mine, tanggalSampai: '2025-08-31' };
			const actions = ['previewDeleteHistory', 'deleteHistory'] as const;

			// Hanya untuk staf.
			for (const action of actions) {
				await expect(mockRequest(action, studentToken, untilAugust)).rejects.toMatchObject({
					code: 'FORBIDDEN'
				});
			}
			// Tanggal yang salah ditolak seperti di `getHistory`.
			for (const action of actions) {
				await expect(
					mockRequest(action, staffToken, { tanggalSampai: 'Agustus 2025' })
				).rejects.toMatchObject({
					code: 'VALIDATION_ERROR',
					message: 'Format `tanggalSampai` tidak valid (gunakan YYYY-MM-DD).'
				});
			}

			// Pratinjau: dua tiket yang selesai sebelum September, masing-masing naskah, bukti, dan
			// PDF hasil, beserta ukuran berkasnya. Tidak mengubah apa pun.
			const filesBefore = fileCount();
			const storageBefore = (
				await mockRequest<BootstrapData>('getBootstrap', staffToken)
			).storageBytes!;
			const preview = await previewDelete(untilAugust);
			expect(preview.tickets).toBe(2);
			expect(preview.files).toBe(6);
			expect(preview.bytes).toBeGreaterThan(0);
			expect(fileCount()).toBe(filesBefore);

			// Yang dikonfirmasi adalah jumlah pada pratinjau.
			await expect(bulkDelete({ ...untilAugust, expectedTickets: 1 })).rejects.toMatchObject({
				code: 'VALIDATION_ERROR',
				message:
					'Jumlah tiket berubah sejak dihitung (pratinjau 1, sekarang 2). Hitung ulang, lalu hapus lagi.'
			});
			await expect(bulkDelete({ ...untilAugust, expectedTickets: 'dua' })).rejects.toMatchObject({
				code: 'VALIDATION_ERROR',
				message: '`expectedTickets` harus berupa bilangan bulat yang tidak negatif.'
			});
			expect(
				(await mockRequest<HistoryPageResponse>('getHistory', staffToken, mine)).totalItems
			).toBe(3);

			expect(await bulkDelete({ ...untilAugust, expectedTickets: 2 })).toEqual({
				deletedTickets: 2,
				deletedFiles: 6,
				bytes: preview.bytes
			});
			expect(fileCount()).toBe(filesBefore - 6);

			// Riwayat tinggal tiket September; tiket antrean dan berkasnya tidak tersentuh.
			const history = await mockRequest<HistoryPageResponse>('getHistory', staffToken, mine);
			expect(history.items.map((t) => t.idTiket)).toEqual([done[2].idTiket]);
			const staffBoot = await mockRequest<BootstrapData>('getBootstrap', staffToken);
			const mineOnly = (tickets: Ticket[]) =>
				tickets.filter((t) => t.email === 'budi.baru@kampus.ac.id').map((t) => t.idTiket);
			expect(mineOnly(staffBoot.tickets)).toEqual([waiting.idTiket]);
			expect(staffBoot.storageBytes).toBe(storageBefore - preview.bytes);
			const studentBoot = await mockRequest<BootstrapData>('getBootstrap', student);
			expect(mineOnly(studentBoot.tickets)).toEqual([done[2].idTiket, waiting.idTiket]);
			await expect(
				mockRequest('getFileBlob', staffToken, {
					ticketId: done[0].idTiket,
					fileType: 'naskah'
				})
			).rejects.toMatchObject({ code: 'NOT_FOUND', message: 'Tiket tidak ditemukan.' });

			// Dihapus lagi: tidak ada yang cocok lagi, dan itu bukan error.
			expect(await previewDelete(untilAugust)).toEqual({ tickets: 0, files: 0, bytes: 0 });
			expect(await bulkDelete(untilAugust)).toEqual({ deletedTickets: 0, deletedFiles: 0, bytes: 0 });

			// Nomor tiket yang dihapus sekaligus pun tidak dipakai ulang — termasuk nomor terbesar.
			const newest = (await submitTicket('Tiket bernomor terbesar')).ticket;
			await mockRequest('claimTicket', staffToken, { ticketId: newest.idTiket });
			await mockRequest('submitResult', staffToken, {
				ticketId: newest.idTiket,
				skorSimilarity: 10,
				catatanStaff: '',
				fileHasil: {
					fileName: 'hasil.pdf',
					mimeType: 'application/pdf',
					base64: btoa('dummy-pdf'),
					sizeBytes: 9
				}
			});
			editDemoDb((db) => {
				db.tickets.find((t) => t.idTiket === newest.idTiket)!.waktuSelesai =
					'2025-10-01T02:00:00.000Z';
			});
			expect(
				(await bulkDelete({ ...mine, tanggalDari: '2025-08-01' })).deletedTickets
			).toBe(2);
			const after = await submitTicket('Setelah nomor terbesar dihapus');
			expect(after.ticket.idTiket).not.toBe(newest.idTiket);
		},
		20_000
	);
});
