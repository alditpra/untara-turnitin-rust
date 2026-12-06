<script lang="ts">
	import { KeyRound } from '@lucide/svelte';
	import { getPortalConfig } from '#lib/api/client';
	import { portal } from '#lib/stores/portal.svelte';
	import ResponsiveSheet from '#lib/components/ResponsiveSheet.svelte';

	const config = getPortalConfig();
	let reauthSlot: HTMLDivElement | undefined = $state();

	$effect(() => {
		if (!portal.tokenExpired || !config.googleClientId || !reauthSlot) return;
		const gsi = window.google?.accounts?.id;
		if (!gsi) return;
		gsi.initialize({
			client_id: config.googleClientId,
			callback: (resp) => {
				if (resp.credential) {
					void portal.loginWithToken(resp.credential);
				}
			}
		});
		reauthSlot.innerHTML = '';
		gsi.renderButton(reauthSlot, {
			theme: 'outline',
			size: 'large',
			text: 'continue_with',
			shape: 'pill',
			width: 280,
			locale: 'id'
		});
	});
</script>

<ResponsiveSheet open={portal.tokenExpired} title="Sesi berakhir" disableClose={true} maxWidth="420px">
	<div class="body">
		<span class="icon" aria-hidden="true">
			<KeyRound size={22} />
		</span>
		<p class="desc">Masuk ulang untuk melanjutkan tanpa kehilangan data.</p>
		{#if config.hasLiveConfig}
			<div class="slot" bind:this={reauthSlot}></div>
		{:else}
			<button
				type="button"
				class="btn btn-primary btn-lg btn-block"
				onclick={() => void portal.loginDemo(portal.role === 'staff' ? 'staff' : 'student')}
			>
				Perbarui sesi
			</button>
		{/if}
	</div>

	{#snippet footer()}
		<button type="button" class="btn btn-ghost" onclick={() => portal.logout()}>
			Keluar
		</button>
	{/snippet}
</ResponsiveSheet>

<style>
	.body {
		display: flex;
		flex-direction: column;
		align-items: center;
		text-align: center;
		gap: 14px;
		padding: 8px 0 4px;
	}

	.icon {
		width: 52px;
		height: 52px;
		border-radius: 16px;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		background-color: var(--st-fix-bg);
		color: var(--st-fix);
	}

	.desc {
		font-size: 0.933rem;
		color: var(--text-2);
		line-height: 1.5;
		max-width: 300px;
	}

	.slot {
		min-height: 44px;
		display: flex;
		justify-content: center;
		width: 100%;
		/* Sama seperti .gsi-slot di LoginView: mencegah kanvas iframe Google menjadi putih
		   saat mode gelap. */
		color-scheme: light;
	}
</style>
