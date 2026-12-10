import type { AssetPath } from '$app/types';
import { asset } from '$app/paths';
import type { PDFDocumentProxy, PDFPageProxy } from 'pdfjs-dist';
import workerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url';

/** Pratinjau PDF di browser. Pustaka PDF (±135 KB terkompresi) dan worker-nya (±380 KB) baru
 *  diunduh saat PDF pertama dibuka, jadi jangan sampai modul ini masuk bundle awal: FileDropzone
 *  mengimpornya lewat `import()` dinamis, sedangkan PdfPages.svelte sudah dimuat secara dinamis. */

type Pdfjs = typeof import('pdfjs-dist');

let pdfjsModule: Promise<Pdfjs> | null = null;

/** pdfjs-dist dimuat sekali per halaman; worker-nya diambil dari aset build. */
function loadPdfjs(): Promise<Pdfjs> {
	if (!pdfjsModule) {
		pdfjsModule = import('pdfjs-dist').then((pdfjs) => {
			pdfjs.GlobalWorkerOptions.workerSrc = workerUrl;
			return pdfjs;
		});
	}
	return pdfjsModule;
}

// Berkas pendukung di static/pdfjs/ (lihat scripts/sync-pdfjs-assets.mjs); browser hanya
// mengunduhnya saat sebuah PDF membutuhkannya. pdf.js menambahkan nama berkasnya sendiri, jadi
// yang dibutuhkan adalah foldernya.
const assetUrl = asset('pdfjs/' as AssetPath);

/** Membuka PDF dari isinya, bukan dari URL, supaya tidak bergantung pada aturan CORS. `bytes`
 *  diserahkan ke worker pdf.js dan tidak boleh dipakai lagi. Setelah selesai panggil `closePdf()`
 *  agar worker-nya dihentikan. */
export async function openPdf(bytes: ArrayBuffer | Uint8Array): Promise<PDFDocumentProxy> {
	const pdfjs = await loadPdfjs();
	const task = pdfjs.getDocument({
		data: bytes,
		// Teks yang fontnya tidak disematkan di PDF (mis. Helvetica bawaan Word) memakai font
		// sistem; berkas di sini hanya untuk simbol (butir •, tanda ✓), cadangan Helvetica bila
		// perangkat tidak punya font semacamnya (LiberationSans), serta gambar hasil pindai mesin
		// fotokopi (JBIG2, JPEG2000) dan profil warnanya — tanpa itu gambar pindai semacam itu
		// tampil kosong.
		standardFontDataUrl: `${assetUrl}standard_fonts/`,
		wasmUrl: `${assetUrl}wasm/`,
		iccUrl: `${assetUrl}iccs/`
	});
	try {
		return await task.promise;
	} catch (err) {
		// PDF rusak tetap bisa meninggalkan worker hidup.
		void task.destroy().catch(() => {});
		throw err;
	}
}

/** Menghentikan worker pdf.js dan membebaskan memori dokumen. Aman dipanggil berulang. */
export function closePdf(doc: PDFDocumentProxy | null | undefined): void {
	if (doc) void doc.loadingTask.destroy().catch(() => {});
}

// Batas ketajaman canvas: layar ber-rasio piksel 3 tidak perlu digambar penuh, dan canvas yang
// terlalu besar memakan memori (A4 selebar 1600 px ≈ 14 MB).
const MAX_PIXEL_RATIO = 2;
const MAX_CANVAS_WIDTH = 1600;

/** Lebar canvas (piksel) untuk halaman yang ditampilkan selebar `widthCss` piksel CSS. */
export function canvasWidthFor(widthCss: number, pixelRatio: number): number {
	const ratio = Math.min(Math.max(pixelRatio || 1, 1), MAX_PIXEL_RATIO);
	return Math.max(1, Math.min(Math.round(widthCss * ratio), MAX_CANVAS_WIDTH));
}

async function drawPage(page: PDFPageProxy, canvas: HTMLCanvasElement, widthPx: number) {
	const unit = page.getViewport({ scale: 1 });
	const viewport = page.getViewport({ scale: widthPx / unit.width });
	const context = canvas.getContext('2d');
	if (!context) throw new Error('Canvas tidak tersedia di browser ini.');
	canvas.width = Math.max(1, Math.ceil(viewport.width));
	canvas.height = Math.max(1, Math.ceil(viewport.height));
	await page.render({ canvas, viewport }).promise;
}

/** Menggambar satu halaman penuh ke canvas, selebar ukuran CSS canvas itu dan se tajam layar. */
export async function renderPdfPage(
	page: PDFPageProxy,
	canvas: HTMLCanvasElement,
	widthCss: number
): Promise<void> {
	await drawPage(page, canvas, canvasWidthFor(widthCss, window.devicePixelRatio));
}

/** Thumbnail halaman pertama: halaman utuh yang dimuatkan dalam kotak `boxPx` piksel, digambar
 *  dua kali lebih besar supaya tetap tajam. Mengembalikan data URL PNG. */
export async function pdfThumbnail(doc: PDFDocumentProxy, boxPx: number): Promise<string> {
	const page = await doc.getPage(1);
	const unit = page.getViewport({ scale: 1 });
	const widthPx = Math.max(1, Math.round((boxPx * 2 * unit.width) / Math.max(unit.width, unit.height)));
	const canvas = document.createElement('canvas');
	await drawPage(page, canvas, widthPx);
	return canvas.toDataURL('image/png');
}
