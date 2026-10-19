<!--
	Menu — accessible dropdown menu (menu button pattern).
	Items: actions, checkable items, section headings, separators, and one level
	of submenus. Arrow keys move, Enter/Space activate, Escape closes.
-->
<script lang="ts" module>
	import type { IconName } from './Icon.svelte';

	export type MenuItem =
		| { kind?: 'item'; label: string; icon?: IconName; shortcut?: string; checked?: boolean; disabled?: boolean; hint?: string; onSelect?: () => void; submenu?: MenuItem[] }
		| { kind: 'separator' }
		| { kind: 'heading'; label: string };
</script>

<script lang="ts">
	import type { Snippet } from 'svelte';
	import Icon from './Icon.svelte';

	interface Props {
		items: MenuItem[];
		/** Trigger contents. */
		trigger: Snippet;
		label: string;
		align?: 'start' | 'end';
		triggerClass?: string;
		/** Open when the pointer enters while a sibling menubar menu is open. */
		menubar?: { active: string | null; id: string; set: (id: string | null) => void };
		disabled?: boolean;
		title?: string;
	}

	let { items, trigger, label, align = 'start', triggerClass = 'btn ghost', menubar, disabled = false, title }: Props = $props();

	let localOpen = $state(false);
	const open = $derived(menubar ? menubar.active === menubar.id : localOpen);
	let root = $state<HTMLDivElement | null>(null);
	let list = $state<HTMLDivElement | null>(null);
	let subOpen = $state<number | null>(null);

	function setOpen(v: boolean) {
		if (menubar) menubar.set(v ? menubar.id : null);
		else localOpen = v;
		if (!v) subOpen = null;
	}

	function focusables(container: HTMLElement | null): HTMLElement[] {
		return container ? [...container.querySelectorAll<HTMLElement>(':scope > [role^="menuitem"]:not([aria-disabled="true"])')] : [];
	}

	$effect(() => {
		if (!open) return;
		queueMicrotask(() => focusables(list)[0]?.focus());
		const onDoc = (e: PointerEvent) => {
			if (root && !root.contains(e.target as Node)) setOpen(false);
		};
		document.addEventListener('pointerdown', onDoc, true);
		return () => document.removeEventListener('pointerdown', onDoc, true);
	});

	function activate(item: MenuItem, idx: number) {
		if (item.kind === 'separator' || item.kind === 'heading' || item.disabled) return;
		if (item.submenu) {
			// Open, never toggle: hovering already opened it, so a toggling
			// click would close the submenu the user is reaching for.
			subOpen = idx;
			return;
		}
		setOpen(false);
		item.onSelect?.();
	}

	function onKey(e: KeyboardEvent, container: HTMLElement | null, isSub = false) {
		const els = focusables(container);
		const i = els.indexOf(document.activeElement as HTMLElement);
		if (e.key === 'ArrowDown') {
			e.preventDefault();
			els[(i + 1) % els.length]?.focus();
		} else if (e.key === 'ArrowUp') {
			e.preventDefault();
			els[(i - 1 + els.length) % els.length]?.focus();
		} else if (e.key === 'Home') {
			e.preventDefault();
			els[0]?.focus();
		} else if (e.key === 'End') {
			e.preventDefault();
			els[els.length - 1]?.focus();
		} else if (e.key === 'Escape') {
			e.preventDefault();
			e.stopPropagation();
			if (isSub) {
				subOpen = null;
				focusables(list)[0]?.focus();
			} else {
				setOpen(false);
				root?.querySelector<HTMLElement>('.menu-trigger')?.focus();
			}
		} else if (e.key === 'ArrowLeft' && isSub) {
			e.preventDefault();
			subOpen = null;
		} else if (e.key === 'Tab') {
			setOpen(false);
		}
	}
</script>

<div class="menu-root" bind:this={root}>
	<button
		type="button"
		class={`menu-trigger ${triggerClass}`}
		class:open
		aria-haspopup="menu"
		aria-expanded={open}
		aria-label={label}
		{title}
		{disabled}
		onclick={() => setOpen(!open)}
		onpointerenter={() => {
			if (menubar && menubar.active && menubar.active !== menubar.id) menubar.set(menubar.id);
		}}
		onkeydown={(e) => {
			if (e.key === 'ArrowDown' && !open) {
				e.preventDefault();
				setOpen(true);
			}
		}}
	>
		{@render trigger()}
	</button>

	{#if open}
		<div class="menu" class:end={align === 'end'} role="menu" aria-label={label} tabindex="-1" bind:this={list} onkeydown={(e) => onKey(e, list)}>
			{#each items as item, idx (idx)}
				{#if item.kind === 'separator'}
					<div class="sep" role="separator"></div>
				{:else if item.kind === 'heading'}
					<div class="heading" role="presentation">{item.label}</div>
				{:else}
					<button
						type="button"
						role={item.checked !== undefined ? 'menuitemcheckbox' : 'menuitem'}
						aria-checked={item.checked !== undefined ? item.checked : undefined}
						aria-disabled={item.disabled ? 'true' : undefined}
						aria-haspopup={item.submenu ? 'menu' : undefined}
						aria-expanded={item.submenu ? subOpen === idx : undefined}
						class="item"
						class:disabled={item.disabled}
						onclick={() => activate(item, idx)}
						onkeydown={(e) => {
							if (item.submenu && e.key === 'ArrowRight') {
								e.preventDefault();
								subOpen = idx;
								queueMicrotask(() => {
									const sub = list?.querySelector<HTMLElement>(`[data-sub="${idx}"]`);
									focusables(sub ?? null)[0]?.focus();
								});
							}
						}}
						onpointerenter={() => {
							if (item.submenu) subOpen = idx;
							else if (subOpen !== null) subOpen = null;
						}}
					>
						<span class="check" aria-hidden="true">
							{#if item.checked}<Icon name="check" size={14} />{:else if item.icon}<Icon name={item.icon} size={15} />{/if}
						</span>
						<span class="label">
							{item.label}
							{#if item.hint}<span class="hint">{item.hint}</span>{/if}
						</span>
						{#if item.shortcut}<span class="shortcut">{item.shortcut}</span>{/if}
						{#if item.submenu}<Icon name="chevron-right" size={14} />{/if}
					</button>
					{#if item.submenu && subOpen === idx}
						{@const sub = item.submenu}
						<div class="menu submenu" role="menu" tabindex="-1" aria-label={item.label} data-sub={idx} onkeydown={(e) => onKey(e, e.currentTarget as HTMLElement, true)}>
							{#each sub as s, j (j)}
								{#if s.kind === 'separator'}
									<div class="sep" role="separator"></div>
								{:else if s.kind === 'heading'}
									<div class="heading" role="presentation">{s.label}</div>
								{:else}
									<button
										type="button"
										role={s.checked !== undefined ? 'menuitemcheckbox' : 'menuitem'}
										aria-checked={s.checked !== undefined ? s.checked : undefined}
										aria-disabled={s.disabled ? 'true' : undefined}
										class="item"
										class:disabled={s.disabled}
										onclick={() => {
											if (s.disabled) return;
											setOpen(false);
											s.onSelect?.();
										}}
									>
										<span class="check" aria-hidden="true">
											{#if s.checked}<Icon name="check" size={14} />{:else if s.icon}<Icon name={s.icon} size={15} />{/if}
										</span>
										<span class="label">{s.label}</span>
										{#if s.shortcut}<span class="shortcut">{s.shortcut}</span>{/if}
									</button>
								{/if}
							{/each}
						</div>
					{/if}
				{/if}
			{/each}
		</div>
	{/if}
</div>

<style>
	.menu-root {
		position: relative;
		display: inline-flex;
	}
	.menu-trigger.open {
		background: var(--c-raised);
	}
	.menu {
		position: absolute;
		top: calc(100% + 4px);
		left: 0;
		z-index: var(--z-menu);
		min-width: 220px;
		/* No overflow clipping: submenus are positioned outside the box. */
		padding: var(--space-1);
		background: var(--c-panel);
		border: 1px solid var(--c-border);
		border-radius: var(--radius-lg);
		box-shadow: var(--shadow-lg);
		color: var(--c-fg);
		animation: pop var(--duration-fast) var(--ease-out);
	}
	.menu.end {
		left: auto;
		right: 0;
	}
	.submenu {
		position: absolute;
		top: auto;
		left: calc(100% - 4px);
		margin-top: -36px;
	}
	.menu.end .submenu {
		left: auto;
		right: calc(100% - 4px);
	}
	@keyframes pop {
		from {
			opacity: 0;
			transform: translateY(-4px);
		}
	}
	.item {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		min-height: 32px;
		padding: 0 var(--space-2);
		border: none;
		border-radius: var(--radius-md);
		background: transparent;
		text-align: left;
		font-size: 13px;
	}
	.item:hover,
	.item:focus-visible,
	.item[aria-expanded='true'] {
		background: var(--c-raised);
		outline: none;
	}
	.item.disabled {
		opacity: 0.45;
		cursor: default;
	}
	.check {
		width: 16px;
		display: inline-flex;
		color: var(--c-primary-text);
	}
	.label {
		flex: 1;
		display: flex;
		flex-direction: column;
		line-height: 1.25;
		padding: 0.35rem 0;
	}
	.hint {
		font-size: 11.5px;
		color: var(--c-muted);
	}
	.shortcut {
		font-family: var(--font-mono);
		font-size: 11px;
		color: var(--c-muted);
	}
	.sep {
		height: 1px;
		margin: var(--space-1) var(--space-1);
		background: var(--c-border);
	}
	.heading {
		padding: var(--space-2) var(--space-2) var(--space-1);
		font-size: 11px;
		font-weight: 600;
		letter-spacing: 0.06em;
		text-transform: uppercase;
		color: var(--c-muted);
	}
	@media (pointer: coarse) {
		.item {
			min-height: 40px;
		}
	}
</style>
