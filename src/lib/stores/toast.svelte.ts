export type ToastVariant = 'success' | 'error' | 'warning' | 'info';

export interface ToastItem {
	id: string;
	title: string;
	description?: string;
	detailCode?: string;
	variant: ToastVariant;
	duration: number;
}

class ToastStore {
	items = $state<ToastItem[]>([]);
	private timers = new Map<string, { timeoutId: number; remaining: number; startedAt: number }>();
	private isPaused = false;

	constructor() {
		if (typeof document !== 'undefined') {
			document.addEventListener('visibilitychange', () => {
				if (document.hidden) {
					this.pauseAll();
				} else {
					this.resumeAll();
				}
			});
		}
	}

	private schedule(item: ToastItem) {
		if (typeof window === 'undefined' || item.duration <= 0) return;
		const timeoutId = window.setTimeout(() => this.dismiss(item.id), item.duration);
		this.timers.set(item.id, {
			timeoutId,
			remaining: item.duration,
			startedAt: Date.now()
		});
	}

	pauseAll() {
		if (this.isPaused || typeof window === 'undefined') return;
		this.isPaused = true;
		for (const [id, timer] of this.timers.entries()) {
			window.clearTimeout(timer.timeoutId);
			const elapsed = Date.now() - timer.startedAt;
			this.timers.set(id, {
				...timer,
				remaining: Math.max(800, timer.remaining - elapsed)
			});
		}
	}

	resumeAll() {
		if (!this.isPaused || typeof window === 'undefined') return;
		this.isPaused = false;
		for (const [id, timer] of this.timers.entries()) {
			const timeoutId = window.setTimeout(() => this.dismiss(id), timer.remaining);
			this.timers.set(id, {
				...timer,
				timeoutId,
				startedAt: Date.now()
			});
		}
	}

	push(
		variant: ToastVariant,
		title: string,
		description?: string,
		duration = 4200,
		detailCode?: string
	): string {
		const id = `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
		const item: ToastItem = { id, title, description, detailCode, variant, duration };
		this.items = [item, ...this.items].slice(0, 4);
		if (!this.isPaused) {
			this.schedule(item);
		}
		return id;
	}

	dismiss(id: string) {
		const timer = this.timers.get(id);
		if (timer && typeof window !== 'undefined') {
			window.clearTimeout(timer.timeoutId);
		}
		this.timers.delete(id);
		this.items = this.items.filter((t) => t.id !== id);
	}

	success(title: string, description?: string) {
		return this.push('success', title, description);
	}

	error(title: string, description?: string, detailCode?: string) {
		return this.push('error', title, description, detailCode ? 9000 : 5500, detailCode);
	}

	warning(title: string, description?: string) {
		return this.push('warning', title, description, 5000);
	}

	info(title: string, description?: string) {
		return this.push('info', title, description);
	}
}

export const toast = new ToastStore();
