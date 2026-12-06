<script lang="ts">
	import { Sun, Moon } from '@lucide/svelte';
	import { theme } from '#lib/stores/theme.svelte';
</script>

<button
	type="button"
	role="switch"
	aria-checked={theme.isDark}
	aria-label={theme.isDark ? 'Mode terang' : 'Mode gelap'}
	title={theme.isDark ? 'Mode terang' : 'Mode gelap'}
	class="theme-btn pressable btn btn-ghost btn-icon"
	onclick={() => theme.toggle()}
>
	<span class="icons" class:dark={theme.isDark} aria-hidden="true">
		<span class="ic sun"><Sun size={18} /></span>
		<span class="ic moon"><Moon size={18} /></span>
	</span>
</button>

<style>
	.theme-btn {
		color: var(--text-2);
	}

	.icons {
		position: relative;
		display: grid;
		place-items: center;
		width: 18px;
		height: 18px;
	}

	.ic {
		grid-area: 1 / 1;
		display: inline-flex;
		transition:
			opacity var(--dur-base) ease,
			transform var(--dur-base) var(--ease-out);
	}

	.sun {
		opacity: 1;
		transform: none;
	}

	.moon {
		opacity: 0;
		transform: rotate(-35deg) scale(0.9);
	}

	.icons.dark .sun {
		opacity: 0;
		transform: rotate(35deg) scale(0.9);
	}

	.icons.dark .moon {
		opacity: 1;
		transform: none;
	}

	@media (hover: hover) and (pointer: fine) {
		.theme-btn:hover {
			color: var(--text-1);
		}
	}
</style>
