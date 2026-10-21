<!--
	LinkedFilesDialog — add a file linked to a URL, to a file of another
	project, or to another project's compiled PDF; refresh linked files.
-->
<script lang="ts">
	import Modal from './Modal.svelte';
	import Icon from './Icon.svelte';
	import {
		ApiError,
		createLinkedFile,
		listFiles,
		listLinkedFiles,
		listProjects,
		refreshLinkedFile,
		type LinkedFile
	} from '$lib/api';
	import type { Project, ProjectFile } from '$lib/types';

	interface Props {
		open: boolean;
		projectId: string;
		canWrite: boolean;
		onClose: () => void;
		/** A linked file was created or refreshed. */
		onChanged: (path: string) => void;
		onSessionError: (e: unknown) => boolean;
	}

	let { open, projectId, canWrite, onClose, onChanged, onSessionError }: Props = $props();

	let mode = $state<'url' | 'project'>('url');
	let url = $state('');
	let path = $state('');
	let projects = $state<Project[]>([]);
	let source = $state('');
	let sourceFiles = $state<ProjectFile[]>([]);
	let sourcePath = $state('');
	let linked = $state<LinkedFile[]>([]);
	let busy = $state('');
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	function errText(e: unknown): string {
		if (e instanceof ApiError) return `${e.message}${e.code ? ` (${e.code})` : ''}`;
		return e instanceof Error ? e.message : String(e);
	}

	async function act(name: string, fn: () => Promise<void>) {
		busy = name;
		error = null;
		notice = null;
		try {
			await fn();
		} catch (e) {
			if (!onSessionError(e)) error = errText(e);
		} finally {
			busy = '';
		}
	}

	$effect(() => {
		if (open) {
			void act('load', async () => {
				linked = await listLinkedFiles(projectId);
				projects = (await listProjects()).filter((p) => p.id !== projectId && !p.trashed);
			});
		}
	});

	async function pickProject(id: string) {
		source = id;
		sourcePath = '';
		sourceFiles = [];
		if (id) await act('files', async () => (sourceFiles = await listFiles(id)));
	}

	// Suggest a target name from the source.
	$effect(() => {
		if (mode === 'url' && url && !path) {
			const last = url.split(/[?#]/)[0].split('/').filter(Boolean).pop();
			if (last && /\.[a-z0-9]+$/i.test(last)) path = decodeURIComponent(last);
		}
	});

	async function create() {
		await act('create', async () => {
			const target = path.trim();
			if (mode === 'url') await createLinkedFile(projectId, { path: target, url: url.trim() });
			else if (sourcePath === '::output') await createLinkedFile(projectId, { path: target, source_project: source, output: true });
			else await createLinkedFile(projectId, { path: target, source_project: source, source_path: sourcePath });
			notice = `Linked ${target}.`;
			linked = await listLinkedFiles(projectId);
			onChanged(target);
			url = '';
			path = '';
		});
	}

	function describe(l: LinkedFile): string {
		if (l.source_kind === 'url') return l.source_url ?? '';
		const name = projects.find((p) => p.id === l.source_project)?.name ?? 'another project';
		return l.source_kind === 'project_output' ? `PDF of ${name}` : `${name}: ${l.source_path}`;
	}
</script>

<Modal {open} title="Linked files" {onClose} width="560px">
	<div class="panel">
		{#if canWrite}
			<div class="seg" role="radiogroup" aria-label="Link source">
				<label><input type="radio" name="link-mode" checked={mode === 'url'} onchange={() => (mode = 'url')} /> From a URL</label>
				<label><input type="radio" name="link-mode" checked={mode === 'project'} onchange={() => (mode = 'project')} /> From another project</label>
			</div>
			<form
				class="form"
				onsubmit={(e) => {
					e.preventDefault();
					void create();
				}}
			>
				{#if mode === 'url'}
					<label for="link-url">URL</label>
					<input id="link-url" class="field" bind:value={url} placeholder="https://example.org/figure.png" autocomplete="off" />
				{:else}
					<label for="link-project">Project</label>
					<select id="link-project" class="field" value={source} onchange={(e) => void pickProject((e.currentTarget as HTMLSelectElement).value)}>
						<option value="">Choose a project</option>
						{#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
					</select>
					<label for="link-source">File</label>
					<select id="link-source" class="field" bind:value={sourcePath} disabled={!source}>
						<option value="">Choose a file</option>
						<option value="::output">Compiled PDF</option>
						{#each sourceFiles as f (f.path)}<option value={f.path}>{f.path}</option>{/each}
					</select>
				{/if}
				<label for="link-path">Save as</label>
				<input id="link-path" class="field" bind:value={path} placeholder="figures/plot.png" autocomplete="off" />
				<button
					class="btn primary"
					type="submit"
					disabled={busy !== '' || !path.trim() || (mode === 'url' ? !url.trim() : !source || !sourcePath)}>{busy === 'create' ? 'Linking…' : 'Link file'}</button
				>
			</form>
		{/if}

		{#if linked.length}
			<ul class="list" aria-label="Linked files">
				{#each linked as l (l.path)}
					<li>
						<Icon name="link" size={14} />
						<span class="p">{l.path}</span>
						<span class="src" title={describe(l)}>{describe(l)}</span>
						{#if canWrite}
							<button
								class="btn ghost"
								disabled={busy !== ''}
								onclick={() =>
									void act('refresh', async () => {
										await refreshLinkedFile(projectId, l.path);
										notice = `Refreshed ${l.path}.`;
										linked = await listLinkedFiles(projectId);
										onChanged(l.path);
									})}>Refresh</button
							>
						{/if}
					</li>
				{/each}
			</ul>
		{:else}
			<p class="muted">No linked files yet.</p>
		{/if}

		{#if notice}<p class="ok" role="status">{notice}</p>{/if}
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
	.form {
		display: grid;
		gap: 6px;
	}
	.form label {
		font-size: 13px;
		font-weight: 500;
		margin-top: 4px;
	}
	.form .btn {
		justify-self: start;
		margin-top: 6px;
	}
	.list {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 6px;
	}
	.list li {
		display: flex;
		gap: 8px;
		align-items: center;
	}
	.p {
		font-family: var(--font-mono);
		font-size: 13px;
	}
	.src {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--c-muted);
		font-size: 12px;
	}
	.muted {
		color: var(--c-muted);
		margin: 0;
		font-size: 13px;
	}
	.ok {
		color: var(--c-success);
		margin: 0;
	}
	.err {
		color: var(--c-error);
		margin: 0;
	}
</style>
