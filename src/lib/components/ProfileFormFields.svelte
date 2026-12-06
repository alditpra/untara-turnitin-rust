<script lang="ts">
	import { groupProdiByFaculty } from '#lib/utils/format';

	let {
		email,
		daftarProdi,
		namaLengkap = $bindable(''),
		nim = $bindable(''),
		prodi = $bindable(''),
		noWhatsapp = $bindable(''),
		idPrefix = 'profile'
	}: {
		email: string;
		daftarProdi: string[];
		namaLengkap: string;
		nim: string;
		prodi: string;
		noWhatsapp: string;
		idPrefix?: string;
	} = $props();

	let prodiGroups = $derived(groupProdiByFaculty(daftarProdi));
</script>

<div class="fields">
	<div class="field span-2">
		<label class="field-label" for="{idPrefix}-email">Email</label>
		<input id="{idPrefix}-email" type="email" class="input" value={email} readonly />
	</div>

	<div class="field span-2">
		<label class="field-label" for="{idPrefix}-nama">
			<span>Nama lengkap</span>
			<span class="req" aria-hidden="true">*</span>
		</label>
		<input
			id="{idPrefix}-nama"
			type="text"
			class="input"
			placeholder="Sesuai nama resmi akademik"
			autocomplete="name"
			bind:value={namaLengkap}
			required
			enterkeyhint="next"
		/>
	</div>

	<div class="field">
		<label class="field-label" for="{idPrefix}-nim">
			<span>NIM</span>
			<span class="req" aria-hidden="true">*</span>
		</label>
		<input
			id="{idPrefix}-nim"
			type="text"
			inputmode="numeric"
			autocapitalize="none"
			autocorrect="off"
			class="input mono"
			placeholder="Contoh: 2104010012"
			bind:value={nim}
			required
			enterkeyhint="next"
		/>
	</div>

	<div class="field">
		<label class="field-label" for="{idPrefix}-wa">
			<span>WhatsApp</span>
			<span class="req" aria-hidden="true">*</span>
		</label>
		<input
			id="{idPrefix}-wa"
			type="tel"
			inputmode="tel"
			autocomplete="tel"
			class="input mono"
			placeholder="Contoh: 081234567890"
			bind:value={noWhatsapp}
			required
			enterkeyhint="next"
		/>
	</div>

	<div class="field span-2">
		<label class="field-label" for="{idPrefix}-prodi">
			<span>Program studi</span>
			<span class="req" aria-hidden="true">*</span>
		</label>
		<select id="{idPrefix}-prodi" class="input" bind:value={prodi} required>
			{#each prodiGroups as group (group.faculty)}
				<optgroup label={group.faculty}>
					{#each group.prodi as item (item)}
						<option value={item}>{item}</option>
					{/each}
				</optgroup>
			{/each}
		</select>
	</div>
</div>

<style>
	.fields {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: 16px;
		min-width: 0;
	}

	@media (min-width: 560px) {
		.fields {
			grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
		}
	}

	.span-2 {
		grid-column: 1 / -1;
	}

	.req {
		color: var(--danger);
	}
</style>
