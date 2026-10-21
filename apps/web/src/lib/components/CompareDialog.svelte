<!--
	CompareDialog — a PDF of the main document with the changes since an
	earlier point marked (latexdiff): a labelled version, a time, or a branch.
-->
<script lang="ts">
	import Modal from './Modal.svelte';
	import { ApiError, createDiff, fetchExport, listBranches, listVersions, saveBlob, waitForBuild, type Branch } from '$lib/api';
	import type { FileVersion } from '$lib/types';

	interface Props {
		open: boolean;
		projectId: string;
		rootFile: string;
		available: boolean;
		onClose: () => void;
		onSessionError: (e: unknown) => boolean;
	}

	let { open, projectId, rootFile, available, onClose, onSessionError }: Props = $props();

	type Mode = 'time' | 'label' | 'branch';
	let mode = $state<Mode>('time');
	let preset = $state('1d');
	let custom = $state('');
	let labels = $state<FileVersion[]>([]);
	let labelId = $state('');
	let branches = $state<Branch[]>([]);
	let branch = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);
	let result = $state<{ url: string; name: string; blob: Blob } | null>(null);

	const PRESETS: [string, string][] = [
		['1h', '1 hour ago'],
		['1d', 'Yesterday'],
		['7d', 'Last week'],
		['30d', 'Last month'],
		['custom', 'Pick a time']
	];

	function errText(e: unknown): string {
		if (e instanceof ApiError) return `${e.message}${e.code ? ` (${e.code})` : ''}`;
		return e instanceof Error ? e.message : String(e);
	}

	$effect(() => {
		if (!open) return;
		error = null;
		void listVersions(projectId)
			.then((v) => {
				labels = v.filter((x) => x.label);
				if (!labelId && labels[0]) labelId = labels[0].id;
			})
			.catch((e) => onSessionError(e));
		void listBranches(projectId)
			.then((b) => {
				branches = b.filter((x) => x.name !== 'main');
				if (!branch && branches[0]) branch = branches[0].name;
			})
			.catch(() => (branches = []));
	});

	function since(): string | null {
		const hours: Record<string, number> = { '1h': 1, '1d': 24, '7d': 24 * 7, '30d': 24 * 30 };
		if (preset === 'custom') return custom ? new Date(custom).toISOString() : null;
		return new Date(Date.now() - hours[preset] * 3600_000).toISOString();
	}

	async function run() {
		const against =
			mode === 'label' ? (labelId ? { version_id: labelId } : null) : mode === 'branch' ? (branch ? { branch } : null) : since() ? { at: since()! } : null;
		if (!against) return;
		busy = true;
		error = null;
		if (result) URL.revokeObjectURL(result.url);
		result = null;
		try {
			const { build_id } = await createDiff(projectId, against, rootFile);
			const b = await waitForBuild(build_id);
			if (b.status !== 'SUCCEEDED') {
				const tail = (b.log ?? '').trim().split('\n').slice(-3).join(' ').slice(0, 300);
				error = `Comparison ${b.status.toLowerCase()}${b.error_code ? ` (${b.error_code})` : ''}${tail ? `: ${tail}` : ''}`;
				return;
			}
			const f = await fetchExport(build_id);
			result = { url: URL.createObjectURL(f.blob), name: f.name, blob: f.blob };
		} catch (e) {
			if (!onSessionError(e)) error = errText(e);
		} finally {
			busy = false;
		}
	}
</script>

<Modal {open} title="Compare versions" {onClose} width="500px">
	<div class="panel">
		<div class="seg" role="radiogroup" aria-label="Compare with">
			<label><input type="radio" name="cmp-mode" checked={mode === 'time'} onchange={() => (mode = 'time')} /> Time</label>
			<label><input type="radio" name="cmp-mode" checked={mode === 'label'} onchange={() => (mode = 'label')} disabled={labels.length === 0} /> Labelled version</label>
			<label><input type="radio" name="cmp-mode" checked={mode === 'branch'} onchange={() => (mode = 'branch')} disabled={branches.length === 0} /> Branch</label>
		</div>

		{#if mode === 'time'}
			<label class="sr-only" for="cmp-preset">Since</label>
			<select id="cmp-preset" class="field" bind:value={preset}>
				{#each PRESETS as [id, label] (id)}<option value={id}>{label}</option>{/each}
			</select>
			{#if preset === 'custom'}
				<input class="field" type="datetime-local" aria-label="Compare with the project as of" bind:value={custom} />
			{/if}
		{:else if mode === 'label'}
			<select class="field" aria-label="Labelled version" bind:value={labelId}>
				{#each labels as v (v.id)}<option value={v.id}>{v.label} · {v.path} · {new Date(v.updated_at).toLocaleString()}</option>{/each}
			</select>
		{:else}
			<select class="field" aria-label="Branch" bind:value={branch}>
				{#each branches as b (b.name)}<option value={b.name}>{b.name}</option>{/each}
			</select>
		{/if}

		<div class="row">
			<button class="btn primary" disabled={busy || !available || (mode === 'time' && preset === 'custom' && !custom)} onclick={() => void run()}>
				{busy ? 'Comparing…' : 'Compare'}
			</button>
			{#if !available}<span class="muted">Not installed on the server</span>{/if}
		</div>

		{#if result}
			<div class="row" role="status">
				<a class="btn" href={result.url} target="_blank" rel="noopener">Open PDF</a>
				<button class="btn ghost" onclick={() => result && saveBlob(result.blob, result.name)}>Download</button>
			</div>
		{/if}
		{#if error}<p class="err" role="alert">{error}</p>{/if}
	</div>
</Modal>

<style>
	.panel {
		display: grid;
		gap: 12px;
	}
	.seg {
		display: flex;
		gap: 16px;
		flex-wrap: wrap;
		font-size: 13px;
	}
	.row {
		display: flex;
		gap: 8px;
		align-items: center;
	}
	.muted {
		color: var(--c-muted);
		font-size: 12.5px;
	}
	.err {
		color: var(--c-error);
		margin: 0;
		overflow-wrap: anywhere;
	}
</style>
