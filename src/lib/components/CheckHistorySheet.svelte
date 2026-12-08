<script lang="ts">
	import { Download, LoaderCircle } from '@lucide/svelte';
	import { portal } from '#lib/stores/portal.svelte';
	import type { Ticket } from '#lib/types';
	import { downloadButtonLabel, formatDateTime } from '#lib/utils/format';
	import ResponsiveSheet from '#lib/components/ResponsiveSheet.svelte';

	let {
		open = $bindable(false),
		ticket
	}: {
		open: boolean;
		ticket: Ticket | null;
	} = $props();

	let ordered = $derived(
		ticket ? [...(ticket.riwayatCek || [])].sort((a, b) => b.putaran - a.putaran) : []
	);
	let latestRound = $derived(ordered[0]?.putaran ?? 0);
</script>

<ResponsiveSheet
	bind:open
	title="Hasil & riwayat cek"
	subtitle={ticket ? `${ticket.idTiket} · ${ticket.judulSingkat}` : ''}
	maxWidth="540px"
>
	{#if ticket}
		<div class="hist-list">
			{#each ordered as item (item.putaran)}
				{@const dlKey = `blob:${ticket.idTiket}:hasil:r${item.putaran}`}
				{@const isLatest = item.putaran === latestRound}
				<article class="hist-card" class:latest={isLatest}>
					<div class="hist-top">
						<div class="hist-meta">
							<div class="hist-round-row">
								<span class="hist-round tnum">Cek #{item.putaran}</span>
								{#if isLatest && ordered.length > 1}
									<span class="hist-latest-tag">Terbaru</span>
								{/if}
							</div>
							<span class="hist-date tnum">{formatDateTime(item.waktuCek)}</span>
						</div>

						<div class="hist-score-col">
							<span
								class="hist-score tnum"
								class:pass={item.status === 'Lulus'}
								class:revisi={item.status === 'Revisi'}
							>
								{item.skorSimilarity}%
							</span>
							<span
								class="hist-status"
								class:pass={item.status === 'Lulus'}
								class:revisi={item.status === 'Revisi'}
							>
								{item.status}
							</span>
						</div>
					</div>

					{#if item.catatanStaff}
						<p class="hist-note">{item.catatanStaff}</p>
					{/if}

					{#if item.fileHasilId}
						{@const busy = portal.busyActionKey === dlKey}
						{@const loaded = busy && portal.downloadProgress?.key === dlKey
							? portal.downloadProgress.loaded
							: null}
						<div class="hist-actions">
							<button
								type="button"
								class="btn btn-sm {isLatest ? 'btn-primary' : 'btn-secondary'}"
								disabled={busy}
								aria-busy={busy}
								onclick={() => void portal.downloadFile(ticket.idTiket, 'hasil', item.putaran)}
							>
								{#if busy}
									<LoaderCircle size={15} class="spin" />
								{:else}
									<Download size={15} />
								{/if}
								{busy ? downloadButtonLabel(loaded) : `Unduh PDF #${item.putaran}`}
							</button>
						</div>
					{/if}
				</article>
			{/each}
		</div>
	{/if}

	{#snippet footer()}
		<button type="button" class="btn btn-secondary" onclick={() => (open = false)}>
			Tutup
		</button>
	{/snippet}
</ResponsiveSheet>

<style>
	.hist-list {
		display: flex;
		flex-direction: column;
		gap: 10px;
	}

	.hist-card {
		display: flex;
		flex-direction: column;
		gap: 10px;
		padding: 14px;
		border-radius: var(--radius-md);
		background-color: var(--bg-subtle);
		border: 1px solid var(--line);
	}

	.hist-card.latest {
		background-color: var(--bg-surface);
		border-color: var(--line-strong);
		box-shadow: var(--shadow-xs);
	}

	.hist-top {
		display: flex;
		align-items: flex-start;
		justify-content: space-between;
		gap: 12px;
	}

	.hist-meta {
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 0;
	}

	.hist-round-row {
		display: flex;
		align-items: center;
		gap: 6px;
	}

	.hist-round {
		font-size: 0.933rem;
		font-weight: 700;
		color: var(--text-1);
	}

	.hist-latest-tag {
		padding: 1px 7px;
		border-radius: var(--radius-full);
		background-color: var(--primary-soft);
		color: var(--primary-text);
		font-size: 0.667rem;
		font-weight: 700;
		letter-spacing: 0.03em;
		text-transform: uppercase;
	}

	.hist-date {
		font-size: 0.8rem;
		color: var(--text-3);
	}

	.hist-score-col {
		display: flex;
		flex-direction: column;
		align-items: flex-end;
		line-height: 1.1;
		flex-shrink: 0;
	}

	.hist-score {
		font-size: 1.333rem;
		font-weight: 700;
		letter-spacing: -0.02em;
	}

	.hist-status {
		font-size: 0.733rem;
		font-weight: 700;
		text-transform: uppercase;
		letter-spacing: 0.04em;
	}

	.hist-score.pass,
	.hist-status.pass {
		color: var(--st-pass);
	}

	.hist-score.revisi,
	.hist-status.revisi {
		color: var(--st-revisi);
	}

	.hist-note {
		font-size: 0.867rem;
		color: var(--text-2);
		line-height: 1.45;
	}

	.hist-actions {
		display: flex;
		justify-content: flex-end;
	}

	@media (max-width: 559px) {
		.hist-actions .btn {
			width: 100%;
		}
	}
</style>
