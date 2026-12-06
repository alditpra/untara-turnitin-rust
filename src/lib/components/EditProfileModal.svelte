<script lang="ts">
	import { portal } from '#lib/stores/portal.svelte';
	import { getErrorMessage, normalizeWhatsapp, validateWhatsapp } from '#lib/utils/format';
	import ResponsiveSheet from '#lib/components/ResponsiveSheet.svelte';
	import ProfileFormFields from '#lib/components/ProfileFormFields.svelte';

	let namaLengkap = $state('');
	let nim = $state('');
	let prodi = $state('');
	let noWhatsapp = $state('');
	let formError = $state<string | null>(null);

	let isSubmitting = $derived(portal.busyActionKey === 'saveProfile');

	$effect(() => {
		if (portal.profileSheetOpen && portal.profile) {
			namaLengkap = portal.profile.namaLengkap;
			nim = portal.profile.nim;
			prodi = portal.profile.prodi || portal.settings?.daftarProdi[0] || '';
			noWhatsapp = portal.profile.noWhatsapp || '';
			formError = null;
		}
	});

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
			portal.profileSheetOpen = false;
		} catch (err) {
			formError = getErrorMessage(err, 'Gagal menyimpan profil.');
		}
	}
</script>

<ResponsiveSheet bind:open={portal.profileSheetOpen} title="Edit profil" disableClose={isSubmitting}>
	<form id="edit-profile-form" class="form" onsubmit={handleSubmit}>
		<ProfileFormFields
			idPrefix="edit"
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
	</form>

	{#snippet footer()}
		<button
			type="button"
			class="btn btn-secondary"
			disabled={isSubmitting}
			onclick={() => (portal.profileSheetOpen = false)}
		>
			Batal
		</button>
		<button type="submit" form="edit-profile-form" class="btn btn-primary" disabled={isSubmitting}>
			{isSubmitting ? 'Menyimpan…' : 'Simpan'}
		</button>
	{/snippet}
</ResponsiveSheet>

<style>
	.form {
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
</style>
