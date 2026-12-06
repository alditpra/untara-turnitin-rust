<script lang="ts">
	import { onMount } from 'svelte';
	import { portal } from '#lib/stores/portal.svelte';
	import LoginView from '#lib/components/LoginView.svelte';
	import Navbar from '#lib/components/Navbar.svelte';
	import OnboardingForm from '#lib/components/OnboardingForm.svelte';
	import StudentPortal from '#lib/components/StudentPortal.svelte';
	import StaffDashboard from '#lib/components/StaffDashboard.svelte';
	import TokenExpiredModal from '#lib/components/TokenExpiredModal.svelte';
	import EditProfileModal from '#lib/components/EditProfileModal.svelte';

	onMount(() => {
		portal.restoreSession();
	});

	let bootStage = $state<0 | 1 | 2>(0);

	$effect(() => {
		if (!(portal.isBootstrapping && !portal.isAuthenticated)) {
			bootStage = 0;
			return;
		}
		bootStage = 0;
		const t1 = window.setTimeout(() => (bootStage = 1), 2200);
		const t2 = window.setTimeout(() => (bootStage = 2), 6000);
		return () => {
			window.clearTimeout(t1);
			window.clearTimeout(t2);
		};
	});
</script>

{#if portal.isBootstrapping && !portal.isAuthenticated}
	<main class="boot-screen">
		<div class="spinner" aria-hidden="true"></div>
		<p class="boot-title">
			{bootStage === 0
				? 'Memuat portal…'
				: bootStage === 1
					? 'Menghubungkan ke server LPPM…'
					: 'Server LPPM sedang bersiap, mohon tunggu sebentar…'}
		</p>
		{#if bootStage === 2}
			<button type="button" class="btn btn-secondary btn-sm" onclick={() => portal.logout()}>
				Batalkan
			</button>
		{/if}
	</main>
{:else if !portal.isAuthenticated}
	<LoginView />
{:else}
	<div class="app-shell">
		<Navbar />
		<main class="app-main">
			{#if portal.role === 'onboarding'}
				<OnboardingForm />
			{:else if portal.role === 'staff'}
				<StaffDashboard />
			{:else}
				<StudentPortal />
			{/if}
		</main>
		<TokenExpiredModal />
		{#if portal.role === 'student'}
			<EditProfileModal />
		{/if}
	</div>
{/if}

<style>
	.app-shell {
		min-height: 100dvh;
		display: flex;
		flex-direction: column;
	}

	.app-main {
		flex: 1;
	}

	.boot-screen {
		min-height: 100dvh;
		padding: 24px;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 14px;
		text-align: center;
	}

	.boot-title {
		max-width: 320px;
		font-size: 0.933rem;
		color: var(--text-2);
	}
</style>
