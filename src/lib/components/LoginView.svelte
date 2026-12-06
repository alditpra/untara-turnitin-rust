<script lang="ts">
	import { Check, GraduationCap, UserPlus, Users, type LucideIcon } from '@lucide/svelte';
	import { getPortalConfig } from '#lib/api/client';
	import { portal } from '#lib/stores/portal.svelte';
	import type { DemoPersona } from '#lib/types';
	import ThemeSwitch from '#lib/components/ThemeSwitch.svelte';

	const config = getPortalConfig();
	let googleBtnContainer: HTMLDivElement | undefined = $state();
	let gisReady = $state(false);
	let gisTimedOut = $state(false);

	const demos: { persona: DemoPersona; title: string; sub: string; icon: LucideIcon }[] = [
		{ persona: 'student', title: 'Mahasiswa', sub: 'Rina Marlina', icon: GraduationCap },
		{ persona: 'onboarding', title: 'Baru', sub: 'Isi profil', icon: UserPlus },
		{ persona: 'staff', title: 'Admin', sub: 'Antrean & hasil', icon: Users }
	];

	$effect(() => {
		if (!config.googleClientId || !googleBtnContainer) return;

		let cancelled = false;
		const tryInit = () => {
			if (cancelled || !googleBtnContainer) return;
			const gsi = window.google?.accounts?.id;
			if (!gsi) return false;

			gsi.initialize({
				client_id: config.googleClientId,
				callback: (resp) => {
					if (resp.credential) {
						void portal.loginWithToken(resp.credential);
					}
				}
			});

			googleBtnContainer.innerHTML = '';
			gsi.renderButton(googleBtnContainer, {
				theme: 'outline',
				size: 'large',
				text: 'signin_with',
				shape: 'pill',
				width: 320,
				locale: 'id'
			});
			gisReady = true;
			return true;
		};

		if (!tryInit()) {
			gisTimedOut = false;
			const startAt = Date.now();
			const timer = window.setInterval(() => {
				if (tryInit()) {
					window.clearInterval(timer);
				} else if (Date.now() - startAt > 6500) {
					gisTimedOut = true;
				}
			}, 250);
			return () => {
				cancelled = true;
				window.clearInterval(timer);
			};
		}

		return () => {
			cancelled = true;
		};
	});
</script>

<main class="login">
	<div class="login-theme">
		<ThemeSwitch />
	</div>

	<div class="login-card">
		<div class="mark" aria-hidden="true">
			<Check size={30} strokeWidth={3} />
		</div>
		<h1 class="title">Cek Turnitin</h1>
		<p class="sub">LPPM · Universitas Tangerang Raya</p>

		{#if portal.authError}
			<div class="form-error auth-alert" role="alert">
				<span>{portal.authError}</span>
				{#if portal.authErrorCode}
					<code class="err-code mono">{portal.authErrorCode}</code>
				{/if}
			</div>
		{/if}

		<div class="auth">
			{#if config.hasLiveConfig}
				<div class="gsi-slot" bind:this={googleBtnContainer}>
					{#if !gisReady}
						{#if gisTimedOut}
							<div class="gsi-timeout">
								<p>Script login Google tidak merespons. Periksa koneksi atau adblocker.</p>
								<button
									type="button"
									class="btn btn-secondary btn-sm"
									onclick={() => window.location.reload()}
								>
									Muat ulang halaman
								</button>
							</div>
						{:else}
							<div class="gsi-skeleton">
								<span class="spinner" aria-hidden="true"></span>
							</div>
						{/if}
					{/if}
				</div>
			{:else}
				<p class="config-note">
					Login Google belum dikonfigurasi (<code>VITE_GOOGLE_CLIENT_ID</code>).
				</p>
			{/if}
		</div>

		{#if config.demoAvailable}
			<div class="divider" aria-hidden="true"><span>atau coba demo</span></div>

			<div class="demo-grid">
				{#each demos as d (d.persona)}
					<button
						type="button"
						class="demo-btn pressable"
						disabled={portal.isBootstrapping}
						onclick={() => void portal.loginDemo(d.persona)}
					>
						<span class="demo-icon" aria-hidden="true">
							<d.icon size={20}></d.icon>
						</span>
						<span class="demo-text">
							<strong>{d.title}</strong>
							<span>{d.sub}</span>
						</span>
					</button>
				{/each}
			</div>

			<button type="button" class="link-btn reset" onclick={() => portal.resetDemo()}>
				Reset data demo
			</button>
		{/if}
	</div>
</main>

<style>
	.login {
		position: relative;
		min-height: 100svh;
		display: flex;
		align-items: center;
		justify-content: center;
		padding: 24px 20px calc(24px + env(safe-area-inset-bottom, 0px));
	}

	.login-theme {
		position: absolute;
		top: calc(12px + env(safe-area-inset-top, 0px));
		right: 12px;
	}

	.login-card {
		width: 100%;
		max-width: 400px;
		display: flex;
		flex-direction: column;
		align-items: center;
		text-align: center;
	}

	.mark {
		width: 64px;
		height: 64px;
		border-radius: 20px;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		background-color: var(--primary);
		color: #fff;
		box-shadow:
			0 12px 28px -10px color-mix(in srgb, var(--primary) 55%, transparent),
			var(--shadow-sm);
		margin-bottom: 20px;
	}

	.title {
		font-size: 1.867rem;
		font-weight: 800;
		letter-spacing: -0.025em;
		line-height: 1.15;
	}

	.sub {
		margin-top: 6px;
		font-size: 0.933rem;
		color: var(--text-2);
	}

	.form-error {
		margin-top: 20px;
	}

	.auth-alert {
		width: 100%;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 6px;
		text-align: center;
	}

	.err-code {
		padding: 2px 8px;
		border-radius: 6px;
		background-color: color-mix(in srgb, var(--danger) 10%, var(--bg-surface));
		font-size: 0.733rem;
		color: var(--danger-text);
		word-break: break-all;
	}

	.gsi-timeout {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 10px;
		padding: 12px 14px;
		border-radius: var(--radius-md);
		border: 1px solid var(--line);
		background-color: var(--bg-subtle);
		font-size: 0.867rem;
		color: var(--text-2);
	}

	.auth {
		width: 100%;
		margin-top: 28px;
		display: flex;
		justify-content: center;
	}

	.gsi-slot {
		width: 100%;
		min-height: 44px;
		display: flex;
		justify-content: center;
		/* Tombol Google digambar Google di iframe bertema terang. Tanpa ini iframe mewarisi
		   color-scheme: dark dari halaman, dan Chromium melukis kanvasnya putih pekat sehingga
		   tombol pil tampak berada di dalam kotak putih saat mode gelap. */
		color-scheme: light;
	}

	.gsi-skeleton {
		width: 100%;
		max-width: 320px;
		height: 44px;
		border-radius: var(--radius-full);
		background-color: var(--bg-surface);
		border: 1px solid var(--line-strong);
		display: flex;
		align-items: center;
		justify-content: center;
	}

	.config-note {
		font-size: 0.867rem;
		line-height: 1.5;
		color: var(--text-3);
		padding: 12px 14px;
		border-radius: var(--radius-md);
		background-color: var(--bg-surface);
		border: 1px solid var(--line);
	}

	.config-note code {
		font-family: var(--font-mono);
		font-size: 0.8rem;
		color: var(--text-2);
	}

	.divider {
		width: 100%;
		display: flex;
		align-items: center;
		gap: 12px;
		margin: 24px 0 16px;
		font-size: 0.8rem;
		font-weight: 600;
		letter-spacing: 0.04em;
		text-transform: uppercase;
		color: var(--text-3);
	}

	.divider::before,
	.divider::after {
		content: '';
		flex: 1;
		height: 1px;
		background: var(--line);
	}

	.demo-grid {
		width: 100%;
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 8px;
	}

	.demo-btn {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 8px;
		padding: 16px 8px 14px;
		border: 1px solid var(--line);
		border-radius: var(--radius-lg);
		background-color: var(--bg-surface);
		box-shadow: var(--shadow-xs);
		text-align: center;
	}

	@media (hover: hover) and (pointer: fine) {
		.demo-btn:hover:not(:disabled) {
			border-color: var(--line-strong);
			background-color: var(--bg-subtle);
		}
	}

	.demo-icon {
		width: 40px;
		height: 40px;
		border-radius: 12px;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		background-color: var(--primary-soft);
		color: var(--primary-text);
	}

	.demo-text {
		display: flex;
		flex-direction: column;
		gap: 1px;
	}

	.demo-text strong {
		font-size: 0.933rem;
		font-weight: 600;
	}

	.demo-text span {
		font-size: 0.8rem;
		color: var(--text-3);
	}

	.reset {
		margin-top: 18px;
	}
</style>
