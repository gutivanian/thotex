<!--
	RepoPicker — choose one of the user's GitHub repositories: a dropdown
	with a search box (type to filter, arrows to move, Enter to pick, Esc to
	close).
-->
<script lang="ts">
	import { tick } from 'svelte';
	import Icon from './Icon.svelte';
	import type { GithubRepo } from '$lib/api';

	interface Props {
		repos: GithubRepo[];
		/** The chosen repository's full name ("owner/name"). */
		value: string;
		id?: string;
		loading?: boolean;
		placeholder?: string;
	}

	let { repos, value = $bindable(), id = 'repo-picker', loading = false, placeholder = 'Select a repository' }: Props = $props();

	let open = $state(false);
	let query = $state('');
	let active = $state(0);
	let root = $state<HTMLDivElement | null>(null);
	let search = $state<HTMLInputElement | null>(null);
	let list = $state<HTMLUListElement | null>(null);
	/** Fixed position under (or above) the button, so a scrolling dialog never clips it. */
	let place = $state('');

	const POP_HEIGHT = 290;

	function position() {
		const b = root?.querySelector<HTMLButtonElement>('.trigger')?.getBoundingClientRect();
		if (!b) return;
		const below = window.innerHeight - b.bottom;
		const up = below < POP_HEIGHT && b.top > below;
		place = up
			? `left:${b.left}px;width:${b.width}px;bottom:${window.innerHeight - b.top + 4}px`
			: `left:${b.left}px;width:${b.width}px;top:${b.bottom + 4}px`;
	}

	const shown = $derived.by(() => {
		const q = query.trim().toLowerCase();
		return q ? repos.filter((r) => r.full_name.toLowerCase().includes(q)) : repos;
	});
	const chosen = $derived(repos.find((r) => r.full_name === value) ?? null);

	async function show() {
		position();
		open = true;
		query = '';
		active = Math.max(0, shown.findIndex((r) => r.full_name === value));
		await tick();
		search?.focus();
		scrollToActive();
	}

	function hide(refocus = true) {
		open = false;
		if (refocus) root?.querySelector<HTMLButtonElement>('.trigger')?.focus();
	}

	function pick(r: GithubRepo) {
		value = r.full_name;
		hide();
	}

	function scrollToActive() {
		list?.querySelector<HTMLElement>(`[data-index="${active}"]`)?.scrollIntoView({ block: 'nearest' });
	}

	function onKey(e: KeyboardEvent) {
		if (e.key === 'ArrowDown') {
			e.preventDefault();
			active = Math.min(active + 1, shown.length - 1);
			scrollToActive();
		} else if (e.key === 'ArrowUp') {
			e.preventDefault();
			active = Math.max(active - 1, 0);
			scrollToActive();
		} else if (e.key === 'Enter') {
			e.preventDefault();
			if (shown[active]) pick(shown[active]);
		} else if (e.key === 'Escape') {
			// Close only the dropdown, not the dialog around it.
			e.preventDefault();
			e.stopPropagation();
			hide();
		} else if (e.key === 'Tab') {
			hide(false);
		}
	}

	function onDocPointer(e: PointerEvent) {
		if (open && root && !root.contains(e.target as Node)) hide(false);
	}
</script>

<svelte:document onpointerdown={onDocPointer} />
<svelte:window onresize={() => open && position()} onscrollcapture={(e) => { if (open && !(e.target instanceof Node && list?.contains(e.target))) position(); }} />

<div class="picker" bind:this={root}>
	<button
		type="button"
		class="trigger field"
		{id}
		aria-haspopup="listbox"
		aria-expanded={open}
		onclick={() => (open ? hide() : void show())}
		onkeydown={(e) => {
			if ((e.key === 'ArrowDown' || e.key === 'Enter' || e.key === ' ') && !open) {
				e.preventDefault();
				void show();
			}
		}}
	>
		{#if chosen}
			<span class="name" title={chosen.full_name}>{chosen.full_name}</span>
			{#if chosen.private}<span class="pill muted">private</span>{/if}
		{:else}
			<span class="ph">{loading ? 'Loading repositories…' : value || placeholder}</span>
		{/if}
		<Icon name="chevron-down" size={15} />
	</button>
	{#if open}
		<div class="pop" style={place}>
			<div class="search">
				<Icon name="search" size={14} />
				<input
					bind:this={search}
					bind:value={query}
					oninput={() => (active = 0)}
					onkeydown={onKey}
					placeholder="Search repositories"
					aria-label="Search repositories"
					role="combobox"
					aria-expanded="true"
					aria-controls={`${id}-list`}
					aria-activedescendant={shown[active] ? `${id}-opt-${active}` : undefined}
					autocomplete="off"
				/>
			</div>
			<ul bind:this={list} id={`${id}-list`} role="listbox" aria-label="Repositories">
				{#each shown as r, i (r.full_name)}
					<li
						id={`${id}-opt-${i}`}
						role="option"
						data-index={i}
						aria-selected={r.full_name === value}
						class:active={i === active}
						onpointermove={() => (active = i)}
						onclick={() => pick(r)}
						onkeydown={() => {}}
					>
						<span class="name" title={r.full_name}>
							<span class="repo">{r.full_name.split('/').slice(1).join('/')}</span>
							<span class="owner">{r.full_name.split('/')[0]}</span>
						</span>
						{#if r.private}<span class="pill muted">private</span>{/if}
						{#if r.full_name === value}<Icon name="check" size={14} />{/if}
					</li>
				{:else}
					<li class="empty" role="presentation">{loading ? 'Loading…' : repos.length ? 'No match' : 'No repositories'}</li>
				{/each}
			</ul>
		</div>
	{/if}
</div>

<style>
	.picker {
		position: relative;
	}
	.trigger {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		text-align: left;
		cursor: pointer;
	}
	.trigger .name,
	.trigger .ph {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.ph {
		color: var(--c-muted);
	}
	.pop {
		position: fixed;
		z-index: 1000;
		border: 1px solid var(--c-border);
		border-radius: 8px;
		background: var(--c-panel);
		box-shadow: 0 8px 24px rgb(0 0 0 / 0.18);
		overflow: hidden;
	}
	.search {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 0 10px;
		border-bottom: 1px solid var(--c-border);
		color: var(--c-muted);
	}
	.search input {
		flex: 1;
		min-width: 0;
		height: 36px;
		border: none;
		background: none;
		color: var(--c-fg);
		font: inherit;
		font-size: 14px;
		outline: none;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 4px;
		max-height: 240px;
		overflow-y: auto;
	}
	li {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 7px 8px;
		border-radius: 6px;
		font-size: 13px;
		cursor: pointer;
	}
	li .name {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	li .repo,
	li .owner {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	li .repo {
		font-weight: 500;
	}
	li .owner {
		font-size: 11px;
		color: var(--c-muted);
	}
	li.active {
		background: var(--c-raised);
	}
	li[aria-selected='true'] .repo {
		font-weight: 700;
	}
	li.empty {
		color: var(--c-muted);
		cursor: default;
	}
	.pill {
		flex-shrink: 0;
	}
</style>
