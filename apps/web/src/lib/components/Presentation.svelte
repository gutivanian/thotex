<!--
	Presentation — show the PDF as slides: full screen, keyboard navigation,
	black screen, and a presenter window (current and next slide, notes,
	timer). Beamer notes typeset with
	\setbeameroption{show notes on second screen=right} are split off: the
	audience sees the left half, the presenter the right half as notes.
-->
<script lang="ts">
	import { onDestroy, onMount, tick } from 'svelte';
	import * as pdfjsLib from 'pdfjs-dist';
	import type { PDFDocumentProxy } from 'pdfjs-dist';
	import pdfWorkerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url';
	import Icon from './Icon.svelte';

	pdfjsLib.GlobalWorkerOptions.workerSrc = pdfWorkerUrl;

	interface Props {
		pdfUrl: string;
		startPage?: number;
		onClose: () => void;
	}

	let { pdfUrl, startPage = 1, onClose }: Props = $props();

	let root = $state<HTMLDivElement | null>(null);
	let stage = $state<HTMLCanvasElement | null>(null);
	let doc: PDFDocumentProxy | null = null;
	let page = $state(1);
	let count = $state(0);
	let black = $state(false);
	/** Pages are two screens wide: slide left, notes right. */
	let split = $state(false);
	let started = Date.now();
	let presenter: Window | null = null;
	let clock: ReturnType<typeof setInterval> | undefined;
	let error = $state<string | null>(null);

	async function open() {
		try {
			doc = await pdfjsLib.getDocument(pdfUrl).promise;
			count = doc.numPages;
			const vp = (await doc.getPage(1)).getViewport({ scale: 1 });
			split = vp.width / vp.height > 2.2;
			page = Math.min(Math.max(1, startPage), count);
			await tick();
			root?.requestFullscreen?.().catch(() => {});
			root?.focus();
			await draw();
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}
	onMount(() => void open());

	/** Render one page (or one half of it) to fit a canvas into `box`. */
	async function render(n: number, canvas: HTMLCanvasElement, box: { w: number; h: number }, half: 'left' | 'right' | 'all') {
		if (!doc || n < 1 || n > count) {
			canvas.width = canvas.height = 0;
			return;
		}
		const p = await doc.getPage(n);
		const base = p.getViewport({ scale: 1 });
		const srcW = half === 'all' ? base.width : base.width / 2;
		const scale = Math.min(box.w / srcW, box.h / base.height);
		const dpr = Math.min(window.devicePixelRatio || 1, 2);
		const vp = p.getViewport({ scale: scale * dpr });
		const full = canvas.ownerDocument.createElement('canvas');
		full.width = Math.floor(vp.width);
		full.height = Math.floor(vp.height);
		const ctx = full.getContext('2d');
		if (!ctx) return;
		ctx.fillStyle = '#fff';
		ctx.fillRect(0, 0, full.width, full.height);
		await p.render({ canvasContext: ctx, viewport: vp }).promise;
		const sw = half === 'all' ? full.width : Math.floor(full.width / 2);
		const sx = half === 'right' ? full.width - sw : 0;
		canvas.width = sw;
		canvas.height = full.height;
		canvas.style.width = `${sw / dpr}px`;
		canvas.style.height = `${full.height / dpr}px`;
		canvas.getContext('2d')?.drawImage(full, sx, 0, sw, full.height, 0, 0, sw, full.height);
	}

	async function draw() {
		if (stage && root) await render(page, stage, { w: root.clientWidth, h: root.clientHeight }, split ? 'left' : 'all');
		await drawPresenter();
	}

	function go(n: number) {
		const next = Math.min(Math.max(1, n), count);
		if (next === page) return;
		page = next;
		black = false;
		void draw();
	}

	function onKey(e: KeyboardEvent) {
		const k = e.key;
		if (['ArrowRight', 'ArrowDown', 'PageDown', ' ', 'Enter', 'n'].includes(k)) go(page + 1);
		else if (['ArrowLeft', 'ArrowUp', 'PageUp', 'Backspace', 'p'].includes(k)) go(page - 1);
		else if (k === 'Home') go(1);
		else if (k === 'End') go(count);
		else if (k === 'b' || k === '.') black = !black;
		else if (k === 'Escape') close();
		else return;
		e.preventDefault();
		void drawPresenter();
	}

	// ---- presenter window ----

	function openPresenter() {
		presenter = window.open('', 'thotex-presenter', 'width=1100,height=700');
		if (!presenter) return;
		const d = presenter.document;
		d.title = 'Presenter view';
		d.body.innerHTML = '';
		const style = d.createElement('style');
		style.textContent = `body{margin:0;background:#111;color:#eee;font:14px system-ui,sans-serif;display:grid;grid-template-columns:3fr 2fr;grid-template-rows:1fr auto;height:100vh;gap:12px;padding:12px;box-sizing:border-box}
#cur,#side{min-height:0;display:flex;align-items:center;justify-content:center}#side{flex-direction:column;gap:10px}
canvas{max-width:100%;max-height:100%;background:#fff}#bar{grid-column:1/3;display:flex;gap:16px;align-items:center;font-size:18px}
#bar button{font:inherit;padding:4px 14px;background:#333;color:#eee;border:1px solid #555;border-radius:6px;cursor:pointer}.lbl{color:#999;font-size:12px}`;
		d.head.append(style);
		d.body.innerHTML = `<div id="cur"><canvas id="c1"></canvas></div><div id="side"><span class="lbl" id="l2">Next</span><canvas id="c2"></canvas></div><div id="bar"><button id="prev">◀</button><span id="num"></span><button id="next">▶</button><span id="time"></span><button id="reset">Reset timer</button></div>`;
		d.getElementById('prev')?.addEventListener('click', () => go(page - 1));
		d.getElementById('next')?.addEventListener('click', () => go(page + 1));
		d.getElementById('reset')?.addEventListener('click', () => (started = Date.now()));
		d.addEventListener('keydown', onKey);
		presenter.addEventListener('resize', () => void drawPresenter());
		started = Date.now();
		clearInterval(clock);
		clock = setInterval(tickClock, 1000);
		tickClock();
		void drawPresenter();
	}

	function tickClock() {
		const el = presenter?.document.getElementById('time');
		if (!el) return;
		const s = Math.floor((Date.now() - started) / 1000);
		el.textContent = `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`;
	}

	async function drawPresenter() {
		if (!presenter || presenter.closed) return;
		const d = presenter.document;
		const c1 = d.getElementById('c1') as HTMLCanvasElement | null;
		const c2 = d.getElementById('c2') as HTMLCanvasElement | null;
		const cur = d.getElementById('cur');
		const side = d.getElementById('side');
		const num = d.getElementById('num');
		const l2 = d.getElementById('l2');
		if (num) num.textContent = `${page} / ${count}`;
		if (!c1 || !c2 || !cur || !side) return;
		await render(page, c1, { w: cur.clientWidth, h: cur.clientHeight }, split ? 'left' : 'all');
		// With notes: the notes of this slide; otherwise the next slide.
		if (l2) l2.textContent = split ? 'Notes' : 'Next';
		await render(split ? page : page + 1, c2, { w: side.clientWidth, h: side.clientHeight - 30 }, split ? 'right' : 'all');
	}

	function close() {
		if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
		onClose();
	}

	function onFullscreen() {
		// Leaving full screen with the browser's own key ends the presentation.
		if (!document.fullscreenElement && root && count) close();
	}

	onDestroy(() => {
		clearInterval(clock);
		if (presenter && !presenter.closed) presenter.close();
		void doc?.destroy();
	});
</script>

<svelte:document onfullscreenchange={onFullscreen} />
<svelte:window onresize={() => void draw()} />

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div class="present" bind:this={root} tabindex="0" role="dialog" aria-modal="true" aria-label="Presentation" onkeydown={onKey}>
	{#if error}
		<p class="err">{error}</p>
	{/if}
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
	<canvas bind:this={stage} class:black onclick={() => go(page + 1)} aria-label={`Slide ${page} of ${count}`}></canvas>
	<div class="controls">
		<button class="ctl" aria-label="Previous slide" onclick={() => go(page - 1)}><Icon name="chevron-left" /></button>
		<span class="num">{page} / {count}</span>
		<button class="ctl" aria-label="Next slide" onclick={() => go(page + 1)}><Icon name="chevron-right" /></button>
		<button class="ctl" aria-label="Black screen" aria-pressed={black} onclick={() => (black = !black)}><Icon name="square" /></button>
		<button class="ctl" aria-label="Presenter view" onclick={openPresenter}><Icon name="monitor" /></button>
		<button class="ctl" aria-label="End presentation" onclick={close}><Icon name="x" /></button>
	</div>
</div>

<style>
	.present {
		position: fixed;
		inset: 0;
		z-index: 1000;
		background: #000;
		display: flex;
		align-items: center;
		justify-content: center;
		outline: none;
	}
	canvas {
		cursor: pointer;
	}
	canvas.black {
		visibility: hidden;
	}
	.controls {
		position: absolute;
		bottom: 16px;
		left: 50%;
		transform: translateX(-50%);
		display: flex;
		gap: 6px;
		align-items: center;
		padding: 6px 10px;
		border-radius: 10px;
		background: rgb(0 0 0 / 0.6);
		color: #ddd;
		opacity: 0;
		transition: opacity 0.2s;
	}
	.present:hover .controls,
	.controls:focus-within {
		opacity: 1;
	}
	.ctl {
		background: none;
		border: 0;
		color: inherit;
		padding: 4px;
		cursor: pointer;
		display: flex;
	}
	.num {
		font-variant-numeric: tabular-nums;
		min-width: 64px;
		text-align: center;
	}
	.err {
		color: #f88;
	}
</style>
