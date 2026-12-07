import { toast } from '#lib/stores/toast.svelte';
import type { Ticket } from '#lib/types';
import type { CertificatePdfOptions } from '#lib/utils/certificatePdf';
import { downloadBlob, getErrorMessage } from '#lib/utils/format';

/** Membuat surat keterangan lulus Turnitin (PDF) lalu mengunduhnya, dengan pemberitahuan hasilnya.
 *  Pustaka PDF hanya dimuat saat dibutuhkan, jadi fungsi ini diimpor secara dinamis oleh komponen. */
export async function downloadCertificate(
	ticket: Ticket,
	options: CertificatePdfOptions
): Promise<void> {
	try {
		const { buildCertificateFileName, generateCertificatePdf } = await import(
			'#lib/utils/certificatePdf'
		);
		const pdfBytes = await generateCertificatePdf(ticket, options);
		const blob = new Blob([new Uint8Array(pdfBytes)], { type: 'application/pdf' });
		downloadBlob(blob, buildCertificateFileName(ticket));
		toast.success(
			'Surat keterangan diunduh',
			`Surat keterangan Turnitin untuk ${ticket.nama} (${ticket.idTiket}) siap digunakan.`
		);
	} catch (err) {
		toast.error(
			'Gagal membuat surat PDF',
			getErrorMessage(err, 'Terjadi kesalahan saat menyusun surat keterangan.')
		);
	}
}
