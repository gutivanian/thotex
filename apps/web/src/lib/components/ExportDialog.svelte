<!--
	ExportDialog — HTML pages (zip), OpenDocument text, an arXiv source package
	(server-side, through the build queue) and a smaller PDF (in the browser).
-->
<script lang="ts">
	import Modal from './Modal.svelte';
	import {
		ApiError,
		createExport,
		fetchExport,
		listToolBuilds,
		saveBlob,
		waitForBuild,
		type TexTools
	} from '$lib/api';
	import type { BuildRecord } from '$lib/types';
	import { compressPdf, PRESETS } from '$lib/pdf/compress';

	interface Props {
		open: boolean;
		projectId: string;
		projectName: string;
		rootFile: string;
		tools: TexTools | null;
		/** Object URL of the PDF shown (for compressing). */
		pdfUrl: string | null;
		onClose: () => void;
		onSessionError: (e: unknown) => boolean;
	}

	let { open, projectId, projectName, rootFile, tools, pdfUrl, onClose, onSessionError }: Props = $props();

	type Format = 'html' | 'odt' | 'arxiv';
	const FORMATS: { id: Format; label: string; ext: string }[] = [
		{ id: 'html', label: 'HTML', ext: 'zip' },
		{ id: 'odt', label: 'OpenDocument', ext: 'odt' },
		{ id: 'arxiv', label: 'arXiv package', ext: 'zip' }
	];
	const LABEL: Record<string, string> = { html: 'HTML', odt: 'OpenDocument', arxiv: 'arXiv', diff: 'Changes' };

	let busy = $state<string>('');
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);
	let recent = $state<BuildRecord[]>([]);
	const QUALITIES = ['small', 'medium', 'high'] as const;
	let preset = $state<keyof typeof PRESETS>('medium');
	let progress = $state('');

	function errText(e: unknown): string {
		if (e instanceof ApiError) return `${e.message}${e.code ? ` (${e.code})` : ''}`;
		return e instanceof Error ? e.message : String(e);
	}

	async function refresh() {
		try {
			recent = (await listToolBuilds(projectId)).slice(0, 8);
		} catch (e) {
			if (!onSessionError(e)) recent = [];
		}
	}

	$effect(() => {
		if (open) {
			error = null;
			notice = null;
			void refresh();
		}
	});

	async function run(format: Format) {
		busy = format;
		error = null;
		notice = null;
		try {
			const { build_id } = await createExport(projectId, format, rootFile);
			const b = await waitForBuild(build_id);
			if (b.status !== 'SUCCEEDED') {
				const tail = (b.log ?? '').trim().split('\n').slice(-4).join(' ').slice(0, 300);
				error = `${LABEL[format]} export ${b.status.toLowerCase()}${b.error_code ? ` (${b.error_code})` : ''}${tail ? `: ${tail}` : ''}`;
			} else {
				const f = await fetchExport(build_id);
				saveBlob(f.blob, f.name);
				notice = `Saved ${f.name}`;
			}
		} catch (e) {
			if (!onSessionError(e)) error = errText(e);
		} finally {
			busy = '';
			void refresh();
		}
	}

	async function download(b: BuildRecord) {
		try {
			const f = await fetchExport(b.id);
			saveBlob(f.blob, f.name);
		} catch (e) {
			if (!onSessionError(e)) error = errText(e);
		}
	}

	async function compress() {
		if (!pdfUrl) return;
		busy = 'compress';
		error = null;
		notice = null;
		try {
			const input = await (await fetch(pdfUrl)).arrayBuffer();
			const r = await compressPdf(input, PRESETS[preset], (d, t) => (progress = t ? `${d}/${t}` : ''));
			const kb = (n: number) => `${Math.round(n / 1024).toLocaleString()} KB`;
			if (r.bytes.length >= input.byteLength) {
				notice = `Already compact (${kb(input.byteLength)})`;
				return;
			}
			saveBlob(new Blob([r.bytes.slice()], { type: 'application/pdf' }), `${rootFile.replace(/^.*\//, '').replace(/\.tex$/i, '')}-compressed.pdf`);
			notice = `${kb(input.byteLength)} → ${kb(r.bytes.length)} · ${r.recompressed}/${r.images} images`;
		} catch (e) {
			error = errText(e);
		} finally {
			busy = '';
			progress = '';
		}
	}
</script>

<Modal {open} title="Export" {onClose} width="520px">
	<div class="panel">
		<div class="grid">
			{#each FORMATS as f (f.id)}
				<button
					class="btn"
					disabled={busy !== '' || !tools?.[f.id]}
					title={tools && !tools[f.id] ? 'Not installed on the server' : undefined}
					onclick={() => void run(f.id)}
				>
					{busy === f.id ? 'Exporting…' : f.label}
					<span class="ext">.{f.ext}</span>
				</button>
			{/each}
		</div>

		<div class="compress">
			<span class="h">Compressed PDF</span>
			<div class="seg" role="radiogroup" aria-label="Image quality">
				{#each QUALITIES as p (p)}
					<label><input type="radio" name="pdf-quality" checked={preset === p} onchange={() => (preset = p)} /> {p === 'small' ? 'Small' : p === 'medium' ? 'Medium' : 'High'}</label>
				{/each}
			</div>
			<button class="btn primary" disabled={busy !== '' || !pdfUrl} onclick={() => void compress()}>
				{busy === 'compress' ? `Compressing… ${progress}` : 'Compress'}
			</button>
		</div>

		{#if notice}<p class="ok" role="status">{notice}</p>{/if}
		{#if error}<p class="err" role="alert">{error}</p>{/if}

		{#if recent.length}
			<ul class="recent" aria-label="Recent exports">
				{#each recent as b (b.id)}
					<li>
						<span class="kind">{LABEL[b.kind ?? ''] ?? b.kind}</span>
						<span class="when">{new Date(b.created_at).toLocaleString()}</span>
						<span class="st" class:bad={b.status !== 'SUCCEEDED'}>{b.status.toLowerCase()}</span>
						{#if b.status === 'SUCCEEDED'}
							<button class="btn ghost" onclick={() => void download(b)}>Download</button>
						{/if}
					</li>
				{/each}
			</ul>
		{/if}
	</div>
</Modal>

<style>
	.panel {
		display: grid;
		gap: 14px;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(3, 1fr);
		gap: 8px;
	}
	.grid .btn {
		flex-direction: column;
		height: auto;
		padding: 10px 8px;
		gap: 2px;
	}
	.ext {
		font-size: 11px;
		color: var(--c-muted);
		font-family: var(--font-mono);
	}
	.compress {
		display: flex;
		gap: 12px;
		align-items: center;
		flex-wrap: wrap;
		padding-top: 12px;
		border-top: 1px solid var(--c-border);
	}
	.h {
		font-weight: 600;
		font-size: 13px;
	}
	.seg {
		display: flex;
		gap: 10px;
		font-size: 13px;
		flex: 1;
	}
	.recent {
		list-style: none;
		margin: 0;
		padding: 10px 0 0;
		border-top: 1px solid var(--c-border);
		display: grid;
		gap: 6px;
		font-size: 12.5px;
	}
	.recent li {
		display: flex;
		gap: 10px;
		align-items: center;
	}
	.kind {
		font-weight: 600;
		min-width: 90px;
	}
	.when {
		flex: 1;
		color: var(--c-muted);
	}
	.st {
		color: var(--c-success);
	}
	.st.bad {
		color: var(--c-error);
	}
	.ok {
		color: var(--c-success);
		margin: 0;
	}
	.err {
		color: var(--c-error);
		margin: 0;
		overflow-wrap: anywhere;
	}
	@media (max-width: 480px) {
		.grid {
			grid-template-columns: 1fr;
		}
	}
</style>
