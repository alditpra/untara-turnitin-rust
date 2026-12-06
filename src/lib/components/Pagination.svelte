<script lang="ts">
	import { ChevronLeft, ChevronRight } from '@lucide/svelte';

	let {
		page,
		pageSize,
		totalItems,
		totalPages,
		disabled = false,
		onPageChange
	}: {
		page: number;
		pageSize: number;
		totalItems: number;
		totalPages: number;
		disabled?: boolean;
		onPageChange: (nextPage: number) => void;
	} = $props();

	let startItem = $derived(totalItems === 0 ? 0 : (page - 1) * pageSize + 1);
	let endItem = $derived(Math.min(totalItems, page * pageSize));
</script>

{#if totalPages > 1}
	<nav class="pager" aria-label="Navigasi halaman">
		<span class="pager-info tnum">
			Menampilkan <b>{startItem}–{endItem}</b> dari <b>{totalItems}</b>
		</span>
		<div class="pager-controls">
			<button
				type="button"
				class="btn btn-secondary btn-sm"
				disabled={disabled || page <= 1}
				onclick={() => onPageChange(page - 1)}
				aria-label="Halaman sebelumnya"
			>
				<ChevronLeft size={15} />
				<span class="pager-btn-label">Sebelumnya</span>
			</button>
			<span class="pager-page tnum" aria-live="polite">
				{page} / {totalPages}
			</span>
			<button
				type="button"
				class="btn btn-secondary btn-sm"
				disabled={disabled || page >= totalPages}
				onclick={() => onPageChange(page + 1)}
				aria-label="Halaman berikutnya"
			>
				<span class="pager-btn-label">Berikutnya</span>
				<ChevronRight size={15} />
			</button>
		</div>
	</nav>
{/if}

<style>
	.pager {
		display: flex;
		align-items: center;
		justify-content: space-between;
		flex-wrap: wrap;
		gap: 10px 16px;
		margin-top: 14px;
		padding: 4px 2px;
	}

	.pager-info {
		font-size: 0.867rem;
		color: var(--text-3);
	}

	.pager-info b {
		color: var(--text-1);
		font-weight: 600;
	}

	.pager-controls {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		margin-left: auto;
	}

	.pager-page {
		min-width: 54px;
		text-align: center;
		font-size: 0.867rem;
		font-weight: 600;
		color: var(--text-2);
	}

	@media (max-width: 480px) {
		.pager-btn-label {
			display: none;
		}
	}
</style>
