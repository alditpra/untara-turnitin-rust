<script lang="ts">
	let {
		name = '',
		src = null,
		size = 32
	}: {
		name?: string;
		src?: string | null;
		size?: number;
	} = $props();

	let initials = $derived(
		name
			.trim()
			.split(/\s+/)
			.filter(Boolean)
			.slice(0, 2)
			.map((w) => w[0]!.toUpperCase())
			.join('') || '?'
	);
</script>

{#if src}
	<img class="avatar" {src} alt="" width={size} height={size} style="--s: {size}px" />
{:else}
	<span class="avatar" style="--s: {size}px" aria-hidden="true">{initials}</span>
{/if}

<style>
	.avatar {
		width: var(--s);
		height: var(--s);
		border-radius: 50%;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex-shrink: 0;
		background-color: var(--primary-soft);
		color: var(--primary-text);
		font-size: calc(var(--s) * 0.42);
		font-weight: 700;
		letter-spacing: 0.02em;
		line-height: 1;
		object-fit: cover;
		user-select: none;
	}
</style>
