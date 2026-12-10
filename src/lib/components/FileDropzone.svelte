<script lang="ts">
	import { Upload, FileText, Image as ImageIcon, RefreshCw, Trash2, AlertCircle } from '@lucide/svelte';
	import { formatFileSize, getFileExtension, validateUploadFile } from '#lib/utils/format';
	import { compressProofImage } from '#lib/utils/image';

	let {
		label,
		helper,
		accept,
		allowedExts,
		maxBytes,
		rawMaxBytes,
		pdfMaxBytes,
		autoResizeImage = false,
		file = $bindable<File | null>(null),
		busy = $bindable(false),
		showPreview = false,
		required = true,
		errorText = $bindable<string | null>(null)
	}: {
		label: string;
		helper: string;
		accept: string;
		allowedExts: readonly string[];
		maxBytes: number;
		rawMaxBytes?: number;
		pdfMaxBytes?: number;
		autoResizeImage?: boolean;
		file: File | null;
		busy?: boolean;
		showPreview?: boolean;
		required?: boolean;
		errorText?: string | null;
	} = $props();

	let inputEl: HTMLInputElement | undefined = $state();
	let isDragOver = $state(false);
	let compressedFromBytes = $state<number | null>(null);
	let previewUrl = $state<string | null>(null);
	let pdfThumb = $state<string | null>(null);
	let pickSeq = 0;

	let fileExt = $derived(file ? getFileExtension(file.name).toUpperCase() : '');

	function isImageFile(candidate: File): boolean {
		// Ekstensi menang atas jenis MIME: berkas PDF yang dilaporkan browser sebagai gambar tetap
		// PDF.
		if (isPdfFile(candidate)) return false;
		return (
			candidate.type.startsWith('image/') ||
			['jpg', 'jpeg', 'png'].includes(getFileExtension(candidate.name))
		);
	}

	function isPdfFile(candidate: File): boolean {
		return getFileExtension(candidate.name) === 'pdf';
	}

	$effect(() => {
		if (!file) compressedFromBytes = null;
	});

	$effect(() => {
		if (file && showPreview && isImageFile(file)) {
			const url = URL.createObjectURL(file);
			previewUrl = url;
			return () => URL.revokeObjectURL(url);
		} else {
			previewUrl = null;
		}
	});

	// Thumbnail PDF: halaman pertama digambar setelah pustaka PDF selesai dimuat. Sementara itu
	// (dan bila gagal, misalnya PDF rusak) ikon biasa tetap dipakai, dan unggah tidak ditunda.
	$effect(() => {
		pdfThumb = null;
		if (!file || !showPreview || !isPdfFile(file)) return;
		const current = file;
		let cancelled = false;
		void (async () => {
			try {
				const pdfPreview = await import('#lib/utils/pdfPreview');
				if (cancelled) return;
				const doc = await pdfPreview.openPdf(await current.arrayBuffer());
				try {
					if (cancelled) return;
					const thumbnail = await pdfPreview.pdfThumbnail(doc, 52);
					if (!cancelled) pdfThumb = thumbnail;
				} finally {
					pdfPreview.closePdf(doc);
				}
			} catch {
				// Pratinjau gagal (PDF rusak atau pustaka tidak termuat): ikon tetap dipakai,
				// berkasnya sendiri sudah sah.
			}
		})();
		return () => {
			cancelled = true;
		};
	});

	async function assignFile(candidate: File | null) {
		if (!candidate) return;
		const seq = ++pickSeq;
		// Gambar boleh lebih besar dari batas karena akan diperkecil; batas PDF tidak berubah.
		const resizeable = autoResizeImage && isImageFile(candidate);
		const initialLimit = resizeable ? (rawMaxBytes ?? maxBytes) : maxBytes;
		const preErr = validateUploadFile(candidate, allowedExts, initialLimit, label, pdfMaxBytes);
		if (preErr) {
			errorText = preErr;
			compressedFromBytes = null;
			file = null;
			return;
		}

		let finalFile = candidate;
		let origSize: number | null = null;

		if (resizeable && candidate.size > maxBytes) {
			busy = true;
			errorText = null;
			try {
				const resized = await compressProofImage(candidate, maxBytes);
				if (seq !== pickSeq) return;
				if (resized !== candidate && resized.size < candidate.size) {
					origSize = candidate.size;
					finalFile = resized;
				}
			} catch {
				// Ignore resize errors and let final validation report if still oversized.
			} finally {
				if (seq === pickSeq) busy = false;
			}
		}

		if (seq !== pickSeq) return;
		const finalErr = validateUploadFile(finalFile, allowedExts, maxBytes, label, pdfMaxBytes);
		if (finalErr) {
			errorText = finalErr;
			compressedFromBytes = null;
			file = null;
			return;
		}

		errorText = null;
		compressedFromBytes = origSize;
		file = finalFile;
	}

	function onInputChange(e: Event) {
		const target = e.currentTarget as HTMLInputElement;
		const picked = target.files?.[0] ?? null;
		void assignFile(picked);
		target.value = '';
	}

	function onDrop(e: DragEvent) {
		e.preventDefault();
		isDragOver = false;
		const picked = e.dataTransfer?.files?.[0] ?? null;
		void assignFile(picked);
	}

	function clearFile() {
		pickSeq++;
		busy = false;
		compressedFromBytes = null;
		file = null;
		errorText = null;
	}

	function openPicker() {
		if (busy) return;
		inputEl?.click();
	}
</script>

<div class="dropzone">
	<div class="field-label">
		<span>{label}</span>
		{#if required}
			<span class="req" aria-hidden="true">*</span>
		{/if}
	</div>

	<input
		bind:this={inputEl}
		type="file"
		{accept}
		class="sr-input"
		tabindex="-1"
		aria-label={label}
		onchange={onInputChange}
	/>

	{#if !file}
		<button
			type="button"
			class="drop pressable"
			class:drag-over={isDragOver}
			class:has-error={Boolean(errorText)}
			disabled={busy}
			aria-busy={busy}
			onclick={openPicker}
			ondragover={(e) => {
				e.preventDefault();
				if (!busy) isDragOver = true;
			}}
			ondragleave={() => (isDragOver = false)}
			ondrop={onDrop}
		>
			<span class="drop-icon" aria-hidden="true">
				<Upload size={20} />
			</span>
			<span class="drop-cta">{busy ? 'Memperkecil gambar…' : 'Pilih atau seret file'}</span>
			<span class="drop-helper">{helper}</span>
		</button>
	{:else}
		<div class="file" class:is-busy={busy} aria-busy={busy}>
			{#if previewUrl}
				<img src={previewUrl} alt="Pratinjau {file.name}" class="thumb" />
			{:else if pdfThumb}
				<img src={pdfThumb} alt="Pratinjau halaman pertama {file.name}" class="thumb thumb-pdf" />
			{:else}
				<span class="file-icon" aria-hidden="true">
					{#if isImageFile(file)}
						<ImageIcon size={22} />
					{:else}
						<FileText size={22} />
					{/if}
				</span>
			{/if}

			<div class="file-meta">
				<p class="file-name" title={file.name}>{file.name}</p>
				<p class="file-size tnum">
					{#if busy}
						Memperkecil gambar…
					{:else}
						{#if fileExt}<span class="ext">{fileExt}</span> · {/if}{formatFileSize(file.size)}
					{/if}
				</p>
				{#if !busy && compressedFromBytes}
					<p class="compressed-from tnum">Dikompres dari {formatFileSize(compressedFromBytes)}</p>
				{/if}
			</div>

			<div class="file-actions">
				<button
					type="button"
					class="btn btn-ghost btn-icon btn-sm"
					aria-label="Ganti file"
					title="Ganti"
					disabled={busy}
					onclick={openPicker}
				>
					<RefreshCw size={16} />
				</button>
				<button
					type="button"
					class="btn btn-ghost btn-icon btn-sm danger"
					aria-label="Hapus file"
					title="Hapus"
					disabled={busy}
					onclick={clearFile}
				>
					<Trash2 size={16} />
				</button>
			</div>
		</div>
	{/if}

	{#if errorText}
		<p class="error-line" role="alert">
			<AlertCircle size={14} />
			<span>{errorText}</span>
		</p>
	{/if}
</div>

<style>
	.dropzone {
		position: relative;
		display: flex;
		flex-direction: column;
		gap: 6px;
		min-width: 0;
		max-width: 100%;
	}

	.req {
		color: var(--danger);
	}

	.sr-input {
		position: absolute;
		width: 1px;
		height: 1px;
		opacity: 0;
		pointer-events: none;
	}

	.drop {
		width: 100%;
		min-height: 116px;
		padding: 18px 16px;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 4px;
		border: 1.5px dashed var(--line-strong);
		border-radius: var(--radius-md);
		background-color: var(--primary-softer);
		color: var(--text-1);
		text-align: center;
		transition:
			transform var(--dur-press) var(--ease-out),
			border-color var(--dur-fast) ease,
			background-color var(--dur-fast) ease;
	}

	.drop.drag-over,
	.drop.has-error {
		transform: none;
	}

	.drop.drag-over {
		border-color: var(--primary);
		background-color: var(--primary-softer);
	}

	.drop.has-error {
		border-color: var(--danger);
		background-color: var(--danger-soft);
	}

	@media (hover: hover) and (pointer: fine) {
		.drop:hover {
			border-color: var(--primary);
			background-color: var(--primary-softer);
		}
	}

	.drop-icon {
		width: 40px;
		height: 40px;
		margin-bottom: 4px;
		border-radius: 12px;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		background-color: var(--bg-surface);
		border: 1px solid var(--line);
		color: var(--primary);
	}

	.drop-cta {
		font-size: 0.933rem;
		font-weight: 600;
	}

	.drop-helper {
		font-size: 0.8rem;
		color: var(--text-3);
	}

	.file {
		display: flex;
		align-items: center;
		gap: 12px;
		width: 100%;
		min-width: 0;
		max-width: 100%;
		padding: 10px 10px 10px 12px;
		border: 1px solid var(--line);
		border-radius: var(--radius-md);
		background-color: var(--bg-surface);
		box-shadow: var(--shadow-xs);
		animation: file-in 200ms var(--ease-out) both;
	}

	.file.is-busy {
		opacity: 0.72;
	}

	@keyframes file-in {
		from {
			opacity: 0;
			transform: scale(0.98);
		}
	}

	.thumb {
		width: 52px;
		height: 52px;
		border-radius: 8px;
		object-fit: cover;
		flex-shrink: 0;
		background-color: var(--bg-subtle);
	}

	/* Halaman PDF utuh (tidak dipotong) di kotak setinggi thumbnail gambar, dengan warna kertas. */
	.thumb-pdf {
		width: auto;
		object-fit: contain;
		padding: 2px;
		background-color: #fff;
		border: 1px solid var(--line);
	}

	.file-icon {
		width: 44px;
		height: 44px;
		margin: 4px;
		border-radius: 10px;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex-shrink: 0;
		background-color: var(--primary-soft);
		color: var(--primary-text);
	}

	.file-meta {
		flex: 1;
		min-width: 0;
		overflow: hidden;
	}

	.file-name {
		font-size: 0.933rem;
		font-weight: 600;
		color: var(--text-1);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.file-size {
		margin-top: 1px;
		font-size: 0.8rem;
		color: var(--text-3);
	}

	.ext {
		font-weight: 700;
		color: var(--primary-text);
	}

	.compressed-from {
		margin-top: 1px;
		font-size: 0.733rem;
		color: var(--text-3);
	}

	.file-actions {
		display: flex;
		gap: 2px;
		flex-shrink: 0;
	}

	.file-actions .danger {
		color: var(--danger-text);
	}

	.error-line {
		display: flex;
		align-items: center;
		gap: 5px;
		font-size: 0.867rem;
		font-weight: 500;
		color: var(--danger-text);
	}
</style>
