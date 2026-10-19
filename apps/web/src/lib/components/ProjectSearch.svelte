<!-- ProjectSearch — search across every text file in the project (case / regex / whole word). -->
<script lang="ts">
	import Icon from './Icon.svelte';

	interface Props {
		files: string[];
		/** Returns the current text of a file (open buffers win over the server copy). */
		getContent: (path: string) => Promise<string>;
		onOpen: (path: string, line: number) => void;
		onClose: () => void;
	}

	let { files, getContent, onOpen, onClose }: Props = $props();

	interface Hit {
		line: number;
		before: string;
		match: string;
		after: string;
	}

	let query = $state('');
	let caseSensitive = $state(false);
	let regex = $state(false);
	let wholeWord = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let results = $state<{ path: string; hits: Hit[] }[] | null>(null);
	let input = $state<HTMLInputElement | null>(null);

	$effect(() => {
		input?.focus();
	});

	const total = $derived(results?.reduce((n, r) => n + r.hits.length, 0) ?? 0);
	const TEXT = /\.(tex|bib|sty|cls|txt|md|bbx|cbx|cfg|def|ltx|dtx|ins|latexmkrc)$|^[^.]+$/i;

	function buildRegex(): RegExp | null {
		let src = regex ? query : query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
		if (wholeWord) src = `\\b${src}\\b`;
		try {
			return new RegExp(src, caseSensitive ? 'g' : 'gi');
		} catch (e) {
			error = `Invalid regular expression: ${e instanceof Error ? e.message : String(e)}`;
			return null;
		}
	}

	async function run() {
		error = null;
		if (!query) {
			results = null;
			return;
		}
		const re = buildRegex();
		if (!re) return;
		busy = true;
		try {
			const out: { path: string; hits: Hit[] }[] = [];
			const targets = files.filter((f) => TEXT.test(f.split('/').pop() ?? f));
			const contents = await Promise.all(targets.map((p) => getContent(p).catch(() => '')));
			targets.forEach((path, fi) => {
				const hits: Hit[] = [];
				contents[fi].split('\n').forEach((text, li) => {
					re.lastIndex = 0;
					let m: RegExpExecArray | null;
					while ((m = re.exec(text)) && hits.length < 200) {
						if (m[0] === '') {
							re.lastIndex++;
							continue;
						}
						const start = Math.max(0, m.index - 30);
						hits.push({
							line: li + 1,
							before: (start > 0 ? '…' : '') + text.slice(start, m.index),
							match: m[0],
							after: text.slice(m.index + m[0].length, m.index + m[0].length + 60)
						});
					}
				});
				if (hits.length) out.push({ path, hits });
			});
			results = out;
		} finally {
			busy = false;
		}
	}
</script>

<div class="search">
	<div class="head">
		<span class="title">Search</span>
		<button class="icon-btn" aria-label="Close search" onclick={onClose}><Icon name="x" /></button>
	</div>
	<form
		class="controls"
		onsubmit={(e) => {
			e.preventDefault();
			void run();
		}}
	>
		<div class="row">
			<input class="field" bind:this={input} bind:value={query} placeholder="Search all project files" aria-label="Search all project files" />
			<button class="btn primary" type="submit" disabled={busy}>{busy ? '…' : 'Search'}</button>
		</div>
		<div class="opts" role="group" aria-label="Search options">
			<button type="button" class="opt" aria-pressed={caseSensitive} title="Match case" onclick={() => (caseSensitive = !caseSensitive)}>Aa</button>
			<button type="button" class="opt mono" aria-pressed={regex} title="Regular expression" onclick={() => (regex = !regex)}>.*</button>
			<button type="button" class="opt" aria-pressed={wholeWord} title="Whole word" onclick={() => (wholeWord = !wholeWord)}><u>W</u></button>
		</div>
	</form>
	<div class="results">
		{#if error}
			<p class="error">{error}</p>
		{:else if results === null}
			<p class="hint">Find text across every file in this project.</p>
		{:else if results.length === 0}
			<p class="hint">No results for “{query}”.</p>
		{:else}
			<p class="summary">{total} result{total === 1 ? '' : 's'} in {results.length} file{results.length === 1 ? '' : 's'}</p>
			{#each results as r (r.path)}
				<div class="group">
					<div class="file"><Icon name="file-text" size={14} /> {r.path} <span class="n">{r.hits.length}</span></div>
					{#each r.hits as h, i (i)}
						<button class="hit" onclick={() => onOpen(r.path, h.line)}>
							<span class="ln">{h.line}</span>
							<span class="txt">{h.before}<mark>{h.match}</mark>{h.after}</span>
						</button>
					{/each}
				</div>
			{/each}
		{/if}
	</div>
</div>

<style>
	.search {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
	}
	.head {
		display: flex;
		align-items: center;
		height: var(--toolbar-h);
		padding: 0 var(--space-2) 0 var(--space-3);
		border-bottom: 1px solid var(--c-border);
	}
	.title {
		flex: 1;
		font-family: var(--font-display);
		font-weight: 600;
		font-size: 15px;
	}
	.controls {
		padding: var(--space-3);
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		border-bottom: 1px solid var(--c-border);
	}
	.row {
		display: flex;
		gap: var(--space-2);
	}
	.row .field {
		height: 32px;
		min-width: 0;
	}
	.opts {
		display: flex;
		gap: 4px;
	}
	.opt {
		height: 26px;
		min-width: 30px;
		padding: 0 6px;
		border: 1px solid var(--c-border);
		border-radius: var(--radius-sm);
		background: var(--c-panel);
		color: var(--c-muted);
		font-size: 12px;
		font-weight: 600;
	}
	.opt[aria-pressed='true'] {
		background: var(--c-primary-soft);
		border-color: var(--c-primary);
		color: var(--c-primary-text);
	}
	.results {
		flex: 1;
		overflow-y: auto;
		padding: var(--space-2) var(--space-1);
	}
	.hint,
	.summary,
	.error {
		margin: var(--space-2) var(--space-2);
		font-size: 12px;
		color: var(--c-muted);
	}
	.error {
		color: var(--c-error);
	}
	.group {
		margin-bottom: var(--space-2);
	}
	.file {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 4px var(--space-2);
		font-size: 12px;
		font-weight: 600;
	}
	.n {
		margin-left: auto;
		font-weight: 500;
		color: var(--c-muted);
	}
	.hit {
		display: flex;
		gap: var(--space-2);
		width: 100%;
		padding: 3px var(--space-2);
		border: none;
		border-radius: var(--radius-sm);
		background: none;
		text-align: left;
		font-family: var(--font-mono);
		font-size: 11.5px;
	}
	.hit:hover {
		background: var(--c-raised);
	}
	.ln {
		min-width: 28px;
		color: var(--c-muted);
		text-align: right;
	}
	.txt {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--c-muted);
	}
	mark {
		background: var(--c-warning-soft);
		color: var(--c-fg);
		border-radius: 2px;
		outline: 1px solid var(--c-warning);
	}
</style>
