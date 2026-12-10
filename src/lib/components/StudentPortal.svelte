<script lang="ts">
	import {
		Download,
		Plus,
		Wrench,
		FileText,
		Lock,
		CheckCircle2,
		ShieldAlert,
		RotateCw,
		History,
		RefreshCw,
		Clock,
		LoaderCircle
	} from '@lucide/svelte';
	import { isCancelledError } from '#lib/api/client';
	import { portal } from '#lib/stores/portal.svelte';
	import type { Ticket } from '#lib/types';
	import {
		buildLppmWhatsappMessage,
		canReviseTicket,
		downloadButtonLabel,
		fileToPayload,
		formatDateTime,
		formatRefreshClock,
		getErrorMessage,
		getRemainingChecks,
		getTargetPerbaikanLabel,
		getWhatsappUrl,
		isTicketClosed,
		isTicketWaitingStudent,
		runWithSlowHint,
		uploadButtonLabel,
		UPLOAD_RULES,
		type StudentWhatsappKind,
		type UploadPhase
	} from '#lib/utils/format';
	import StatusBadge from '#lib/components/StatusBadge.svelte';
	import CheckHistorySheet from '#lib/components/CheckHistorySheet.svelte';
	import TicketStatusSheet from '#lib/components/TicketStatusSheet.svelte';
	import WhatsappSheet from '#lib/components/WhatsappSheet.svelte';
	import Pagination from '#lib/components/Pagination.svelte';
	import ResponsiveSheet from '#lib/components/ResponsiveSheet.svelte';
	import FileDropzone from '#lib/components/FileDropzone.svelte';
	import RefreshErrorBanner from '#lib/components/RefreshErrorBanner.svelte';
	import EmptyState from '#lib/components/ui/EmptyState.svelte';
	import Avatar from '#lib/components/ui/Avatar.svelte';

	// Form Ajukan Baru state
	let jenisDokumen = $state(portal.settings?.daftarJenisDokumen[0] || '');
	let judulSingkat = $state('');
	let newNaskah = $state<File | null>(null);
	let newBukti = $state<File | null>(null);
	let newNaskahErr = $state<string | null>(null);
	let newBuktiErr = $state<string | null>(null);
	let newBuktiBusy = $state(false);
	let agreementChecked = $state(false);
	let sendWaAfterNew = $state(false);
	let submitError = $state<string | null>(null);

	// Modal Perbaiki Berkas state
	let fixSheetOpen = $state(false);
	let activeFixTicket = $state<Ticket | null>(null);
	let fixNaskah = $state<File | null>(null);
	let fixBukti = $state<File | null>(null);
	let fixNaskahErr = $state<string | null>(null);
	let fixBuktiErr = $state<string | null>(null);
	let fixBuktiBusy = $state(false);
	let sendWaAfterFix = $state(false);
	let fixSubmitErr = $state<string | null>(null);

	// Modal Kirim Revisi state
	let revSheetOpen = $state(false);
	let activeRevTicket = $state<Ticket | null>(null);
	let revNaskah = $state<File | null>(null);
	let revNaskahErr = $state<string | null>(null);
	let sendWaAfterRev = $state(false);
	let revSubmitErr = $state<string | null>(null);

	// Modal Riwayat Cek state
	let historySheetOpen = $state(false);
	let historyTicket = $state<Ticket | null>(null);

	// Modal Status Pengajuan state
	let statusSheetOpen = $state(false);
	let statusTicket = $state<Ticket | null>(null);

	// Modal WhatsApp LPPM state
	let waSheetOpen = $state(false);
	let waTicket = $state<Ticket | null>(null);
	let waKind = $state<StudentWhatsappKind>('baru');
	let waMessage = $state('');

	let lppmPhone = $derived(portal.settings?.whatsappLppm || '');
	let hasLppmWa = $derived(Boolean(getWhatsappUrl(lppmPhone)));

	let maxQueue = $derived(portal.settings?.maksAntreanAktif ?? 3);
	let maxChecks = $derived(portal.settings?.maksCekPerTiket ?? 3);
	let batasLulus = $derived(portal.settings?.batasLulusSimilarity ?? 25);
	let downloadingCertId = $state<string | null>(null);
	let activeQueueCount = $derived(portal.activeStudentQueueCount);
	let queueFull = $derived(activeQueueCount >= maxQueue);

	let needFix = $derived(portal.tickets.filter((t) => isTicketWaitingStudent(t, maxChecks)));
	let inProgress = $derived(
		portal.tickets.filter((t) => t.status === 'Menunggu' || t.status === 'Diproses')
	);
	let done = $derived(portal.tickets.filter((t) => isTicketClosed(t, maxChecks)));
	const DONE_PAGE_SIZE = 10;
	let donePage = $state(1);
	let doneTotalPages = $derived(Math.max(1, Math.ceil(done.length / DONE_PAGE_SIZE)));
	let clampedDonePage = $derived(Math.min(donePage, doneTotalPages));
	let pagedDone = $derived(
		done.slice((clampedDonePage - 1) * DONE_PAGE_SIZE, clampedDonePage * DONE_PAGE_SIZE)
	);

	let isSubmittingNew = $derived(portal.busyActionKey === 'submitTicket');
	let isSubmittingFix = $derived(
		activeFixTicket ? portal.busyActionKey === `submitFix:${activeFixTicket.idTiket}` : false
	);
	let isSubmittingRev = $derived(
		activeRevTicket ? portal.busyActionKey === `submitRevision:${activeRevTicket.idTiket}` : false
	);

	let newUploadPhase = $state<UploadPhase>('idle');
	let fixUploadPhase = $state<UploadPhase>('idle');
	let revUploadPhase = $state<UploadPhase>('idle');
	// Berkas sudah terbaca dan sedang dikirim: saat ini unggah bisa dibatalkan.
	let newUploading = $derived(newUploadPhase === 'uploading' || newUploadPhase === 'slow');
	let fixUploading = $derived(fixUploadPhase === 'uploading' || fixUploadPhase === 'slow');
	let revUploading = $derived(revUploadPhase === 'uploading' || revUploadPhase === 'slow');
	let refreshClock = $derived(formatRefreshClock(portal.lastRefreshedAt));
	let newSubmitRow: HTMLDivElement | undefined = $state();
	let slowHintEl: HTMLParagraphElement | undefined = $state();

	// Di ponsel, tombol batalkan dan petunjuk koneksi lambat muncul di bawah tombol kirim, yang bisa
	// tertutup menu bawah. Begitu muncul, gulir seperlunya supaya terlihat penuh.
	$effect(() => {
		if (!newUploading) return;
		const target =
			newUploadPhase === 'slow' ? slowHintEl : newSubmitRow?.querySelector<HTMLElement>('.btn-cancel');
		target?.scrollIntoView({
			block: 'nearest',
			behavior: window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth'
		});
	});

	function hasNote(t: Ticket): boolean {
		return Boolean(t.catatanStaff) && ['Perlu Perbaikan', 'Ditolak', 'Lulus', 'Revisi'].includes(t.status);
	}

	function noteLabel(t: Ticket): string {
		if (t.status === 'Perlu Perbaikan') return `Ganti ${getTargetPerbaikanLabel(t.targetPerbaikan).toLowerCase()}`;
		if (t.status === 'Ditolak') return 'Alasan';
		return 'Catatan admin';
	}

	function openFixModal(ticket: Ticket) {
		activeFixTicket = ticket;
		fixNaskah = null;
		fixBukti = null;
		fixNaskahErr = null;
		fixBuktiErr = null;
		sendWaAfterFix = false;
		fixSubmitErr = null;
		fixSheetOpen = true;
	}

	function openRevisionModal(ticket: Ticket) {
		activeRevTicket = ticket;
		revNaskah = null;
		revNaskahErr = null;
		sendWaAfterRev = false;
		revSubmitErr = null;
		revSheetOpen = true;
	}

	function getPortalOrigin(): string {
		return typeof window !== 'undefined' ? window.location.origin : '';
	}

	function openLppmWhatsappSheet(ticket: Ticket, kind: StudentWhatsappKind) {
		waTicket = ticket;
		waKind = kind;
		waMessage = buildLppmWhatsappMessage(ticket, kind, getPortalOrigin());
		waSheetOpen = true;
	}

	function resetLppmWhatsappTemplate() {
		if (!waTicket) return;
		waMessage = buildLppmWhatsappMessage(waTicket, waKind, getPortalOrigin());
	}

	function openStatusSheet(ticket: Ticket) {
		statusTicket = ticket;
		statusSheetOpen = true;
		void portal.refresh();
	}

	function openHistorySheet(ticket: Ticket) {
		historyTicket = ticket;
		historySheetOpen = true;
	}

	function handlePdfButtonClick(ticket: Ticket) {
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

	function goToNewSubmission(prefillJenis?: string) {
		if (prefillJenis && portal.settings?.daftarJenisDokumen.includes(prefillJenis)) {
			jenisDokumen = prefillJenis;
		}
		portal.studentTab = 'ajukan';
	}

	async function handleSubmitNew(e: SubmitEvent) {
		e.preventDefault();
		submitError = null;

		if (queueFull) {
			submitError = `Batas ${maxQueue} antrean aktif tercapai.`;
			return;
		}
		if (newBuktiBusy) {
			submitError = 'Tunggu proses kompresi gambar surat lampiran selesai.';
			return;
		}

		let hasMissing = false;
		if (!jenisDokumen || !judulSingkat.trim()) {
			submitError = 'Jenis dokumen dan judul wajib diisi.';
			hasMissing = true;
		}
		if (!newNaskah) {
			newNaskahErr = 'File naskah wajib diunggah.';
			hasMissing = true;
		}
		if (!newBukti) {
			newBuktiErr = 'Surat lampiran wajib diunggah.';
			hasMissing = true;
		}
		if (hasMissing) return;

		if (!agreementChecked) {
			submitError = 'Centang pernyataan kesesuaian naskah dan keabsahan surat lampiran.';
			return;
		}

		try {
			newUploadPhase = 'reading';
			const shouldOpenWa = sendWaAfterNew && hasLppmWa;
			const [naskahPayload, buktiPayload] = await Promise.all([
				fileToPayload(newNaskah!),
				fileToPayload(newBukti!)
			]);

			const created = await runWithSlowHint(
				(p) => (newUploadPhase = p),
				() =>
					portal.submitTicket({
						jenisDokumen,
						judulSingkat: judulSingkat.trim(),
						naskah: naskahPayload,
						buktiBayar: buktiPayload
					})
			);

			judulSingkat = '';
			newNaskah = null;
			newBukti = null;
			agreementChecked = false;
			sendWaAfterNew = false;
			if (shouldOpenWa) {
				openLppmWhatsappSheet(created, 'baru');
			}
		} catch (err) {
			newUploadPhase = 'idle';
			if (!isCancelledError(err)) submitError = getErrorMessage(err, 'Gagal mengirim pengajuan.');
		}
	}

	async function handleSubmitFix(e: SubmitEvent) {
		e.preventDefault();
		if (!activeFixTicket) return;
		fixSubmitErr = null;

		const target = activeFixTicket.targetPerbaikan;
		const needNaskah = target === 'Naskah' || target === 'Keduanya';
		const needBukti = target === 'Bukti_Bayar' || target === 'Keduanya';

		if (needBukti && fixBuktiBusy) {
			fixSubmitErr = 'Tunggu proses kompresi gambar surat lampiran selesai.';
			return;
		}

		let hasMissing = false;
		if (needNaskah && !fixNaskah) {
			fixNaskahErr = 'Unggah file naskah pengganti.';
			hasMissing = true;
		}
		if (needBukti && !fixBukti) {
			fixBuktiErr = 'Unggah surat lampiran pengganti.';
			hasMissing = true;
		}
		if (hasMissing) return;

		try {
			fixUploadPhase = 'reading';
			const shouldOpenWa = sendWaAfterFix && hasLppmWa;
			const naskahPayload = needNaskah && fixNaskah ? await fileToPayload(fixNaskah) : undefined;
			const buktiPayload = needBukti && fixBukti ? await fileToPayload(fixBukti) : undefined;
			const targetTicketId = activeFixTicket.idTiket;

			const updated = await runWithSlowHint(
				(p) => (fixUploadPhase = p),
				() =>
					portal.submitFix({
						ticketId: targetTicketId,
						naskah: naskahPayload,
						buktiBayar: buktiPayload
					})
			);

			fixSheetOpen = false;
			if (shouldOpenWa) {
				openLppmWhatsappSheet(updated, 'perbaikan');
			}
		} catch (err) {
			fixUploadPhase = 'idle';
			if (!isCancelledError(err)) fixSubmitErr = getErrorMessage(err, 'Gagal mengirim perbaikan berkas.');
		}
	}

	async function handleSubmitRevision(e: SubmitEvent) {
		e.preventDefault();
		if (!activeRevTicket) return;
		revSubmitErr = null;

		if (!revNaskah) {
			revNaskahErr = 'Unggah file naskah hasil revisi.';
			return;
		}

		try {
			revUploadPhase = 'reading';
			const shouldOpenWa = sendWaAfterRev && hasLppmWa;
			const naskahPayload = await fileToPayload(revNaskah);
			const targetTicketId = activeRevTicket.idTiket;

			const updated = await runWithSlowHint(
				(p) => (revUploadPhase = p),
				() =>
					portal.submitRevision({
						ticketId: targetTicketId,
						naskah: naskahPayload
					})
			);

			revSheetOpen = false;
			if (shouldOpenWa) {
				openLppmWhatsappSheet(updated, 'revisi');
			}
		} catch (err) {
			revUploadPhase = 'idle';
			if (!isCancelledError(err)) revSubmitErr = getErrorMessage(err, 'Gagal mengirim naskah revisi.');
		}
	}
</script>

{#snippet pdfDownloadBtn(t: Ticket, wideOnMobile: boolean, historyCount: number)}
	{@const key = `blob:${t.idTiket}:hasil`}
	{@const busy = historyCount <= 1 && portal.busyActionKey === key}
	{@const loaded = busy && portal.downloadProgress?.key === key ? portal.downloadProgress.loaded : null}
	<button
		type="button"
		class="btn btn-secondary"
		class:m-wide={wideOnMobile}
		disabled={busy}
		aria-busy={busy}
		onclick={() => handlePdfButtonClick(t)}
	>
		{#if busy}
			<LoaderCircle size={16} class="spin" />
			{downloadButtonLabel(loaded)}
		{:else}
			<Download size={16} />
			Unduh PDF
		{/if}
	</button>
{/snippet}

{#snippet certificateBtn(t: Ticket)}
	{@const busy = downloadingCertId === t.idTiket}
	<button
		type="button"
		class="btn btn-primary"
		title={busy ? 'Membuat surat…' : 'Unduh surat keterangan lulus Turnitin (PDF)'}
		aria-busy={busy}
		disabled={busy}
		onclick={() => void handleDownloadCertificate(t)}
	>
		{#if busy}
			<LoaderCircle size={16} class="spin" />
		{:else}
			<FileText size={16} />
		{/if}
		{busy ? 'Membuat surat…' : 'Unduh surat'}
	</button>
{/snippet}

{#snippet row(t: Ticket, i: number)}
	{@const revisable = canReviseTicket(t, maxChecks)}
	{@const remaining = getRemainingChecks(t, maxChecks)}
	{@const historyCount = t.riwayatCek?.length ?? 0}
	{@const isActiveStatus =
		t.status === 'Menunggu' || t.status === 'Diproses' || t.status === 'Perlu Perbaikan'}
	{@const badgeCheckLabel =
		t.jumlahCek > 0 ? (isActiveStatus ? `Revisi #${t.jumlahCek}` : `Cek ${t.jumlahCek}/${maxChecks}`) : ''}
	<article
		class="trow ticket rise"
		class:is-fix={t.status === 'Perlu Perbaikan' || revisable}
		class:is-processing={t.status === 'Diproses'}
		style="--i: {i}"
	>
		<div class="c-status">
			<StatusBadge status={t.status} checkBadge={badgeCheckLabel} />
		</div>

		<div class="c-score">
			{#if t.skorSimilarity !== null && (t.status === 'Lulus' || t.status === 'Revisi')}
				<span class="score tnum" class:pass={t.status === 'Lulus'} class:revisi={t.status === 'Revisi'}>
					{t.skorSimilarity}%
				</span>
				<span class="score-label">similarity</span>
			{/if}
		</div>

		<div class="c-doc">
			<p class="r-type">{t.jenisDokumen}</p>
			<h3 class="r-title" title={t.judulSingkat}>{t.judulSingkat}</h3>
			{#if hasNote(t)}
				<p class="r-note"><b>{noteLabel(t)}:</b> {t.catatanStaff}</p>
			{/if}
			{#if revisable}
				<p class="r-meta rev-quota">
					Tanpa bayar ulang · Sisa <b>{remaining}x</b> kesempatan revisi
				</p>
			{:else if t.status === 'Revisi'}
				<p class="r-meta rev-exhausted">
					Kuota {maxChecks}x cek untuk tiket ini telah habis. Ajukan baru untuk cek ulang.
				</p>
			{/if}
			{#if t.status === 'Diproses' && t.diprosesOleh}
				<p class="r-meta">Diproses oleh {t.diprosesOleh}</p>
			{/if}
			<p class="r-meta tnum">
				<span class="mono">{t.idTiket}</span> · <span class="nowrap">{formatDateTime(t.timestamp)}</span>
			</p>
		</div>

		<div class="c-actions r-actions">
			{#if t.status === 'Perlu Perbaikan'}
				{#if historyCount > 0}
					<button type="button" class="btn btn-secondary" onclick={() => openHistorySheet(t)}>
						<History size={16} />
						Riwayat ({historyCount})
					</button>
				{/if}
				<button type="button" class="btn btn-primary m-wide" onclick={() => openFixModal(t)}>
					<Wrench size={16} />
					Perbaiki berkas
				</button>
			{:else if t.status === 'Lulus'}
				{@render pdfDownloadBtn(t, false, historyCount)}
				{@render certificateBtn(t)}
			{:else if t.status === 'Revisi'}
				{@render pdfDownloadBtn(t, false, historyCount)}
				{#if revisable}
					<button type="button" class="btn btn-primary" onclick={() => openRevisionModal(t)}>
						<RotateCw size={16} />
						Kirim revisi
					</button>
				{:else}
					<button type="button" class="btn btn-primary" onclick={() => goToNewSubmission(t.jenisDokumen)}>
						<Plus size={16} />
						Ajukan baru
					</button>
				{/if}
			{:else if t.status === 'Ditolak'}
				{#if historyCount > 0}
					<button type="button" class="btn btn-secondary" onclick={() => openHistorySheet(t)}>
						<History size={16} />
						Riwayat ({historyCount})
					</button>
				{/if}
				<button type="button" class="btn btn-secondary m-wide" onclick={() => goToNewSubmission(t.jenisDokumen)}>
					<Plus size={16} />
					Ajukan baru
				</button>
			{:else if t.status === 'Menunggu' || t.status === 'Diproses'}
				{#if historyCount > 0}
					<button type="button" class="btn btn-secondary" onclick={() => openHistorySheet(t)}>
						<History size={16} />
						Riwayat ({historyCount})
					</button>
				{/if}
				<button type="button" class="btn btn-secondary m-wide" onclick={() => openStatusSheet(t)}>
					<Clock size={16} />
					Cek status
				</button>
			{:else if historyCount > 0}
				<button type="button" class="btn btn-secondary m-wide" onclick={() => openHistorySheet(t)}>
					<History size={16} />
					Riwayat cek ({historyCount})
				</button>
			{/if}
		</div>
	</article>
{/snippet}

<div class="page">
	{#if portal.studentTab === 'dokumen'}
		{#key 'dokumen'}
			<div class="page-enter">
				<header class="page-head">
					<div class="page-head-title">
						<h1 class="page-title">Dokumen</h1>
						{#if portal.tickets.length > 0}
							<span class="count-pill" title="Jumlah pengajuan">{portal.tickets.length}</span>
						{/if}
					</div>
					<div class="page-head-actions">
						<button
							type="button"
							class="btn btn-secondary btn-icon"
							aria-label="Muat ulang data"
							title={refreshClock ? `Muat ulang · terakhir ${refreshClock}` : 'Muat ulang data'}
							disabled={portal.isRefreshing}
							onclick={() => void portal.refresh()}
						>
							<RefreshCw size={16} class={portal.isRefreshing ? 'spin' : ''} />
						</button>
						{#if portal.tickets.length > 0}
							<button type="button" class="btn btn-primary" onclick={() => goToNewSubmission()}>
								<Plus size={16} />
								Ajukan cek
							</button>
						{/if}
					</div>
				</header>

				<RefreshErrorBanner />

				{#if portal.tickets.length === 0}
					<EmptyState icon={FileText} title="Belum ada pengajuan" text="Ajukan naskah pertama Anda untuk dicek.">
						<button type="button" class="btn btn-primary" onclick={() => goToNewSubmission()}>
							<Plus size={16} />
							Ajukan sekarang
						</button>
					</EmptyState>
				{:else}
					{#if needFix.length > 0}
						<h2 class="section-label">Perlu tindakan</h2>
						<div class="tlist">
							{#each needFix as t, i (t.idTiket)}
								{@render row(t, i)}
							{/each}
						</div>
					{/if}

					{#if inProgress.length > 0}
						<h2 class="section-label">Berjalan</h2>
						<div class="tlist">
							{#each inProgress as t, i (t.idTiket)}
								{@render row(t, i)}
							{/each}
						</div>
					{/if}

					{#if done.length > 0}
						<h2 class="section-label">Selesai</h2>
						<div class="tlist">
							{#each pagedDone as t, i (t.idTiket)}
								{@render row(t, i)}
							{/each}
						</div>
						<Pagination
							page={clampedDonePage}
							pageSize={DONE_PAGE_SIZE}
							totalItems={done.length}
							totalPages={doneTotalPages}
							onPageChange={(next) => (donePage = next)}
						/>
					{/if}
				{/if}
			</div>
		{/key}
	{:else}
		{#key 'ajukan'}
			<div class="page-enter page-narrow">
				<header class="page-head">
					<h1 class="page-title">Ajukan</h1>
				</header>
				<p class="page-sub rule">Satu pengajuan untuk satu naskah.</p>

				{#if queueFull}
					<div class="callout callout-fix queue-note" role="alert">
						<ShieldAlert size={18} />
						<div>
							<strong>Antrean penuh ({activeQueueCount}/{maxQueue}).</strong>
							Tunggu salah satu tiket selesai diproses.
						</div>
					</div>
				{/if}

				<form class="card surface" onsubmit={handleSubmitNew}>
					<div class="who">
						<Avatar name={portal.profile?.namaLengkap ?? ''} size={36} />
						<div class="who-text">
							<strong>{portal.profile?.namaLengkap}</strong>
							<span>{portal.profile?.nim} · {portal.profile?.prodi}</span>
						</div>
						<button type="button" class="link-btn" onclick={() => (portal.profileSheetOpen = true)}>
							Edit
						</button>
					</div>

					<div class="field">
						<label class="field-label" for="new-jenis">Jenis dokumen</label>
						<select id="new-jenis" class="input" bind:value={jenisDokumen} required>
							{#each portal.settings?.daftarJenisDokumen || [] as j (j)}
								<option value={j}>{j}</option>
							{/each}
						</select>
					</div>

					<div class="field">
						<label class="field-label" for="new-judul">Judul</label>
						<input
							id="new-judul"
							type="text"
							class="input"
							placeholder="Contoh: Bab 1–5 Sistem Informasi Layanan Akademik"
							bind:value={judulSingkat}
							maxlength={160}
							required
							enterkeyhint="done"
						/>
					</div>

					<div class="dropzones">
						<FileDropzone
							label="File naskah"
							helper={UPLOAD_RULES.naskah.helper}
							accept={UPLOAD_RULES.naskah.accept}
							allowedExts={UPLOAD_RULES.naskah.exts}
							maxBytes={UPLOAD_RULES.naskah.maxBytes}
							bind:file={newNaskah}
							bind:errorText={newNaskahErr}
						/>
						<FileDropzone
							label="Surat lampiran"
							helper={UPLOAD_RULES.buktiBayar.helper}
							accept={UPLOAD_RULES.buktiBayar.accept}
							allowedExts={UPLOAD_RULES.buktiBayar.exts}
							maxBytes={UPLOAD_RULES.buktiBayar.maxBytes}
							rawMaxBytes={UPLOAD_RULES.buktiBayar.rawMaxBytes}
							pdfMaxBytes={UPLOAD_RULES.buktiBayar.pdfMaxBytes}
							autoResizeImage={true}
							showPreview={true}
							bind:file={newBukti}
							bind:busy={newBuktiBusy}
							bind:errorText={newBuktiErr}
						/>
					</div>

					<label class="check">
						<input type="checkbox" bind:checked={agreementChecked} />
						<span>
							Naskah bebas cover &amp; daftar pustaka, dan surat lampiran sah serta belum pernah dipakai.
						</span>
					</label>

					{#if hasLppmWa}
						<label class="check">
							<input type="checkbox" bind:checked={sendWaAfterNew} />
							<span>Siapkan pesan WhatsApp ke LPPM setelah terkirim</span>
						</label>
					{/if}

					{#if submitError}
						<p class="form-error" role="alert">{submitError}</p>
					{/if}

					<div class="submit-row" class:is-uploading={newUploading} bind:this={newSubmitRow}>
						{#if newUploading}
							<button
								type="button"
								class="btn btn-secondary btn-lg btn-cancel"
								onclick={() => portal.cancelActiveUpload()}
							>
								Batalkan unggah
							</button>
						{:else}
							<span class="d-only">
								<button type="button" class="btn btn-secondary btn-lg" disabled={isSubmittingNew || newUploadPhase !== 'idle'} onclick={() => (portal.studentTab = 'dokumen')}>
									Batal
								</button>
							</span>
						{/if}
						<button
							type="submit"
							class="btn btn-primary btn-lg btn-block"
							disabled={queueFull || isSubmittingNew || newUploadPhase !== 'idle' || newBuktiBusy}
							aria-busy={newUploadPhase !== 'idle'}
						>
							{#if newUploadPhase !== 'idle'}
								<LoaderCircle size={18} class="spin" />
							{/if}
							{uploadButtonLabel(newUploadPhase, 'Kirim pengajuan', newUploading ? portal.uploadProgress : null)}
						</button>
					</div>
					{#if newUploadPhase === 'slow'}
						<p class="slow-upload-hint" bind:this={slowHintEl}>
							Pada koneksi lambat, berkas besar bisa memakan beberapa menit. Jangan tutup atau muat ulang halaman ini.
						</p>
					{/if}
				</form>
			</div>
		{/key}
	{/if}
</div>

<ResponsiveSheet
	bind:open={fixSheetOpen}
	title="Perbaiki berkas"
	subtitle={activeFixTicket ? `${activeFixTicket.idTiket} · ${activeFixTicket.judulSingkat}` : ''}
	disableClose={isSubmittingFix}
>
	{#if activeFixTicket}
		<form id="fix-form" class="fix-form" onsubmit={handleSubmitFix}>
			<div class="callout">
				<Wrench size={17} />
				<div>
					<strong>{getTargetPerbaikanLabel(activeFixTicket.targetPerbaikan)}</strong> perlu diganti.
					{#if activeFixTicket.catatanStaff}
						{activeFixTicket.catatanStaff}
					{/if}
				</div>
			</div>

			<p class="no-repay">
				<CheckCircle2 size={16} />
				Tanpa bayar ulang
			</p>

			{#if activeFixTicket.targetPerbaikan === 'Bukti_Bayar'}
				<div class="safe">
					<Lock size={15} />
					<span>File naskah sudah tersimpan</span>
				</div>
			{:else}
				<FileDropzone
					label="File naskah"
					helper={UPLOAD_RULES.naskah.helper}
					accept={UPLOAD_RULES.naskah.accept}
					allowedExts={UPLOAD_RULES.naskah.exts}
					maxBytes={UPLOAD_RULES.naskah.maxBytes}
					bind:file={fixNaskah}
					bind:errorText={fixNaskahErr}
				/>
			{/if}

			{#if activeFixTicket.targetPerbaikan === 'Naskah'}
				<div class="safe">
					<Lock size={15} />
					<span>Surat lampiran sudah tersimpan</span>
				</div>
			{:else}
				<FileDropzone
					label="Surat lampiran"
					helper={UPLOAD_RULES.buktiBayar.helper}
					accept={UPLOAD_RULES.buktiBayar.accept}
					allowedExts={UPLOAD_RULES.buktiBayar.exts}
					maxBytes={UPLOAD_RULES.buktiBayar.maxBytes}
					rawMaxBytes={UPLOAD_RULES.buktiBayar.rawMaxBytes}
					pdfMaxBytes={UPLOAD_RULES.buktiBayar.pdfMaxBytes}
					autoResizeImage={true}
					showPreview={true}
					bind:file={fixBukti}
					bind:busy={fixBuktiBusy}
					bind:errorText={fixBuktiErr}
				/>
			{/if}

			{#if hasLppmWa}
				<label class="check">
					<input type="checkbox" bind:checked={sendWaAfterFix} />
					<span>Siapkan pesan WhatsApp ke LPPM setelah terkirim</span>
				</label>
			{/if}

			{#if fixSubmitErr}
				<p class="form-error" role="alert">{fixSubmitErr}</p>
			{/if}
		</form>
	{/if}

	{#snippet footer()}
		<button
			type="button"
			class="btn btn-secondary"
			disabled={!fixUploading && (isSubmittingFix || fixUploadPhase !== 'idle')}
			onclick={() => (fixUploading ? portal.cancelActiveUpload() : (fixSheetOpen = false))}
		>
			{fixUploading ? 'Batalkan' : 'Batal'}
		</button>
		<button
			type="submit"
			form="fix-form"
			class="btn btn-primary"
			disabled={isSubmittingFix || fixUploadPhase !== 'idle' || fixBuktiBusy}
			aria-busy={fixUploadPhase !== 'idle'}
		>
			{#if fixUploadPhase !== 'idle'}
				<LoaderCircle size={16} class="spin" />
			{/if}
			{uploadButtonLabel(fixUploadPhase, 'Kirim perbaikan', fixUploading ? portal.uploadProgress : null)}
		</button>
	{/snippet}
</ResponsiveSheet>

<ResponsiveSheet
	bind:open={revSheetOpen}
	title="Kirim revisi naskah"
	subtitle={activeRevTicket ? `${activeRevTicket.idTiket} · ${activeRevTicket.judulSingkat}` : ''}
	disableClose={isSubmittingRev}
>
	{#if activeRevTicket}
		<form id="rev-form" class="fix-form" onsubmit={handleSubmitRevision}>
			<div class="callout">
				<RotateCw size={17} />
				<div>
					<strong>Putaran cek ke-{activeRevTicket.jumlahCek + 1} dari {maxChecks}.</strong>
					Skor sebelumnya {activeRevTicket.skorSimilarity ?? '-'}%.
					{#if activeRevTicket.catatanStaff}
						{activeRevTicket.catatanStaff}
					{/if}
				</div>
			</div>

			<p class="no-repay">
				<CheckCircle2 size={16} />
				Tanpa bayar ulang (sisa {getRemainingChecks(activeRevTicket, maxChecks)}x kesempatan revisi)
			</p>

			<div class="safe">
				<Lock size={15} />
				<span>Surat lampiran sudah tersimpan</span>
			</div>

			<FileDropzone
				label="File naskah revisi"
				helper={UPLOAD_RULES.naskah.helper}
				accept={UPLOAD_RULES.naskah.accept}
				allowedExts={UPLOAD_RULES.naskah.exts}
				maxBytes={UPLOAD_RULES.naskah.maxBytes}
				bind:file={revNaskah}
				bind:errorText={revNaskahErr}
			/>

			{#if hasLppmWa}
				<label class="check">
					<input type="checkbox" bind:checked={sendWaAfterRev} />
					<span>Siapkan pesan WhatsApp ke LPPM setelah terkirim</span>
				</label>
			{/if}

			{#if revSubmitErr}
				<p class="form-error" role="alert">{revSubmitErr}</p>
			{/if}
		</form>
	{/if}

	{#snippet footer()}
		<button
			type="button"
			class="btn btn-secondary"
			disabled={!revUploading && (isSubmittingRev || revUploadPhase !== 'idle')}
			onclick={() => (revUploading ? portal.cancelActiveUpload() : (revSheetOpen = false))}
		>
			{revUploading ? 'Batalkan' : 'Batal'}
		</button>
		<button
			type="submit"
			form="rev-form"
			class="btn btn-primary"
			disabled={isSubmittingRev || revUploadPhase !== 'idle'}
			aria-busy={revUploadPhase !== 'idle'}
		>
			{#if revUploadPhase !== 'idle'}
				<LoaderCircle size={16} class="spin" />
			{/if}
			{uploadButtonLabel(revUploadPhase, 'Kirim revisi', revUploading ? portal.uploadProgress : null)}
		</button>
	{/snippet}
</ResponsiveSheet>

<CheckHistorySheet bind:open={historySheetOpen} ticket={historyTicket} />

<TicketStatusSheet
	bind:open={statusSheetOpen}
	ticket={statusTicket}
	onAskLppm={(ticket) => openLppmWhatsappSheet(ticket, 'tanya')}
/>

<WhatsappSheet
	bind:open={waSheetOpen}
	title="WhatsApp LPPM"
	subtitle={waTicket ? `Admin LPPM UNTARA · ${lppmPhone}` : ''}
	badgeLabel={waKind === 'tanya' ? 'Tanya perkembangan ke LPPM' : 'Konfirmasi pengajuan ke LPPM'}
	status={waTicket?.status}
	recipientPhone={lppmPhone}
	bind:message={waMessage}
	onReset={resetLppmWhatsappTemplate}
/>

<style>
	/* ---------- Row grid: kartu di ponsel, dua kolom di tablet, kolom sejajar di desktop ---------- */
	.ticket {
		grid-template-columns: minmax(0, 1fr) auto;
		grid-template-areas:
			'status score'
			'doc doc'
			'actions actions';
		align-items: center;
		column-gap: 12px;
		row-gap: 10px;
	}

	.c-status {
		grid-area: status;
		min-width: 0;
	}

	.c-score {
		grid-area: score;
		display: flex;
		flex-direction: column;
		align-items: flex-end;
		line-height: 1.1;
	}

	/* Tanpa skor sel ini tidak menempati ruang sama sekali. */
	.c-score:empty {
		display: none;
	}

	.c-doc {
		grid-area: doc;
		display: flex;
		flex-direction: column;
		gap: 4px;
		min-width: 0;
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
		font-size: 0.733rem;
		font-weight: 600;
		letter-spacing: 0.04em;
		text-transform: uppercase;
		color: var(--text-3);
	}

	.nowrap {
		white-space: nowrap;
	}

	/* Ponsel: satu aksi memenuhi lebar, dua aksi membagi baris */
	@media (max-width: 767px) {
		.c-actions:not(:has(.btn + .btn)) .btn.m-wide {
			width: 100%;
		}

		.c-actions:has(.btn + .btn) .btn {
			flex: 1 1 130px;
		}
	}

	/* 768–1023 px: status dan skor di kiri, dokumen di tengah, aksi di kanan. Kolom aksi hanya
	   selebar tombolnya, jadi baris dengan satu aksi menyisakan lebih banyak tempat untuk dokumen. */
	@media (min-width: 768px) {
		.ticket {
			grid-template-columns: 150px minmax(0, 1fr) auto;
			grid-template-areas:
				'status doc actions'
				'score doc actions';
			column-gap: 20px;
			row-gap: 0;
			align-items: start;
		}

		.c-score {
			align-items: flex-start;
			margin-top: 6px;
		}

		.c-actions {
			align-self: center;
			margin-top: 0;
			flex-wrap: nowrap;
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

	/* >=1024 px: kolom tetap, jadi status, skor, dan aksi tiap baris — juga antar-kelompok —
	   persis sejajar. 264 px muat untuk "Riwayat (n)" ditambah aksi utamanya. */
	@media (min-width: 1024px) {
		.ticket {
			grid-template-columns: minmax(0, 1fr) 150px 80px 264px;
			grid-template-areas: 'doc status score actions';
			column-gap: 20px;
			row-gap: 0;
		}

		.score {
			font-size: 1.2rem;
		}

		.c-actions {
			align-self: center;
			margin-top: 0;
			justify-content: flex-end;
		}

		.c-doc {
			gap: 3px;
		}
	}

	/* ---------- Form Ajukan ---------- */
	.rule {
		margin: -8px 0 16px;
	}

	.queue-note {
		margin-bottom: 14px;
	}

	.card {
		display: flex;
		flex-direction: column;
		gap: 18px;
		padding: 18px 16px;
	}

	@media (min-width: 900px) {
		.card {
			padding: 24px;
		}
	}

	.who {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 10px 12px;
		border-radius: var(--radius-md);
		background-color: var(--bg-subtle);
	}

	.who-text {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		line-height: 1.3;
	}

	.who-text strong {
		font-size: 0.933rem;
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.who-text span {
		font-size: 0.8rem;
		color: var(--text-3);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.dropzones {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: 18px;
		min-width: 0;
	}

	@media (min-width: 560px) {
		.dropzones {
			grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
		}
	}

	.submit-row {
		display: flex;
		gap: 10px;
	}

	.submit-row .btn-block {
		flex: 1;
	}

	/* Saat mengunggah di ponsel: tombol kirim memenuhi satu baris, tombol batalkan di bawahnya,
	   supaya keduanya tetap lebar dan label persentase tidak terpotong. Keduanya bisa berhenti di
	   belakang menu bawah, jadi beri jarak untuk pengguliran otomatis. */
	.submit-row.is-uploading {
		flex-wrap: wrap;
	}

	.submit-row.is-uploading .btn-block {
		flex: 1 1 100%;
		order: -1;
	}

	.submit-row.is-uploading .btn-cancel {
		flex: 1 1 100%;
		scroll-margin-bottom: calc(var(--tabbar-h) + 12px);
	}

	.slow-upload-hint {
		scroll-margin-bottom: calc(var(--tabbar-h) + 12px);
	}

	@media (min-width: 900px) {
		.submit-row {
			justify-content: flex-end;
		}

		.submit-row .btn-block {
			width: auto;
			flex: 0 0 auto;
			min-width: 220px;
		}

		/* Di layar lebar keduanya berdampingan, seperti tombol Batal dan Kirim biasa. */
		.submit-row.is-uploading {
			flex-wrap: nowrap;
		}

		.submit-row.is-uploading .btn-block {
			order: 0;
			width: auto;
			flex: 0 0 auto;
		}

		.submit-row.is-uploading .btn-cancel {
			flex: 0 0 auto;
			scroll-margin-bottom: 0;
		}

		.slow-upload-hint {
			scroll-margin-bottom: 0;
		}
	}

	/* ---------- Fix sheet ---------- */
	.fix-form {
		display: flex;
		flex-direction: column;
		gap: 14px;
	}

	.no-repay {
		display: flex;
		align-items: center;
		gap: 7px;
		font-size: 0.867rem;
		font-weight: 600;
		color: var(--st-pass);
	}

	.safe {
		display: flex;
		align-items: center;
		gap: 9px;
		padding: 12px 14px;
		border-radius: var(--radius-md);
		background-color: var(--st-pass-bg);
		color: var(--st-pass);
		font-size: 0.933rem;
		font-weight: 500;
	}

	.rev-quota {
		color: var(--st-pass);
		font-weight: 500;
	}

	.rev-exhausted {
		color: var(--st-revisi);
		font-weight: 500;
	}
</style>
