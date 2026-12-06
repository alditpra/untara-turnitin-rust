<script lang="ts">
	import { CheckCircle2, AlertTriangle, XCircle, Info, X } from '@lucide/svelte';
	import { toast, type ToastItem } from '#lib/stores/toast.svelte';

	let dragState = $state<{
		id: string | null;
		startY: number;
		startTime: number;
		offsetY: number;
	}>({
		id: null,
		startY: 0,
		startTime: 0,
		offsetY: 0
	});

	function onPointerDown(e: PointerEvent, item: ToastItem) {
		if ((e.target as HTMLElement).closest('button')) return;
		const el = e.currentTarget as HTMLElement;
		el.setPointerCapture(e.pointerId);
		dragState = {
			id: item.id,
			startY: e.clientY,
			startTime: Date.now(),
			offsetY: 0
		};
	}

	function onPointerMove(e: PointerEvent, item: ToastItem) {
		if (dragState.id !== item.id) return;
		dragState.offsetY = e.clientY - dragState.startY;
	}

	function onPointerUp(e: PointerEvent, item: ToastItem) {
		if (dragState.id !== item.id) return;
		const elapsed = Math.max(1, Date.now() - dragState.startTime);
		const velocity = Math.abs(dragState.offsetY) / elapsed;
		if (Math.abs(dragState.offsetY) > 48 || velocity > 0.11) {
			toast.dismiss(item.id);
		}
		dragState = { id: null, startY: 0, startTime: 0, offsetY: 0 };
	}
</script>

<div
	class="toast-viewport"
	role="region"
	aria-live="polite"
	aria-label="Notifikasi"
	onmouseenter={() => toast.pauseAll()}
	onmouseleave={() => toast.resumeAll()}
>
	{#each toast.items as item (item.id)}
		{@const isDragging = dragState.id === item.id}
		<div
			class="toast-card"
			style={isDragging ? `transform: translateY(${dragState.offsetY}px); transition: none;` : ''}
			role="status"
			onpointerdown={(e) => onPointerDown(e, item)}
			onpointermove={(e) => onPointerMove(e, item)}
			onpointerup={(e) => onPointerUp(e, item)}
			onpointercancel={() => {
				dragState = { id: null, startY: 0, startTime: 0, offsetY: 0 };
			}}
		>
			<span class="toast-icon variant-{item.variant}" aria-hidden="true">
				{#if item.variant === 'success'}
					<CheckCircle2 size={18} />
				{:else if item.variant === 'error'}
					<XCircle size={18} />
				{:else if item.variant === 'warning'}
					<AlertTriangle size={18} />
				{:else}
					<Info size={18} />
				{/if}
			</span>
			<div class="toast-body">
				<p class="toast-title">{item.title}</p>
				{#if item.description}
					<p class="toast-desc">{item.description}</p>
				{/if}
				{#if item.detailCode}
					<p class="toast-code mono">{item.detailCode}</p>
				{/if}
			</div>
			<button
				type="button"
				class="toast-close pressable"
				aria-label="Tutup notifikasi"
				onclick={() => toast.dismiss(item.id)}
			>
				<X size={15} />
			</button>
		</div>
	{/each}
</div>

<style>
	.toast-viewport {
		position: fixed;
		z-index: 120;
		top: calc(10px + env(safe-area-inset-top, 0px));
		left: 12px;
		right: 12px;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 8px;
		pointer-events: none;
	}

	@media (min-width: 900px) {
		.toast-viewport {
			top: auto;
			left: auto;
			bottom: 20px;
			right: 20px;
			width: 360px;
			align-items: stretch;
		}
	}

	/* Sonner-style: slightly slower, `ease`, so the whole experience feels cohesive */
	.toast-card {
		pointer-events: auto;
		display: flex;
		align-items: flex-start;
		gap: 10px;
		width: 100%;
		max-width: 420px;
		padding: 12px 12px 12px 14px;
		background-color: var(--bg-surface);
		border: 1px solid var(--line);
		border-radius: 14px;
		box-shadow: var(--shadow-lg);
		touch-action: none;
		opacity: 1;
		transform: translateY(0);
		transition:
			transform 400ms ease,
			opacity 400ms ease;

		@starting-style {
			opacity: 0;
			transform: translateY(-16px) scale(0.98);
		}
	}

	@media (min-width: 900px) {
		.toast-card {
			@starting-style {
				opacity: 0;
				transform: translateY(16px) scale(0.98);
			}
		}
	}

	.toast-icon {
		flex-shrink: 0;
		margin-top: 1px;
		display: inline-flex;
	}

	.variant-success {
		color: var(--st-pass);
	}

	.variant-error {
		color: var(--st-rejected);
	}

	.variant-warning {
		color: var(--st-fix);
	}

	.variant-info {
		color: var(--st-processing);
	}

	.toast-body {
		flex: 1;
		min-width: 0;
	}

	.toast-title {
		font-size: 0.933rem;
		font-weight: 600;
		color: var(--text-1);
		line-height: 1.35;
	}

	.toast-desc {
		margin-top: 2px;
		font-size: 0.867rem;
		color: var(--text-2);
		line-height: 1.4;
		overflow-wrap: anywhere;
	}

	.toast-code {
		display: inline-block;
		margin-top: 6px;
		padding: 2px 7px;
		border-radius: 6px;
		background-color: var(--bg-subtle);
		border: 1px solid var(--line);
		font-size: 0.733rem;
		color: var(--text-3);
		word-break: break-all;
	}

	.toast-close {
		position: relative;
		flex-shrink: 0;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 30px;
		height: 30px;
		border: none;
		background: transparent;
		color: var(--text-3);
		border-radius: 8px;
		padding: 0;
		transition:
			background-color 140ms ease,
			color 140ms ease,
			transform var(--dur-press) var(--ease-out);
	}

	.toast-close::after {
		content: '';
		position: absolute;
		inset: -7px;
	}

	@media (hover: hover) and (pointer: fine) {
		.toast-close:hover {
			background-color: var(--bg-subtle);
			color: var(--text-1);
		}
	}
</style>
