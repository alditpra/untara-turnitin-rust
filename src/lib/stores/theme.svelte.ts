export type ThemeMode = 'light' | 'dark';

const THEME_STORAGE_KEY = 'lppm_turnitin_theme_v1';

class ThemeStore {
	mode = $state<ThemeMode>('light');

	get isDark(): boolean {
		return this.mode === 'dark';
	}

	init(): void {
		if (typeof window === 'undefined') return;
		const saved = localStorage.getItem(THEME_STORAGE_KEY);
		if (saved === 'light' || saved === 'dark') {
			this.apply(saved, false);
		} else {
			const prefersDark = window.matchMedia('(prefers-color-scheme: dark)').matches;
			this.apply(prefersDark ? 'dark' : 'light', false);
		}

		const mq = window.matchMedia('(prefers-color-scheme: dark)');
		mq.addEventListener('change', (e) => {
			if (!localStorage.getItem(THEME_STORAGE_KEY)) {
				this.apply(e.matches ? 'dark' : 'light', false);
			}
		});
	}

	toggle(): void {
		this.apply(this.mode === 'dark' ? 'light' : 'dark', true);
	}

	private apply(next: ThemeMode, persist: boolean): void {
		this.mode = next;
		if (typeof document !== 'undefined') {
			document.documentElement.dataset.theme = next;
			document.documentElement.style.colorScheme = next;
			const color = next === 'dark' ? '#0b0c0f' : '#f5f6f8';
			document.querySelectorAll('meta[name="theme-color"]').forEach((meta) => {
				meta.setAttribute('content', color);
			});
		}
		if (persist && typeof localStorage !== 'undefined') {
			localStorage.setItem(THEME_STORAGE_KEY, next);
		}
	}
}

export const theme = new ThemeStore();
