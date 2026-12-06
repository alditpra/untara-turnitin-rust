const COMPRESS_ATTEMPTS = [
	{ maxDim: 1600, quality: 0.84 },
	{ maxDim: 1600, quality: 0.74 },
	{ maxDim: 1360, quality: 0.72 },
	{ maxDim: 1120, quality: 0.64 },
	{ maxDim: 960, quality: 0.56 }
] as const;

export function computeScaledDimensions(
	srcWidth: number,
	srcHeight: number,
	maxDim: number
): { width: number; height: number } {
	if (srcWidth <= 0 || srcHeight <= 0) return { width: 1, height: 1 };
	const longest = Math.max(srcWidth, srcHeight);
	if (longest <= maxDim) return { width: srcWidth, height: srcHeight };
	const scale = maxDim / longest;
	return {
		width: Math.max(1, Math.round(srcWidth * scale)),
		height: Math.max(1, Math.round(srcHeight * scale))
	};
}

function toJpegFileName(name: string): string {
	return /\.(jpe?g|png)$/i.test(name) ? name.replace(/\.(jpe?g|png)$/i, '.jpg') : `${name}.jpg`;
}

async function decodeImageSource(
	file: File
): Promise<{ width: number; height: number; draw: (ctx: CanvasRenderingContext2D, w: number, h: number) => void; cleanup: () => void }> {
	if (typeof createImageBitmap === 'function') {
		try {
			const bitmap = await createImageBitmap(file, { imageOrientation: 'from-image' });
			return {
				width: bitmap.width,
				height: bitmap.height,
				draw: (ctx, w, h) => ctx.drawImage(bitmap, 0, 0, w, h),
				cleanup: () => bitmap.close()
			};
		} catch {
			// Fall back to HTMLImageElement if imageOrientation option or bitmap fails.
		}
	}

	const url = URL.createObjectURL(file);
	const img = await new Promise<HTMLImageElement>((resolve, reject) => {
		const el = new Image();
		el.onload = () => resolve(el);
		el.onerror = () => reject(new Error('Gagal membaca gambar.'));
		el.src = url;
	});

	return {
		width: img.naturalWidth || img.width,
		height: img.naturalHeight || img.height,
		draw: (ctx, w, h) => ctx.drawImage(img, 0, 0, w, h),
		cleanup: () => URL.revokeObjectURL(url)
	};
}

function canvasToJpegBlob(canvas: HTMLCanvasElement, quality: number): Promise<Blob | null> {
	return new Promise((resolve) => canvas.toBlob((blob) => resolve(blob), 'image/jpeg', quality));
}

/**
 * Resize and compress proof images exceeding `targetMaxBytes` (usually camera photos)
 * into sharp JPEGs <= `targetMaxBytes` to keep the upload payload small and fast.
 * Images already within `targetMaxBytes` (e.g. crisp m-banking screenshots) are kept as-is.
 */
export async function compressProofImage(file: File, targetMaxBytes: number): Promise<File> {
	if (file.size <= targetMaxBytes) return file;
	if (typeof document === 'undefined') return file;

	const source = await decodeImageSource(file);
	try {
		const canvas = document.createElement('canvas');
		const ctx = canvas.getContext('2d');
		if (!ctx) return file;

		let bestBlob: Blob | null = null;

		for (const attempt of COMPRESS_ATTEMPTS) {
			const { width, height } = computeScaledDimensions(source.width, source.height, attempt.maxDim);
			canvas.width = width;
			canvas.height = height;
			// Paint white background first so transparent PNG screenshots don't get black alpha regions in JPEG.
			ctx.fillStyle = '#ffffff';
			ctx.fillRect(0, 0, width, height);
			source.draw(ctx, width, height);

			const blob = await canvasToJpegBlob(canvas, attempt.quality);
			if (!blob) continue;

			if (!bestBlob || blob.size < bestBlob.size) {
				bestBlob = blob;
			}
			if (blob.size <= targetMaxBytes) {
				break;
			}
		}

		if (!bestBlob || bestBlob.size >= file.size) return file;
		return new File([bestBlob], toJpegFileName(file.name), {
			type: 'image/jpeg',
			lastModified: file.lastModified
		});
	} finally {
		source.cleanup();
	}
}
