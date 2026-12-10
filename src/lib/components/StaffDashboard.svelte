<script lang="ts">
	import { untrack } from 'svelte';
	import {
		Eye,
		Download,
		CheckSquare,
		Wrench,
		Ban,
		Unlock,
		Search,
		Check,
		SlidersHorizontal,
		ChevronDown,
		Info,
		ListFilter,
		FileCheck2,
		AlertCircle,
		Inbox,
		Clock,
		MessageCircle,
		History,
		FileText,
		LoaderCircle,
		Trash2
	} from '@lucide/svelte';
	import { portal } from '#lib/stores/portal.svelte';
	import { toast } from '#lib/stores/toast.svelte';
	import { isCancelledError } from '#lib/api/client';
	import type {
		DeleteHistoryPreview,
		FileBlobResponse,
		StaffTab,
		TargetPerbaikan,
		Ticket
	} from '#lib/types';
	import {
		base64ToBlobUrl,
		buildTicketWhatsappMessage,
		canReviseTicket,
		downloadButtonLabel,
		fileToPayload,
		formatDateTime,
		formatTotalSize,
		getErrorMessage,
		getRemainingChecks,
		getTargetPerbaikanLabel,
		getWhatsappUrl,
		groupProdiByFaculty,
		isTicketWaitingStudent,
		runWithSlowHint,
		triggerBlobDownload,
		uploadButtonLabel,
		UPLOAD_RULES,
		type UploadPhase
	} from '#lib/utils/format';
	import { PERIODE_PRESETS, resolvePeriode, type PeriodePreset } from '#lib/utils/periode';
	import StatusBadge from '#lib/components/StatusBadge.svelte';
	import CheckHistorySheet from '#lib/components/CheckHistorySheet.svelte';
	import WhatsappSheet from '#lib/components/WhatsappSheet.svelte';
	import Pagination from '#lib/components/Pagination.svelte';
	import ResponsiveSheet from '#lib/components/ResponsiveSheet.svelte';
	import FileDropzone from '#lib/components/FileDropzone.svelte';
	import SegmentedControl from '#lib/components/SegmentedControl.svelte';
	import RefreshErrorBanner from '#lib/components/RefreshErrorBanner.svelte';
	import EmptyState from '#lib/components/ui/EmptyState.svelte';
	import Menu, { type MenuItem } from '#lib/components/ui/Menu.svelte';

	// Filters & pagination for Riwayat
	const HISTORY_PAGE_SIZE = 20;
	const STATUS_OPTIONS = [
		{ value: 'ALL', label: 'Semua' },
		{ value: 'Lulus', label: 'Lulus' },
		{ value: 'Revisi', label: 'Revisi' },
		{ value: 'Ditolak', label: 'Ditolak' }
	];
	let searchQuery = $state('');
	let debouncedSearch = $state('');
	let statusFilter = $state<string>('ALL');
	let prodiFilter = $state<string>('ALL');
	let periodePreset = $state<PeriodePreset>('all');
	let tanggalDari = $state('');
	let tanggalSampai = $state('');
	let historyPageNum = $state(1);

	// Di ponsel filter diubah di dalam lembar "Filter"; isinya baru berlaku setelah "Terapkan".
	let filterSheetOpen = $state(false);
	// Dibuka dari "Hapus semua" saat belum ada periode: beri penerangan, lalu setelah diterapkan
	// lanjut ke konfirmasi.
	let filterSheetExplainDelete = $state(false);
	let filterDraft = $state<{
		status: string;
		prodi: string;
		periode: PeriodePreset;
		dari: string;
		sampai: string;
	}>({ status: 'ALL', prodi: 'ALL', periode: 'all', dari: '', sampai: '' });

	// Proof preview modal
	let proofSheetOpen = $state(false);
	let proofTicket = $state<Ticket | null>(null);
	let proofLoading = $state(false);
	let proofError = $state<string | null>(null);
	let proofBlob = $state<FileBlobResponse | null>(null);
	let proofObjectUrl = $state<string | null>(null);
	let proofReqSeq = 0;

	// Input Result modal
	let resultSheetOpen = $state(false);
	let resultTicket = $state<Ticket | null>(null);
	let skorStr = $state('');
	let resultPdf = $state<File | null>(null);
	let resultPdfErr = $state<string | null>(null);
	let resultCatatan = $state('');
	let resultFormErr = $state<string | null>(null);

	// Request Fix modal
	let reqFixSheetOpen = $state(false);
	let reqFixTicket = $state<Ticket | null>(null);
	let reqFixTarget = $state<Exclude<TargetPerbaikan, ''>>('Naskah');
	let reqFixAlasan = $state('');
	let reqFixCatatan = $state('');
	let reqFixErr = $state<string | null>(null);

	// Reject / Cancel modal
	let cancelSheetOpen = $state(false);
	let cancelTicketTarget = $state<Ticket | null>(null);
	let cancelAlasan = $state('');
	let cancelCatatan = $state('');
	let cancelConfirmed = $state(false);
	let cancelErr = $state<string | null>(null);

	// Delete ticket confirmation
	let deleteSheetOpen = $state(false);
	let deleteTicketTarget = $state<Ticket | null>(null);
	let deleteErr = $state<string | null>(null);

	// Bulk delete of the filtered Riwayat
	let bulkDeleteSheetOpen = $state(false);
	let bulkDeletePreview = $state<DeleteHistoryPreview | null>(null);
	let bulkDeletePreviewError = $state<string | null>(null);
	let bulkDeleteError = $state<string | null>(null);
	let bulkDeleteReqSeq = 0;

	// WhatsApp preview & send modal
	let waSheetOpen = $state(false);
	let waTicket = $state<Ticket | null>(null);
	let waMessage = $state('');
	let sendWaAfterSave = $state(false);

	// Check history modal
	let historySheetOpen = $state(false);
	let historyTicket = $state<Ticket | null>(null);

	// Certificate PDF generation state
	let downloadingCertId = $state<string | null>(null);

	let batasLulus = $derived(portal.settings?.batasLulusSimilarity ?? 25);
	let maksCek = $derived(portal.settings?.maksCekPerTiket ?? 3);

	// Metrics
	let countWaiting = $derived(portal.tickets.filter((t) => t.status === 'Menunggu').length);
	let countProcessing = $derived(portal.tickets.filter((t) => t.status === 'Diproses').length);
	let countFixPending = $derived(
		portal.tickets.filter((t) => isTicketWaitingStudent(t, maksCek)).length
	);

	let metrics = $derived<{ id: StaffTab; label: string; value: number; tone: string }[]>([
		{ id: 'antrean', label: 'Menunggu', value: countWaiting, tone: 'var(--text-3)' },
		{ id: 'antrean', label: 'Diproses', value: countProcessing, tone: 'var(--st-processing)' },
		{ id: 'perbaikan', label: 'Perbaikan / Revisi', value: countFixPending, tone: 'var(--st-fix)' }
	]);

	let pageTitle = $derived(
		portal.staffTab === 'antrean'
			? 'Antrean'
			: portal.staffTab === 'perbaikan'
				? 'Menunggu perbaikan & revisi'
				: 'Riwayat'
	);

	// Tab datasets
	let activeQueue = $derived(
		portal.tickets
			.filter((t) => t.status === 'Menunggu' || t.status === 'Diproses')
			.sort((a, b) => new Date(a.timestamp).getTime() - new Date(b.timestamp).getTime())
	);

	let fixQueue = $derived(
		portal.tickets
			.filter((t) => isTicketWaitingStudent(t, maksCek))
			.sort((a, b) => new Date(b.waktuUpdate).getTime() - new Date(a.waktuUpdate).getTime())
	);

	let historyList = $derived(portal.historyPage?.items ?? []);
	let historyTotalItems = $derived(portal.historyPage?.totalItems ?? 0);
	let historyTotalPages = $derived(portal.historyPage?.totalPages ?? 1);
	let historyCurrentPage = $derived(portal.historyPage?.page ?? historyPageNum);
	// "Hapus filter" hanya muncul kalau ada filter yang bukan nilai bawaannya.
	let hasActiveFilter = $derived(
		searchQuery.trim() !== '' ||
			statusFilter !== 'ALL' ||
			prodiFilter !== 'ALL' ||
			periodePreset !== 'all'
	);
	// Hapus massal hanya untuk satu periode: "Semua waktu" (atau periode kustom tanpa tanggal)
	// berarti seluruh riwayat, dan tombolnya memang tentang satu periode.
	let hasBoundedPeriode = $derived(
		periodePreset !== 'all' && (periodePreset !== 'custom' || Boolean(tanggalDari || tanggalSampai))
	);

	let tabCount = $derived(
		portal.staffTab === 'antrean'
			? activeQueue.length
			: portal.staffTab === 'perbaikan'
				? fixQueue.length
				: historyTotalItems
	);

	$effect(() => {
		const raw = searchQuery;
		const timer = window.setTimeout(() => {
			if (debouncedSearch !== raw) {
				debouncedSearch = raw;
				historyPageNum = 1;
			}
		}, 320);
		return () => window.clearTimeout(timer);
	});

	$effect(() => {
		if (portal.staffTab !== 'riwayat') return;
		void portal.historyVersion;
		loadHistoryPage();
	});

	/** Saringan Riwayat yang sedang dipakai, tanpa nomor halaman. */
	function historyFilterParams() {
		return {
			search: debouncedSearch,
			status: statusFilter,
			prodi: prodiFilter,
			...resolvePeriode(periodePreset, tanggalDari, tanggalSampai)
		};
	}

	// Membaca semua filter riwayat. Dipanggil dari effect, jadi perubahan filter mana pun
	// memuat halaman itu lagi.
	function loadHistoryPage() {
		void portal.loadHistory({
			page: historyPageNum,
			pageSize: HISTORY_PAGE_SIZE,
			...historyFilterParams()
		});
	}

	function setHistoryStatusFilter(next: string) {
		statusFilter = next;
		historyPageNum = 1;
	}

	function setHistoryProdiFilter(next: string) {
		prodiFilter = next;
		historyPageNum = 1;
	}

	function setPeriodePreset(next: string) {
		// "Kustom…" dimulai dari rentang periode yang tadi dipilih, tinggal disesuaikan.
		if (next === 'custom') {
			const current = resolvePeriode(periodePreset, tanggalDari, tanggalSampai);
			tanggalDari = current.tanggalDari;
			tanggalSampai = current.tanggalSampai;
		}
		periodePreset = next as PeriodePreset;
		historyPageNum = 1;
	}

	function setTanggalDari(next: string) {
		tanggalDari = next;
		historyPageNum = 1;
	}

	function setTanggalSampai(next: string) {
		tanggalSampai = next;
		historyPageNum = 1;
	}

	function resetHistoryFilters() {
		searchQuery = '';
		debouncedSearch = '';
		statusFilter = 'ALL';
		prodiFilter = 'ALL';
		periodePreset = 'all';
		tanggalDari = '';
		tanggalSampai = '';
		historyPageNum = 1;
	}

	let dynamicFixReasons = $derived.by(() => {
		const naskahReasons = portal.settings?.daftarAlasanPerbaikanNaskah || [];
		const bayarReasons = portal.settings?.daftarAlasanPerbaikanBayar || [];
		if (reqFixTarget === 'Naskah') return naskahReasons;
		if (reqFixTarget === 'Bukti_Bayar') return bayarReasons;
		return [...naskahReasons, ...bayarReasons];
	});

	$effect(() => {
		const list = dynamicFixReasons;
		if (list.length > 0 && !list.includes(reqFixAlasan) && reqFixAlasan !== '__custom__') {
			reqFixAlasan = list[0];
		}
	});

	$effect(() => {
		if (!proofSheetOpen) {
			proofReqSeq++;
			untrack(() => {
				if (proofObjectUrl) {
					URL.revokeObjectURL(proofObjectUrl);
					proofObjectUrl = null;
				}
			});
			proofBlob = null;
			proofError = null;
			proofLoading = false;
		}
	});

	$effect(() => {
		return () => {
			if (proofObjectUrl) URL.revokeObjectURL(proofObjectUrl);
		};
	});

	let parsedSkor = $derived.by(() => {
		if (skorStr.trim() === '') return null;
		const n = Number(skorStr);
		if (Number.isNaN(n) || n < 0 || n > 100) return null;
		return Math.round(n);
	});

	let previewOutcome = $derived.by(() => {
		if (parsedSkor === null) return null;
		return parsedSkor <= batasLulus ? 'Lulus' : 'Revisi';
	});

	async function openProofPreview(ticket: Ticket) {
		const seq = ++proofReqSeq;
		proofTicket = ticket;
		proofError = null;
		proofBlob = null;
		if (proofObjectUrl) {
			URL.revokeObjectURL(proofObjectUrl);
			proofObjectUrl = null;
		}
		proofSheetOpen = true;
		proofLoading = true;
		try {
			const blob = await portal.fetchFileBlob(ticket.idTiket, 'bukti');
			if (seq !== proofReqSeq || !proofSheetOpen) return;
			proofBlob = blob;
			proofObjectUrl = base64ToBlobUrl(blob.base64, blob.mimeType);
		} catch (err) {
			if (seq !== proofReqSeq || !proofSheetOpen) return;
			proofError = getErrorMessage(err, 'Gagal memuat surat lampiran.');
		} finally {
			if (seq === proofReqSeq) {
				proofLoading = false;
			}
		}
	}

	function openResultModal(ticket: Ticket) {
		resultTicket = ticket;
		skorStr = '';
		resultPdf = null;
		resultPdfErr = null;
		resultCatatan = '';
		resultFormErr = null;
		sendWaAfterSave = false;
		resultSheetOpen = true;
	}

	function openRequestFixModal(ticket: Ticket) {
		reqFixTicket = ticket;
		reqFixTarget = 'Naskah';
		reqFixAlasan = portal.settings?.daftarAlasanPerbaikanNaskah[0] || '';
		reqFixCatatan = '';
		reqFixErr = null;
		sendWaAfterSave = false;
		reqFixSheetOpen = true;
	}

	function openCancelModal(ticket: Ticket) {
		cancelTicketTarget = ticket;
		cancelAlasan = portal.settings?.daftarAlasanTolakPermanen[0] || '';
		cancelCatatan = '';
		cancelConfirmed = false;
		cancelErr = null;
		sendWaAfterSave = false;
		cancelSheetOpen = true;
	}

	function getPortalOrigin(): string {
		return typeof window !== 'undefined' ? window.location.origin : '';
	}

	function openWhatsappSheet(ticket: Ticket) {
		waTicket = ticket;
		waMessage = buildTicketWhatsappMessage(ticket, getPortalOrigin(), maksCek);
		waSheetOpen = true;
	}

	function openHistorySheet(ticket: Ticket) {
		historyTicket = ticket;
		historySheetOpen = true;
	}

	function isHasilDownloading(ticket: Ticket): boolean {
		return (
			(ticket.riwayatCek?.length ?? 0) <= 1 &&
			portal.busyActionKey === `blob:${ticket.idTiket}:hasil`
		);
	}

	function isClaiming(ticket: Ticket): boolean {
		return portal.busyActionKey === `claim:${ticket.idTiket}`;
	}

	/** Tooltip tombol "Naskah" saat mengunduh. Jumlah data tidak masuk label tombolnya: tombol aksi
	    di baris ini berbagi lebar yang sempit di ponsel. */
	function claimDownloadLabel(ticket: Ticket): string {
		return downloadButtonLabel(
			portal.downloadProgress?.key === `claim:${ticket.idTiket}`
				? portal.downloadProgress.loaded
				: null
		);
	}

	function handleHasilClick(ticket: Ticket) {
		if ((ticket.riwayatCek?.length ?? 0) > 1) {
			openHistorySheet(ticket);
			return;
		}
		void portal.downloadFile(ticket.idTiket, 'hasil');
	}

	async function handleDownloadCertificate(ticket: Ticket) {
		if (ticket.status !== 'Lulus' || downloadingCertId === ticket.idTiket) return;
		downloadingCertId = ticket.idTiket;
		try {
			const { downloadCertificate } = await import('#lib/utils/downloadCertificate');
			await downloadCertificate(ticket, { batasLulusSimilarity: batasLulus });
		} finally {
			downloadingCertId = null;
		}
	}

	function resetWhatsappTemplate() {
		if (!waTicket) return;
		waMessage = buildTicketWhatsappMessage(waTicket, getPortalOrigin(), maksCek);
	}

	function queueMenu(t: Ticket): MenuItem[] {
		const items: MenuItem[] = [
			{ label: 'Minta perbaikan', icon: Wrench, onSelect: () => openRequestFixModal(t) }
		];
		if ((t.riwayatCek?.length ?? 0) > 0) {
			items.push({
				label: `Riwayat cek (${t.riwayatCek.length})`,
				icon: History,
				onSelect: () => openHistorySheet(t)
			});
		}
		if (t.status === 'Diproses') {
			items.push({
				label: 'Lepas kunci',
				icon: Unlock,
				disabled: portal.busyActionKey === `release:${t.idTiket}`,
				onSelect: () => void portal.releaseTicket(t.idTiket)
			});
		}
		items.push({
			label: 'Tolak permanen',
			icon: Ban,
			danger: true,
			separated: true,
			onSelect: () => openCancelModal(t)
		});
		items.push({
			label: 'Hapus tiket',
			icon: Trash2,
			danger: true,
			onSelect: () => openDeleteModal(t)
		});
		return items;
	}

	function downloadNaskahMenuItem(t: Ticket): MenuItem {
		return {
			label: 'Unduh naskah',
			icon: Download,
			disabled: portal.busyActionKey === `blob:${t.idTiket}:naskah`,
			onSelect: () => void portal.downloadFile(t.idTiket, 'naskah')
		};
	}

	function fixMenu(t: Ticket): MenuItem[] {
		const items: MenuItem[] = [];
		if (t.fileNaskahId) {
			items.push(downloadNaskahMenuItem(t));
		}
		items.push({
			label: 'Tolak permanen',
			icon: Ban,
			danger: true,
			separated: items.length > 0,
			onSelect: () => openCancelModal(t)
		});
		items.push({
			label: 'Hapus tiket',
			icon: Trash2,
			danger: true,
			onSelect: () => openDeleteModal(t)
		});
		return items;
	}

	function historyMenu(t: Ticket): MenuItem[] {
		const items: MenuItem[] = t.fileNaskahId ? [downloadNaskahMenuItem(t)] : [];
		items.push({
			label: 'Hapus tiket',
			icon: Trash2,
			danger: true,
			separated: items.length > 0,
			onSelect: () => openDeleteModal(t)
		});
		return items;
	}

	async function handleResultSubmit(e: SubmitEvent) {
		e.preventDefault();
		if (!resultTicket) return;
		resultFormErr = null;

		if (parsedSkor === null) {
			resultFormErr = 'Masukkan nilai similarity antara 0 hingga 100.';
			return;
		}
		if (!resultPdf) {
			resultPdfErr = 'File PDF hasil Turnitin wajib diunggah.';
			return;
		}

		const targetId = resultTicket.idTiket;
		const skorNilai = parsedSkor;
		const shouldOpenWa = sendWaAfterSave && Boolean(getWhatsappUrl(resultTicket.noWhatsapp));
		try {
			resultUploadPhase = 'reading';
			const filePayload = await fileToPayload(resultPdf);
			const updated = await runWithSlowHint(
				(p) => (resultUploadPhase = p),
				() =>
					portal.submitResult({
						ticketId: targetId,
						skorSimilarity: skorNilai,
						catatanStaff: resultCatatan.trim(),
						fileHasil: filePayload
					})
			);
			resultSheetOpen = false;
			if (shouldOpenWa && updated) {
				openWhatsappSheet(updated);
			}
		} catch (err) {
			resultUploadPhase = 'idle';
			if (!isCancelledError(err)) resultFormErr = getErrorMessage(err, 'Gagal menyimpan hasil Turnitin.');
		}
	}

	async function handleReqFixSubmit(e: SubmitEvent) {
		e.preventDefault();
		if (!reqFixTicket) return;
		reqFixErr = null;
		const alasan = reqFixAlasan === '__custom__' ? '' : reqFixAlasan;
		if (!alasan && !reqFixCatatan.trim()) {
			reqFixErr = 'Pilih alasan standar atau isi catatan tambahan.';
			return;
		}

		const targetId = reqFixTicket.idTiket;
		const shouldOpenWa = sendWaAfterSave && Boolean(getWhatsappUrl(reqFixTicket.noWhatsapp));
		try {
			await portal.requestFix({
				ticketId: targetId,
				targetPerbaikan: reqFixTarget,
				alasan,
				catatanTambahan: reqFixCatatan.trim()
			});
			reqFixSheetOpen = false;
			if (shouldOpenWa) {
				const updated = portal.tickets.find((item) => item.idTiket === targetId);
				if (updated) openWhatsappSheet(updated);
			}
		} catch (err) {
			reqFixErr = getErrorMessage(err, 'Gagal mengirim permintaan perbaikan.');
		}
	}

	async function handleCancelSubmit(e: SubmitEvent) {
		e.preventDefault();
		if (!cancelTicketTarget) return;
		cancelErr = null;
		if (!cancelConfirmed) {
			cancelErr = 'Centang konfirmasi pembatalan permanen terlebih dahulu.';
			return;
		}
		const combined = cancelCatatan.trim()
			? `${cancelAlasan} — ${cancelCatatan.trim()}`
			: cancelAlasan;
		if (!combined) {
			cancelErr = 'Alasan pembatalan wajib diisi.';
			return;
		}

		const targetId = cancelTicketTarget.idTiket;
		const shouldOpenWa =
			sendWaAfterSave && Boolean(getWhatsappUrl(cancelTicketTarget.noWhatsapp));
		try {
			const updated = await portal.cancelTicket({
				ticketId: targetId,
				alasan: combined
			});
			cancelSheetOpen = false;
			if (shouldOpenWa && updated) {
				openWhatsappSheet(updated);
			}
		} catch (err) {
			cancelErr = getErrorMessage(err, 'Gagal membatalkan tiket.');
		}
	}

	function openDeleteModal(ticket: Ticket) {
		deleteTicketTarget = ticket;
		deleteErr = null;
		deleteSheetOpen = true;
	}

	async function handleDeleteConfirm() {
		if (!deleteTicketTarget) return;
		deleteErr = null;
		try {
			await portal.deleteTicket(deleteTicketTarget.idTiket);
			deleteSheetOpen = false;
		} catch (err) {
			deleteErr = getErrorMessage(err, 'Gagal menghapus tiket.');
		}
	}

	function formatLongDate(ymd: string): string {
		return new Intl.DateTimeFormat('id-ID', {
			day: 'numeric',
			month: 'long',
			year: 'numeric'
		}).format(new Date(`${ymd}T00:00:00`));
	}

	/** Periode yang sedang dipilih, mis. "Bulan lalu" atau "Sampai 31 Agustus 2025". */
	let periodeLabel = $derived.by(() => {
		if (periodePreset !== 'custom') {
			return PERIODE_PRESETS.find((preset) => preset.value === periodePreset)?.label ?? '';
		}
		if (tanggalDari && tanggalSampai) {
			return `${formatLongDate(tanggalDari)} – ${formatLongDate(tanggalSampai)}`;
		}
		if (tanggalDari) return `Sejak ${formatLongDate(tanggalDari)}`;
		if (tanggalSampai) return `Sampai ${formatLongDate(tanggalSampai)}`;
		return 'Semua waktu';
	});

	/** Filter yang sedang dipakai, seperti yang terbaca di bilah filter. */
	let bulkDeleteSummary = $derived(
		[
			`Periode: ${periodeLabel}`,
			statusFilter !== 'ALL' ? `Status: ${statusFilter}` : '',
			prodiFilter !== 'ALL' ? `Prodi: ${prodiFilter}` : '',
			debouncedSearch.trim() ? `Kata kunci: “${debouncedSearch.trim()}”` : ''
		]
			.filter(Boolean)
			.join(' · ')
	);

	/** Filter yang sedang aktif (bukan nilai bawaannya): satu label per saringan. */
	let activeFilterLabels = $derived(
		[
			statusFilter !== 'ALL' ? statusFilter : '',
			prodiFilter !== 'ALL' ? prodiFilter : '',
			periodePreset !== 'all' ? periodeLabel : '',
			searchQuery.trim() ? `“${searchQuery.trim()}”` : ''
		].filter(Boolean)
	);
	// Ringkasan filter di ponsel dan jumlahnya di tombol "Filter".
	let activeFilterSummary = $derived(activeFilterLabels.join(' · '));
	let activeFilterCount = $derived(activeFilterLabels.length);

	let draftHasActiveFilter = $derived(
		filterDraft.status !== 'ALL' || filterDraft.prodi !== 'ALL' || filterDraft.periode !== 'all'
	);
	let draftHasBoundedPeriode = $derived(
		filterDraft.periode !== 'all' &&
			(filterDraft.periode !== 'custom' || Boolean(filterDraft.dari || filterDraft.sampai))
	);

	/** Menu "⋮" di bilah filter desktop: kedua aksi "Hapus…" ada di satu tempat. */
	let historyActionsMenu = $derived.by<MenuItem[]>(() => {
		const items: MenuItem[] = [
			{
				header: true,
				label: `${historyTotalItems.toLocaleString('id-ID')} tiket cocok dengan filter`,
				description: !hasBoundedPeriode
					? 'Pilih dulu sebuah periode untuk menghapus'
					: historyTotalItems === 0
						? 'Tidak ada tiket yang cocok'
						: periodeLabel
			}
		];
		if (hasActiveFilter) {
			items.push({ label: 'Hapus filter', icon: ListFilter, onSelect: resetHistoryFilters });
		}
		items.push({
			label: 'Hapus semua yang tampil',
			icon: Trash2,
			danger: true,
			// Aksi permanen dipisah garis dari "Hapus filter" supaya tidak salah tekan.
			separated: hasActiveFilter,
			disabled: !hasBoundedPeriode || historyTotalItems === 0,
			onSelect: () => void openBulkDeleteModal()
		});
		return items;
	});

	let isPreviewingBulkDelete = $derived(portal.busyActionKey === 'deleteHistory:preview');
	let isDeletingHistory = $derived(portal.busyActionKey === 'deleteHistory');
	let canConfirmBulkDelete = $derived(
		Boolean(bulkDeletePreview && bulkDeletePreview.tickets > 0) && !isPreviewingBulkDelete
	);

	async function loadBulkDeletePreview() {
		const seq = ++bulkDeleteReqSeq;
		bulkDeletePreview = null;
		bulkDeletePreviewError = null;
		try {
			const preview = await portal.previewDeleteHistory(historyFilterParams());
			if (seq === bulkDeleteReqSeq) bulkDeletePreview = preview;
		} catch (err) {
			if (seq === bulkDeleteReqSeq) {
				bulkDeletePreviewError = getErrorMessage(err, 'Gagal menghitung tiket yang akan dihapus.');
			}
		}
	}

	async function openBulkDeleteModal() {
		// Kata kunci yang baru diketik langsung dipakai, supaya yang dihitung sama dengan yang tampil.
		if (debouncedSearch !== searchQuery) {
			debouncedSearch = searchQuery;
			historyPageNum = 1;
		}
		bulkDeleteError = null;
		bulkDeleteSheetOpen = true;
		await loadBulkDeletePreview();
	}

	async function handleBulkDeleteConfirm() {
		if (!canConfirmBulkDelete || !bulkDeletePreview) return;
		bulkDeleteError = null;
		// Halaman yang sedang terbuka bisa saja kosong sesudah banyak tiket dihapus.
		historyPageNum = 1;
		try {
			await portal.deleteHistory(historyFilterParams(), bulkDeletePreview.tickets);
			bulkDeleteSheetOpen = false;
		} catch (err) {
			bulkDeleteError = getErrorMessage(err, 'Gagal menghapus riwayat.');
			// Jumlahnya mungkin sudah berubah sejak pratinjau: hitung ulang, supaya yang
			// dikonfirmasi berikutnya memang yang baru.
			void loadBulkDeletePreview();
		}
	}

	/** Lembar "Filter" di ponsel, dimulai dari filter yang sedang dipakai. */
	function openFilterSheet(explainDelete = false) {
		filterDraft = {
			status: statusFilter,
			prodi: prodiFilter,
			periode: periodePreset,
			dari: tanggalDari,
			sampai: tanggalSampai
		};
		filterSheetExplainDelete = explainDelete;
		filterSheetOpen = true;
	}

	// "Kustom…" dimulai dari rentang periode yang tadi dipilih, sama seperti di bilah filter.
	function setDraftPeriode(next: string) {
		if (next === 'custom') {
			const current = resolvePeriode(filterDraft.periode, filterDraft.dari, filterDraft.sampai);
			filterDraft.dari = current.tanggalDari;
			filterDraft.sampai = current.tanggalSampai;
		}
		filterDraft.periode = next as PeriodePreset;
	}

	function applyFilterSheet() {
		statusFilter = filterDraft.status;
		prodiFilter = filterDraft.prodi;
		tanggalDari = filterDraft.dari;
		tanggalSampai = filterDraft.sampai;
		periodePreset = filterDraft.periode;
		historyPageNum = 1;
		filterSheetOpen = false;
		// Dibuka dari "Hapus semua": begitu periodenya satu periode, lanjut ke konfirmasi.
		if (filterSheetExplainDelete && hasBoundedPeriode) void openBulkDeleteModal();
	}

	function clearFiltersFromSheet() {
		resetHistoryFilters();
		filterSheetOpen = false;
	}

	/** Tombol "Hapus semua" di ponsel: tanpa satu periode, arahkan ke lembar "Filter" dulu. */
	function handleBulkDeleteClick() {
		if (!hasBoundedPeriode) {
			openFilterSheet(true);
			return;
		}
		void openBulkDeleteModal();
	}

	let isSavingResult = $derived(
		resultTicket ? portal.busyActionKey === `submitResult:${resultTicket.idTiket}` : false
	);
	let resultUploadPhase = $state<UploadPhase>('idle');
	let resultUploading = $derived(resultUploadPhase === 'uploading' || resultUploadPhase === 'slow');
	let isSavingReqFix = $derived(
		reqFixTicket ? portal.busyActionKey === `requestFix:${reqFixTicket.idTiket}` : false
	);
	let isSavingCancel = $derived(
		cancelTicketTarget ? portal.busyActionKey === `cancel:${cancelTicketTarget.idTiket}` : false
	);
	let isDeletingTicket = $derived(
		deleteTicketTarget
			? portal.busyActionKey === `delete:${deleteTicketTarget.idTiket}`
			: false
	);

	let proofHasActions = $derived(
		Boolean(proofTicket && (proofBlob || getWhatsappUrl(proofTicket.noWhatsapp)))
	);
</script>

<!-- Pilihan prodi dan periode dipakai dua kali: di bilah filter desktop dan di lembar "Filter".
     `label` hanya untuk yang tanpa label terlihat. -->
{#snippet prodiSelect(
	id: string,
	cls: string,
	label: string,
	get: () => string,
	set: (value: string) => void
)}
	<select {id} class="input {cls}" bind:value={() => get(), set} aria-label={label || undefined}>
		<option value="ALL">Semua prodi</option>
		{#each groupProdiByFaculty(portal.settings?.daftarProdi || []) as group (group.faculty)}
			<optgroup label={group.faculty}>
				{#each group.prodi as prodi (prodi)}
					<option value={prodi}>{prodi}</option>
				{/each}
			</optgroup>
		{/each}
	</select>
{/snippet}

{#snippet periodeSelect(
	id: string,
	cls: string,
	label: string,
	get: () => string,
	set: (value: string) => void
)}
	<select {id} class="input {cls}" bind:value={() => get(), set} aria-label={label || undefined}>
		{#each PERIODE_PRESETS as preset (preset.value)}
			<option value={preset.value}>{preset.label}</option>
		{/each}
	</select>
{/snippet}

{#snippet hasilDownloadBtn(t: Ticket)}
	{@const busy = isHasilDownloading(t)}
	{@const key = `blob:${t.idTiket}:hasil`}
	{@const loaded = busy && portal.downloadProgress?.key === key ? portal.downloadProgress.loaded : null}
	<button
		type="button"
		class="btn btn-secondary btn-sm act"
		class:is-busy={busy}
		title={busy ? downloadButtonLabel(loaded) : undefined}
		aria-busy={busy}
		disabled={busy}
		onclick={() => handleHasilClick(t)}
	>
		{#if busy}
			<LoaderCircle size={15} class="spin" />
		{:else}
			<Download size={15} />
		{/if}
		Hasil
	</button>
{/snippet}

<!-- Satu blok mahasiswa untuk semua lebar layar: nama (dengan tombol WhatsApp), NIM · prodi,
     lalu ID tiket · waktu. `timeLabel` menjelaskan waktu yang ditampilkan bila perlu. -->
{#snippet studentCell(t: Ticket, timeLabel: string, timeValue: string)}
	<div class="c-stud">
		<div class="stud-head">
			<strong class="r-title name">{t.nama}</strong>
			{#if t.noWhatsapp && getWhatsappUrl(t.noWhatsapp)}
				<button
					type="button"
					class="wa-btn pressable"
					title="Kirim pesan WhatsApp ke {t.nama}"
					aria-label="Kirim pesan WhatsApp ke {t.nama}"
					onclick={() => openWhatsappSheet(t)}
				>
					<MessageCircle size={15} />
				</button>
			{/if}
		</div>
		<span class="r-meta mono">{t.nim} · {t.prodi}</span>
		<span class="r-meta tnum">
			<span class="mono">{t.idTiket}</span> · <span class="nowrap">{timeLabel}{timeValue}</span>
		</span>
	</div>
{/snippet}

<!-- Baris judul kolom tata letak tabel. Kolom "Skor" hanya ada di Riwayat; `noscore` membuat kolom
     dokumen memakai lengkung skor yang tidak terpakai. -->
{#snippet rowHeader(hasScore: boolean)}
	<div class="thead" class:noscore={!hasScore} aria-hidden="true">
		<span>Mahasiswa</span>
		{#if hasScore}
			<span>Skor</span>
		{/if}
		<span>Dokumen</span>
		<span class="th-actions">Aksi</span>
	</div>
{/snippet}

<div class="page">
	{#key portal.staffTab}
		<div class="page-enter">
			<section class="metrics surface" aria-label="Ringkasan">
				{#each metrics as m (m.label)}
					<button
						type="button"
						class="metric pressable"
						aria-label="{m.label}: {m.value}"
						onclick={() => (portal.staffTab = m.id)}
					>
						<span class="metric-label"><i class="dot" style="background: {m.tone}"></i>{m.label}</span>
						<span class="metric-value tnum">{m.value}</span>
					</button>
				{/each}
				<div
					class="metric"
					title="Total ukuran semua berkas di server: naskah, surat lampiran, dan PDF hasil"
				>
					<span class="metric-label"><i class="dot" style="background: var(--text-3)"></i>Ukuran berkas</span>
					<span class="metric-value tnum">{formatTotalSize(portal.storageBytes)}</span>
				</div>
			</section>

			<header class="page-head">
				<div class="page-head-title">
					<h1 class="page-title">{pageTitle}</h1>
					<span class="count-pill">{tabCount}</span>
				</div>
				{#if portal.staffTab === 'riwayat' && portal.historyLoading && historyList.length > 0}
					<div class="page-head-actions">
						<span class="hist-loading-note">
							<span class="spinner" aria-hidden="true"></span>
							Memuat…
						</span>
					</div>
				{/if}
			</header>

			<RefreshErrorBanner />

			{#if portal.staffTab === 'antrean'}
				{#if activeQueue.length === 0}
					<EmptyState icon={Inbox} title="Antrean kosong" text="Tidak ada naskah berstatus Menunggu atau Diproses." />
				{:else}
					<div class="tlist">
						{@render rowHeader(false)}
						{#each activeQueue as t, i (t.idTiket)}
							<article
								class="trow staff noscore rise"
								class:is-processing={t.status === 'Diproses'}
								style="--i: {i}"
							>
								<div class="c-status">
									<StatusBadge
										status={t.status}
										updatedBadge={t.jumlahPerbaikan > 0}
										checkBadge={t.jumlahCek > 0 ? `Revisi #${t.jumlahCek}` : ''}
									/>
								</div>

								{@render studentCell(t, '', formatDateTime(t.timestamp))}

								<div class="c-doc">
									<span class="r-type">{t.jenisDokumen}</span>
									<span class="r-title" title={t.judulSingkat}>{t.judulSingkat}</span>
									{#if t.status === 'Diproses' && t.diprosesOleh}
										<span class="r-meta">Dikunci oleh {t.diprosesOleh}</span>
									{/if}
								</div>

								<div class="c-actions r-actions">
									<button
										type="button"
										class="btn btn-secondary btn-sm act act-long"
										title="Pratinjau surat lampiran"
										onclick={() => void openProofPreview(t)}
									>
										<Eye size={15} />
										Lampiran
									</button>
									<button
										type="button"
										class="btn btn-secondary btn-sm act"
										disabled={isClaiming(t)}
										aria-busy={isClaiming(t)}
										title={isClaiming(t)
											? claimDownloadLabel(t)
											: 'Unduh naskah (tiket terkunci sebagai Diproses)'}
										onclick={() => void portal.claimAndDownloadNaskah(t.idTiket)}
									>
										{#if isClaiming(t)}
											<LoaderCircle size={15} class="spin" />
										{:else}
											<Download size={15} />
										{/if}
										Naskah
									</button>
									<button
										type="button"
										class="btn btn-primary btn-sm act"
										onclick={() => openResultModal(t)}
									>
										<CheckSquare size={15} />
										Hasil
									</button>
									<Menu label="Aksi lain" items={queueMenu(t)} />
								</div>
							</article>
						{/each}
					</div>
				{/if}
			{:else if portal.staffTab === 'perbaikan'}
				{#if fixQueue.length === 0}
					<EmptyState
						icon={AlertCircle}
						title="Tidak ada tiket menunggu mahasiswa"
						text="Semua perbaikan berkas dan naskah revisi sudah dikirim ulang oleh mahasiswa."
					/>
				{:else}
					<div class="tlist">
						{@render rowHeader(false)}
						{#each fixQueue as t, i (t.idTiket)}
							{@const isRevisiOpen = canReviseTicket(t, maksCek)}
							{@const noteLabel = isRevisiOpen
								? `Skor ${t.skorSimilarity ?? '-'}% · Sisa ${getRemainingChecks(t, maksCek)}x revisi:`
								: `${getTargetPerbaikanLabel(t.targetPerbaikan)}:`}
							{@const noteText = isRevisiOpen
								? (t.catatanStaff || 'Menunggu naskah revisi mahasiswa.')
								: (t.catatanStaff || '—')}
							<article class="trow staff is-fix noscore rise" style="--i: {i}">
								<div class="c-status">
									<StatusBadge
										status={t.status}
										checkBadge={t.jumlahCek > 0 ? `Cek ${t.jumlahCek}/${maksCek}` : ''}
									/>
								</div>

								{@render studentCell(t, isRevisiOpen ? 'Dicek ' : 'Diminta ', formatDateTime(t.waktuUpdate))}

								<div class="c-doc">
									<span class="r-type">{t.jenisDokumen}</span>
									<span class="r-title" title={t.judulSingkat}>{t.judulSingkat}</span>
									<p class="r-note" title={`${noteLabel} ${noteText}`}>
										<b>{noteLabel}</b>
										{noteText}
									</p>
								</div>

								<div class="c-actions r-actions">
									<button
										type="button"
										class="btn btn-secondary btn-sm act act-long"
										title="Pratinjau surat lampiran"
										onclick={() => void openProofPreview(t)}
									>
										<Eye size={15} />
										Lampiran
									</button>
									{#if isRevisiOpen && t.fileHasilId}
										{@render hasilDownloadBtn(t)}
									{:else if !isRevisiOpen && (t.riwayatCek?.length ?? 0) > 0}
										<button
											type="button"
											class="btn btn-secondary btn-sm act"
											onclick={() => openHistorySheet(t)}
										>
											<History size={15} />
											Riwayat
										</button>
									{/if}
									<Menu label="Aksi lain" items={fixMenu(t)} />
								</div>
							</article>
						{/each}
					</div>
				{/if}
			{:else}
				<div class="filters">
					<div class="input-wrap">
						<Search size={16} />
						<input
							type="search"
							class="input"
							placeholder="Cari NIM, nama, email, atau ID tiket"
							aria-label="Cari riwayat"
							enterkeyhint="search"
							bind:value={searchQuery}
						/>
					</div>

					<!-- Desktop: kontrol tetap terbaris, kedua aksi "Hapus…" ada di menu "⋮". -->
					<div class="filter-row">
						<SegmentedControl
							name="Filter status"
							size="sm"
							options={STATUS_OPTIONS}
							bind:value={() => statusFilter, setHistoryStatusFilter}
						/>
						{@render prodiSelect('filter-prodi', 'prodi', 'Filter prodi', () => prodiFilter, setHistoryProdiFilter)}
						{@render periodeSelect('filter-periode', 'prodi periode', 'Filter periode', () => periodePreset, setPeriodePreset)}
						<Menu
							label="Kelola riwayat"
							items={historyActionsMenu}
							btnClass="btn btn-secondary btn-icon filter-menu-btn"
						/>
					</div>
					{#if periodePreset === 'custom'}
						<div class="date-row">
							<label class="date-field">
								<span class="field-label">Dari</span>
								<input
									type="date"
									class="input"
									bind:value={() => tanggalDari, setTanggalDari}
								/>
							</label>
							<label class="date-field">
								<span class="field-label">Sampai</span>
								<input
									type="date"
									class="input"
									bind:value={() => tanggalSampai, setTanggalSampai}
								/>
							</label>
						</div>
					{/if}

					<!-- Ponsel: dua tombol sama lebar di bawah kotak cari. -->
					<div class="filter-actions">
						<button
							type="button"
							class="btn btn-secondary filter-btn"
							aria-haspopup="dialog"
							onclick={() => openFilterSheet()}
						>
							<SlidersHorizontal size={16} />
							Filter
							{#if activeFilterCount > 0}
								<span class="filter-count">{activeFilterCount}</span>
							{/if}
						</button>
						<button
							type="button"
							class="btn btn-danger-soft bulk-btn"
							disabled={hasBoundedPeriode && historyTotalItems === 0}
							title={hasBoundedPeriode
								? 'Hapus semua riwayat yang tampil pada periode ini, beserta berkasnya'
								: 'Pilih dulu sebuah periode di Filter'}
							onclick={handleBulkDeleteClick}
						>
							<Trash2 size={16} />
							Hapus semua
						</button>
					</div>
					{#if activeFilterSummary}
						<button
							type="button"
							class="filter-summary"
							aria-label="Ubah filter"
							onclick={() => openFilterSheet()}
						>
							<Check size={14} />
							<span class="filter-summary-text">{activeFilterSummary}</span>
							<ChevronDown size={14} />
						</button>
					{/if}
				</div>

				{#if portal.historyLoading && historyList.length === 0}
					<div class="preview-loading surface">
						<span class="spinner" aria-hidden="true"></span>
						Memuat riwayat…
					</div>
				{:else if portal.historyError}
					<EmptyState icon={AlertCircle} title="Gagal memuat riwayat" text={portal.historyError}>
						<button type="button" class="btn btn-secondary" onclick={() => void loadHistoryPage()}>
							Coba lagi
						</button>
					</EmptyState>
				{:else if historyList.length === 0}
					{#if hasActiveFilter}
						<EmptyState
							icon={Clock}
							title="Tidak ada riwayat yang cocok"
							text="Tidak ada tiket selesai yang cocok dengan kata kunci atau filter ini."
						>
							<button type="button" class="btn btn-secondary" onclick={resetHistoryFilters}>
								Hapus filter
							</button>
						</EmptyState>
					{:else}
						<EmptyState
							icon={Clock}
							title="Belum ada riwayat"
							text="Tiket akan muncul di sini setelah selesai diproses."
						/>
					{/if}
				{:else}
					<div class="tlist" class:is-hist-loading={portal.historyLoading}>
						{@render rowHeader(true)}
						{#each historyList as t, i (t.idTiket)}
							<article class="trow staff rise" style="--i: {i}">
								<div class="c-status">
									<StatusBadge
										status={t.status}
										checkBadge={t.jumlahCek > 1 ? `${t.jumlahCek}x cek` : ''}
									/>
								</div>

								{@render studentCell(t, 'Selesai ', formatDateTime(t.waktuSelesai || t.waktuUpdate))}

								<div class="c-doc">
									<span class="r-type">{t.jenisDokumen}</span>
									<span class="r-title" title={t.judulSingkat}>{t.judulSingkat}</span>
									{#if t.catatanStaff}
										<p class="r-note" title={t.catatanStaff}>{t.catatanStaff}</p>
									{/if}
									{#if t.diprosesOleh}
										<span class="r-meta">Diproses oleh {t.diprosesOleh}</span>
									{/if}
								</div>

								<div class="c-score">
									{#if t.skorSimilarity !== null}
										<span class="score tnum" class:pass={t.status === 'Lulus'} class:revisi={t.status === 'Revisi'}>
											{t.skorSimilarity}%
										</span>
										<span class="score-label">similarity</span>
									{/if}
								</div>

								<div class="c-actions r-actions">
									<button
										type="button"
										class="btn btn-secondary btn-sm act act-long"
										title="Pratinjau surat lampiran"
										onclick={() => void openProofPreview(t)}
									>
										<Eye size={15} />
										Lampiran
									</button>
									{#if t.fileHasilId}
										{@render hasilDownloadBtn(t)}
									{:else if (t.riwayatCek?.length ?? 0) > 0}
										<button
											type="button"
											class="btn btn-secondary btn-sm act"
											onclick={() => openHistorySheet(t)}
										>
											<History size={15} />
											Riwayat
										</button>
									{/if}
									{#if t.status === 'Lulus'}
										<button
											type="button"
											class="btn btn-primary btn-sm act"
											title={downloadingCertId === t.idTiket ? 'Membuat surat…' : 'Unduh surat keterangan lulus Turnitin (PDF)'}
											aria-busy={downloadingCertId === t.idTiket}
											disabled={downloadingCertId === t.idTiket}
											onclick={() => void handleDownloadCertificate(t)}
										>
											{#if downloadingCertId === t.idTiket}
												<LoaderCircle size={15} class="spin" />
											{:else}
												<FileText size={15} />
											{/if}
											Surat
										</button>
									{/if}
									<Menu label="Aksi lain" items={historyMenu(t)} />
								</div>
							</article>
						{/each}
					</div>
					<Pagination
						page={historyCurrentPage}
						pageSize={HISTORY_PAGE_SIZE}
						totalItems={historyTotalItems}
						totalPages={historyTotalPages}
						disabled={portal.historyLoading}
						onPageChange={(next) => (historyPageNum = next)}
					/>
				{/if}
			{/if}
		</div>
	{/key}
</div>

<!-- Modal 1: Pratinjau Surat Lampiran -->
<ResponsiveSheet
	bind:open={proofSheetOpen}
	title="Surat lampiran"
	subtitle={proofTicket ? `${proofTicket.idTiket} · ${proofTicket.nama}` : ''}
	maxWidth="620px"
>
	{#if proofTicket}
		<dl class="proof-meta">
			<div><dt>NIM</dt><dd class="mono">{proofTicket.nim}</dd></div>
			<div><dt>Prodi</dt><dd>{proofTicket.prodi}</dd></div>
			<div><dt>Jenis</dt><dd>{proofTicket.jenisDokumen}</dd></div>
		</dl>

		{#if proofLoading}
			<div class="preview-loading">
				<span class="spinner" aria-hidden="true"></span>
				Memuat…
			</div>
		{:else if proofError}
			<p class="form-error" role="alert">{proofError}</p>
		{:else if proofBlob && proofObjectUrl}
			<div class="preview-frame">
				{#if proofBlob.mimeType.startsWith('image/')}
					<img src={proofObjectUrl} alt="Surat lampiran {proofTicket.idTiket}" class="proof-img" />
				{:else if proofBlob.mimeType === 'application/pdf'}
					<!-- Perender PDF dimuat hanya saat dibutuhkan; lihat utils/pdfPreview. -->
					{#await import('#lib/components/PdfPages.svelte')}
						<div class="preview-loading">
							<span class="spinner" aria-hidden="true"></span>
							Memuat pratinjau…
						</div>
					{:then PdfPages}
						<PdfPages.default url={proofObjectUrl} fileName={proofBlob.fileName} />
					{:catch}
						<div class="preview-loading">Pratinjau tidak bisa dimuat. Unduh berkasnya untuk melihat isinya.</div>
					{/await}
				{:else}
					<div class="preview-loading">Pratinjau tidak tersedia untuk format {proofBlob.mimeType}.</div>
				{/if}
			</div>
		{/if}
	{/if}

	{#snippet footer()}
		{#if proofTicket && getWhatsappUrl(proofTicket.noWhatsapp)}
			<button
				type="button"
				class="btn btn-wa"
				onclick={() => {
					const target = proofTicket;
					proofSheetOpen = false;
					if (target) openWhatsappSheet(target);
				}}
			>
				<MessageCircle size={15} />
				WhatsApp
			</button>
		{/if}
		{#if proofBlob}
			<button
				type="button"
				class="btn btn-secondary"
				onclick={() =>
					proofBlob && triggerBlobDownload(proofBlob.base64, proofBlob.mimeType, proofBlob.fileName)}
			>
				<Download size={15} />
				Unduh
			</button>
		{/if}
		<button
			type="button"
			class={proofHasActions ? 'btn btn-secondary' : 'btn btn-primary'}
			onclick={() => (proofSheetOpen = false)}
		>
			Tutup
		</button>
	{/snippet}
</ResponsiveSheet>

<!-- Modal 2: Input Hasil Turnitin -->
<ResponsiveSheet
	bind:open={resultSheetOpen}
	title="Input hasil"
	subtitle={resultTicket ? `${resultTicket.idTiket} · ${resultTicket.nama}` : ''}
	disableClose={isSavingResult}
>
	{#if resultTicket}
		{@const nextRound = (resultTicket.jumlahCek || 0) + 1}
		{@const remainingAfter = Math.max(0, maksCek - nextRound)}
		<form id="result-form" class="modal-form" onsubmit={handleResultSubmit}>
			<div class="callout callout-info">
				<FileCheck2 size={17} />
				<div>
					<strong>Putaran cek ke-{nextRound} dari {maksCek}.</strong>
					{#if previewOutcome === 'Revisi'}
						{#if remainingAfter > 0}
							Mahasiswa masih memiliki <strong>{remainingAfter}x</strong> kesempatan revisi tanpa bayar ulang.
						{:else}
							Kuota {maksCek}x cek habis — tiket akan ditutup permanen.
						{/if}
					{/if}
				</div>
			</div>
			<div class="score-row">
				<div class="field">
					<label class="field-label" for="skor-input">Similarity</label>
					<div class="score-input">
						<input
							id="skor-input"
							type="text"
							inputmode="numeric"
							pattern="[0-9]*"
							autocomplete="off"
							class="score-field tnum"
							placeholder="0"
							bind:value={skorStr}
							required
						/>
						<span class="pct" aria-hidden="true">%</span>
					</div>
				</div>
				{#if previewOutcome}
					<span class="outcome" class:pass={previewOutcome === 'Lulus'} class:revisi={previewOutcome === 'Revisi'}>
						<FileCheck2 size={15} />
						{previewOutcome}
					</span>
				{/if}
			</div>
			<p class="field-hint">Lulus jika skor ≤ {batasLulus}%.</p>

			<FileDropzone
				label="PDF hasil Turnitin"
				helper={UPLOAD_RULES.hasilTurnitin.helper}
				accept={UPLOAD_RULES.hasilTurnitin.accept}
				allowedExts={UPLOAD_RULES.hasilTurnitin.exts}
				maxBytes={UPLOAD_RULES.hasilTurnitin.maxBytes}
				bind:file={resultPdf}
				bind:errorText={resultPdfErr}
			/>

			<div class="field">
				<label class="field-label" for="result-note">
					Catatan admin <span class="field-optional">(opsional)</span>
				</label>
				<textarea
					id="result-note"
					class="input"
					rows={3}
					placeholder="Arahan singkat untuk mahasiswa…"
					bind:value={resultCatatan}
				></textarea>
			</div>

			{#if getWhatsappUrl(resultTicket.noWhatsapp)}
				<label class="check">
					<input type="checkbox" bind:checked={sendWaAfterSave} />
					<span>Siapkan pesan WhatsApp setelah disimpan</span>
				</label>
			{/if}

			{#if resultFormErr}
				<p class="form-error" role="alert">{resultFormErr}</p>
			{/if}
		</form>
	{/if}

	{#snippet footer()}
		<button
			type="button"
			class="btn btn-secondary"
			disabled={!resultUploading && (isSavingResult || resultUploadPhase !== 'idle')}
			onclick={() => (resultUploading ? portal.cancelActiveUpload() : (resultSheetOpen = false))}
		>
			{resultUploading ? 'Batalkan' : 'Batal'}
		</button>
		<button
			type="submit"
			form="result-form"
			class="btn btn-primary"
			disabled={isSavingResult || resultUploadPhase !== 'idle'}
			aria-busy={resultUploadPhase !== 'idle'}
		>
			{#if resultUploadPhase !== 'idle'}
				<LoaderCircle size={16} class="spin" />
			{/if}
			{uploadButtonLabel(resultUploadPhase, 'Simpan hasil', resultUploading ? portal.uploadProgress : null)}
		</button>
	{/snippet}
</ResponsiveSheet>

<!-- Modal 3: Minta Perbaikan Berkas -->
<ResponsiveSheet
	bind:open={reqFixSheetOpen}
	title="Minta perbaikan"
	subtitle={reqFixTicket ? `${reqFixTicket.idTiket} · ${reqFixTicket.nama}` : ''}
	disableClose={isSavingReqFix}
>
	{#if reqFixTicket}
		<form id="reqfix-form" class="modal-form" onsubmit={handleReqFixSubmit}>
			<div class="callout callout-info">
				<CheckSquare size={17} />
				<div>Tiket kembali ke mahasiswa <strong>tanpa bayar ulang</strong>.</div>
			</div>

			<div class="field">
				<span class="field-label">Berkas yang diperbaiki</span>
				<SegmentedControl
					name="Pilih berkas perbaikan"
					options={[
						{ value: 'Naskah', label: 'Naskah' },
						{ value: 'Bukti_Bayar', label: 'Lampiran' },
						{ value: 'Keduanya', label: 'Keduanya' }
					]}
					bind:value={reqFixTarget}
				/>
			</div>

			<div class="field">
				<label class="field-label" for="alasan-std">Alasan</label>
				<select id="alasan-std" class="input" bind:value={reqFixAlasan}>
					{#each dynamicFixReasons as reason (reason)}
						<option value={reason}>{reason}</option>
					{/each}
					<option value="__custom__">Alasan lain (tulis di catatan)</option>
				</select>
			</div>

			<div class="field">
				<label class="field-label" for="reqfix-note">
					Catatan tambahan <span class="field-optional">(opsional)</span>
				</label>
				<textarea
					id="reqfix-note"
					class="input"
					rows={3}
					placeholder="Detail bagian yang perlu diperbaiki…"
					bind:value={reqFixCatatan}
				></textarea>
			</div>

			{#if getWhatsappUrl(reqFixTicket.noWhatsapp)}
				<label class="check">
					<input type="checkbox" bind:checked={sendWaAfterSave} />
					<span>Siapkan pesan WhatsApp setelah dikirim</span>
				</label>
			{/if}

			{#if reqFixErr}
				<p class="form-error" role="alert">{reqFixErr}</p>
			{/if}
		</form>
	{/if}

	{#snippet footer()}
		<button type="button" class="btn btn-secondary" disabled={isSavingReqFix} onclick={() => (reqFixSheetOpen = false)}>
			Batal
		</button>
		<button type="submit" form="reqfix-form" class="btn btn-primary" disabled={isSavingReqFix}>
			{isSavingReqFix ? 'Mengirim…' : 'Kirim permintaan'}
		</button>
	{/snippet}
</ResponsiveSheet>

<!-- Modal 4: Tolak Permanen / Batalkan Tiket -->
<ResponsiveSheet
	bind:open={cancelSheetOpen}
	title="Tolak permanen"
	subtitle={cancelTicketTarget ? `${cancelTicketTarget.idTiket} · ${cancelTicketTarget.nama}` : ''}
	disableClose={isSavingCancel}
>
	{#if cancelTicketTarget}
		<form id="cancel-form" class="modal-form" onsubmit={handleCancelSubmit}>
			<div class="callout callout-danger">
				<Ban size={17} />
				<div>
					<strong>Tiket ditutup permanen</strong> dan dikeluarkan dari rekap pendapatan. Untuk kesalahan
					administratif, gunakan <strong>Minta perbaikan</strong>.
				</div>
			</div>

			<div class="field">
				<label class="field-label" for="cancel-reason">Alasan</label>
				<select id="cancel-reason" class="input" bind:value={cancelAlasan} required>
					{#each portal.settings?.daftarAlasanTolakPermanen || [] as r (r)}
						<option value={r}>{r}</option>
					{/each}
				</select>
			</div>

			<div class="field">
				<label class="field-label" for="cancel-note">
					Keterangan <span class="field-optional">(opsional)</span>
				</label>
				<textarea
					id="cancel-note"
					class="input"
					rows={3}
					placeholder="Misal: surat lampiran terdeteksi duplikat dengan tiket sebelumnya."
					bind:value={cancelCatatan}
				></textarea>
			</div>

			<label class="check bold danger">
				<input type="checkbox" bind:checked={cancelConfirmed} />
				<span>Saya yakin membatalkan tiket ini secara permanen.</span>
			</label>

			{#if getWhatsappUrl(cancelTicketTarget.noWhatsapp)}
				<label class="check">
					<input type="checkbox" bind:checked={sendWaAfterSave} />
					<span>Siapkan pesan WhatsApp setelah tiket dibatalkan</span>
				</label>
			{/if}

			{#if cancelErr}
				<p class="form-error" role="alert">{cancelErr}</p>
			{/if}
		</form>
	{/if}

	{#snippet footer()}
		<button type="button" class="btn btn-secondary" disabled={isSavingCancel} onclick={() => (cancelSheetOpen = false)}>
			Kembali
		</button>
		<button
			type="submit"
			form="cancel-form"
			class="btn btn-danger"
			disabled={!cancelConfirmed || isSavingCancel}
		>
			{isSavingCancel ? 'Membatalkan…' : 'Tolak permanen'}
		</button>
	{/snippet}
</ResponsiveSheet>

<!-- Modal 5: Hapus Tiket -->
<ResponsiveSheet
	bind:open={deleteSheetOpen}
	title="Hapus tiket"
	subtitle={deleteTicketTarget ? `${deleteTicketTarget.idTiket} · ${deleteTicketTarget.nama}` : ''}
	maxWidth="520px"
	disableClose={isDeletingTicket}
>
	{#if deleteTicketTarget}
		<div class="callout callout-danger">
			<Trash2 size={17} />
			<div>
				Tiket beserta <strong>seluruh berkasnya</strong> (naskah, surat lampiran, dan PDF hasil)
				dihapus permanen dari server. Tindakan ini <strong>tidak bisa dibatalkan</strong>.
			</div>
		</div>

		{#if deleteErr}
			<p class="form-error" role="alert">{deleteErr}</p>
		{/if}
	{/if}

	{#snippet footer()}
		<button
			type="button"
			class="btn btn-secondary"
			disabled={isDeletingTicket}
			onclick={() => (deleteSheetOpen = false)}
		>
			Batal
		</button>
		<button
			type="button"
			class="btn btn-danger"
			disabled={isDeletingTicket}
			onclick={handleDeleteConfirm}
		>
				{isDeletingTicket ? 'Menghapus…' : 'Hapus tiket'}
		</button>
	{/snippet}
</ResponsiveSheet>

<!-- Modal 6: Hapus semua riwayat yang tampil -->
<ResponsiveSheet
	bind:open={bulkDeleteSheetOpen}
	title="Hapus semua yang tampil"
	subtitle={bulkDeleteSummary}
	maxWidth="520px"
	disableClose={isDeletingHistory}
>
	<div class="callout callout-danger">
		<Trash2 size={17} />
		<div>
			{#if isPreviewingBulkDelete}
				Menghitung tiket dan berkas yang akan dihapus…
			{:else if bulkDeletePreviewError}
				{bulkDeletePreviewError}
			{:else if bulkDeletePreview}
				{#if bulkDeletePreview.tickets === 0}
					Tidak ada tiket selesai yang cocok dengan filter ini.
				{:else}
					<strong>{bulkDeletePreview.tickets.toLocaleString('id-ID')} tiket</strong> beserta
					<strong>{bulkDeletePreview.files.toLocaleString('id-ID')} berkas</strong>
					({formatTotalSize(bulkDeletePreview.bytes)}) dihapus permanen dari server, termasuk seluruh
					naskah, surat lampiran, dan PDF hasilnya. Tiket yang masih di antrean tidak terpengaruh.
					Tindakan ini <strong>tidak bisa dibatalkan</strong>.
				{/if}
			{/if}
		</div>
	</div>

	{#if bulkDeletePreviewError}
		<button type="button" class="btn btn-secondary" onclick={() => void loadBulkDeletePreview()}>
			Hitung ulang
		</button>
	{/if}
	{#if bulkDeleteError}
		<p class="form-error" role="alert">{bulkDeleteError}</p>
	{/if}

	{#snippet footer()}
		<button
			type="button"
			class="btn btn-secondary"
			disabled={isDeletingHistory}
			onclick={() => (bulkDeleteSheetOpen = false)}
		>
			Batal
		</button>
		<button
			type="button"
			class="btn btn-danger"
			disabled={!canConfirmBulkDelete}
			onclick={handleBulkDeleteConfirm}
		>
			{#if isDeletingHistory}
				Menghapus…
			{:else if bulkDeletePreview && bulkDeletePreview.tickets > 0}
				Hapus {bulkDeletePreview.tickets.toLocaleString('id-ID')} tiket
			{:else}
				Hapus tiket
			{/if}
		</button>
	{/snippet}
</ResponsiveSheet>

<!-- Modal 7: Pratinjau & Kirim Pesan WhatsApp -->
<WhatsappSheet
	bind:open={waSheetOpen}
	title="Pesan WhatsApp"
	subtitle={waTicket ? `${waTicket.nama} · ${waTicket.noWhatsapp}` : ''}
	badgeLabel="Template sesuai status"
	status={waTicket?.status}
	recipientPhone={waTicket?.noWhatsapp ?? ''}
	bind:message={waMessage}
	onReset={resetWhatsappTemplate}
/>

<CheckHistorySheet bind:open={historySheetOpen} ticket={historyTicket} />

<!-- Modal 8: Filter riwayat (ponsel) -->
<ResponsiveSheet bind:open={filterSheetOpen} title="Filter riwayat" maxWidth="480px">
	<div class="modal-form">
		{#if filterSheetExplainDelete && !draftHasBoundedPeriode}
			<div class="callout">
				<Info size={17} />
				<div>Riwayat dihapus sekaligus per periode. Pilih periode terlebih dahulu.</div>
			</div>
		{/if}

		<div class="field">
			<span class="field-label">Status</span>
			<SegmentedControl name="Status" options={STATUS_OPTIONS} bind:value={filterDraft.status} />
		</div>

		<div class="field">
			<label class="field-label" for="filter-sheet-prodi">Program studi</label>
			{@render prodiSelect('filter-sheet-prodi', '', '', () => filterDraft.prodi, (value) => (filterDraft.prodi = value))}
		</div>

		<div class="field">
			<label class="field-label" for="filter-sheet-periode">Periode</label>
			{@render periodeSelect('filter-sheet-periode', '', '', () => filterDraft.periode, setDraftPeriode)}
		</div>

		{#if filterDraft.periode === 'custom'}
			<div class="sheet-dates">
				<label class="date-field">
					<span class="field-label">Dari</span>
					<input type="date" class="input" bind:value={filterDraft.dari} />
				</label>
				<label class="date-field">
					<span class="field-label">Sampai</span>
					<input type="date" class="input" bind:value={filterDraft.sampai} />
				</label>
			</div>
		{/if}
	</div>

	{#snippet footer()}
		{#if draftHasActiveFilter}
			<button type="button" class="btn btn-secondary" onclick={clearFiltersFromSheet}>
				Hapus filter
			</button>
		{/if}
		<button type="button" class="btn btn-primary" onclick={applyFilterSheet}>Terapkan</button>
	{/snippet}
</ResponsiveSheet>

<style>
	/* ---------- Metrics ---------- */
	.metrics {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 1px;
		background-color: var(--line);
		overflow: hidden;
		margin-bottom: 22px;
	}

	@media (min-width: 900px) {
		.metrics {
			grid-template-columns: repeat(4, minmax(0, 1fr));
			margin-bottom: 28px;
		}
	}

	/* Di ponsel kartu ringkasan dibuat ringkas supaya daftar tiket lebih cepat terlihat. */
	.metric {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 10px 12px;
		border: none;
		background-color: var(--bg-surface);
		text-align: left;
		transition:
			transform var(--dur-press) var(--ease-out),
			background-color var(--dur-fast) ease;
	}

	@media (hover: hover) and (pointer: fine) {
		.metric.pressable:hover {
			background-color: var(--bg-subtle);
		}
	}

	.metric-label {
		display: flex;
		align-items: center;
		gap: 7px;
		font-size: 0.8rem;
		font-weight: 600;
		color: var(--text-2);
		white-space: nowrap;
	}

	.metric-label .dot {
		width: 7px;
		height: 7px;
		border-radius: 50%;
		flex-shrink: 0;
	}

	.metric-value {
		font-size: 1.467rem;
		font-weight: 700;
		letter-spacing: -0.02em;
		line-height: 1.1;
		color: var(--text-1);
	}

	@media (min-width: 900px) {
		.metric {
			gap: 6px;
			padding: 14px 16px;
		}

		.metric-value {
			font-size: 1.867rem;
		}
	}

	/* ---------- Staff rows ----------
	   Ponsel: kartu bertumpuk. 768–1023 px: kartu dua kolom. >=1024 px: baris sejajar dengan
	   kolom tetap (blok media di bawah). */
	.staff {
		grid-template-columns: minmax(0, 1fr) auto;
		grid-template-areas:
			'status score'
			'stud stud'
			'doc doc'
			'actions actions';
		align-items: center;
		column-gap: 12px;
		row-gap: 10px;
	}

	.c-stud {
		grid-area: stud;
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 0;
	}

	/* Nama dan tombol WhatsApp pada satu baris; nama panjang tetap terlipat. */
	.stud-head {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}

	/* Nama hanya selebar teksnya, jadi tombol WhatsApp menempel di belakangnya. */
	.stud-head .name {
		flex: 0 1 auto;
		min-width: 0;
		font-size: 1.067rem;
	}

	.wa-btn {
		flex: 0 0 auto;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 28px;
		height: 28px;
		border: none;
		border-radius: var(--radius-full);
		background-color: transparent;
		color: var(--st-wa);
		transition: background-color var(--dur-fast) ease;
	}

	/* Di layar sentuh targetnya 36 px; margin negatif menjaga tinggi baris nama. */
	@media (pointer: coarse) {
		.wa-btn {
			width: 36px;
			height: 36px;
			margin: -4px 0;
		}
	}

	.wa-btn:active {
		background-color: var(--st-wa-bg);
	}

	@media (hover: hover) and (pointer: fine) {
		.wa-btn:hover {
			background-color: var(--st-wa-bg);
		}
	}

	.nowrap {
		white-space: nowrap;
	}

	.c-doc {
		grid-area: doc;
		display: flex;
		flex-direction: column;
		gap: 3px;
		min-width: 0;
	}

	/* Bilah lencana status; di ponsel lencana tambahan turun ke baris berikutnya bila tak muat. */
	.c-status {
		grid-area: status;
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px 8px;
		min-width: 0;
	}

	.c-status :global(.badge-group) {
		flex: 0 0 auto;
	}

	.c-score {
		grid-area: score;
		display: flex;
		flex-direction: column;
		align-items: flex-end;
		line-height: 1.1;
	}

	/* Tanpa skor (tiket Ditolak) sel ini tidak menempati ruang sama sekali. */
	.c-score:empty {
		display: none;
	}

	.c-actions {
		grid-area: actions;
		margin-top: 4px;
	}

	.score {
		font-size: 1.467rem;
		font-weight: 700;
		letter-spacing: -0.02em;
	}

	.score.pass {
		color: var(--st-pass);
	}

	.score.revisi {
		color: var(--st-revisi);
	}

	.score-label {
		font-size: 0.667rem;
		font-weight: 600;
		letter-spacing: 0.05em;
		text-transform: uppercase;
		color: var(--text-3);
	}

	/* Ponsel dan tablet: tiga aksi utama membagi satu baris. Di bawah 1024 px (umumnya layar
	   sentuh) target sentuhnya 44 px. */
	@media (max-width: 1023px) {
		.c-actions .act,
		.c-actions :global(.btn-icon) {
			flex: 1 1 0;
			min-width: 44px;
			padding: 0 8px;
			--btn-h: 44px;
		}

		/* Jaraknya dirapatkan supaya label terpanjang ("Lampiran") tetap muat di layar 360 px. */
		.c-actions .act {
			gap: 4px;
			padding: 0 6px;
		}

		/* "Lampiran" tidak muat bersama ikonnya di ponsel: ikonnya baru tampil di layar ≥ 432 px
		   (di desktop tombolnya selebar isinya). Di bawah 350 px semua ikon disembunyikan supaya
		   teks tidak terpotong; yang berputar tetap ditampilkan. */
		@media (max-width: 431px) {
			.c-actions .act-long :global(svg:not(.spin)) {
				display: none;
			}
		}

		@media (max-width: 349px) {
			.c-actions .act :global(svg:not(.spin)) {
				display: none;
			}
		}

		.c-actions :global(.btn-icon) {
			flex: 0 0 44px;
		}
	}

	/* >=1024 px: menunya tak melebar dan tingginya sama dengan tombol di sebelahnya. */
	@media (min-width: 1024px) {
		.c-actions :global(.btn-icon) {
			flex: 0 0 auto;
			--btn-h: 34px;
		}
	}

	@media (min-width: 1024px) and (pointer: coarse) {
		.c-actions :global(.btn-icon) {
			--btn-h: 38px;
		}
	}

	/* 768–1023 px: kartu dua kolom — status, skor, dan aksi di atas; mahasiswa dan dokumen di
	   bawahnya. Kolom status minimal 184 px agar sepasang lencana terpanjang tetap satu baris. */
	@media (min-width: 768px) {
		.staff {
			grid-template-columns: minmax(184px, 3fr) minmax(0, 2fr) minmax(0, 3fr) minmax(0, 4fr);
			grid-template-areas:
				'status score actions actions'
				'stud stud doc doc';
			column-gap: 16px;
			row-gap: 12px;
			align-items: start;
		}

		.c-status,
		.c-score {
			align-self: center;
		}

		.c-status {
			flex-wrap: nowrap;
		}

		/* Skor rata kiri, tepat di bawah judul kolomnya pada tata letak tabel. */
		.c-score {
			align-items: flex-start;
		}

		.c-actions {
			margin-top: 0;
			justify-content: flex-end;
			flex-wrap: nowrap;
		}

		.c-actions .act {
			flex: 0 0 auto;
			padding: 0 12px;
		}

		.c-doc .r-title,
		.c-doc .r-note {
			display: -webkit-box;
			-webkit-line-clamp: 2;
			line-clamp: 2;
			-webkit-box-orient: vertical;
			overflow: hidden;
		}
	}

	/* >=1024 px: baris sejajar seperti tabel. Kolom-kolom ini tetap lebarnya, jadi status, nama,
	   dokumen, dan aksi tiap baris persis di kolom yang sama. Kolom "Skor" hanya ada di Riwayat;
	   pada tab tanpa skor kolom dokumen memakai lengkungnya. Lebar 236 + 72 px muat untuk nama
	   terpanjang beserta tombol WhatsApp dan baris ID tiket terpanjang, dan 308 px untuk tiga
	   tombol aksi plus menunya. */
	.thead {
		display: none;
	}

	@media (min-width: 1024px) {
		.staff,
		.thead {
			grid-template-columns: 236px 72px minmax(0, 1fr) 308px;
			column-gap: 16px;
		}

		.staff {
			grid-template-areas:
				'status score doc actions'
				'stud stud doc actions';
			row-gap: 8px;
			align-items: start;
			padding-block: 12px;
		}

		.staff.noscore,
		.thead.noscore {
			grid-template-columns: 236px minmax(0, 1fr) 308px;
		}

		.staff.noscore {
			grid-template-areas:
				'status doc actions'
				'stud doc actions';
		}

		.thead {
			display: grid;
			align-items: center;
			padding: 10px 20px;
			border-bottom: 1px solid var(--line);
			font-size: 0.733rem;
			font-weight: 600;
			letter-spacing: 0.05em;
			text-transform: uppercase;
			color: var(--text-3);
		}

		.thead .th-actions {
			text-align: right;
		}

		/* Lencana dan skor berdiri di atas garis yang sama dengan nama mahasiswa. */
		.c-status,
		.c-score {
			align-self: end;
		}

		/* Keterangannya ada di baris judul, jadi angkanya berdiri sendiri. */
		.score-label {
			display: none;
		}

		.score {
			font-size: 1.2rem;
		}

		.c-doc,
		.c-actions {
			align-self: center;
		}
	}

	/* ---------- Filters (Riwayat) ---------- */
	.filters {
		display: flex;
		flex-direction: column;
		gap: 10px;
		margin-bottom: 14px;
	}

	/* Ponsel: filter diubah di lembar "Filter", jadi bilah kontrol dan tanggalnya tersembunyi. */
	.filter-row,
	.date-row {
		display: none;
	}

	/* Ponsel: dua tombol sama lebar di bawah kotak cari — "Filter" dan "Hapus semua". */
	.filter-actions {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 8px;
	}

	.filter-btn,
	.bulk-btn {
		--btn-h: 44px;
	}

	/* Jumlah filter yang aktif, di ujung tombol "Filter". */
	.filter-count {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		min-width: 19px;
		height: 19px;
		padding: 0 6px;
		border-radius: var(--radius-full);
		background-color: var(--primary-soft);
		color: var(--primary-text);
		font-size: 0.733rem;
		font-weight: 700;
	}

	/* Ringkasan filter yang aktif; disentuh untuk membuka lembar "Filter" lagi. */
	.filter-summary {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		align-self: flex-start;
		max-width: 100%;
		min-height: 36px;
		padding: 6px 12px 6px 10px;
		border: 1px solid var(--line-strong);
		border-radius: var(--radius-full);
		background-color: var(--bg-surface);
		color: var(--text-2);
		font-size: 0.867rem;
		font-weight: 500;
		transition:
			background-color var(--dur-fast) ease,
			transform var(--dur-press) var(--ease-out);
	}

	.filter-summary:active {
		transform: scale(0.97);
	}

	.filter-summary :global(svg:last-child) {
		color: var(--text-3);
	}

	.filter-summary-text {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.date-field {
		display: flex;
		flex-direction: column;
		gap: 6px;
	}

	.date-field .input {
		font-size: 16px;
	}

	/* Tanggal kustom di dalam lembar "Filter". */
	.sheet-dates {
		display: flex;
		flex-direction: column;
		gap: 8px;
	}

	@media (min-width: 560px) {
		.date-row,
		.sheet-dates {
			flex-direction: row;
		}

		.date-field {
			flex: 0 1 200px;
		}
	}

	@media (min-width: 900px) {
		.filters {
			flex-direction: row;
			/* Kotak cari dan baris filter tidak selalu muat satu baris: biarkan melipat. */
			flex-wrap: wrap;
			align-items: center;
			gap: 10px 8px;
			margin-bottom: 16px;
		}

		.input-wrap {
			flex: 1 1 260px;
		}

		/* Lebar tiap kontrol tetap, jadi tidak saling meremas ketika satu baris muat. */
		.filter-row {
			display: flex;
			flex: 0 0 auto;
			align-items: center;
			gap: 8px;
		}

		.filter-row > * {
			flex: 0 0 auto;
		}

		.filter-row :global(.segmented) {
			width: 280px;
		}

		.filter-row :global(.filter-menu-btn) {
			--btn-h: 44px;
			width: 44px;
		}

		.prodi {
			width: 200px;
			max-width: none;
			min-height: 44px;
		}

		.periode {
			width: auto;
			min-width: 0;
		}

		.date-row {
			display: flex;
			flex: 1 0 100%;
		}

		.date-field {
			flex: 0 1 180px;
		}

		/* Di layar lebar "Hapus filter" dan "Hapus semua" ada di menu "⋮". */
		.filter-actions,
		.filter-summary {
			display: none;
		}
	}

	@media (min-width: 900px) and (pointer: fine) {
		.prodi,
		.date-field .input {
			font-size: 0.867rem;
		}
	}

	/* ---------- Modal bodies ---------- */
	.proof-meta {
		margin: 0 0 14px;
		padding: 12px 14px;
		border-radius: var(--radius-md);
		background-color: var(--bg-subtle);
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 12px;
	}

	.proof-meta dt {
		font-size: 0.733rem;
		font-weight: 600;
		letter-spacing: 0.04em;
		text-transform: uppercase;
		color: var(--text-3);
	}

	.proof-meta dd {
		margin: 2px 0 0;
		font-size: 0.933rem;
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.preview-loading {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 12px;
		padding: 36px 16px;
		font-size: 0.933rem;
		color: var(--text-3);
		background-color: var(--bg-subtle);
		border-radius: var(--radius-md);
	}

	.preview-frame {
		border-radius: var(--radius-md);
		overflow: hidden;
		background-color: var(--bg-subtle);
		border: 1px solid var(--line);
	}

	.proof-img {
		width: 100%;
		max-height: 460px;
		object-fit: contain;
		display: block;
		animation: img-in 220ms ease-out both;
	}

	@keyframes img-in {
		from {
			opacity: 0;
		}
	}

	.modal-form {
		display: flex;
		flex-direction: column;
		gap: 16px;
	}

	.score-row {
		display: flex;
		align-items: flex-end;
		gap: 14px;
		flex-wrap: wrap;
	}

	.score-row .field {
		flex: 0 0 auto;
	}

	.score-input {
		position: relative;
		display: flex;
		align-items: center;
	}

	.score-field {
		width: 150px;
		min-height: 56px;
		padding: 8px 40px 8px 16px;
		font-size: 1.867rem;
		font-weight: 700;
		letter-spacing: -0.02em;
		font-variant-numeric: tabular-nums;
	}

	.pct {
		position: absolute;
		right: 16px;
		font-size: 1.2rem;
		font-weight: 600;
		color: var(--text-3);
		pointer-events: none;
	}

	.outcome {
		display: inline-flex;
		align-items: center;
		gap: 7px;
		height: 40px;
		padding: 0 14px;
		border-radius: var(--radius-full);
		font-size: 0.933rem;
		font-weight: 600;
	}

	.outcome.pass {
		background-color: var(--st-pass-bg);
		color: var(--st-pass);
	}

	.outcome.revisi {
		background-color: var(--st-revisi-bg);
		color: var(--st-revisi);
	}

	.is-hist-loading {
		opacity: 0.62;
		filter: blur(1.5px);
		pointer-events: none;
		transition:
			opacity 180ms var(--ease-out),
			filter 180ms var(--ease-out);
	}

	.hist-loading-note {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 0.8rem;
		color: var(--text-3);
	}
</style>
