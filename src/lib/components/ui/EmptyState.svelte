<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { LucideIcon } from '@lucide/svelte';

	let {
		icon,
		title,
		text = '',
		children
	}: {
		icon: LucideIcon;
		title: string;
		text?: string;
		children?: Snippet;
	} = $props();
</script>

<div class="empty">
	<span class="empty-icon" aria-hidden="true">
		<icon size={22}></icon>
	</span>
	<p class="empty-title">{title}</p>
	{#if text}
		<p class="empty-text">{text}</p>
	{/if}
	{#if children}
		{@render children()}
	{/if}
</div>
