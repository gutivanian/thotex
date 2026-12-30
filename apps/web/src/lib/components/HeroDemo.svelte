<!--
	HeroDemo — landing illustration: three authors type in turn, each edit compiles
	and fills in the PDF page. Everything is derived from one clock (`t`), which
	stops off screen, in a hidden tab, when paused, and under "reduce motion"
	(the finished paper is shown instead).
-->
<script lang="ts">
	import { onMount } from 'svelte';
	import Icon from './Icon.svelte';

	type Edit = { who: string; color: string; text: string; at: number };

	const CHAR = 55;
	const COMPILE = 800;
	const LOOP = 16000;
	const EDITS: Edit[] = [
		{ who: 'Ana', color: 'var(--c-accent-solid)', text: '  y = \\frac{1}{2} g t^2', at: 1000 },
		{ who: 'Budi', color: 'var(--c-primary-solid)', text: '\\includegraphics{fall}', at: 4400 },
		{ who: 'Citra', color: 'var(--c-success)', text: '\\bibliography{physics}', at: 7800 }
	];
	const LINES: (string | number)[] = [
		'\\documentclass{article}',
		'\\title{How Apples Fall}',
		'\\begin{document}',
		'\\maketitle',
		'\\section{Introduction}',
		'An apple at rest falls',
		'\\begin{equation}',
		0,
		'\\end{equation}',
		1,
		2,
		'\\end{document}'
	];

	const typedAt = (e: Edit) => e.at + e.text.length * CHAR + 250;

	let t = $state(LOOP - 1);
	let playing = $state(false);
	let visible = $state(true);
	let root: HTMLElement;

	const typed = $derived(EDITS.map((e) => e.text.slice(0, Math.max(0, Math.floor((t - e.at) / CHAR)))));
	const done = $derived(EDITS.map((e) => t >= typedAt(e) + COMPILE));
	const compiling = $derived(EDITS.some((e) => t >= typedAt(e) && t < typedAt(e) + COMPILE));
	const active = $derived(Math.max(0, EDITS.findLastIndex((e) => t >= e.at - 500)));

	/** Split a source line into commands and plain text for colouring. */
	const tokens = (s: string) => s.split(/(\\[a-zA-Z]+)/).filter(Boolean);

	onMount(() => {
		if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
			t = 0;
			playing = true;
		}
		const io = new IntersectionObserver(([e]) => (visible = e.isIntersecting));
		io.observe(root);
		return () => io.disconnect();
	});

	$effect(() => {
		if (!playing || !visible) return;
		let last = performance.now();
		const timer = setInterval(() => {
			const now = performance.now();
			// A hidden tab throttles timers: never jump ahead by more than one beat.
			t = (t + Math.min(now - last, 100)) % LOOP;
			last = now;
		}, CHAR);
		return () => clearInterval(timer);
	});
</script>

<div class="shot" bind:this={root}>
	<div class="win">
		<div class="bar">
			<span class="dot"></span><span class="dot"></span><span class="dot"></span>
			<em aria-hidden="true">main.tex</em>
			<div class="people" aria-hidden="true">
				{#each EDITS as e, i (e.who)}
					<b style:background={e.color} class:on={i === active}>{e.who[0]}</b>
				{/each}
			</div>
			<button
				type="button"
				onclick={() => (playing = !playing)}
				aria-label={playing ? 'Pause demo' : 'Play demo'}
				title={playing ? 'Pause' : 'Play'}
			>
				<Icon name={playing ? 'pause' : 'play'} size={14} />
			</button>
		</div>
		<div class="code" aria-hidden="true">
			{#each LINES as line, n (n)}
				{@const src = typeof line === 'number' ? typed[line] : line}
				<div class="line">
					{#each tokens(src) as tok, k (k)}<span class:k={tok[0] === '\\'}>{tok}</span>{/each}{#if line === active}<span
							class="caret"
							style:--who={EDITS[active].color}><i>{EDITS[active].who}</i></span
						>{/if}
				</div>
			{/each}
		</div>
	</div>

	<div class="page" aria-hidden="true">
		<div class="progress" class:run={compiling}></div>
		<p class="title">How Apples Fall</p>
		<p class="by">Ana, Budi and Citra</p>
		<p class="h">1&ensp;Introduction</p>
		<p>An apple at rest falls a distance that grows with the square of time. Air is ignored throughout.</p>
		<div class="part eq" class:in={done[0]}>
			<span><i>y</i> =</span>
			<span class="frac"><span>1</span><span>2</span></span>
			<span><i>g t</i><sup>2</sup></span>
			<small>(1)</small>
		</div>
		<div class="part" class:in={done[1]}>
			<svg viewBox="0 0 200 92" class="plot">
				<path class="grid" d="M22 58H192M22 34H192M64 10V82M107 10V82M150 10V82" />
				<path class="axis" d="M22 8V82H194" />
				<path class="curve" pathLength="1" d="M22 82C75 82 135 60 188 12" />
				<text x="10" y="16">y</text>
				<text x="188" y="91">t</text>
			</svg>
			<p class="cap"><b>Figure 1.</b> Distance fallen over time.</p>
		</div>
		<div class="part" class:in={done[2]}>
			<p class="h">References</p>
			<p class="ref">[1]&ensp;I. Newton. <i>Principia</i>. London, 1687.</p>
		</div>
	</div>
</div>

<style>
	.shot {
		position: relative;
	}
	.win {
		border: 1px solid var(--c-border);
		border-radius: var(--radius-xl);
		background: var(--c-panel);
		box-shadow: var(--shadow-lg);
		overflow: hidden;
	}
	.bar {
		display: flex;
		align-items: center;
		gap: 6px;
		height: 42px;
		padding: 0 6px 0 12px;
		border-bottom: 1px solid var(--c-border);
		background: var(--c-surface);
	}
	.dot {
		width: 10px;
		height: 10px;
		border-radius: 50%;
		background: var(--c-border-strong);
		opacity: 0.5;
	}
	.bar em {
		margin-left: 8px;
		font: 12px var(--font-mono);
		color: var(--c-muted);
	}
	.people {
		display: flex;
		margin-left: auto;
	}
	.people b {
		display: grid;
		place-items: center;
		width: 24px;
		height: 24px;
		margin-left: -5px;
		border: 2px solid var(--c-surface);
		border-radius: 50%;
		color: var(--c-panel);
		font: 600 11px var(--font-sans);
		transition: transform 0.2s var(--ease-out);
	}
	.people b.on {
		z-index: 1;
		transform: scale(1.18);
	}
	.bar button {
		display: grid;
		place-items: center;
		width: 32px;
		height: 32px;
		border: 0;
		border-radius: var(--radius-md);
		background: none;
		color: var(--c-muted);
		cursor: pointer;
	}
	.bar button:hover {
		background: var(--c-raised);
		color: var(--c-fg);
	}

	/* ---- source ---- */
	.code {
		padding: 16px 16px 52px;
		font: 12.5px/22px var(--font-mono);
		white-space: pre;
	}
	.line {
		height: 22px;
	}
	.k {
		color: var(--c-primary-text);
	}
	.caret {
		position: relative;
		display: inline-block;
		width: 2px;
		height: 17px;
		margin-left: 1px;
		vertical-align: -4px;
		background: var(--who);
	}
	.caret i {
		position: absolute;
		left: 0;
		bottom: 100%;
		padding: 0 6px;
		border-radius: 4px 4px 4px 0;
		background: var(--who);
		color: var(--c-panel);
		font: 600 11px/17px var(--font-sans);
	}

	/* ---- typeset page: always white paper ---- */
	.page {
		position: relative;
		width: min(74%, 300px);
		margin: -44px 12px 0 auto;
		padding: 22px 22px 18px;
		border-radius: 6px;
		overflow: hidden;
		background: white;
		color: #222;
		box-shadow: var(--shadow-lg);
		font: 10px/1.5 'Iowan Old Style', 'Palatino Linotype', Georgia, serif;
	}
	.page p {
		margin: 0;
		text-align: justify;
	}
	.page .title {
		font-size: 17px;
		line-height: 1.2;
		text-align: center;
	}
	.page .by {
		margin: 4px 0 10px;
		text-align: center;
	}
	.page .h {
		margin-bottom: 3px;
		font-size: 12px;
		font-weight: 700;
	}
	.progress {
		position: absolute;
		inset: 0 0 auto;
		height: 3px;
		background: #9a5a96;
		transform: scaleX(0);
		transform-origin: left;
	}
	.progress.run {
		transform: scaleX(1);
		transition: transform 0.75s var(--ease-out);
	}
	/* Faint lines hold the place of a part until its edit has compiled. */
	.part {
		position: relative;
	}
	.part::before {
		content: '';
		position: absolute;
		inset: 7px 0;
		background: repeating-linear-gradient(#f1ecf0 0 5px, transparent 5px 14px);
		transition: opacity 0.35s var(--ease-out);
	}
	.part > * {
		opacity: 0;
		transition: opacity 0.35s var(--ease-out);
	}
	.in::before {
		opacity: 0;
	}
	.in > * {
		opacity: 1;
	}
	.eq {
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 4px;
		padding: 6px 0;
		font-size: 14px;
		line-height: 1.2;
	}
	.eq small {
		position: absolute;
		right: 0;
		font-size: 10px;
	}
	.eq sup {
		font-size: 9px;
		line-height: 0;
	}
	.frac {
		display: grid;
		font-size: 11px;
		text-align: center;
	}
	.frac span:first-child {
		padding: 0 2px;
		border-bottom: 1px solid;
	}
	.plot {
		display: block;
		width: 100%;
		fill: none;
		stroke: #222;
	}
	.plot .grid {
		stroke: #e6e0e5;
	}
	.plot .curve {
		stroke: #7a63c4;
		stroke-width: 2.5;
		stroke-linecap: round;
		stroke-dasharray: 1;
		stroke-dashoffset: 1;
	}
	.in .curve {
		stroke-dashoffset: 0;
		transition: stroke-dashoffset 1.1s 0.15s var(--ease-out);
	}
	.plot text {
		fill: #222;
		stroke: none;
		font-size: 11px;
		font-style: italic;
	}
	.page .cap {
		margin: 2px 0 8px;
		font-size: 9px;
		text-align: center;
	}
	.page .ref {
		font-size: 9px;
		text-align: left;
	}

	@media (min-width: 900px) {
		.shot {
			padding-bottom: 76px;
		}
		.code {
			padding-bottom: 22px;
		}
		.page {
			position: absolute;
			right: 18px;
			bottom: 0;
			width: min(52%, 276px);
			margin: 0;
		}
	}
</style>
