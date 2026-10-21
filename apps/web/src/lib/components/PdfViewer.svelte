<!--
	PdfViewer — continuous-scroll PDF.js viewer.
	Pages render lazily as they scroll into view, at devicePixelRatio for
	crispness. Zoom supports fit-width, fit-page, and fixed scales. The scroll
	position is preserved when a new build replaces the document.
	Parent toolbars drive it through the exported functions and bindable state.
	SyncTeX: `showBoxes` scrolls to and flashes PDF rectangles; a double-click
	reports the page and position in PDF points through `onPdfDblClick`.
	`badBoxes` stay marked (overfull / underfull boxes from the log).
-->
<script lang="ts" module>
	import type { PdfBox as Box } from '$lib/types';
	export type ZoomMode = 'fit-width' | 'fit-page' | number;
	/** An overfull / underfull box from the log, in PDF points. */
	export interface BadBox extends Box {
		message: string;
		file: string;
		line: number;
		overfull: boolean;
	}
</script>

<script lang="ts">
	import { onDestroy, onMount, tick } from 'svelte';
	import * as pdfjsLib from 'pdfjs-dist';
	import type { PDFDocumentProxy, RenderTask } from 'pdfjs-dist';
	import pdfWorkerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url';
	import Icon from './Icon.svelte';
	import type { PdfBox } from '$lib/types';


	pdfjsLib.GlobalWorkerOptions.workerSrc = pdfWorkerUrl;

	interface Props {
		/** Object URL (or http URL) of the PDF to render. Null = empty state. */
		pdfUrl: string | null;
		/** Invert page colours (dark reading mode). */
		invert?: boolean;
		page?: number;
		pageCount?: number;
		zoom?: ZoomMode;
		/** Effective scale after resolving fit modes (for the % label). */
		scale?: number;
		/** Rendered while there is no PDF yet. */
		emptyMessage?: string;
		busy?: boolean;
		/** Double-click on a page: page number and position in PDF points (top-left origin). */
		onPdfDblClick?: (page: number, x: number, y: number) => void;
		/** Marked until the next build. */
		badBoxes?: BadBox[];
		onBadBoxClick?: (b: BadBox) => void;
	}

	let {
		pdfUrl,
		invert = false,
		page = $bindable(1),
		pageCount = $bindable(0),
		zoom = $bindable<ZoomMode>('fit-width'),
		scale = $bindable(1),
		emptyMessage = 'Compile the project to see the PDF here.',
		busy = false,
		onPdfDblClick,
		badBoxes = [],
		onBadBoxClick
	}: Props = $props();

	/** A page rendered to PNG at `dpi` (for saving it as an image). */
	export async function pagePng(n: number, dpi = 200): Promise<Blob | null> {
		if (!doc || n < 1 || n > doc.numPages) return null;
		const p = await doc.getPage(n);
		const vp = p.getViewport({ scale: dpi / 72 });
		const c = document.createElement('canvas');
		c.width = Math.floor(vp.width);
		c.height = Math.floor(vp.height);
		const ctx = c.getContext('2d');
		if (!ctx) return null;
		ctx.fillStyle = '#fff';
		ctx.fillRect(0, 0, c.width, c.height);
		await p.render({ canvasContext: ctx, viewport: vp }).promise;
		return new Promise((resolve) => c.toBlob((b) => resolve(b), 'image/png'));
	}

	/** SyncTeX highlights currently shown (fade out on their own). */
	let marks = $state<(PdfBox & { key: number })[]>([]);
	let markSeq = 0;
	let markTimer: ReturnType<typeof setTimeout> | undefined;

	/** Scroll the first box into view and flash every box briefly. */
	export function showBoxes(boxes: PdfBox[]) {
		if (!scroller || pages.length === 0 || boxes.length === 0) return;
		const first = boxes[0];
		const pi = Math.min(Math.max(1, first.page), pages.length) - 1;
		let y = PAD;
		for (let i = 0; i < pi; i++) y += pages[i].h * effScale + GAP;
		const top = y + first.y * effScale - scroller.clientHeight / 3;
		scroller.scrollTo({ top: Math.max(0, top), behavior: 'smooth' });
		page = pi + 1;
		marks = boxes.map((b) => ({ ...b, key: ++markSeq }));
		clearTimeout(markTimer);
		markTimer = setTimeout(() => (marks = []), 2600);
	}

	function onPageDblClick(e: MouseEvent, i: number) {
		if (!onPdfDblClick) return;
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		onPdfDblClick(i + 1, (e.clientX - rect.left) / effScale, (e.clientY - rect.top) / effScale);
	}

	interface PageInfo {
		w: number;
		h: number;
	}

	let scroller = $state<HTMLDivElement | null>(null);
	let pages = $state<PageInfo[]>([]);
	let status = $state<'idle' | 'loading' | 'ok' | 'error'>('idle');
	let error = $state<string | null>(null);
	let doc: PDFDocumentProxy | null = null;
	let loadToken = 0;
	let containerW = $state(0);
	let containerH = $state(0);
	const canvases: (HTMLCanvasElement | null)[] = [];
	const rendered = new Map<number, number>(); // page index → scale it was rendered at
	const tasks = new Map<number, RenderTask>();
	let observer: IntersectionObserver | undefined;
	const visible = new Set<number>();

	const GAP = 12;
	const PAD = 16;

	const effScale = $derived.by(() => {
		const first = pages[0];
		if (!first || containerW === 0) return typeof zoom === 'number' ? zoom : 1;
		if (zoom === 'fit-width') return Math.max(0.25, (containerW - PAD * 2) / first.w);
		if (zoom === 'fit-page') return Math.max(0.25, Math.min((containerW - PAD * 2) / first.w, (containerH - PAD * 2) / first.h));
		return zoom;
	});

	$effect(() => {
		scale = effScale;
	});

	$effect(() => {
		const url = pdfUrl;
		void load(url);
	});

	async function load(url: string | null) {
		const token = ++loadToken;
		// Remember where the reader was, relative to the document height.
		const ratio = scroller && scroller.scrollHeight > 0 ? scroller.scrollTop / scroller.scrollHeight : 0;
		cancelAll();
		if (!url) {
			doc = null;
			pages = [];
			pageCount = 0;
			page = 1;
			status = 'idle';
			error = null;
			return;
		}
		status = status === 'ok' ? 'ok' : 'loading';
		error = null;
		try {
			const d = await pdfjsLib.getDocument(url).promise;
			if (token !== loadToken) {
				void d.destroy();
				return;
			}
			const infos: PageInfo[] = [];
			for (let i = 1; i <= d.numPages; i++) {
				const vp = (await d.getPage(i)).getViewport({ scale: 1 });
				infos.push({ w: vp.width, h: vp.height });
			}
			if (token !== loadToken) return;
			const old = doc;
			doc = d;
			rendered.clear();
			pages = infos;
			pageCount = d.numPages;
			page = Math.min(Math.max(1, page), d.numPages);
			status = 'ok';
			await tick();
			if (scroller) scroller.scrollTop = ratio * scroller.scrollHeight;
			observe();
			renderVisible();
			if (old) void old.destroy();
		} catch (e: unknown) {
			if (token !== loadToken) return;
			status = 'error';
			error = `PDF preview failed: ${e instanceof Error ? e.message : String(e)}`;
		}
	}

	function cancelAll() {
		for (const t of tasks.values()) t.cancel();
		tasks.clear();
	}

	function observe() {
		observer?.disconnect();
		visible.clear();
		if (!scroller) return;
		observer = new IntersectionObserver(
			(entries) => {
				for (const e of entries) {
					const i = Number((e.target as HTMLElement).dataset.index);
					if (e.isIntersecting) visible.add(i);
					else visible.delete(i);
				}
				renderVisible();
			},
			{ root: scroller, rootMargin: '600px 0px' }
		);
		scroller.querySelectorAll('.page').forEach((el) => observer?.observe(el));
	}

	async function renderPage(i: number) {
		if (!doc) return;
		const canvas = canvases[i];
		const s = effScale;
		if (!canvas || rendered.get(i) === s) return;
		tasks.get(i)?.cancel();
		const token = loadToken;
		try {
			const p = await doc.getPage(i + 1);
			const dpr = Math.min(window.devicePixelRatio || 1, 2);
			const vp = p.getViewport({ scale: s * dpr });
			const off = document.createElement('canvas');
			off.width = Math.floor(vp.width);
			off.height = Math.floor(vp.height);
			const ctx = off.getContext('2d');
			if (!ctx) return;
			const task = p.render({ canvasContext: ctx, viewport: vp });
			tasks.set(i, task);
			await task.promise;
			tasks.delete(i);
			if (token !== loadToken || effScale !== s) return;
			// Swap in the finished bitmap in one step (no blank flash on re-render).
			canvas.width = off.width;
			canvas.height = off.height;
			canvas.getContext('2d')?.drawImage(off, 0, 0);
			rendered.set(i, s);
		} catch (e: unknown) {
			if (e instanceof Error && e.name === 'RenderingCancelledException') return;
		}
	}

	/** Track page canvases without making them reactive state. */
	function registerCanvas(node: HTMLCanvasElement, i: number) {
		canvases[i] = node;
		return {
			destroy() {
				if (canvases[i] === node) canvases[i] = null;
			}
		};
	}

	function renderVisible() {
		for (const i of visible) void renderPage(i);
	}

	// Re-render visible pages when the effective scale changes.
	let scaleTimer: ReturnType<typeof setTimeout> | undefined;
	$effect(() => {
		void effScale;
		clearTimeout(scaleTimer);
		scaleTimer = setTimeout(renderVisible, 80);
	});

	function onScroll() {
		if (!scroller || pages.length === 0) return;
		const mid = scroller.scrollTop + scroller.clientHeight / 3;
		let y = PAD;
		for (let i = 0; i < pages.length; i++) {
			const h = pages[i].h * effScale;
			if (mid < y + h + GAP) {
				if (page !== i + 1) page = i + 1;
				return;
			}
			y += h + GAP;
		}
	}

	export function goToPage(n: number) {
		if (!scroller || pages.length === 0) return;
		const target = Math.min(Math.max(1, Math.round(n)), pages.length);
		let y = PAD;
		for (let i = 0; i < target - 1; i++) y += pages[i].h * effScale + GAP;
		scroller.scrollTo({ top: y - PAD / 2 });
		page = target;
	}

	const STEPS = [0.5, 0.67, 0.75, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3];

	export function zoomIn() {
		const s = effScale;
		zoom = STEPS.find((x) => x > s + 0.01) ?? 3;
	}

	export function zoomOut() {
		const s = effScale;
		zoom = [...STEPS].reverse().find((x) => x < s - 0.01) ?? 0.5;
	}

	function onWheel(e: WheelEvent) {
		if (!e.ctrlKey && !e.metaKey) return;
		e.preventDefault();
		if (e.deltaY < 0) zoomIn();
		else zoomOut();
	}

	onMount(() => {
		if (!scroller) return;
		const ro = new ResizeObserver(([entry]) => {
			containerW = entry.contentRect.width;
			containerH = entry.contentRect.height;
		});
		ro.observe(scroller);
		return () => ro.disconnect();
	});

	onDestroy(() => {
		clearTimeout(markTimer);
		loadToken++;
		cancelAll();
		observer?.disconnect();
		if (doc) void doc.destroy();
	});
</script>

<div class="viewer" class:invert>
	<div class="scroller" bind:this={scroller} onscroll={onScroll} onwheel={onWheel} tabindex="0" role="region" aria-label="PDF pages">
		{#if status === 'ok'}
			<div class="pages" style:padding={`${PAD}px`} style:gap={`${GAP}px`}>
				{#each pages as p, i (i)}
					<!-- svelte-ignore a11y_no_static_element_interactions -->
					<div
						class="page"
						data-index={i}
						style:width={`${p.w * effScale}px`}
						style:height={`${p.h * effScale}px`}
						ondblclick={(e) => onPageDblClick(e, i)}
					>
						<canvas use:registerCanvas={i} aria-label={`Page ${i + 1}`}></canvas>
						{#each badBoxes.filter((b) => b.page === i + 1) as b, bi (bi)}
							<button
								class="bad-box"
								class:over={b.overfull}
								title={`${b.message} (${b.file}:${b.line})`}
								aria-label={`${b.overfull ? 'Overfull' : 'Underfull'} box from ${b.file} line ${b.line}`}
								style:left={`${b.x * effScale}px`}
								style:top={`${b.y * effScale}px`}
								style:width={`${Math.max(4, Math.min(b.w, p.w - b.x)) * effScale}px`}
								style:height={`${Math.max(b.h, 4) * effScale}px`}
								onclick={() => onBadBoxClick?.(b)}
							></button>
						{/each}
						{#each marks.filter((m) => m.page === i + 1) as m (m.key)}
							<span
								class="sync-mark"
								aria-hidden="true"
								style:left={`${m.x * effScale}px`}
								style:top={`${m.y * effScale}px`}
								style:width={`${Math.max(m.w, 4) * effScale}px`}
								style:height={`${Math.max(m.h, 4) * effScale}px`}
							></span>
						{/each}
					</div>
				{/each}
			</div>
		{:else}
			<div class="placeholder">
				{#if status === 'loading'}
					<div class="spinner" aria-hidden="true"></div>
					<p>Loading PDF…</p>
				{:else if status === 'error'}
					<Icon name="alert-circle" size={28} />
					<p class="error">{error}</p>
				{:else}
					<div class="sheet" aria-hidden="true">
						<span></span><span></span><span></span><span class="short"></span>
					</div>
					<p>{busy ? 'Compiling…' : emptyMessage}</p>
				{/if}
			</div>
		{/if}
	</div>
	{#if busy && status === 'ok'}
		<div class="busy-bar" aria-hidden="true"></div>
	{/if}
</div>

<style>
	.viewer {
		position: relative;
		height: 100%;
		min-height: 0;
		background: var(--c-pdf-bg);
	}
	.scroller {
		height: 100%;
		overflow: auto;
		outline: none;
	}
	.pages {
		display: flex;
		flex-direction: column;
		align-items: center;
		width: max-content;
		min-width: 100%;
	}
	.page {
		position: relative;
		flex: none;
		background: white;
		box-shadow: var(--shadow-md);
		border-radius: 2px;
		overflow: hidden;
	}
	.page canvas {
		display: block;
		width: 100%;
		height: 100%;
	}
	.sync-mark {
		position: absolute;
		pointer-events: none;
		border-radius: 2px;
		background: color-mix(in oklch, var(--c-accent) 28%, transparent);
		outline: 2px solid var(--c-accent);
		animation: sync-fade 2.6s var(--ease-out) forwards;
	}
	.bad-box {
		position: absolute;
		padding: 0;
		border: 0;
		border-radius: 2px;
		background: color-mix(in oklch, var(--c-warning) 14%, transparent);
		outline: 1.5px dashed var(--c-warning);
		cursor: pointer;
	}
	.bad-box.over {
		background: color-mix(in oklch, var(--c-error) 12%, transparent);
		outline-color: var(--c-error);
	}
	@keyframes sync-fade {
		0%,
		60% {
			opacity: 1;
		}
		100% {
			opacity: 0;
		}
	}
	.invert .page {
		filter: invert(0.92) hue-rotate(180deg);
	}
	.placeholder {
		height: 100%;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: var(--space-3);
		padding: var(--space-6);
		text-align: center;
		color: var(--c-muted);
	}
	.placeholder p {
		margin: 0;
		max-width: 32ch;
	}
	.error {
		color: var(--c-error);
	}
	.sheet {
		width: 120px;
		height: 156px;
		padding: 22px 18px;
		display: flex;
		flex-direction: column;
		gap: 10px;
		background: var(--c-panel);
		border: 1px solid var(--c-border);
		border-radius: 4px;
		box-shadow: var(--shadow-md);
	}
	.sheet span {
		height: 6px;
		border-radius: 3px;
		background: var(--c-raised);
	}
	.sheet span:first-child {
		width: 60%;
		height: 9px;
		background: var(--c-primary-soft);
	}
	.sheet .short {
		width: 45%;
	}
	.spinner {
		width: 26px;
		height: 26px;
		border-radius: 50%;
		border: 3px solid var(--c-border);
		border-top-color: var(--c-primary);
		animation: spin 0.8s linear infinite;
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
	.busy-bar {
		position: absolute;
		top: 0;
		left: 0;
		right: 0;
		height: 3px;
		overflow: hidden;
		background: var(--c-primary-soft);
	}
	.busy-bar::after {
		content: '';
		position: absolute;
		inset: 0 auto 0 0;
		width: 35%;
		background: var(--c-primary);
		animation: slide 1.1s var(--ease-out) infinite;
	}
	@keyframes slide {
		from {
			transform: translateX(-100%);
		}
		to {
			transform: translateX(300%);
		}
	}
</style>
