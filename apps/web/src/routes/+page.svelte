<!--
	Landing page for visitors; signed-in users go straight to their projects.
	Mobile first: one column, the editor illustration simplifies on phones.
-->
<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { getToken } from '$lib/auth';
	import { prefs, cycleTheme } from '$lib/prefs.svelte';
	import Icon, { type IconName } from '$lib/components/Icon.svelte';

	let signedIn = $state(true);

	onMount(() => {
		if (getToken()) goto('/projects', { replaceState: true });
		else signedIn = false;
	});

	const FEATURES: { icon: IconName; title: string; text: string }[] = [
		{ icon: 'users', title: 'Write together', text: 'Live co-editing, comments, chat and tracked changes on every file.' },
		{ icon: 'refresh', title: 'Fast compiles', text: 'Incremental XeLaTeX, pdfLaTeX or LuaLaTeX with readable error logs and SyncTeX.' },
		{ icon: 'arrow-left-right', title: 'Compare versions', text: 'A PDF with every change since a version, a date or a branch marked.' },
		{ icon: 'book', title: 'References', text: 'Find papers, cite by DOI or arXiv, import from Zotero, Mendeley and BibTeX.' },
		{ icon: 'git-branch', title: 'Git and GitHub', text: 'Clone, branch and push, or keep a GitHub repository in sync.' },
		{ icon: 'sparkle', title: 'AI help', text: 'Plain-language explanations of errors and help polishing your writing.' },
		{ icon: 'external', title: 'Export anywhere', text: 'PDF, HTML, OpenDocument, an arXiv-ready package or the source as ZIP.' },
		{ icon: 'target', title: 'Yours to host', text: 'Self-hosted, sandboxed compiles, plain LaTeX files you can always take with you.' }
	];

	const STEPS: { title: string; text: string }[] = [
		{ title: 'Start a project', text: 'From a template, a ZIP or a GitHub repository.' },
		{ title: 'Write and compile', text: 'Source and PDF side by side, one key to recompile.' },
		{ title: 'Share and publish', text: 'Invite co-authors, review changes, export the result.' }
	];
</script>

<svelte:head>
	<title>ThoTeX — collaborative LaTeX editor</title>
	<meta name="description" content="Write LaTeX together: live co-editing, fast compiles, tracked changes, references, Git and exports. Self-hosted." />
</svelte:head>

{#if signedIn}
	<div class="boot" aria-busy="true">
		<span class="mark" aria-hidden="true">T</span>
		<span class="sr-only">Loading ThoTeX…</span>
	</div>
{:else}
	<a class="skip" href="#main">Skip to content</a>
	<header class="nav">
		<a class="brand" href="/" aria-label="ThoTeX home"><span class="mark" aria-hidden="true">T</span><span>ThoTeX</span></a>
		<nav class="links" aria-label="Sections">
			<a href="#features">Features</a>
			<a href="#how">How it works</a>
		</nav>
		<div class="actions">
			<button class="icon-btn" onclick={cycleTheme} aria-label={`Theme: ${prefs.theme}`} title={`Theme: ${prefs.theme}`}>
				<Icon name={prefs.theme === 'dark' ? 'moon' : prefs.theme === 'light' ? 'sun' : 'monitor'} />
			</button>
			<a class="btn ghost" href="/login">Sign in</a>
			<a class="btn primary hide-xs" href="/login?mode=register">Get started</a>
		</div>
	</header>

	<main id="main">
		<section class="hero" aria-labelledby="hero-title">
			<div class="hero-copy">
				<p class="eyebrow">Collaborative LaTeX, self-hosted</p>
				<h1 id="hero-title">Write LaTeX <span class="ink">together</span>.</h1>
				<p class="lede">Source and PDF side by side, live co-editing and fast compiles — with every file kept as plain LaTeX.</p>
				<div class="cta">
					<a class="btn primary lg" href="/login?mode=register">Start writing <Icon name="arrow-right" size={16} /></a>
					<a class="btn lg" href="/login">Sign in</a>
				</div>
				<ul class="ticks" aria-label="Highlights">
					<li><Icon name="check" size={15} /> Free to use</li>
					<li><Icon name="check" size={15} /> Works on your phone</li>
					<li><Icon name="check" size={15} /> No lock-in</li>
				</ul>
			</div>

			<div class="shot" aria-hidden="true">
				<div class="win">
					<div class="win-bar"><span></span><span></span><span></span><em>main.tex</em></div>
					<pre class="code"><span class="k">\documentclass</span>&#123;article&#125;
<span class="k">\usepackage</span>&#123;amsmath&#125;
<span class="k">\begin</span>&#123;document&#125;
<span class="k">\section</span>&#123;Introduction&#125;
Energy and mass are
<span class="k">\begin</span>&#123;equation&#125;
  E = mc^2
<span class="k">\end</span>&#123;equation&#125;
<span class="k">\end</span>&#123;document&#125;</pre>
					<div class="cursor-tag">Ana</div>
				</div>
				<div class="page">
					<p class="pt">1&ensp;Introduction</p>
					<p class="pl"></p>
					<p class="pl short"></p>
					<p class="eq"><i>E</i> = <i>mc</i><sup>2</sup><span>(1)</span></p>
					<p class="pl"></p>
					<p class="pl mid"></p>
				</div>
			</div>
		</section>

		<section id="features" class="features" aria-labelledby="features-title">
			<h2 id="features-title">Everything a paper needs</h2>
			<ul class="grid">
				{#each FEATURES as f (f.title)}
					<li class="feature">
						<span class="ficon"><Icon name={f.icon} size={18} /></span>
						<h3>{f.title}</h3>
						<p>{f.text}</p>
					</li>
				{/each}
			</ul>
		</section>

		<section id="how" class="how" aria-labelledby="how-title">
			<h2 id="how-title">How it works</h2>
			<ol class="steps">
				{#each STEPS as s, i (s.title)}
					<li>
						<span class="num" aria-hidden="true">{i + 1}</span>
						<div>
							<h3>{s.title}</h3>
							<p>{s.text}</p>
						</div>
					</li>
				{/each}
			</ol>
		</section>

		<section class="final" aria-labelledby="final-title">
			<h2 id="final-title">Your next paper starts here.</h2>
			<a class="btn primary lg" href="/login?mode=register">Create a free account</a>
		</section>
	</main>

	<footer class="foot">
		<span class="brand small"><span class="mark" aria-hidden="true">T</span>ThoTeX</span>
		<span class="muted">Collaborative LaTeX, self-hosted.</span>
		<a href="/login">Sign in</a>
	</footer>
{/if}

<style>
	.boot {
		min-height: 100dvh;
		display: grid;
		place-items: center;
	}
	.mark {
		display: inline-grid;
		place-items: center;
		width: 32px;
		height: 32px;
		border-radius: 9px;
		background: linear-gradient(135deg, var(--c-primary), var(--c-accent));
		color: var(--c-primary-fg);
		font: 700 18px var(--font-display);
	}
	.boot .mark {
		width: 40px;
		height: 40px;
	}
	.skip {
		position: absolute;
		left: -999px;
		top: 8px;
		z-index: 10;
		padding: 8px 12px;
		border-radius: var(--radius-md);
		background: var(--c-panel);
		color: var(--c-fg);
	}
	.skip:focus {
		left: 8px;
	}

	/* ---- nav ---- */
	.nav {
		position: sticky;
		top: 0;
		z-index: 5;
		display: flex;
		align-items: center;
		gap: var(--space-3);
		padding: var(--space-3) var(--space-4);
		background: color-mix(in oklch, var(--c-bg) 88%, transparent);
		backdrop-filter: blur(10px);
		border-bottom: 1px solid color-mix(in oklch, var(--c-border) 60%, transparent);
	}
	.brand {
		display: inline-flex;
		align-items: center;
		gap: 10px;
		color: var(--c-fg);
		font: 700 20px var(--font-display);
		text-decoration: none;
	}
	.brand.small {
		font-size: 16px;
	}
	.brand.small .mark {
		width: 24px;
		height: 24px;
		font-size: 14px;
		border-radius: 7px;
	}
	.links {
		display: none;
		gap: var(--space-5);
		margin-left: var(--space-6);
	}
	.links a {
		color: var(--text-2);
		text-decoration: none;
		font-weight: 500;
	}
	.links a:hover {
		color: var(--c-fg);
	}
	.actions {
		margin-left: auto;
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.btn {
		text-decoration: none;
	}
	.btn.lg {
		height: 48px;
		padding: 0 22px;
		font-size: 15px;
		border-radius: var(--radius-lg);
	}

	/* ---- hero ---- */
	:global(body) {
		/* Neutral secondary text (the palette's secondary is a hue). */
		--text-2: color-mix(in oklch, var(--c-fg) 72%, var(--c-bg));
	}
	main {
		max-width: 1160px;
		margin: 0 auto;
		padding: 0 var(--space-4);
	}
	.hero {
		display: grid;
		gap: var(--space-8);
		padding: var(--space-8) 0 var(--space-12);
	}
	.eyebrow {
		margin: 0 0 var(--space-3);
		color: var(--c-primary-text);
		font-size: 12px;
		font-weight: 600;
		letter-spacing: 0.08em;
		text-transform: uppercase;
	}
	h1 {
		margin: 0;
		font: 600 clamp(40px, 11vw, 72px) / 1.02 var(--font-display);
		letter-spacing: -0.02em;
	}
	.ink {
		background: linear-gradient(transparent 70%, var(--c-accent-soft) 70%);
	}
	.lede {
		margin: var(--space-4) 0 0;
		max-width: 46ch;
		color: var(--text-2);
		font-size: 17px;
		line-height: 1.6;
	}
	.cta {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-3);
		margin-top: var(--space-6);
	}
	.cta .btn {
		flex: 1 1 160px;
		justify-content: center;
	}
	.ticks {
		list-style: none;
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2) var(--space-4);
		margin: var(--space-5) 0 0;
		padding: 0;
		color: var(--text-2);
		font-size: 14px;
	}
	.ticks li {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.ticks :global(svg) {
		color: var(--c-success);
	}

	/* the illustration */
	.shot {
		position: relative;
		padding-bottom: 120px;
	}
	.win {
		position: relative;
		border: 1px solid var(--c-border);
		border-radius: var(--radius-xl);
		background: var(--c-panel);
		box-shadow: var(--shadow-lg);
		overflow: hidden;
	}
	.win-bar {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 10px 12px;
		border-bottom: 1px solid var(--c-border);
		background: var(--c-surface);
	}
	.win-bar span {
		width: 10px;
		height: 10px;
		border-radius: 50%;
		background: var(--c-border-strong);
		opacity: 0.5;
	}
	.win-bar em {
		margin-left: 8px;
		font: 12px var(--font-mono);
		font-style: normal;
		color: var(--c-muted);
	}
	.code {
		margin: 0;
		padding: 14px 16px 18px;
		font: 13px/1.7 var(--font-mono);
		color: var(--c-fg);
		white-space: pre;
		overflow: hidden;
	}
	.code .k {
		color: var(--c-primary-text);
	}
	.cursor-tag {
		position: absolute;
		left: 150px;
		top: 132px;
		padding: 1px 6px;
		border-radius: 4px;
		background: var(--c-accent-solid);
		color: var(--c-accent-fg);
		font: 600 11px var(--font-sans);
	}
	.cursor-tag::before {
		content: '';
		position: absolute;
		left: 0;
		top: 100%;
		width: 2px;
		height: 18px;
		background: var(--c-accent-solid);
	}
	.page {
		position: absolute;
		right: 4%;
		bottom: 0;
		width: min(48%, 260px);
		aspect-ratio: 1 / 1.1;
		padding: 18px 18px;
		border-radius: 6px;
		background: white;
		color: #222;
		box-shadow: var(--shadow-lg);
		font-family: 'Iowan Old Style', Georgia, serif;
	}
	.page p {
		margin: 0 0 9px;
	}
	.pt {
		font-weight: 700;
		font-size: 13px;
	}
	.pl {
		height: 6px;
		border-radius: 3px;
		background: #e6e2e6;
	}
	.pl.short {
		width: 62%;
	}
	.pl.mid {
		width: 80%;
	}
	.eq {
		display: flex;
		justify-content: center;
		position: relative;
		font-size: 14px;
		padding: 4px 0;
	}
	.eq span {
		position: absolute;
		right: 0;
		font-size: 11px;
	}

	/* ---- features ---- */
	.features,
	.how {
		padding: var(--space-12) 0 var(--space-6);
	}
	h2 {
		margin: 0 0 var(--space-6);
		font: 600 clamp(28px, 7vw, 40px) / 1.1 var(--font-display);
		letter-spacing: -0.01em;
	}
	.grid {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: var(--space-3);
	}
	.feature {
		padding: var(--space-5);
		border: 1px solid var(--c-border);
		border-radius: var(--radius-xl);
		background: var(--c-panel);
	}
	.ficon {
		display: inline-grid;
		place-items: center;
		width: 36px;
		height: 36px;
		border-radius: 10px;
		background: var(--c-primary-soft);
		color: var(--c-primary-text);
	}
	h3 {
		margin: var(--space-3) 0 var(--space-1);
		font-size: 16px;
	}
	.feature p,
	.steps p {
		margin: 0;
		color: var(--text-2);
		line-height: 1.55;
	}

	/* ---- steps ---- */
	.steps {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: var(--space-4);
	}
	.steps li {
		display: flex;
		gap: var(--space-4);
		align-items: flex-start;
	}
	.steps h3 {
		margin-top: 2px;
	}
	.num {
		flex: none;
		display: grid;
		place-items: center;
		width: 36px;
		height: 36px;
		border-radius: 50%;
		background: var(--c-accent-soft);
		color: var(--c-accent-text);
		font: 700 16px var(--font-display);
	}

	/* ---- final call to action ---- */
	.final {
		margin: var(--space-12) 0;
		padding: var(--space-8) var(--space-5);
		border-radius: var(--radius-xl);
		background: linear-gradient(135deg, var(--c-primary-soft), var(--c-accent-soft));
		text-align: center;
		display: grid;
		justify-items: center;
		gap: var(--space-2);
	}
	.final h2 {
		margin-bottom: var(--space-4);
	}

	.foot {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-3) var(--space-5);
		max-width: 1160px;
		margin: 0 auto;
		padding: var(--space-6) var(--space-4) calc(var(--space-6) + env(safe-area-inset-bottom));
		border-top: 1px solid var(--c-border);
		font-size: 14px;
	}
	.foot a {
		margin-left: auto;
		color: var(--c-primary-text);
	}
	.muted {
		color: var(--c-muted);
	}

	/* ---- larger screens ---- */
	@media (max-width: 380px) {
		.hide-xs {
			display: none;
		}
		.cursor-tag {
			display: none;
		}
	}
	@media (min-width: 640px) {
		.grid {
			grid-template-columns: repeat(2, 1fr);
		}
		.steps {
			grid-template-columns: repeat(3, 1fr);
		}
		.steps li {
			flex-direction: column;
		}
		.cta .btn {
			flex: none;
		}
	}
	@media (min-width: 900px) {
		.nav {
			padding: var(--space-3) var(--space-8);
		}
		.links {
			display: flex;
		}
		main {
			padding: 0 var(--space-8);
		}
		.shot {
			padding-bottom: 72px;
		}
		.page {
			width: min(58%, 260px);
		}
		.hero {
			grid-template-columns: 1.05fr 1fr;
			align-items: center;
			padding: var(--space-12) 0 var(--space-8);
			min-height: min(64vh, 620px);
		}
		.grid {
			grid-template-columns: repeat(4, 1fr);
		}
		.final {
			padding: var(--space-12);
		}
	}
	@media (prefers-reduced-motion: no-preference) {
		.feature {
			transition: border-color 0.15s, transform 0.15s;
		}
		.feature:hover {
			border-color: var(--c-border-strong);
			transform: translateY(-2px);
		}
	}
</style>
