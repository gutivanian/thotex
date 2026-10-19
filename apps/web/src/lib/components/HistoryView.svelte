<!-- HistoryView — diff of a saved version against the current file or the previous version. -->
<script lang="ts">
	import Icon from './Icon.svelte';
	import { getVersion } from '$lib/api';
	import { diffLines, diffStats, type DiffLine } from '$lib/diff';
	import type { FileVersion } from '$lib/types';

	interface Props {
		projectId: string;
		version: FileVersion;
		/** The version saved just before this one (same file), if any. */
		previous: FileVersion | null;
		/** Current text of the file (null when it no longer exists). */
		current: string | null;
		canWrite: boolean;
		onRestore: (v: FileVersion) => void;
		onLabel: (v: FileVersion, label: string | null) => void;
		onClose: () => void;
	}

	let { projectId, version, previous, current, canWrite, onRestore, onLabel, onClose }: Props = $props();

	let mode = $state<'current' | 'previous'>('current');
	let text = $state<string | null>(null);
	let prevText = $state<string | null>(null);
	let binary = $state(false);
	let error = $state<string | null>(null);
	let collapse = $state(true);
	let labelDraft = $state('');
	let editingLabel = $state(false);

	$effect(() => {
		const vid = version.id;
		const pid = previous?.id ?? null;
		text = null;
		prevText = null;
		error = null;
		labelDraft = version.label ?? '';
		editingLabel = false;
		void (async () => {
			try {
				const v = await getVersion(projectId, vid);
				if (vid !== version.id) return;
				binary = v.binary;
				text = v.content;
				if (pid) prevText = (await getVersion(projectId, pid)).content;
				else prevText = '';
			} catch (e) {
				error = e instanceof Error ? e.message : String(e);
			}
		})();
	});

	// "current": what restoring would change (current → this version).
	// "previous": what this version changed (previous → this version).
	const lines = $derived.by<DiffLine[]>(() => {
		if (text === null) return [];
		if (mode === 'current') return diffLines(current ?? '', text);
		return diffLines(prevText ?? '', text);
	});
	const stats = $derived(diffStats(lines));

	// Fold long unchanged stretches, keeping 3 lines of context.
	type Row = DiffLine | { kind: 'fold'; count: number; at: number };
	const rows = $derived.by<Row[]>(() => {
		if (!collapse) return lines;
		const out: Row[] = [];
		const keep = new Uint8Array(lines.length);
		lines.forEach((l, i) => {
			if (l.kind !== 'equal') for (let j = Math.max(0, i - 3); j <= Math.min(lines.length - 1, i + 3); j++) keep[j] = 1;
		});
		const allEqual = lines.every((x) => x.kind === 'equal');
		let run = 0;
		lines.forEach((l, i) => {
			if (keep[i] || allEqual) {
				if (run) out.push({ kind: 'fold', count: run, at: i });
				run = 0;
				out.push(l);
			} else run++;
		});
		if (run) out.push({ kind: 'fold', count: run, at: lines.length });
		return out;
	});

	function when(iso: string): string {
		return new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
	}
</script>

<div class="hv">
	<header>
		<div class="meta">
			<span class="title">{version.path}</span>
			<span class="sub">
				{when(version.updated_at)} · {version.user_name || version.user_email || 'Collaborator'}
				{#if version.op === 'delete'} · <span class="pill bad">deleted here</span>{/if}
			</span>
		</div>
		<div class="actions">
			{#if canWrite && !binary}
				<button class="btn primary" onclick={() => onRestore(version)} title="Write this version back as the current file">
					<Icon name="history" size={14} /> Restore this version
				</button>
			{/if}
			<button class="btn" onclick={onClose}><Icon name="arrow-left" size={14} /> Back to editor</button>
		</div>
	</header>

	<div class="bar">
		<div class="seg" role="radiogroup" aria-label="Compare with">
			<button role="radio" aria-checked={mode === 'current'} class:active={mode === 'current'} onclick={() => (mode = 'current')}>vs current file</button>
			<button role="radio" aria-checked={mode === 'previous'} class:active={mode === 'previous'} onclick={() => (mode = 'previous')}>Changes in this version</button>
		</div>
		<span class="stats"><span class="add">+{stats.added}</span> <span class="del">−{stats.removed}</span></span>
		<label class="check"><input type="checkbox" bind:checked={collapse} /> Hide unchanged</label>
		<span class="grow"></span>
		{#if canWrite}
			{#if editingLabel}
				<form
					class="label-form"
					onsubmit={(e) => {
						e.preventDefault();
						onLabel(version, labelDraft.trim() || null);
						editingLabel = false;
					}}
				>
					<input class="field" bind:value={labelDraft} placeholder="e.g. Submitted draft" maxlength="120" aria-label="Version label" />
					<button class="btn" type="submit">Save</button>
				</form>
			{:else}
				<button class="btn ghost" onclick={() => (editingLabel = true)}><Icon name="hash" size={13} /> {version.label ? `Label: ${version.label}` : 'Add label'}</button>
			{/if}
		{/if}
	</div>

	<div class="body">
		{#if error}
			<p class="msg err">{error}</p>
		{:else if text === null}
			<p class="msg">Loading version…</p>
		{:else if binary}
			<p class="msg">Binary file — no text diff. {canWrite ? 'You can still restore it from the file history.' : ''}</p>
		{:else if lines.length > 0 && stats.added === 0 && stats.removed === 0}
			<p class="msg">{mode === 'current' ? 'This version is identical to the current file.' : 'No text changes in this version.'}</p>
		{:else}
			<table class="diff">
				<tbody>
					{#each rows as r, i (i)}
						{#if r.kind === 'fold'}
							<tr class="fold"><td colspan="3"><button onclick={() => (collapse = false)}>⋯ {r.count} unchanged line{r.count === 1 ? '' : 's'}</button></td></tr>
						{:else}
							<tr class={r.kind}>
								<td class="no">{r.oldNo ?? ''}</td>
								<td class="no">{r.newNo ?? ''}</td>
								<td class="code"><span class="sign">{r.kind === 'add' ? '+' : r.kind === 'del' ? '−' : ' '}</span>{r.text}</td>
							</tr>
						{/if}
					{/each}
				</tbody>
			</table>
		{/if}
	</div>
</div>

<style>
	.hv {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
		background: var(--c-panel);
	}
	header {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		padding: var(--space-3) var(--space-4);
		border-bottom: 1px solid var(--c-border);
		background: var(--c-surface);
		flex-wrap: wrap;
	}
	.meta {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.title {
		font-family: var(--font-display);
		font-weight: 600;
		font-size: 16px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.sub {
		font-size: 12px;
		color: var(--c-muted);
	}
	.actions {
		display: flex;
		gap: var(--space-2);
	}
	.bar {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		padding: var(--space-2) var(--space-4);
		border-bottom: 1px solid var(--c-border);
		flex-wrap: wrap;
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
		height: 26px;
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
	.stats {
		font-family: var(--font-mono);
		font-size: 12px;
	}
	.add {
		color: var(--c-success);
	}
	.del {
		color: var(--c-error);
	}
	.check {
		display: flex;
		align-items: center;
		gap: 4px;
		font-size: 12px;
		color: var(--c-muted);
	}
	.grow {
		flex: 1;
	}
	.label-form {
		display: flex;
		gap: var(--space-1);
	}
	.label-form .field {
		height: 30px;
		width: 200px;
	}
	.body {
		flex: 1;
		overflow: auto;
	}
	.msg {
		margin: var(--space-6);
		color: var(--c-muted);
	}
	.msg.err {
		color: var(--c-error);
	}
	.diff {
		width: 100%;
		border-collapse: collapse;
		font-family: var(--font-mono);
		font-size: 12.5px;
		line-height: 1.55;
	}
	.diff td {
		padding: 0 var(--space-2);
		vertical-align: top;
	}
	.no {
		width: 1%;
		min-width: 38px;
		text-align: right;
		color: var(--c-muted);
		user-select: none;
		border-right: 1px solid var(--c-border);
	}
	.code {
		white-space: pre-wrap;
		word-break: break-word;
	}
	.sign {
		display: inline-block;
		width: 1.2em;
		color: var(--c-muted);
		user-select: none;
	}
	tr.add {
		background: var(--c-success-soft);
	}
	tr.add .sign {
		color: var(--c-success);
	}
	tr.del {
		background: var(--c-error-soft);
	}
	tr.del .code {
		text-decoration: line-through;
		text-decoration-color: color-mix(in oklch, var(--c-error) 50%, transparent);
	}
	tr.del .sign {
		color: var(--c-error);
	}
	tr.fold td {
		padding: 2px var(--space-2);
		background: var(--c-surface);
	}
	tr.fold button {
		border: none;
		background: none;
		color: var(--c-primary-text);
		font-family: var(--font-sans);
		font-size: 12px;
	}
</style>
