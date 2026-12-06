import { describe, expect, it } from 'vitest';
import { PERIODE_PRESETS, resolvePeriode, toISODate } from '#lib/utils/periode';

// Dibuat lewat konstruktor lokal, jadi tanggal kalendernya sama di zona waktu mana pun.
const TODAY = new Date(2026, 11, 17, 10, 30); // 17 Des 2026

const ALL = { tanggalDari: '', tanggalSampai: '' };

describe('resolvePeriode', () => {
	it('offers the presets from all time up to custom', () => {
		expect(PERIODE_PRESETS.map((preset) => preset.value)).toEqual([
			'all',
			'today',
			'7d',
			'30d',
			'thisMonth',
			'lastMonth',
			'custom'
		]);
	});

	it('resolves rolling windows that end today', () => {
		expect(resolvePeriode('all', '', '', TODAY)).toEqual(ALL);
		expect(resolvePeriode('today', '', '', TODAY)).toEqual({
			tanggalDari: '2026-12-17',
			tanggalSampai: '2026-12-17'
		});
		// Tujuh dan tiga puluh hari kalender, hari ini termasuk.
		expect(resolvePeriode('7d', '', '', TODAY)).toEqual({
			tanggalDari: '2026-12-11',
			tanggalSampai: '2026-12-17'
		});
		expect(resolvePeriode('30d', '', '', TODAY)).toEqual({
			tanggalDari: '2026-11-18',
			tanggalSampai: '2026-12-17'
		});
	});

	it('rolls a 7 day window back across a year boundary', () => {
		expect(resolvePeriode('7d', '', '', new Date(2026, 0, 3, 8))).toEqual({
			tanggalDari: '2025-12-28',
			tanggalSampai: '2026-01-03'
		});
	});

	it('resolves calendar months, also in January and on a leap day', () => {
		const january2 = new Date(2026, 0, 2, 9);
		expect(resolvePeriode('thisMonth', '', '', january2)).toEqual({
			tanggalDari: '2026-01-01',
			tanggalSampai: '2026-01-02'
		});
		expect(resolvePeriode('lastMonth', '', '', january2)).toEqual({
			tanggalDari: '2025-12-01',
			tanggalSampai: '2025-12-31'
		});

		const leapDay = new Date(2024, 1, 29, 23, 59);
		expect(resolvePeriode('thisMonth', '', '', leapDay)).toEqual({
			tanggalDari: '2024-02-01',
			tanggalSampai: '2024-02-29'
		});
		expect(resolvePeriode('lastMonth', '', '', new Date(2024, 2, 1))).toEqual({
			tanggalDari: '2024-02-01',
			tanggalSampai: '2024-02-29'
		});
		expect(resolvePeriode('lastMonth', '', '', new Date(2023, 2, 1))).toEqual({
			tanggalDari: '2023-02-01',
			tanggalSampai: '2023-02-28'
		});
	});

	it('passes a custom range through, open where a bound is empty', () => {
		expect(resolvePeriode('custom', '2026-01-10', '2026-03-02', TODAY)).toEqual({
			tanggalDari: '2026-01-10',
			tanggalSampai: '2026-03-02'
		});
		expect(resolvePeriode('custom', '2026-01-10', '', TODAY)).toEqual({
			tanggalDari: '2026-01-10',
			tanggalSampai: ''
		});
		expect(resolvePeriode('custom', '', '2026-03-02', TODAY)).toEqual({
			tanggalDari: '',
			tanggalSampai: '2026-03-02'
		});
	});

	it('reads an inverted custom range from the earlier date to the later one', () => {
		expect(resolvePeriode('custom', '2026-03-02', '2026-01-10', TODAY)).toEqual({
			tanggalDari: '2026-01-10',
			tanggalSampai: '2026-03-02'
		});
	});

	it('ignores the custom dates for the other presets', () => {
		expect(resolvePeriode('today', '2020-01-01', '2020-01-31', TODAY)).toEqual({
			tanggalDari: '2026-12-17',
			tanggalSampai: '2026-12-17'
		});
		expect(resolvePeriode('all', '2020-01-01', '2020-01-31', TODAY)).toEqual(ALL);
	});
});

describe('toISODate', () => {
	it('pads the month and day and keeps the calendar date', () => {
		expect(toISODate(new Date(2026, 0, 5, 23, 59))).toBe('2026-01-05');
		expect(toISODate(new Date(2026, 11, 17))).toBe('2026-12-17');
	});
});
