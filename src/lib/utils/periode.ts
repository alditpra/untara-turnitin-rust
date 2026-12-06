/** Pilihan periode riwayat admin; `custom` memakai rentang tanggal bebas. */
export type PeriodePreset = 'all' | 'today' | '7d' | '30d' | 'thisMonth' | 'lastMonth' | 'custom';

export const PERIODE_PRESETS: ReadonlyArray<{ value: PeriodePreset; label: string }> = [
	{ value: 'all', label: 'Semua waktu' },
	{ value: 'today', label: 'Hari ini' },
	{ value: '7d', label: '7 hari terakhir' },
	{ value: '30d', label: '30 hari terakhir' },
	{ value: 'thisMonth', label: 'Bulan ini' },
	{ value: 'lastMonth', label: 'Bulan lalu' },
	{ value: 'custom', label: 'Kustom…' }
];

/** Rentang tanggal yang dikirim ke `getHistory`; string kosong berarti batas itu terbuka. */
export interface PeriodeRange {
	tanggalDari: string;
	tanggalSampai: string;
}

/** `yyyy-MM-dd` tanggal kalender lokal — bentuk yang dikirim sebagai `tanggalDari`/`tanggalSampai`. */
export function toISODate(date: Date): string {
	const month = String(date.getMonth() + 1).padStart(2, '0');
	const day = String(date.getDate()).padStart(2, '0');
	return `${date.getFullYear()}-${month}-${day}`;
}

/** `days` hari kalender sesudah (atau sebelum, bila negatif) `date`. */
function addDays(date: Date, days: number): Date {
	return new Date(date.getFullYear(), date.getMonth(), date.getDate() + days);
}

/**
 * Rentang sebuah periode, berakhir pada `today`. `dari`/`sampai` hanya dipakai untuk `custom`;
 * rentang kustom yang terbalik dibaca dari tanggal yang lebih kecil ke yang lebih besar.
 */
export function resolvePeriode(
	preset: PeriodePreset,
	dari = '',
	sampai = '',
	today = new Date()
): PeriodeRange {
	const end = toISODate(today);
	switch (preset) {
		case 'all':
			return { tanggalDari: '', tanggalSampai: '' };
		case 'today':
			return { tanggalDari: end, tanggalSampai: end };
		case '7d':
			return { tanggalDari: toISODate(addDays(today, -6)), tanggalSampai: end };
		case '30d':
			return { tanggalDari: toISODate(addDays(today, -29)), tanggalSampai: end };
		case 'thisMonth':
			return {
				tanggalDari: toISODate(new Date(today.getFullYear(), today.getMonth(), 1)),
				tanggalSampai: end
			};
		case 'lastMonth':
			return {
				tanggalDari: toISODate(new Date(today.getFullYear(), today.getMonth() - 1, 1)),
				tanggalSampai: toISODate(new Date(today.getFullYear(), today.getMonth(), 0))
			};
		case 'custom':
			if (dari && sampai && dari > sampai) {
				return { tanggalDari: sampai, tanggalSampai: dari };
			}
			return { tanggalDari: dari, tanggalSampai: sampai };
	}
}
