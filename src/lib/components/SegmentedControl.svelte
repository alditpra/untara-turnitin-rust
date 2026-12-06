<script lang="ts" module>
	export interface SegmentOption {
		value: string;
		label: string;
	}
</script>

<script lang="ts">
	let {
		options,
		value = $bindable<string>(),
		name = 'segmented',
		size = 'md'
	}: {
		options: SegmentOption[];
		value: string;
		name?: string;
		size?: 'sm' | 'md';
	} = $props();

	let root: HTMLDivElement | undefined = $state();

	let activeIndex = $derived(Math.max(0, options.findIndex((o) => o.value === value)));

	function onKeydown(e: KeyboardEvent) {
		const last = options.length - 1;
		let next = activeIndex;
		if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = Math.min(last, activeIndex + 1);
		else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = Math.max(0, activeIndex - 1);
		else return;
		e.preventDefault();
		value = options[next].value;
		root?.querySelectorAll<HTMLElement>('[role="radio"]')[next]?.focus();
	}
</script>

<div
	class="segmented {size}"
	role="radiogroup"
	aria-label={name}
	bind:this={root}
	style="--seg-count: {options.length}; --seg-idx: {activeIndex};"
>
	<span class="seg-thumb" aria-hidden="true"></span>
	{#each options as opt (opt.value)}
		{@const active = value === opt.value}
		<button
			type="button"
			role="radio"
			aria-checked={active}
			tabindex={active ? 0 : -1}
			class="seg-btn"
			class:active
			onclick={() => (value = opt.value)}
			onkeydown={onKeydown}
		>
			{opt.label}
		</button>
	{/each}
</div>

<style>
	.segmented {
		position: relative;
		display: grid;
		grid-template-columns: repeat(var(--seg-count, 3), minmax(0, 1fr));
		padding: 3px;
		background-color: var(--bg-subtle);
		border-radius: 11px;
		width: 100%;
	}

	.seg-thumb {
		position: absolute;
		top: 3px;
		bottom: 3px;
		left: 3px;
		width: calc((100% - 6px) / var(--seg-count, 3));
		border-radius: 8px;
		background-color: var(--bg-surface);
		box-shadow: var(--shadow-sm);
		transform: translateX(calc(var(--seg-idx, 0) * 100%));
		transition: transform 220ms var(--ease-spring);
		pointer-events: none;
	}

	.seg-btn {
		position: relative;
		z-index: 1;
		min-height: 36px;
		padding: 4px 10px;
		border: none;
		border-radius: 8px;
		background-color: transparent;
		color: var(--text-2);
		font-size: 0.867rem;
		font-weight: 600;
		white-space: nowrap;
		transition:
			color var(--dur-base) ease,
			transform var(--dur-press) var(--ease-out);
	}

	.seg-btn:active {
		transform: scale(0.97);
	}

	.segmented.sm .seg-btn {
		min-height: 32px;
		font-size: 0.8rem;
		padding: 2px 8px;
	}

	@media (pointer: coarse) {
		.segmented.sm .seg-btn {
			min-height: 36px;
		}
	}

	.seg-btn.active {
		color: var(--text-1);
	}

	@media (hover: hover) and (pointer: fine) {
		.seg-btn:not(.active):hover {
			color: var(--text-1);
		}
	}
</style>
