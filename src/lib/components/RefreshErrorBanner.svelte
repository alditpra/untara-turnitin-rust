<script lang="ts">
	import { AlertTriangle, RefreshCw } from '@lucide/svelte';
	import { portal } from '#lib/stores/portal.svelte';
</script>

{#if portal.refreshError}
	<div class="callout callout-fix refresh-error" role="alert">
		<AlertTriangle size={18} />
		<div class="refresh-error-copy">
			<p>
				<strong>Gagal memuat ulang data dari server LPPM.</strong>
				{portal.refreshError.message}
			</p>
			{#if portal.refreshError.code}
				<code class="refresh-error-code mono">{portal.refreshError.code}</code>
			{/if}
		</div>
		<button
			type="button"
			class="btn btn-secondary btn-sm refresh-error-retry"
			disabled={portal.isRefreshing}
			onclick={() => void portal.refresh()}
		>
			<RefreshCw size={14} class={portal.isRefreshing ? 'spin' : ''} />
			Coba lagi
		</button>
	</div>
{/if}

<style>
	.refresh-error {
		margin-bottom: 16px;
		align-items: center;
		flex-wrap: wrap;
	}

	.refresh-error-copy {
		flex: 1 1 200px;
		min-width: 0;
	}

	.refresh-error-code {
		display: inline-block;
		margin-top: 4px;
		padding: 1px 6px;
		border-radius: 5px;
		background-color: var(--bg-surface);
		border: 1px solid var(--line);
		font-size: 0.733rem;
		color: var(--text-3);
	}

	.refresh-error-retry {
		flex-shrink: 0;
	}
</style>
