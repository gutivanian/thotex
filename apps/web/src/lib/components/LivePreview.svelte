<!--
	LivePreview — the equation, TikZ picture, table or figure at the cursor,
	typeset on its own with the project's preamble (a few seconds after
	typing stops). Saves the figure as PDF, PNG or SVG.
-->
<script lang="ts">
	import { onDestroy } from 'svelte';
	import * as pdfjsLib from 'pdfjs-dist';
	import pdfWorkerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url';
	import Icon from './Icon.svelte';
	import { ApiError, createPreview, fetchExport, saveBlob, waitForBuild } from '$lib/api';
	import type { Snippet } from '$lib/latex/snippet';

	pdfjsLib.GlobalWorkerOptions.workerSrc = pdfWorkerUrl;

	interface Props {
		projectId: string;
		rootFile: string;
		snippet: Snippet | null;
		/** The main document's preamble (null when it has none). */
		getPreamble: () => Promise<string | null>;
		svgAvailable: boolean;
		onClose: () => void;
	}

	let { projectId, rootFile, snippet, getPreamble, svgAvailable, onClose }: Props = $props();

	let canvas = $state<HTMLCanvasElement | null>(null);
	let status = $state<'idle' | 'busy' | 'ok' | 'error'>('idle');
	let message = $state('');
	let pdf = $state<Blob | null>(null);
	let lastBody = '';
	let timer: ReturnType<typeof setTimeout> | undefined;
	let seq = 0;
	let saving = $state('');

	$effect(() => {
		const body = snippet?.body ?? '';
		clearTimeout(timer);
		if (!body || body === lastBody) return;
		timer = setTimeout(() => void run(body), 900);
	});

	function firstError(log: string | null): string {
		const line = (log ?? '').split('\n').find((l) => l.startsWith('! '));
		return line ? line.slice(2).trim() : 'Could not typeset this block';
	}

	async function typeset(body: string, format: 'pdf' | 'svg') {
		const preamble = await getPreamble();
		if (!preamble) throw new Error(`No preamble found in ${rootFile}`);
		const { build_id } = await createPreview(projectId, preamble, body, format, rootFile);
		const b = await waitForBuild(build_id, undefined, 90_000);
		if (b.status === 'CANCELLED') return null;
		if (b.status !== 'SUCCEEDED') throw new Error(b.error_code === 'TOOL_MISSING' ? 'dvisvgm is not installed on the server' : firstError(b.log));
		return (await fetchExport(build_id)).blob;
	}

	async function run(body: string) {
		const mine = ++seq;
		lastBody = body;
		status = 'busy';
		try {
			const blob = await typeset(body, 'pdf');
			if (mine !== seq || !blob) return;
			pdf = blob;
			await draw(blob);
			status = 'ok';
		} catch (e) {
			if (mine !== seq) return;
			status = 'error';
			message = e instanceof ApiError ? `${e.message}${e.code ? ` (${e.code})` : ''}` : e instanceof Error ? e.message : String(e);
		}
	}

	async function draw(blob: Blob) {
		const doc = await pdfjsLib.getDocument({ data: new Uint8Array(await blob.arrayBuffer()) }).promise;
		try {
			const page = await doc.getPage(1);
			const base = page.getViewport({ scale: 1 });
			const width = Math.min(380, base.width * 2);
			const dpr = Math.min(window.devicePixelRatio || 1, 2);
			const vp = page.getViewport({ scale: (width / base.width) * dpr });
			if (!canvas) return;
			canvas.width = Math.floor(vp.width);
			canvas.height = Math.floor(vp.height);
			canvas.style.width = `${vp.width / dpr}px`;
			const ctx = canvas.getContext('2d');
			if (!ctx) return;
			ctx.fillStyle = '#fff';
			ctx.fillRect(0, 0, canvas.width, canvas.height);
			await page.render({ canvasContext: ctx, viewport: vp }).promise;
		} finally {
			void doc.destroy();
		}
	}

	async function png(): Promise<Blob | null> {
		if (!pdf) return null;
		const doc = await pdfjsLib.getDocument({ data: new Uint8Array(await pdf.arrayBuffer()) }).promise;
		try {
			const page = await doc.getPage(1);
			const vp = page.getViewport({ scale: 300 / 72 });
			const c = document.createElement('canvas');
			c.width = Math.floor(vp.width);
			c.height = Math.floor(vp.height);
			const ctx = c.getContext('2d');
			if (!ctx) return null;
			ctx.fillStyle = '#fff';
			ctx.fillRect(0, 0, c.width, c.height);
			await page.render({ canvasContext: ctx, viewport: vp }).promise;
			return await new Promise((r) => c.toBlob(r, 'image/png'));
		} finally {
			void doc.destroy();
		}
	}

	async function save(kind: 'pdf' | 'png' | 'svg') {
		saving = kind;
		try {
			const name = `figure-${(snippet?.env ?? 'block').replace(/[^a-z]/gi, '')}`;
			if (kind === 'pdf' && pdf) saveBlob(pdf, `${name}.pdf`);
			if (kind === 'png') {
				const b = await png();
				if (b) saveBlob(b, `${name}.png`);
			}
			if (kind === 'svg' && lastBody) {
				const b = await typeset(lastBody, 'svg');
				if (b) saveBlob(b, `${name}.svg`);
			}
		} catch (e) {
			status = 'error';
			message = e instanceof Error ? e.message : String(e);
		} finally {
			saving = '';
		}
	}

	onDestroy(() => clearTimeout(timer));
</script>

<aside class="live" aria-label="Live preview">
	<div class="head">
		<span class="title">Preview{#if snippet}<span class="env">{snippet.env}</span>{/if}</span>
		{#if status === 'busy'}<span class="spin" aria-label="Typesetting"></span>{/if}
		<span class="grow"></span>
		<button class="icon-btn" aria-label="Close live preview" onclick={onClose}><Icon name="x" size={14} /></button>
	</div>
	<div class="body">
		{#if !snippet}
			<p class="muted">Put the cursor in an equation, TikZ picture, table or figure.</p>
		{/if}
		<canvas bind:this={canvas} class:hidden={!snippet || status === 'idle'} class:stale={status === 'busy' || status === 'error'} aria-label="Typeset block"></canvas>
		{#if status === 'error'}<p class="err" role="alert">{message}</p>{/if}
	</div>
	{#if pdf && snippet}
		<div class="foot">
			<button class="btn ghost sm" disabled={saving !== ''} onclick={() => void save('pdf')}>PDF</button>
			<button class="btn ghost sm" disabled={saving !== ''} onclick={() => void save('png')}>PNG</button>
			<button class="btn ghost sm" disabled={saving !== '' || !svgAvailable} onclick={() => void save('svg')}>{saving === 'svg' ? 'SVG…' : 'SVG'}</button>
		</div>
	{/if}
</aside>

<style>
	.live {
		position: absolute;
		right: 14px;
		bottom: 14px;
		z-index: 6;
		width: min(420px, calc(100% - 28px));
		max-height: 60%;
		display: flex;
		flex-direction: column;
		background: var(--c-panel);
		border: 1px solid var(--c-border);
		border-radius: 10px;
		box-shadow: var(--shadow-md);
		overflow: hidden;
	}
	.head {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 6px 8px 6px 12px;
		border-bottom: 1px solid var(--c-border);
		font-size: 12.5px;
	}
	.title {
		font-weight: 600;
	}
	.env {
		margin-left: 6px;
		font: 11.5px var(--font-mono);
		color: var(--c-muted);
	}
	.grow {
		flex: 1;
	}
	.body {
		padding: 10px;
		overflow: auto;
		display: grid;
		gap: 6px;
		justify-items: center;
	}
	canvas {
		max-width: 100%;
		background: white;
		border-radius: 4px;
		transition: opacity 0.2s;
	}
	canvas.hidden {
		display: none;
	}
	canvas.stale {
		opacity: 0.45;
	}
	.foot {
		display: flex;
		gap: 4px;
		justify-content: flex-end;
		padding: 6px 8px;
		border-top: 1px solid var(--c-border);
	}
	.sm {
		height: 24px;
		font-size: 12px;
	}
	.muted {
		color: var(--c-muted);
		font-size: 12.5px;
		margin: 0;
	}
	.err {
		color: var(--c-error);
		font-size: 12.5px;
		margin: 0;
		justify-self: stretch;
		overflow-wrap: anywhere;
	}
	.spin {
		width: 12px;
		height: 12px;
		border-radius: 50%;
		border: 2px solid var(--c-border);
		border-top-color: var(--c-primary);
		animation: spin 0.8s linear infinite;
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
</style>
