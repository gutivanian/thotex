<!--
	HistoryPanel — three kinds of history: ThoTeX (saved versions of the open
	file or the whole project; diff, label, restore), GitHub (commits on the
	linked repository) and Git (commits in the project's own repository).
-->
<script lang="ts">
	import Icon from './Icon.svelte';
	import CommitHistory from './CommitHistory.svelte';
	import { listVersions } from '$lib/api';
	import type { FileVersion } from '$lib/types';

	interface Props {
		projectId: string;
		activePath: string | null;
		selectedId: string | null;
		/** Bumped by the parent to force a reload (after save / restore). */
		refreshKey: number;
		onSelect: (v: FileVersion, list: FileVersion[]) => void;
		onClose: () => void;
		/** Project file paths (GitHub / Git tabs open changed files). */
		filePaths?: string[];
		onOpenFile?: (path: string) => void;
		/** Open Version control (connect or link GitHub). */
		onVersionControl?: () => void;
		/** GitHub / Git tabs: may restore the project to a commit. */
		canWrite?: boolean;
		/** Save pending edits before a restore. */
		beforeSync?: () => Promise<void>;
		/** Project files changed (restored to a commit). */
		onRestored?: () => void;
	}

	let {
		projectId,
		activePath,
		selectedId,
		refreshKey,
		onSelect,
		onClose,
		filePaths = [],
		onOpenFile = () => {},
		onVersionControl = () => {},
		canWrite = false,
		beforeSync,
		onRestored = () => {}
	}: Props = $props();

	type Kind = 'thotex' | 'github' | 'git';
	const KIND_KEY = 'thotex_history_tab';
	function rememberedKind(): Kind {
		try {
			const k = localStorage.getItem(KIND_KEY);
			return k === 'github' || k === 'git' ? k : 'thotex';
		} catch {
			return 'thotex';
		}
	}
	let kind = $state<Kind>(rememberedKind());
	let commitsKey = $state(0);

	function pickKind(k: Kind) {
		kind = k;
		try {
			localStorage.setItem(KIND_KEY, k);
		} catch {
			/* storage unavailable */
		}
	}

	let scope = $state<'file' | 'all'>('file');
	let versions = $state<FileVersion[]>([]);
	let loading = $state(false);
	let error = $state<string | null>(null);
	let labelsOnly = $state(false);

	async function load() {
		const path = scope === 'file' ? activePath : null;
		if (scope === 'file' && !path) {
			versions = [];
			return;
		}
		loading = true;
		error = null;
		try {
			versions = await listVersions(projectId, path ?? undefined);
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			loading = false;
		}
	}

	$effect(() => {
		void [scope, activePath, refreshKey];
		void load();
	});

	const shown = $derived(labelsOnly ? versions.filter((v) => v.label) : versions);

	const groups = $derived.by(() => {
		const out: { day: string; items: FileVersion[] }[] = [];
		for (const v of shown) {
			const day = new Date(v.updated_at).toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' });
			const g = out[out.length - 1];
			if (g && g.day === day) g.items.push(v);
			else out.push({ day, items: [v] });
		}
		return out;
	});

	function time(iso: string): string {
		return new Date(iso).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
	}

	function who(v: FileVersion): string {
		return v.user_name || v.user_email || 'Collaborator';
	}
</script>

<div class="panel">
	<div class="head">
		<span class="title">History</span>
		<button class="icon-btn" title="Refresh" aria-label="Refresh history" onclick={() => (kind === 'thotex' ? void load() : (commitsKey += 1))}><Icon name="refresh" size={15} /></button>
		<button class="icon-btn" aria-label="Close history" onclick={onClose}><Icon name="x" /></button>
	</div>
	<div class="kinds" role="tablist" aria-label="History type">
		<button role="tab" aria-selected={kind === 'thotex'} class:active={kind === 'thotex'} onclick={() => pickKind('thotex')}>ThoTeX</button>
		<button role="tab" aria-selected={kind === 'github'} class:active={kind === 'github'} onclick={() => pickKind('github')}>GitHub</button>
		<button role="tab" aria-selected={kind === 'git'} class:active={kind === 'git'} onclick={() => pickKind('git')}>Git</button>
	</div>
	{#if kind !== 'thotex'}
		<CommitHistory {kind} {projectId} refreshKey={refreshKey + commitsKey} {filePaths} {onOpenFile} {onVersionControl} {canWrite} {beforeSync} {onRestored} />
	{:else}
	<div class="controls">
		<div class="seg" role="radiogroup" aria-label="History scope">
			<button role="radio" aria-checked={scope === 'file'} class:active={scope === 'file'} onclick={() => (scope = 'file')}>This file</button>
			<button role="radio" aria-checked={scope === 'all'} class:active={scope === 'all'} onclick={() => (scope = 'all')}>All files</button>
		</div>
		<label class="check"><input type="checkbox" bind:checked={labelsOnly} /> Labels only</label>
	</div>
	<div class="list">
		{#if scope === 'file' && !activePath}
			<p class="hint">Open a file to see its history.</p>
		{:else if loading && versions.length === 0}
			<p class="hint">Loading…</p>
		{:else if error}
			<p class="err">{error}</p>
		{:else if shown.length === 0}
			<p class="hint">{labelsOnly ? 'No labelled versions yet.' : 'No history yet. Versions are saved automatically as you edit.'}</p>
		{:else}
			{#each groups as g (g.day)}
				<div class="day">{g.day}</div>
				{#each g.items as v (v.id)}
					<button class="item" class:active={v.id === selectedId} onclick={() => onSelect(v, versions)}>
						<span class="row1">
							<span class="time">{time(v.updated_at)}</span>
							{#if v.op === 'delete'}<span class="pill bad">deleted</span>{/if}
							{#if v.label}<span class="label"><Icon name="hash" size={11} /> {v.label}</span>{/if}
						</span>
						{#if scope === 'all'}<span class="path mono">{v.path}</span>{/if}
						<span class="who"><span class="dot" aria-hidden="true"></span>{who(v)}</span>
					</button>
				{/each}
			{/each}
		{/if}
	</div>
	{/if}
</div>

<style>
	.panel {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
	}
	.kinds {
		display: grid;
		grid-template-columns: repeat(3, 1fr);
		gap: 4px;
		margin: var(--space-2) var(--space-3) 0;
		padding: 3px;
		border-radius: 8px;
		background: var(--c-raised);
		flex-shrink: 0;
	}
	.kinds button {
		height: 28px;
		border: none;
		border-radius: 6px;
		background: none;
		color: var(--c-muted);
		font: inherit;
		font-size: 13px;
		font-weight: 500;
		cursor: pointer;
	}
	.kinds button.active {
		background: var(--c-panel);
		color: var(--c-fg);
		box-shadow: 0 1px 2px rgb(0 0 0 / 0.12);
	}
	.kinds button:focus-visible {
		outline: 2px solid var(--c-ring);
		outline-offset: 1px;
	}
	.head {
		display: flex;
		align-items: center;
		height: var(--toolbar-h);
		padding: 0 var(--space-2) 0 var(--space-3);
		border-bottom: 1px solid var(--c-border);
	}
	.title {
		flex: 1;
		font-family: var(--font-display);
		font-weight: 600;
		font-size: 15px;
	}
	.controls {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		border-bottom: 1px solid var(--c-border);
	}
	.seg {
		display: inline-flex;
		padding: 2px;
		gap: 2px;
		border-radius: var(--radius-md);
		background: var(--c-surface);
		border: 1px solid var(--c-border);
	}
	.seg button {
		white-space: nowrap;
		height: 24px;
		padding: 0 var(--space-2);
		border: none;
		border-radius: var(--radius-sm);
		background: none;
		color: var(--c-muted);
		font-size: 12px;
		font-weight: 500;
	}
	.seg button.active {
		background: var(--c-panel);
		color: var(--c-fg);
		box-shadow: var(--shadow-sm);
	}
	.check {
		display: flex;
		align-items: center;
		gap: 4px;
		font-size: 12px;
		color: var(--c-muted);
	}
	.list {
		flex: 1;
		overflow-y: auto;
		padding: var(--space-1) var(--space-2) var(--space-3);
	}
	.hint,
	.err {
		margin: var(--space-3) var(--space-1);
		font-size: 12.5px;
		color: var(--c-muted);
	}
	.err {
		color: var(--c-error);
	}
	.day {
		position: sticky;
		top: 0;
		padding: var(--space-2) var(--space-1) var(--space-1);
		background: var(--c-panel);
		font-size: 11px;
		font-weight: 600;
		letter-spacing: 0.05em;
		text-transform: uppercase;
		color: var(--c-muted);
	}
	.item {
		position: relative;
		display: flex;
		flex-direction: column;
		gap: 2px;
		width: 100%;
		padding: var(--space-2) var(--space-3);
		margin-bottom: 2px;
		border: 1px solid transparent;
		border-radius: var(--radius-md);
		background: none;
		text-align: left;
	}
	.item:hover {
		background: var(--c-raised);
	}
	.item.active {
		background: var(--c-primary-soft);
		border-color: var(--c-primary);
	}
	.row1 {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.time {
		font-weight: 600;
		font-size: 13px;
	}
	.label {
		display: inline-flex;
		align-items: center;
		gap: 2px;
		padding: 0 6px;
		border-radius: var(--radius-full);
		background: var(--c-accent-soft);
		color: var(--c-accent-text);
		font-size: 11px;
		font-weight: 600;
	}
	.path {
		font-size: 11.5px;
		color: var(--c-fg);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.who {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: 12px;
		color: var(--c-muted);
	}
	.dot {
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: var(--c-secondary);
	}
</style>
