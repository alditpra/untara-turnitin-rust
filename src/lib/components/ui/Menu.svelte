<script lang="ts" module>
	import type { LucideIcon } from '@lucide/svelte';

	export interface MenuItem {
		label: string;
		description?: string;
		icon?: LucideIcon;
		danger?: boolean;
		disabled?: boolean;
		checked?: boolean;
		separated?: boolean;
		header?: boolean;
		onSelect?: () => void;
	}

	/** Move a node to <body> so the menu escapes row stacking contexts and overflow clipping. */
	function portal(node: HTMLElement) {
		document.body.appendChild(node);
		return {
			destroy() {
				node.remove();
			}
		};
	}
</script>

<script lang="ts">
	import { Check, EllipsisVertical } from '@lucide/svelte';
	import type { Snippet } from 'svelte';

	let {
		items,
		label = 'Opsi lain',
		trigger,
		btnClass = 'btn btn-secondary btn-icon btn-sm',
		disabled = false
	}: {
		items: MenuItem[];
		label?: string;
		trigger?: Snippet;
		btnClass?: string;
		disabled?: boolean;
	} = $props();

	let open = $state(false);
	let flip = $state(false);
	// Only keyboard opens move focus into the menu; pointer opens keep focus on the trigger
	let focusFirstOnOpen = $state(false);
	let root: HTMLDivElement | undefined = $state();
	let btn: HTMLButtonElement | undefined = $state();
	let list: HTMLUListElement | undefined = $state();
	let pos = $state({ top: 0, right: 0 });

	function focusables(): HTMLElement[] {
		if (!list) return [];
		return Array.from(list.querySelectorAll<HTMLElement>('[role="menuitem"]:not([aria-disabled="true"])'));
	}

	function place() {
		if (!btn) return;
		const rect = btn.getBoundingClientRect();
		const gap = 6;
		const h = list?.offsetHeight ?? 0;
		const below = window.innerHeight - rect.bottom - gap;
		const above = rect.top - gap;
		flip = h > 0 && below < h && above > below;
		pos = {
			top: Math.round(flip ? Math.max(gap, rect.top - gap - h) : rect.bottom + gap),
			right: Math.round(Math.max(8, window.innerWidth - rect.right))
		};
	}

	function show(focusFirst: boolean) {
		focusFirstOnOpen = focusFirst;
		open = true;
	}

	function toggle(e: MouseEvent) {
		if (disabled) return;
		if (open) {
			close();
			return;
		}
		// Keyboard-activated clicks have no pointer coordinates (detail === 0)
		show(e.detail === 0);
	}

	function onTriggerKeydown(e: KeyboardEvent) {
		if (open || disabled) return;
		if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
			e.preventDefault();
			show(true);
		}
	}

	function close(restoreFocus = false) {
		open = false;
		if (restoreFocus) btn?.focus({ preventScroll: true });
	}

	function select(item: MenuItem) {
		if (item.disabled) return;
		close(true);
		item.onSelect?.();
	}

	function onMenuKeydown(e: KeyboardEvent) {
		if (!open) return;
		const els = focusables();
		if (els.length === 0) return;
		const idx = els.indexOf(document.activeElement as HTMLElement);
		switch (e.key) {
			case 'Escape':
				e.preventDefault();
				e.stopPropagation();
				close(true);
				break;
			case 'ArrowDown':
				e.preventDefault();
				els[(idx + 1) % els.length]?.focus();
				break;
			case 'ArrowUp':
				e.preventDefault();
				els[(idx - 1 + els.length) % els.length]?.focus();
				break;
			case 'Home':
				e.preventDefault();
				els[0]?.focus();
				break;
			case 'End':
				e.preventDefault();
				els[els.length - 1]?.focus();
				break;
			case 'Tab':
				close();
				break;
		}
	}

	// Position after mount, then keep focus/dismiss wiring in sync
	$effect(() => {
		if (!open || !list) return;
		place();
		// Second pass once the box has its final height (font metrics, scrolling)
		const raf = requestAnimationFrame(() => place());
		if (focusFirstOnOpen) {
			queueMicrotask(() => focusables()[0]?.focus({ preventScroll: true }));
		}

		const onPointerDown = (e: PointerEvent) => {
			const target = e.target as Node;
			if (root?.contains(target) || list?.contains(target)) return;
			close();
		};
		const onDismiss = (e?: Event) => {
			if (e?.type === 'scroll' && list && e.target instanceof Node && list.contains(e.target)) {
				return;
			}
			close();
		};

		document.addEventListener('pointerdown', onPointerDown, true);
		window.addEventListener('scroll', onDismiss, true);
		window.addEventListener('resize', onDismiss);
		return () => {
			cancelAnimationFrame(raf);
			document.removeEventListener('pointerdown', onPointerDown, true);
			window.removeEventListener('scroll', onDismiss, true);
			window.removeEventListener('resize', onDismiss);
		};
	});
</script>

<div class="menu-wrap" bind:this={root}>
	<button
		type="button"
		class={btnClass}
		aria-haspopup="menu"
		aria-expanded={open}
		aria-label={label}
		title={label}
		bind:this={btn}
		onclick={toggle}
		onkeydown={onTriggerKeydown}
		{disabled}
	>
		{#if trigger}
			{@render trigger()}
		{:else}
			<EllipsisVertical size={18} />
		{/if}
	</button>
</div>

<ul
	class="menu"
	class:open
	class:flip
	role="menu"
	aria-label={label}
	bind:this={list}
	use:portal
	onkeydown={onMenuKeydown}
	style="top: {pos.top}px; right: {pos.right}px;"
>
	{#each items as item, i (i)}
		{#if item.header}
			<li role="presentation" class="menu-header">
				<strong>{item.label}</strong>
				{#if item.description}<span>{item.description}</span>{/if}
			</li>
			<li role="presentation" class="menu-sep"></li>
		{:else}
			<li role="none">
				<button
					type="button"
					class="menu-item"
					class:danger={item.danger}
					class:separated={item.separated}
					role="menuitem"
					aria-disabled={item.disabled || undefined}
					disabled={item.disabled}
					onclick={() => select(item)}
				>
					{#if item.icon}
						<item.icon size={16}></item.icon>
					{/if}
					<span>{item.label}</span>
					{#if item.checked}
						<Check size={16} class="menu-check" />
					{/if}
				</button>
			</li>
		{/if}
	{/each}
</ul>
