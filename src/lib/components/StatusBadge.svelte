<script lang="ts">
	import type { TicketStatus } from '#lib/types';
	import { getStatusMeta } from '#lib/utils/format';

	let {
		status,
		updatedBadge = false,
		checkBadge = '',
		size = 'sm'
	}: {
		status: TicketStatus;
		updatedBadge?: boolean;
		checkBadge?: string;
		size?: 'sm' | 'md';
	} = $props();

	let meta = $derived(getStatusMeta(status));
</script>

<span class="badge-group">
	<span class="badge {meta.badgeClass}" class:badge-md={size === 'md'}>
		<span class="dot" aria-hidden="true"></span>
		<span>{meta.label}</span>
	</span>
	{#if checkBadge}
		<span class="badge badge-revisi">{checkBadge}</span>
	{/if}
	{#if updatedBadge}
		<span class="badge badge-updated">Diperbarui</span>
	{/if}
</span>

<style>
	.badge-group {
		display: inline-flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 6px;
	}
</style>
