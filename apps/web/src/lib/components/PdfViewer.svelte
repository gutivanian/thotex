<!-- PdfViewer — renders a PDF (object URL or http URL) with PDF.js, with page navigation. -->
<script lang="ts">
	import { onDestroy } from 'svelte';
	import * as pdfjsLib from 'pdfjs-dist';
	import type { PDFDocumentProxy } from 'pdfjs-dist';
	import pdfWorkerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url';

	pdfjsLib.GlobalWorkerOptions.workerSrc = pdfWorkerUrl;

	interface Props {
		/** Object URL (or http URL) of the PDF to render. Null = empty state. */
		pdfUrl: string | null;
	}

	let { pdfUrl }: Props = $props();

	let canvas = $state<HTMLCanvasElement | null>(null);
	let pdfState = $state<'idle' | 'loading' | 'ok' | 'error'>('idle');
	let error = $state<string | null>(null);
	let pageNum = $state(1);
	let pageCount = $state(0);
	let doc: PDFDocumentProxy | null = null;
	let loadToken = 0;

	$effect(() => {
		const url = pdfUrl;
		const token = ++loadToken;
		if (!url) {
			doc = null;
			pageNum = 1;
			pageCount = 0;
			pdfState = 'idle';
			error = null;
			return;
		}
		pdfState = 'loading';
		error = null;
		pdfjsLib
			.getDocument(url)
			.promise.then(async (d) => {
				if (token !== loadToken) return;
				doc = d;
				pageCount = d.numPages;
				pageNum = 1;
				await render(token);
			})
			.catch((e: unknown) => {
				if (token !== loadToken) return;
				pdfState = 'error';
				error = `PDF preview failed: ${e instanceof Error ? e.message : String(e)}`;
			});
	});

	async function render(token: number) {
		if (!doc || !canvas) return;
		try {
			const p = await doc.getPage(pageNum);
			if (token !== loadToken) return;
			const viewport = p.getViewport({ scale: 1.4 });
			canvas.width = Math.floor(viewport.width);
			canvas.height = Math.floor(viewport.height);
			const ctx = canvas.getContext('2d');
			if (!ctx) throw new Error('2d canvas context unavailable');
			await p.render({ canvasContext: ctx, viewport }).promise;
			if (token !== loadToken) return;
			pdfState = 'ok';
		} catch (e: unknown) {
			if (token !== loadToken) return;
			pdfState = 'error';
			error = `PDF render failed: ${e instanceof Error ? e.message : String(e)}`;
		}
	}

	function go(delta: number) {
		const next = pageNum + delta;
		if (!doc || next < 1 || next > pageCount) return;
		pageNum = next;
		pdfState = 'loading';
		void render(loadToken);
	}

	onDestroy(() => {
		loadToken++;
		if (doc) void doc.destroy();
	});
</script>

<div class="viewer">
	{#if pdfState === 'idle'}
		<p class="hint">No PDF yet — compile the project to render a preview here.</p>
	{:else if pdfState === 'loading'}
		<p class="hint">Loading PDF…</p>
	{:else if pdfState === 'error'}
		<p class="error">{error}</p>
	{/if}
	<canvas bind:this={canvas} class="pdf" hidden={pdfState !== 'ok'}></canvas>
	{#if pdfState === 'ok' && pageCount > 1}
		<div class="pager">
			<button onclick={() => go(-1)} disabled={pageNum <= 1} aria-label="Previous page">‹</button>
			<span class="mono">page {pageNum} / {pageCount}</span>
			<button onclick={() => go(1)} disabled={pageNum >= pageCount} aria-label="Next page">›</button>
		</div>
	{/if}
</div>

<style>
	.viewer {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
	}
	.hint {
		color: var(--color-text-muted);
		font-size: 0.85rem;
	}
	.error {
		color: var(--color-danger);
		font-size: 0.85rem;
	}
	canvas.pdf {
		max-width: 100%;
		border: 1px solid var(--color-border);
		border-radius: 4px;
		background: var(--color-surface);
	}
	.pager {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}
	.pager button {
		padding: 0.2rem 0.6rem;
		font-size: 1rem;
		cursor: pointer;
	}
	.pager button:disabled {
		cursor: default;
		opacity: 0.4;
	}
	.mono {
		font-family: monospace;
		font-size: 0.8rem;
	}
</style>
