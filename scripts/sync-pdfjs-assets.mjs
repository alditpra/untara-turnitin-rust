// Menyalin berkas pendukung pdf.js ke static/pdfjs/: font simbol (Symbol dan ZapfDingbats) beserta
// LiberationSans (cadangan Helvetica bila perangkat tidak punya font semacamnya — teks lain yang
// tidak menyematkan font memakai font sistem), wasm (gambar hasil pindai JBIG2/JPEG2000
// dan profil warna), serta profil ICC bawaan untuk gambar CMYK. Browser hanya mengunduhnya saat
// sebuah PDF memang membutuhkannya. Dijalankan sebelum `dev` dan `build` supaya selalu cocok
// dengan versi pdfjs-dist yang terpasang; foldernya diabaikan git.
// Lihat src/lib/utils/pdfPreview.ts.
import { copyFileSync, mkdirSync, readdirSync, rmSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const packageDir = dirname(require.resolve('pdfjs-dist/package.json'));
const targetDir = fileURLToPath(new URL('../static/pdfjs/', import.meta.url));

let copied = 0;
for (const dir of ['standard_fonts', 'wasm', 'iccs']) {
	const from = join(packageDir, dir);
	const to = join(targetDir, dir);
	// Foldernya dibersihkan dulu supaya tidak ada berkas dari versi pdfjs-dist terdahulu.
	rmSync(to, { recursive: true, force: true });
	mkdirSync(to, { recursive: true });
	for (const name of readdirSync(from)) {
		// QuickJS menjalankan JavaScript di dalam PDF (tidak diperlukan); fallback JS hanya untuk
		// browser tanpa WebAssembly. Font Foxit (Sans/Serif/Fixed) hanya dipakai bila substitusi font
		// sistem dimatikan (bawaan pdf.js di browser: aktif).
		if (/quickjs|nowasm|^Foxit(Sans|Serif|Fixed)/i.test(name)) continue;
		copyFileSync(join(from, name), join(to, name));
		copied++;
	}
}
console.log(`pdf.js: ${copied} berkas pendukung disalin ke static/pdfjs/`);
