<script lang="ts">
	import { Check, Clock, MessageCircle, RefreshCw, FileCheck2 } from '@lucide/svelte';
	import { portal } from '#lib/stores/portal.svelte';
	import type { Ticket } from '#lib/types';
	import { formatDateTime, formatRefreshClock, getWhatsappUrl } from '#lib/utils/format';
	import ResponsiveSheet from '#lib/components/ResponsiveSheet.svelte';
	import StatusBadge from '#lib/components/StatusBadge.svelte';
	import RefreshErrorBanner from '#lib/components/RefreshErrorBanner.svelte';

	let {
		open = $bindable(false),
		ticket = null,
		onAskLppm
	}: {
		open: boolean;
		ticket: Ticket | null;
		onAskLppm?: (ticket: Ticket) => void;
	} = $props();

	let liveTicket = $derived(
		ticket ? (portal.tickets.find((item) => item.idTiket === ticket.idTiket) ?? ticket) : null
	);
	let isProcessing = $derived(liveTicket?.status === 'Diproses');
	let isWaiting = $derived(liveTicket?.status === 'Menunggu');
	let isDoneOrUpdated = $derived(Boolean(liveTicket && !isProcessing && !isWaiting));
	let maxChecks = $derived(portal.settings?.maksCekPerTiket ?? 3);
	let checkBadge = $derived(
		liveTicket && liveTicket.jumlahCek > 0
			? isWaiting || isProcessing
				? `Revisi #${liveTicket.jumlahCek}`
				: `Cek ${liveTicket.jumlahCek}/${maxChecks}`
			: ''
	);
	let refreshClock = $derived(formatRefreshClock(portal.lastRefreshedAt));
	let hasLppmWa = $derived(Boolean(getWhatsappUrl(portal.settings?.whatsappLppm || '')));

	function handleAskLppm() {
		if (!liveTicket || !onAskLppm) return;
		const target = liveTicket;
		open = false;
		onAskLppm(target);
	}
</script>

<ResponsiveSheet
	bind:open
	title="Status pengajuan"
	subtitle={liveTicket ? `${liveTicket.idTiket} · ${liveTicket.jenisDokumen}` : ''}
	maxWidth="520px"
>
	{#if liveTicket}
		<div class="status-body">
			<RefreshErrorBanner />

			<div class="status-banner" class:is-processing={isProcessing}>
				<div class="banner-top">
					<StatusBadge
						status={liveTicket.status}
						{checkBadge}
						size="md"
					/>
					<span class="refresh-stamp tnum">
						{#if portal.isRefreshing}
							Memuat ulang…
						{:else if portal.refreshError}
							Gagal memuat ulang
						{:else if refreshClock}
							Dicek {refreshClock}
						{/if}
					</span>
				</div>
				<h3 class="doc-title">{liveTicket.judulSingkat}</h3>
				<p class="banner-note">
					{#if isProcessing}
						Sedang diproses oleh <b>{liveTicket.diprosesOleh || 'Admin LPPM'}</b>. Mohon ditunggu, hasil PDF similarity akan tampil otomatis setelah selesai.
					{:else if isWaiting}
						Berkas sudah masuk antrean verifikasi LPPM sesuai urutan pengajuan. Mohon bersabar, admin akan segera memprosesnya.
					{:else}
						Status pengajuan telah diperbarui menjadi <b>{liveTicket.status}</b>. Tutup jendela ini untuk melihat detail aksinya.
					{/if}
				</p>
			</div>

			<ol class="timeline" aria-label="Tahapan pemrosesan">
				<li class="step is-done">
					<span class="step-marker" aria-hidden="true">
						<Check size={14} />
					</span>
					<div class="step-copy">
						<strong>Pengajuan &amp; berkas diterima</strong>
						<span class="tnum">{formatDateTime(liveTicket.timestamp)}</span>
					</div>
				</li>

				<li
					class="step"
					class:is-active={isWaiting || isProcessing}
					class:is-processing={isProcessing}
					class:is-done={isDoneOrUpdated}
				>
					<span class="step-marker" aria-hidden="true">
						{#if isDoneOrUpdated}
							<Check size={14} />
						{:else if isProcessing}
							<span class="pulse-ring"></span>
							<span class="pulse-core"></span>
						{:else}
							<Clock size={14} />
						{/if}
					</span>
					<div class="step-copy">
						<strong>
							{isProcessing
								? 'Sedang dicek pada Turnitin'
								: isWaiting
									? 'Menunggu antrean pemeriksaan'
									: 'Verifikasi & pemeriksaan selesai'}
						</strong>
						<span>
							{#if isProcessing}
								Ditangani oleh {liveTicket.diprosesOleh || 'Admin LPPM'} · update {formatDateTime(liveTicket.waktuUpdate)}
							{:else if isWaiting}
								Antrean FIFO · update terakhir {formatDateTime(liveTicket.waktuUpdate)}
							{:else}
								Diperbarui {formatDateTime(liveTicket.waktuUpdate)}
							{/if}
						</span>
					</div>
				</li>

				<li class="step" class:is-done={liveTicket.status === 'Lulus' || liveTicket.status === 'Revisi'}>
					<span class="step-marker" aria-hidden="true">
						<FileCheck2 size={14} />
					</span>
					<div class="step-copy">
						<strong>Hasil PDF &amp; skor similarity</strong>
						<span>
							{#if liveTicket.status === 'Lulus' || liveTicket.status === 'Revisi'}
								Skor {liveTicket.skorSimilarity ?? '-'}% · siap diunduh
							{:else}
								Tersedia setelah admin mengunggah laporan PDF
							{/if}
						</span>
					</div>
				</li>
			</ol>
		</div>
	{/if}

	{#snippet footer()}
		{#if hasLppmWa && onAskLppm}
			<button type="button" class="btn btn-wa" onclick={handleAskLppm}>
				<MessageCircle size={15} />
				Tanya LPPM
			</button>
		{/if}
		<button
			type="button"
			class="btn btn-secondary"
			disabled={portal.isRefreshing}
			onclick={() => void portal.refresh()}
		>
			<RefreshCw size={15} class={portal.isRefreshing ? 'spin' : ''} />
			{portal.isRefreshing ? 'Mengecek…' : 'Refresh'}
		</button>
		<button type="button" class="btn btn-primary" onclick={() => (open = false)}>
			Tutup
		</button>
	{/snippet}
</ResponsiveSheet>

<style>
	.status-body {
		display: flex;
		flex-direction: column;
		gap: 18px;
	}

	.status-body :global(.refresh-error) {
		margin-bottom: 0;
	}

	.status-banner {
		display: flex;
		flex-direction: column;
		gap: 8px;
		padding: 14px;
		border-radius: var(--radius-md);
		background-color: var(--bg-subtle);
		border: 1px solid var(--line);
	}

	.status-banner.is-processing {
		background-color: color-mix(in srgb, var(--st-processing-bg) 55%, var(--bg-surface));
		border-color: color-mix(in srgb, var(--st-processing) 30%, var(--line));
	}

	.banner-top {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
		flex-wrap: wrap;
	}

	.refresh-stamp {
		font-size: 0.78rem;
		color: var(--text-3);
	}

	.doc-title {
		font-size: 1rem;
		font-weight: 700;
		color: var(--text-1);
		line-height: 1.35;
	}

	.banner-note {
		font-size: 0.867rem;
		color: var(--text-2);
		line-height: 1.5;
	}

	.timeline {
		list-style: none;
		padding: 0;
		margin: 0;
		display: flex;
		flex-direction: column;
		gap: 14px;
	}

	.step {
		position: relative;
		display: flex;
		align-items: flex-start;
		gap: 12px;
	}

	.step:not(:last-child)::before {
		content: '';
		position: absolute;
		left: 13px;
		top: 28px;
		bottom: -14px;
		width: 2px;
		background-color: var(--line);
	}

	.step.is-done:not(:last-child)::before {
		background-color: color-mix(in srgb, var(--st-pass) 45%, var(--line));
	}

	.step-marker {
		position: relative;
		width: 28px;
		height: 28px;
		flex-shrink: 0;
		border-radius: 50%;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		background-color: var(--bg-subtle);
		border: 1.5px solid var(--line-strong);
		color: var(--text-3);
	}

	.step.is-done .step-marker {
		background-color: var(--st-pass-bg);
		border-color: transparent;
		color: var(--st-pass);
	}

	.step.is-active .step-marker {
		background-color: var(--bg-surface);
		border-color: var(--text-2);
		color: var(--text-1);
	}

	.step.is-active.is-processing .step-marker {
		background-color: var(--st-processing-bg);
		border-color: color-mix(in srgb, var(--st-processing) 45%, transparent);
		color: var(--st-processing);
	}

	.pulse-core {
		width: 8px;
		height: 8px;
		border-radius: 50%;
		background-color: var(--st-processing);
	}

	.pulse-ring {
		position: absolute;
		inset: -2px;
		border-radius: 50%;
		border: 2px solid var(--st-processing);
		opacity: 0;
		animation: status-ring 1.8s var(--ease-out) infinite;
	}

	@keyframes status-ring {
		0% {
			transform: scale(0.75);
			opacity: 0.55;
		}
		100% {
			transform: scale(1.35);
			opacity: 0;
		}
	}

	.step-copy {
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 0;
		padding-top: 2px;
	}

	.step-copy strong {
		font-size: 0.933rem;
		font-weight: 600;
		color: var(--text-1);
	}

	.step:not(.is-done):not(.is-active) .step-copy strong {
		color: var(--text-2);
		font-weight: 500;
	}

	.step-copy span {
		font-size: 0.8rem;
		color: var(--text-3);
		line-height: 1.4;
	}

	@media (prefers-reduced-motion: reduce) {
		.pulse-ring {
			animation: none;
			display: none;
		}
	}
</style>
