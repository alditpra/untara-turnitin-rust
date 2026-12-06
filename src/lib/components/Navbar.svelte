<script lang="ts">
	import {
		FileText,
		Plus,
		Inbox,
		AlertCircle,
		History,
		RefreshCw,
		LogOut,
		UserPen,
		Moon,
		Check,
		type LucideIcon
	} from '@lucide/svelte';
	import { portal } from '#lib/stores/portal.svelte';
	import { theme } from '#lib/stores/theme.svelte';
	import type { StaffTab, StudentTab } from '#lib/types';
	import { formatRefreshClock, isTicketWaitingStudent } from '#lib/utils/format';
	import ThemeSwitch from '#lib/components/ThemeSwitch.svelte';
	import Avatar from '#lib/components/ui/Avatar.svelte';
	import Menu, { type MenuItem } from '#lib/components/ui/Menu.svelte';

	interface NavItem<T extends string> {
		id: T;
		label: string;
		short: string;
		icon: LucideIcon;
		badge: number;
	}

	let maxChecks = $derived(portal.settings?.maksCekPerTiket ?? 3);
	let refreshClock = $derived(formatRefreshClock(portal.lastRefreshedAt));

	let studentNav = $derived<NavItem<StudentTab>[]>([
		{
			id: 'dokumen',
			label: 'Dokumen',
			short: 'Dokumen',
			icon: FileText,
			badge: portal.tickets.filter((t) => isTicketWaitingStudent(t, maxChecks)).length
		},
		{ id: 'ajukan', label: 'Ajukan', short: 'Ajukan', icon: Plus, badge: 0 }
	]);

	let staffNav = $derived<NavItem<StaffTab>[]>([
		{
			id: 'antrean',
			label: 'Antrean',
			short: 'Antrean',
			icon: Inbox,
			badge: portal.tickets.filter((t) => t.status === 'Menunggu' || t.status === 'Diproses').length
		},
		{
			id: 'perbaikan',
			label: 'Perbaikan',
			short: 'Perbaikan',
			icon: AlertCircle,
			badge: portal.tickets.filter((t) => isTicketWaitingStudent(t, maxChecks)).length
		},
		{ id: 'riwayat', label: 'Riwayat', short: 'Riwayat', icon: History, badge: 0 }
	]);

	let nav = $derived(portal.role === 'staff' ? staffNav : portal.role === 'student' ? studentNav : null);
	let activeTab = $derived(portal.role === 'staff' ? portal.staffTab : portal.studentTab);
	let isDemo = $derived(Boolean(portal.idToken?.startsWith('DEMO_TOKEN:')));

	function setTab(id: string) {
		if (portal.role === 'staff') portal.staffTab = id as StaffTab;
		else portal.studentTab = id as StudentTab;
	}

	let accountSub = $derived(
		portal.role === 'staff'
			? 'Admin LPPM'
			: portal.role === 'student' && portal.profile
				? `${portal.profile.nim} · ${portal.profile.prodi}`
				: (portal.user?.email ?? '')
	);

	let accountItems = $derived.by(() => {
		const items: MenuItem[] = [
			{ header: true, label: portal.user?.name ?? 'Akun', description: accountSub }
		];
		if (portal.role !== 'onboarding') {
			items.push({
				label: 'Muat ulang data',
				icon: RefreshCw,
				disabled: portal.isRefreshing,
				onSelect: () => void portal.refresh()
			});
		}
		if (portal.role === 'student') {
			items.push({
				label: 'Edit profil',
				icon: UserPen,
				onSelect: () => (portal.profileSheetOpen = true)
			});
		}
		items.push({
			label: 'Mode gelap',
			icon: Moon,
			checked: theme.isDark,
			onSelect: () => theme.toggle()
		});
		items.push({
			label: 'Keluar',
			icon: LogOut,
			danger: true,
			separated: true,
			onSelect: () => portal.logout()
		});
		return items;
	});

	// Sliding indicator for desktop tabs: measured from the active button
	let tabsEl: HTMLDivElement | undefined = $state();
	let tabRefs: HTMLButtonElement[] = $state([]);

	function measureThumb() {
		if (!tabsEl || !nav) return;
		const idx = nav.findIndex((n) => n.id === activeTab);
		const el = tabRefs[idx];
		if (!el) return;
		tabsEl.style.setProperty('--tab-x', `${el.offsetLeft}px`);
		tabsEl.style.setProperty('--tab-w', `${el.offsetWidth}px`);
	}

	$effect(() => {
		if (!nav || !tabsEl) return;
		void nav.length;
		void nav.map((n) => n.badge).join();
		void activeTab;
		void isDemo;
		queueMicrotask(measureThumb);
		const ro = new ResizeObserver(measureThumb);
		ro.observe(tabsEl);
		document.fonts?.ready.then(measureThumb).catch(() => {});
		return () => ro.disconnect();
	});
</script>

<header class="topbar">
	<div class="topbar-inner">
		<div class="brand">
			<span class="brand-mark" aria-hidden="true">
				<Check size={16} strokeWidth={3.2} />
			</span>
			<span class="brand-text">
				<span class="brand-name">Turnitin</span>
				<span class="brand-sub">LPPM UNTARA</span>
			</span>
			{#if isDemo}
				<span class="demo-chip">Demo</span>
			{/if}
		</div>

		{#if nav}
			<div class="tabs" role="tablist" bind:this={tabsEl}>
				<span class="tab-thumb" aria-hidden="true"></span>
				{#each nav as item, i (item.id)}
					<button
						type="button"
						role="tab"
						aria-selected={activeTab === item.id}
						class="tab"
						class:active={activeTab === item.id}
						bind:this={tabRefs[i]}
						onclick={() => setTab(item.id)}
					>
						<item.icon size={15}></item.icon>
						<span>{item.label}</span>
						{#if item.badge > 0}
							<span class="tab-count tnum" class:warn={item.id === 'perbaikan'}>{item.badge}</span>
						{/if}
					</button>
				{/each}
			</div>
		{/if}

		<div class="actions">
			{#if portal.role === 'staff'}
				<button
					type="button"
					class="btn btn-ghost btn-icon"
					title={refreshClock ? `Muat ulang · terakhir ${refreshClock}` : 'Muat ulang data'}
					aria-label="Muat ulang data"
					disabled={portal.isRefreshing}
					onclick={() => void portal.refresh()}
				>
					<RefreshCw size={17} class={portal.isRefreshing ? 'spin' : ''} />
				</button>
			{/if}
			<div class="theme-slot">
				<ThemeSwitch />
			</div>
			<Menu label="Menu akun" btnClass="account-btn pressable" items={accountItems}>
				{#snippet trigger()}
					<Avatar name={portal.user?.name ?? ''} src={portal.user?.picture ?? null} size={32} />
				{/snippet}
			</Menu>
		</div>
	</div>
</header>

{#if nav}
	<nav class="tabbar" aria-label="Navigasi utama">
		{#each nav as item (item.id)}
			<button
				type="button"
				class="tab"
				class:active={activeTab === item.id}
				aria-current={activeTab === item.id ? 'page' : undefined}
				onclick={() => setTab(item.id)}
			>
				<span class="tab-icon" class:warn={item.id === 'perbaikan'}>
					<item.icon size={22} strokeWidth={activeTab === item.id ? 2.4 : 2}></item.icon>
					{#if item.badge > 0}
						<span class="tab-badge tnum">{item.badge}</span>
					{/if}
				</span>
				<span class="tab-label">{item.short}</span>
			</button>
		{/each}
	</nav>
{/if}

<style>
	.topbar {
		position: sticky;
		top: 0;
		z-index: 50;
		padding-top: env(safe-area-inset-top, 0px);
		background-color: color-mix(in srgb, var(--bg-canvas) 82%, transparent);
		-webkit-backdrop-filter: saturate(180%) blur(14px);
		backdrop-filter: saturate(180%) blur(14px);
		border-bottom: 1px solid var(--line);
	}

	.topbar-inner {
		max-width: var(--container-max);
		margin: 0 auto;
		height: var(--topbar-h);
		padding: 0 var(--page-x);
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
	}

	.brand {
		display: flex;
		align-items: center;
		gap: 9px;
		min-width: 0;
	}

	.brand-mark {
		width: 30px;
		height: 30px;
		border-radius: 9px;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		background-color: var(--primary);
		color: #fff;
		flex-shrink: 0;
		box-shadow: var(--shadow-xs);
	}

	.brand-text {
		display: flex;
		flex-direction: column;
		line-height: 1.1;
	}

	.brand-name {
		font-size: 0.933rem;
		font-weight: 700;
		letter-spacing: -0.01em;
	}

	.brand-sub {
		font-size: 0.667rem;
		font-weight: 600;
		letter-spacing: 0.08em;
		color: var(--text-3);
		margin-top: 2px;
	}

	.demo-chip {
		padding: 2px 7px;
		border-radius: var(--radius-full);
		font-size: 0.667rem;
		font-weight: 700;
		letter-spacing: 0.04em;
		text-transform: uppercase;
		color: var(--text-3);
		background-color: var(--bg-muted);
	}

	/* Desktop tabs */
	.tabs {
		display: none;
		position: relative;
		align-items: center;
		gap: 2px;
		padding: 3px;
		background-color: var(--bg-subtle);
		border-radius: 12px;
	}

	.tab-thumb {
		position: absolute;
		top: 3px;
		bottom: 3px;
		left: 0;
		width: var(--tab-w, 0px);
		transform: translateX(var(--tab-x, 0px));
		border-radius: 9px;
		background-color: var(--bg-surface);
		box-shadow: var(--shadow-sm);
		transition:
			transform 220ms var(--ease-spring),
			width 220ms var(--ease-spring);
		pointer-events: none;
	}

	.tab {
		position: relative;
		z-index: 1;
		display: inline-flex;
		align-items: center;
		gap: 7px;
		height: 34px;
		padding: 0 12px;
		border: none;
		border-radius: 9px;
		background: transparent;
		color: var(--text-2);
		font-size: 0.933rem;
		font-weight: 600;
		white-space: nowrap;
		transition:
			color var(--dur-base) ease,
			transform 130ms var(--ease-out);
	}

	.tab:active:not(:disabled) {
		transform: scale(0.97);
	}

	.tab.active {
		color: var(--text-1);
	}

	@media (hover: hover) and (pointer: fine) {
		.tab:not(.active):hover {
			color: var(--text-1);
		}
	}

	.tab-count {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		min-width: 19px;
		height: 19px;
		padding: 0 6px;
		border-radius: var(--radius-full);
		font-size: 0.733rem;
		font-weight: 700;
		color: var(--st-processing);
		background: var(--st-processing-bg);
	}

	.tab-count.warn {
		color: var(--st-fix);
		background: var(--st-fix-bg);
	}

	.actions {
		display: flex;
		align-items: center;
		gap: 6px;
	}

	.theme-slot {
		display: none;
	}

	/* Passed to <Menu> via a class string, so it must be global to receive these styles */
	:global(.account-btn) {
		width: 36px;
		height: 36px;
		padding: 0;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		border: 2px solid var(--bg-surface);
		border-radius: 50%;
		background: transparent;
		box-shadow: 0 0 0 1px var(--line-strong);
	}

	@media (hover: hover) and (pointer: fine) {
		:global(.account-btn:hover) {
			box-shadow: 0 0 0 1px var(--text-3);
		}
	}

	/* Mobile bottom tab bar */
	.tabbar {
		position: fixed;
		bottom: 0;
		left: 0;
		right: 0;
		z-index: 50;
		display: grid;
		grid-auto-flow: column;
		grid-auto-columns: 1fr;
		height: calc(var(--tabbar-h) + env(safe-area-inset-bottom, 0px));
		padding-bottom: env(safe-area-inset-bottom, 0px);
		background-color: color-mix(in srgb, var(--bg-surface) 88%, transparent);
		-webkit-backdrop-filter: saturate(180%) blur(16px);
		backdrop-filter: saturate(180%) blur(16px);
		border-top: 1px solid var(--line);
	}

	.tabbar .tab {
		flex-direction: column;
		gap: 3px;
		height: auto;
		padding: 6px 4px;
		border-radius: 0;
	}

	.tab-icon {
		position: relative;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 48px;
		height: 28px;
		border-radius: var(--radius-full);
		color: var(--text-3);
		transition:
			background-color var(--dur-base) ease,
			color var(--dur-base) ease;
	}

	.tabbar .tab.active .tab-icon {
		background-color: var(--primary-soft);
		color: var(--primary);
	}

	.tab-label {
		font-size: 0.733rem;
		font-weight: 600;
		color: var(--text-3);
		line-height: 1;
		transition: color var(--dur-base) ease;
	}

	.tabbar .tab.active .tab-label {
		color: var(--text-1);
	}

	.tab-badge {
		position: absolute;
		top: -4px;
		right: 4px;
		min-width: 17px;
		height: 17px;
		padding: 0 4px;
		border-radius: var(--radius-full);
		background-color: var(--primary);
		color: #fff;
		font-size: 0.667rem;
		font-weight: 700;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		border: 2px solid var(--bg-surface);
	}

	.tab-icon.warn .tab-badge {
		background-color: var(--st-fix);
	}

	@media (min-width: 900px) {
		.tabs {
			display: inline-flex;
		}

		.theme-slot {
			display: block;
		}

		.tabbar {
			display: none;
		}
	}
</style>
