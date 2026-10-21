<!--
	FontBrowser — fonts XeLaTeX and LuaLaTeX can use on the server, previewed
	with the font files themselves (loaded as they scroll into view).
-->
<script lang="ts">
	import Modal from './Modal.svelte';
	import { ApiError, fetchFontFile, listFonts, type FontFamily } from '$lib/api';

	interface Props {
		open: boolean;
		engine: string;
		canWrite: boolean;
		onClose: () => void;
		/** Make a family the document's main font. */
		onUse: (family: string) => void;
		onSessionError: (e: unknown) => boolean;
	}

	let { open, engine, canWrite, onClose, onUse, onSessionError }: Props = $props();

	let fonts = $state<FontFamily[]>([]);
	let loading = $state(false);
	let error = $state<string | null>(null);
	let query = $state('');
	let source = $state<'all' | 'texlive' | 'system'>('all');
	let sample = $state('The quick brown fox jumps over the lazy dog 0123456789');
	/** Preview font-family names that are ready, by file id. */
	let ready = $state<Record<string, string>>({});
	const loadingIds = new Set<string>();

	const shown = $derived.by(() => {
		const q = query.trim().toLowerCase();
		return fonts.filter((f) => (source === 'all' || f.source === source) && (!q || f.family.toLowerCase().includes(q))).slice(0, 300);
	});

	$effect(() => {
		if (!open || fonts.length || loading || error) return;
		loading = true;
		error = null;
		listFonts()
			.then((f) => (fonts = f))
			.catch((e) => {
				if (!onSessionError(e)) error = e instanceof ApiError ? e.message : String(e);
			})
			.finally(() => (loading = false));
	});

	/** Regular face (or the first) of a family. */
	function regular(f: FontFamily) {
		return f.styles.find((s) => /^(regular|book|roman|normal)$/i.test(s.style)) ?? f.styles[0];
	}

	async function load(id: string) {
		if (ready[id] || loadingIds.has(id)) return;
		loadingIds.add(id);
		try {
			const name = `thotex-font-${id}`;
			const face = new FontFace(name, await fetchFontFile(id));
			await face.load();
			document.fonts.add(face);
			ready = { ...ready, [id]: name };
		} catch {
			/* collections or unsupported formats: the name is shown in the UI font */
		}
	}

	/** Load a family's preview when its row becomes visible. */
	function lazy(node: HTMLElement, id: string) {
		const io = new IntersectionObserver((entries) => {
			if (entries.some((e) => e.isIntersecting)) {
				void load(id);
				io.disconnect();
			}
		});
		io.observe(node);
		return { destroy: () => io.disconnect() };
	}

	const needsUnicodeEngine = $derived(engine === 'pdflatex');
</script>

<Modal {open} title="Fonts" {onClose} width="680px">
	<div class="panel">
		<div class="row">
			<input class="field grow" type="search" placeholder="Search fonts" aria-label="Search fonts" bind:value={query} />
			<select class="field" aria-label="Font source" bind:value={source}>
				<option value="all">All</option>
				<option value="texlive">TeX Live</option>
				<option value="system">System</option>
			</select>
		</div>
		<input class="field" aria-label="Sample text" bind:value={sample} />
		{#if needsUnicodeEngine}<p class="warn">pdfLaTeX cannot load these fonts; switch the compiler to XeLaTeX or LuaLaTeX.</p>{/if}
		{#if loading}<p class="muted" role="status">Loading…</p>{/if}
		{#if error}<p class="err" role="alert">{error}</p>{/if}
		<ul class="list" aria-label="Fonts">
			{#each shown as f (f.family + f.source)}
				{@const reg = regular(f)}
				<li use:lazy={reg.id}>
					<div class="head">
						<span class="name">{f.family}</span>
						<span class="meta">{f.styles.length} style{f.styles.length === 1 ? '' : 's'} · {f.source === 'texlive' ? 'TeX Live' : 'System'}</span>
						<button class="btn ghost sm" onclick={() => void navigator.clipboard?.writeText(f.family)}>Copy name</button>
						{#if canWrite}<button class="btn sm" disabled={needsUnicodeEngine} onclick={() => onUse(f.family)}>Use as main font</button>{/if}
					</div>
					<div class="sample" style:font-family={ready[reg.id] ? `'${ready[reg.id]}'` : undefined}>{sample}</div>
				</li>
			{:else}
				{#if !loading}<li class="muted">No fonts found.</li>{/if}
			{/each}
		</ul>
	</div>
</Modal>

<style>
	.panel {
		display: grid;
		gap: 10px;
	}
	.row {
		display: flex;
		gap: 8px;
	}
	.grow {
		flex: 1;
	}
	.list {
		list-style: none;
		margin: 0;
		padding: 0;
		max-height: 56vh;
		overflow: auto;
		display: grid;
		gap: 4px;
	}
	.list li {
		padding: 8px 4px;
		border-bottom: 1px solid var(--c-border);
	}
	.head {
		display: flex;
		gap: 8px;
		align-items: center;
		flex-wrap: wrap;
	}
	.name {
		font-weight: 600;
	}
	.meta {
		flex: 1;
		color: var(--c-muted);
		font-size: 12px;
	}
	.sm {
		height: 26px;
		font-size: 12px;
	}
	.sample {
		font-size: 20px;
		margin-top: 4px;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.muted {
		color: var(--c-muted);
		margin: 0;
	}
	.warn {
		color: var(--c-warning);
		margin: 0;
		font-size: 13px;
	}
	.err {
		color: var(--c-error);
		margin: 0;
	}
</style>
