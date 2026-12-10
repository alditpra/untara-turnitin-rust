<script lang="ts">
	import type { PDFDocumentProxy } from 'pdfjs-dist';
	import { closePdf, openPdf, renderPdfPage } from '#lib/utils/pdfPreview';

	let {
		url,
		fileName = 'PDF'
	}: {
		/** URL objek (blob:) berkas PDF. */
		url: string;
		fileName?: string;
	} = $props();

	type PageState = 'queued' | 'rendering' | 'done' | 'failed';

	let frameEl: HTMLDivElement | undefined = $state();
	let pages = $state<{ num: number; ratio: number }[]>([]);
	let pageStates = $state<Record<number, PageState>>({});
	let loading = $state(true);
	let failed = $state(false);
	// Daftar canvas diisi bind:this dan hanya dibaca setelah DOM diperbarui, jadi bukan state.
	let canvasEls: HTMLCanvasElement[] = [];
	// Dokumen pdf.js: bukan state, karena tidak perlu memicu render ulang.
	let doc: PDFDocumentProxy | null = null;
	let renderQueue: Promise<unknown> = Promise.resolve();

	async function load(currentUrl: string, isCancelled: () => boolean) {
		loading = true;
		failed = false;
		pages = [];
		pageStates = {};
		try {
			const response = await fetch(currentUrl);
			if (!response.ok) throw new Error(`HTTP ${response.status}`);
			if (isCancelled()) return;
			const opened = await openPdf(await response.arrayBuffer());
			if (isCancelled()) {
				closePdf(opened);
				return;
			}
			doc = opened;
			// Ukuran setiap halaman dibaca dulu supaya tempatnya sudah terpesan sebelum digambar.
			const boxes: { num: number; ratio: number }[] = [];
			for (let num = 1; num <= opened.numPages; num++) {
				const box = (await opened.getPage(num)).getViewport({ scale: 1 });
				if (isCancelled()) return;
				boxes.push({ num, ratio: box.width / box.height });
			}
			pages = boxes;
		} catch {
			if (!isCancelled()) failed = true;
		} finally {
			if (!isCancelled()) loading = false;
		}
	}

	$effect(() => {
		const currentUrl = url;
		let cancelled = false;
		void load(currentUrl, () => cancelled);
		return () => {
			cancelled = true;
			closePdf(doc);
			doc = null;
		};
	});

	function enqueue(num: number) {
		if (pageStates[num]) return;
		pageStates[num] = 'queued';
		// Satu halaman pada satu waktu: menggambar memakai thread utama.
		renderQueue = renderQueue.then(async () => {
			const canvas = canvasEls[num - 1];
			if (!doc || !canvas) return;
			pageStates[num] = 'rendering';
			try {
				await renderPdfPage(await doc.getPage(num), canvas, Math.max(canvas.clientWidth, 1));
				pageStates[num] = 'done';
			} catch {
				pageStates[num] = 'failed';
			}
		});
	}

	// Halaman hanya digambar saat sudah dekat terlihat, jadi PDF tebal tidak menggambar semua
	// halaman sekaligus.
	$effect(() => {
		if (loading || failed || pages.length === 0 || !frameEl) return;
		const observer = new IntersectionObserver(
			(entries) => {
				for (const entry of entries) {
					if (entry.isIntersecting) {
						enqueue(Number((entry.target as HTMLElement).dataset.page));
					}
				}
			},
			{ root: frameEl, rootMargin: '400px 0px' }
		);
		for (const canvas of canvasEls) {
			if (canvas) observer.observe(canvas);
		}
		return () => observer.disconnect();
	});
</script>

<div class="pdf-pages" bind:this={frameEl}>
	{#if loading}
		<div class="pdf-note">
			<span class="spinner" aria-hidden="true"></span>
			Memuat pratinjau…
		</div>
	{:else if failed}
		<div class="pdf-note">Pratinjau PDF tidak bisa ditampilkan. Unduh berkasnya untuk melihat isinya.</div>
	{:else}
		<p class="pdf-info">{fileName} · {pages.length} halaman</p>
		{#each pages as page (page.num)}
			{@const done = pageStates[page.num] === 'done'}
			<div
				class="page"
				style:--ratio={page.ratio}
				style:aspect-ratio={page.ratio}
				role={done ? 'img' : undefined}
				aria-label={done ? `Halaman ${page.num} dari ${pages.length}` : undefined}
			>
				<canvas
					bind:this={canvasEls[page.num - 1]}
					data-page={page.num}
					aria-hidden="true"
					class:is-done={done}
				></canvas>
				{#if pageStates[page.num] === 'failed'}
					<div class="page-note" role="status">Halaman {page.num} tidak bisa ditampilkan</div>
				{:else if !done}
					<div class="page-note">
						<span class="spinner" aria-hidden="true"></span>
					</div>
				{/if}
			</div>
		{/each}
	{/if}
</div>

<style>
	/* Tiap halaman selebar mungkin, tetapi tidak lebih tinggi dari kotaknya, supaya satu halaman
	   surat terlihat utuh tanpa menggulir. Bila halamannya lebih banyak, kotaknya digulir. */
	.pdf-pages {
		--box: min(70vh, 760px);
		--pad: 12px;
		/* Baris info di atas halaman beserta jaraknya, supaya satu halaman setinggi kotak tetap
	   terlihat utuh. */
		--info: 30px;
		max-height: var(--box);
		overflow-y: auto;
		padding: var(--pad);
		display: flex;
		flex-direction: column;
		gap: 12px;
	}

	.pdf-note {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 12px;
		padding: 36px 16px;
		font-size: 0.933rem;
		color: var(--text-3);
		text-align: center;
	}

	.pdf-info {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		font-size: 0.8rem;
		color: var(--text-3);
		text-align: center;
	}

	/* Halaman selalu berwarna kertas, terlepas dari tema terang/gelap. */
	.page {
		position: relative;
		align-self: center;
		flex-shrink: 0;
		width: 100%;
		max-width: calc((var(--box) - 2 * var(--pad) - var(--info)) * var(--ratio));
		background-color: #fff;
		border-radius: 4px;
		box-shadow: var(--shadow-xs);
		overflow: hidden;
	}

	.page canvas {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		display: block;
		opacity: 0;
	}

	.page canvas.is-done {
		opacity: 1;
	}

	.page-note {
		position: absolute;
		inset: 0;
		display: flex;
		align-items: center;
		justify-content: center;
		padding: 16px;
		font-size: 0.867rem;
		color: var(--text-3);
		background-color: var(--bg-subtle);
		text-align: center;
	}
</style>
