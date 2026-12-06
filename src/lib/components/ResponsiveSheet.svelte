<script module lang="ts">
	let activeSheetLocks = 0;
	let savedBodyOverflow = '';
	let savedBodyPaddingRight = '';
	// Keep the original page trigger across direct sheet-to-sheet transitions (e.g. sheet -> WA preview).
	let rootRestoreFocusEl: HTMLElement | null = null;
</script>

<script lang="ts">
	import type { Snippet } from 'svelte';
	import { X } from '@lucide/svelte';

	let {
		open = $bindable(false),
		title,
		subtitle = '',
		maxWidth = '540px',
		disableClose = false,
		onClose,
		children,
		footer
	}: {
		open: boolean;
		title: string;
		subtitle?: string;
		maxWidth?: string;
		disableClose?: boolean;
		onClose?: () => void;
		children: Snippet;
		footer?: Snippet;
	} = $props();

	const titleId = $props.id();

	let visible = $state(false);
	let entered = $state(false);
	let dragOffsetY = $state(0);
	let isDragging = $state(false);
	let dragStartY = 0;
	let dragStartTime = 0;
	let panel: HTMLDivElement | undefined = $state();

	// Exit duration is 240ms on mobile, 160px on desktop; 260ms covers both.
	const EXIT_MS = 260;

	$effect(() => {
		if (open) {
			if (!visible && typeof document !== 'undefined' && activeSheetLocks === 0) {
				rootRestoreFocusEl = document.activeElement as HTMLElement | null;
			}
			visible = true;
			dragOffsetY = 0;
			const frame = requestAnimationFrame(() => {
				requestAnimationFrame(() => {
					entered = true;
				});
			});
			return () => cancelAnimationFrame(frame);
		} else if (visible) {
			entered = false;
			const timer = setTimeout(() => {
				visible = false;
				dragOffsetY = 0;
			}, EXIT_MS);
			return () => clearTimeout(timer);
		}
	});

	// Lock scroll (compensating scrollbar width so layout does not shift) + restore focus
	$effect(() => {
		if (!visible || typeof document === 'undefined') return;
		if (activeSheetLocks === 0) {
			savedBodyOverflow = document.body.style.overflow;
			savedBodyPaddingRight = document.body.style.paddingRight;
			const scrollbar = window.innerWidth - document.documentElement.clientWidth;
			document.body.style.overflow = 'hidden';
			if (scrollbar > 0) document.body.style.paddingRight = `${scrollbar}px`;
		}
		activeSheetLocks++;
		return () => {
			activeSheetLocks = Math.max(0, activeSheetLocks - 1);
			if (activeSheetLocks === 0) {
				document.body.style.overflow = savedBodyOverflow;
				document.body.style.paddingRight = savedBodyPaddingRight;
				if (rootRestoreFocusEl?.isConnected) {
					rootRestoreFocusEl.focus({ preventScroll: true });
				}
				rootRestoreFocusEl = null;
			}
		};
	});

	$effect(() => {
		if (entered && panel) panel.focus({ preventScroll: true });
	});

	function closeSheet() {
		if (disableClose) return;
		open = false;
		onClose?.();
	}

	const FOCUSABLE =
		'a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

	function trapTab(e: KeyboardEvent) {
		if (e.key !== 'Tab' || !panel) return;
		const els = Array.from(panel.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
			(el) => el.getClientRects().length > 0
		);
		if (els.length === 0) {
			e.preventDefault();
			return;
		}
		const first = els[0];
		const last = els[els.length - 1];
		const active = document.activeElement;
		if (!panel.contains(active)) {
			e.preventDefault();
			first.focus();
		} else if (e.shiftKey && (active === first || active === panel)) {
			e.preventDefault();
			last.focus();
		} else if (!e.shiftKey && active === last) {
			e.preventDefault();
			first.focus();
		}
	}

	function handleKeydown(e: KeyboardEvent) {
		if (e.key === 'Escape' && visible && !disableClose) {
			closeSheet();
		}
	}

	function onHandlePointerDown(e: PointerEvent) {
		if (disableClose || isDragging) return;
		const target = e.currentTarget as HTMLElement;
		target.setPointerCapture(e.pointerId);
		isDragging = true;
		dragStartY = e.clientY;
		dragStartTime = Date.now();
		dragOffsetY = 0;
	}

	function onHandlePointerMove(e: PointerEvent) {
		if (!isDragging) return;
		const rawDelta = e.clientY - dragStartY;
		// Damping when dragging upward instead of a hard stop
		dragOffsetY = rawDelta < 0 ? rawDelta * 0.18 : rawDelta;
	}

	function onHandlePointerUp() {
		if (!isDragging) return;
		const elapsed = Math.max(1, Date.now() - dragStartTime);
		const velocity = dragOffsetY / elapsed;
		isDragging = false;
		if (dragOffsetY >= 100 || velocity > 0.11) {
			closeSheet();
		} else {
			dragOffsetY = 0;
		}
	}

	function cancelDrag() {
		isDragging = false;
		dragOffsetY = 0;
	}
</script>

<svelte:window onkeydown={handleKeydown} />

{#if visible}
	<div class="sheet-root" class:entered>
		<div class="sheet-backdrop" aria-hidden="true" onclick={closeSheet}></div>

		<div
			class="sheet-panel"
			role="dialog"
			aria-modal="true"
			aria-labelledby={titleId}
			tabindex="-1"
			bind:this={panel}
			onkeydown={trapTab}
			style="--sheet-max-w: {maxWidth}; {isDragging || dragOffsetY !== 0
				? `transform: translateY(${dragOffsetY}px); transition: none;`
				: ''}"
		>
			<div
				class="drag-zone"
				role="presentation"
				onpointerdown={onHandlePointerDown}
				onpointermove={onHandlePointerMove}
				onpointerup={onHandlePointerUp}
				onpointercancel={cancelDrag}
			>
				<span class="handle-bar" aria-hidden="true"></span>
			</div>

			<header class="sheet-header">
				<div class="sheet-heading">
					<h2 id={titleId} class="sheet-title">{title}</h2>
					{#if subtitle}
						<p class="sheet-subtitle">{subtitle}</p>
					{/if}
				</div>
				<button
					type="button"
					class="sheet-close pressable"
					aria-label="Tutup"
					disabled={disableClose}
					onclick={closeSheet}
				>
					<X size={18} />
				</button>
			</header>

			<div class="sheet-body">
				{@render children()}
			</div>

			{#if footer}
				<footer class="sheet-footer">
					{@render footer()}
				</footer>
			{/if}
		</div>
	</div>
{/if}

<style>
	.sheet-root {
		position: fixed;
		inset: 0;
		z-index: 90;
		display: flex;
		align-items: flex-end;
		justify-content: center;
	}

	.sheet-backdrop {
		position: fixed;
		inset: 0;
		background-color: var(--backdrop);
		opacity: 0;
		transition: opacity var(--dur-sheet-exit) var(--ease-out);
	}

	.sheet-root.entered .sheet-backdrop {
		opacity: 1;
		transition: opacity var(--dur-sheet-enter) var(--ease-out);
	}

	.sheet-panel {
		position: relative;
		z-index: 1;
		width: 100%;
		max-height: 92dvh;
		display: flex;
		flex-direction: column;
		background-color: var(--bg-surface);
		border-radius: 20px 20px 0 0;
		box-shadow: var(--shadow-lg);
		transform: translateY(100%);
		transition: transform var(--dur-sheet-exit) var(--ease-out);
		will-change: transform;
	}

	.sheet-root.entered .sheet-panel {
		transform: translateY(0);
		transition: transform var(--dur-sheet-enter) var(--ease-drawer);
	}

	.drag-zone {
		display: flex;
		justify-content: center;
		padding: 12px 0 8px;
		touch-action: none;
		cursor: grab;
	}

	.handle-bar {
		width: 36px;
		height: 4px;
		border-radius: 999px;
		background-color: var(--bg-muted);
	}

	.sheet-header {
		display: flex;
		align-items: flex-start;
		justify-content: space-between;
		gap: 12px;
		padding: 10px 20px 12px;
	}

	.sheet-heading {
		min-width: 0;
	}

	.sheet-title {
		font-size: 1.2rem;
		font-weight: 700;
		letter-spacing: -0.015em;
		line-height: 1.3;
		color: var(--text-1);
	}

	.sheet-subtitle {
		margin-top: 3px;
		font-size: 0.867rem;
		color: var(--text-3);
		line-height: 1.4;
		overflow-wrap: anywhere;
	}

	.sheet-close {
		flex-shrink: 0;
		width: 32px;
		height: 32px;
		margin-top: 2px;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		border: none;
		border-radius: 50%;
		background-color: var(--bg-subtle);
		color: var(--text-2);
	}

	@media (pointer: coarse) {
		.sheet-close {
			width: 38px;
			height: 38px;
			margin-top: 0;
		}
	}

	@media (hover: hover) and (pointer: fine) {
		.sheet-close:hover:not(:disabled) {
			background-color: var(--bg-muted);
			color: var(--text-1);
		}
	}

	.sheet-body {
		flex: 1;
		overflow-y: auto;
		overscroll-behavior: contain;
		padding: 8px 20px 20px;
	}

	.sheet-body:last-child {
		padding-bottom: calc(20px + env(safe-area-inset-bottom, 0px));
	}

	.sheet-footer {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		padding: 12px 16px calc(12px + env(safe-area-inset-bottom, 0px));
		background-color: var(--bg-surface);
		border-top: 1px solid var(--line);
	}

	.sheet-footer :global(.btn) {
		flex: 1 1 120px;
		min-width: 0;
	}

	@media (min-width: 900px) {
		.sheet-root {
			align-items: center;
			padding: 24px;
		}

		.sheet-backdrop {
			backdrop-filter: blur(2px);
			-webkit-backdrop-filter: blur(2px);
		}

		.drag-zone {
			display: none;
		}

		.sheet-panel {
			max-width: var(--sheet-max-w);
			max-height: 86dvh;
			border-radius: var(--radius-lg);
			border: 1px solid var(--line);
			transform: scale(0.96);
			opacity: 0;
			/* Modals are not anchored to a trigger: keep the origin centered */
			transform-origin: center;
			transition:
				transform var(--dur-sheet-exit) var(--ease-out),
				opacity var(--dur-sheet-exit) var(--ease-out);
		}

		.sheet-root.entered .sheet-panel {
			transform: none;
			opacity: 1;
			transition:
				transform var(--dur-sheet-enter) var(--ease-out),
				opacity var(--dur-sheet-enter) var(--ease-out);
		}

		.sheet-header {
			padding: 20px 24px 8px;
		}

		.sheet-body {
			padding: 12px 24px 20px;
		}

		.sheet-footer {
			justify-content: flex-end;
			padding: 14px 24px;
		}

		.sheet-footer :global(.btn) {
			flex: 0 0 auto;
		}
	}
</style>
