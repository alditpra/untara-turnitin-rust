<script lang="ts">
	import { portal } from '#lib/stores/portal.svelte';
	import { getErrorMessage, normalizeWhatsapp, validateWhatsapp } from '#lib/utils/format';
	import ProfileFormFields from '#lib/components/ProfileFormFields.svelte';

	let namaLengkap = $state(portal.user?.name || '');
	let nim = $state('');
	let prodi = $state(portal.settings?.daftarProdi[0] || '');
	let noWhatsapp = $state('');
	let formError = $state<string | null>(null);

	let isSubmitting = $derived(portal.busyActionKey === 'saveProfile');

	async function handleSubmit(e: SubmitEvent) {
		e.preventDefault();
		formError = null;
		if (!namaLengkap.trim() || !nim.trim() || !prodi.trim()) {
			formError = 'Lengkapi nama, NIM, dan program studi.';
			return;
		}
		const waErr = validateWhatsapp(noWhatsapp);
		if (waErr) {
			formError = waErr;
			return;
		}
		try {
			await portal.saveProfile({
				namaLengkap: namaLengkap.trim(),
				nim: nim.trim(),
				prodi: prodi.trim(),
				noWhatsapp: normalizeWhatsapp(noWhatsapp)
			});
		} catch (err) {
			formError = getErrorMessage(err, 'Gagal menyimpan profil.');
		}
	}
</script>

<div class="page no-tabs page-narrow">
	<div class="head">
		<h1 class="page-title">Lengkapi profil</h1>
		<p class="page-sub">Sekali saja, saat login pertama.</p>
	</div>

	<form class="card surface" onsubmit={handleSubmit}>
		<ProfileFormFields
			idPrefix="onb"
			email={portal.user?.email || ''}
			daftarProdi={portal.settings?.daftarProdi || []}
			bind:namaLengkap
			bind:nim
			bind:prodi
			bind:noWhatsapp
		/>

		{#if formError}
			<p class="form-error" role="alert">{formError}</p>
		{/if}

		<button type="submit" class="btn btn-primary btn-lg btn-block" disabled={isSubmitting}>
			{isSubmitting ? 'Menyimpan…' : 'Simpan & masuk'}
		</button>
	</form>
</div>

<style>
	.head {
		margin-bottom: 20px;
	}

	.card {
		display: flex;
		flex-direction: column;
		gap: 18px;
		padding: 20px 18px;
	}

	@media (min-width: 900px) {
		.card {
			padding: 28px;
		}
	}
</style>
