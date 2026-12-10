import { describe, expect, it } from 'vitest';
import { canvasWidthFor } from '#lib/utils/pdfPreview';

describe('pdf preview', () => {
	it('draws a page as sharp as the screen', () => {
		expect(canvasWidthFor(600, 1)).toBe(600);
		expect(canvasWidthFor(340, 2)).toBe(680);
		expect(canvasWidthFor(340, 1.5)).toBe(510);
	});

	it('caps the canvas so a page never eats too much memory', () => {
		// Layar ber-rasio 3 tidak perlu digambar penuh, dan lebar canvas dibatasi 1600 px.
		expect(canvasWidthFor(340, 3)).toBe(680);
		expect(canvasWidthFor(2000, 2)).toBe(1600);
	});

	it('never returns zero for an unknown ratio or a hidden element', () => {
		expect(canvasWidthFor(340, 0)).toBe(340);
		expect(canvasWidthFor(340, undefined as unknown as number)).toBe(340);
		expect(canvasWidthFor(0, 2)).toBe(1);
	});
});
