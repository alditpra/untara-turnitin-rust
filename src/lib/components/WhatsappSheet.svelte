<script lang="ts">
	import { Copy, ExternalLink, RotateCcw } from '@lucide/svelte';
	import { toast } from '#lib/stores/toast.svelte';
	import type { TicketStatus } from '#lib/types';
	import { getWhatsappUrl } from '#lib/utils/format';
	import ResponsiveSheet from '#lib/components/ResponsiveSheet.svelte';
	import StatusBadge from '#lib/components/StatusBadge.svelte';

	let {
		open = $bindable(false),
		title = 'Pesan WhatsApp',
		subtitle = '',
		badgeLabel = 'Template sesuai status',
		status,
		recipientPhone = '',
		message = $bindable(''),
		onReset
	}: {
		open: boolean;
		title?: string;
		subtitle?: string;
		badgeLabel?: string;
		status?: TicketStatus;
		recipientPhone: string;
		message: string;
		onReset?: () => void;
	} = $props();

	let waDirectUrl = $derived(getWhatsappUrl(recipientPhone, message));

	async function copyMessage() {
		if (!message.trim()) return;
		try {
			await navigator.clipboard.writeText(message);
			toast.success('Pesan disalin', 'Teks pesan WhatsApp siap ditempel.');
		} catch {
			toast.error('Gagal menyalin', 'Salin teks secara manual dari kolom pesan.');
		}
	}
</script>

<ResponsiveSheet bind:open {title} {subtitle} maxWidth="560px">
	<div class="wa-form">
		<div class="wa-head">
			<div class="wa-meta">
				<span class="r-meta">{badgeLabel}</span>
				{#if status}
					<StatusBadge {status} />
				{/if}
			</div>
			{#if onReset}
				<button type="button" class="btn btn-ghost btn-sm" onclick={onReset}>
					<RotateCcw size={14} />
					Reset
				</button>
			{/if}
		</div>

		<div class="field">
			<label class="field-label" for="wa-message-box">Isi pesan</label>
			<textarea id="wa-message-box" class="input wa-textarea" rows={8} bind:value={message}></textarea>
		</div>
	</div>

	{#snippet footer()}
		<button type="button" class="btn btn-secondary" onclick={copyMessage}>
			<Copy size={15} />
			Salin
		</button>
		{#if waDirectUrl}
			<a
				class="btn btn-wa-solid"
				href={waDirectUrl}
				target="_blank"
				rel="noopener noreferrer"
				onclick={() => (open = false)}
			>
				<ExternalLink size={15} />
				Buka WhatsApp
			</a>
		{/if}
	{/snippet}
</ResponsiveSheet>

<style>
	.wa-form {
		display: flex;
		flex-direction: column;
		gap: 16px;
	}

	.wa-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
		padding: 10px 10px 10px 14px;
		background-color: var(--bg-subtle);
		border-radius: var(--radius-md);
	}

	.wa-meta {
		display: flex;
		flex-direction: column;
		gap: 5px;
	}

	.wa-textarea {
		min-height: 190px;
		line-height: 1.55;
		font-size: 16px;
	}

	@media (min-width: 900px) and (pointer: fine) {
		.wa-textarea {
			font-size: 0.933rem;
		}
	}
</style>
