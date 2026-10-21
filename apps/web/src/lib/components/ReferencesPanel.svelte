<!--
	ReferencesPanel — find papers and add them to a .bib file of the project:
	search (OpenAlex), DOI / arXiv, Zotero, Mendeley, and BibTeX / RIS files
	exported from ReadCube Papers, EndNote, Mendeley or Zotero.
-->
<script lang="ts">
	import Modal from './Modal.svelte';
	import {
		ApiError,
		bibtexFor,
		forgetMendeley,
		getMendeleyToken,
		getZoteroKey,
		mendeleyAuthorizeUrl,
		mendeleyDocuments,
		mendeleyStatus,
		searchRefs,
		setZoteroKey,
		zoteroCollections,
		zoteroItems,
		type RefResult
	} from '$lib/api';
	import { risToBibtex } from '$lib/refs/ris';

	interface Props {
		open: boolean;
		/** .bib files of the project. */
		bibFiles: string[];
		onClose: () => void;
		/** Append BibTeX to `target`; optionally cite `cite` at the cursor. */
		onAdd: (bibtex: string, target: string, cite?: string) => Promise<{ added: number; skipped: number }>;
		onSessionError: (e: unknown) => boolean;
	}

	let { open, bibFiles, onClose, onAdd, onSessionError }: Props = $props();

	type Tab = 'search' | 'id' | 'zotero' | 'mendeley' | 'file';
	let tab = $state<Tab>('search');
	let target = $state('');
	let busy = $state('');
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	let query = $state('');
	let results = $state<RefResult[]>([]);
	let idText = $state('');
	let idBib = $state<{ key: string | null; bibtex: string } | null>(null);
	let zkey = $state(getZoteroKey() ?? '');
	let zSaved = $state(!!getZoteroKey());
	let zCollections = $state<{ key: string; name: string; items: number }[]>([]);
	let zCollection = $state('');
	let mConfigured = $state(false);
	let mConnected = $state(!!getMendeleyToken());
	let fileText = $state('');

	$effect(() => {
		if (open) {
			error = null;
			notice = null;
			if (!target) target = bibFiles[0] ?? 'references.bib';
			void mendeleyStatus().then((s) => (mConfigured = s.configured)).catch(() => {});
		}
	});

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

	async function add(bibtex: string, cite?: string) {
		const r = await onAdd(bibtex, target || 'references.bib', cite);
		notice = `${r.added} added to ${target}${r.skipped ? `, ${r.skipped} already there` : ''}${cite ? ` · cited ${cite}` : ''}.`;
	}

	function onMessage(e: MessageEvent) {
		if (e.origin === location.origin && e.data?.type === 'thotex-mendeley') {
			mConnected = !!getMendeleyToken();
			notice = mConnected ? 'Mendeley connected.' : 'Mendeley was not connected.';
		}
	}

	const TABS: [Tab, string][] = [
		['search', 'Search'],
		['id', 'DOI / arXiv'],
		['zotero', 'Zotero'],
		['mendeley', 'Mendeley'],
		['file', 'Import file']
	];
</script>

<svelte:window onmessage={onMessage} />

<Modal {open} title="References" {onClose} width="640px">
	<div class="panel">
		<div class="target">
			<label for="ref-target">Add to</label>
			<input id="ref-target" class="field" list="bib-files" bind:value={target} placeholder="references.bib" />
			<datalist id="bib-files">
				{#each bibFiles as f (f)}<option value={f}></option>{/each}
			</datalist>
		</div>

		<div class="tabs" role="tablist" aria-label="Reference source">
			{#each TABS as [id, label] (id)}
				<button role="tab" aria-selected={tab === id} class:on={tab === id} onclick={() => (tab = id)}>{label}</button>
			{/each}
		</div>

		{#if tab === 'search'}
			<form
				class="row"
				onsubmit={(e) => {
					e.preventDefault();
					void act('search', async () => {
						results = (await searchRefs(query.trim())).results;
						if (!results.length) notice = 'No results.';
					});
				}}
			>
				<label class="sr-only" for="ref-q">Search papers</label>
				<input id="ref-q" class="field" bind:value={query} placeholder="Title, author or topic" />
				<button class="btn primary" type="submit" disabled={busy !== '' || !query.trim()}>{busy === 'search' ? 'Searching…' : 'Search'}</button>
			</form>
			<ul class="results">
				{#each results as r (r.id)}
					<li>
						<div class="r-title">{r.title}</div>
						<div class="r-meta">{r.authors.slice(0, 3).join(', ')}{r.authors.length > 3 ? ' et al.' : ''}{r.year ? ` · ${r.year}` : ''}{r.venue ? ` · ${r.venue}` : ''}</div>
						<div class="row">
							<code class="key">{r.key}</code>
							<button class="btn" disabled={busy !== ''} onclick={() => void act('add', () => add(r.bibtex))}>Add</button>
							<button class="btn primary" disabled={busy !== ''} onclick={() => void act('add', () => add(r.bibtex, r.key))}>Add &amp; cite</button>
						</div>
					</li>
				{/each}
			</ul>
		{:else if tab === 'id'}
			<form
				class="row"
				onsubmit={(e) => {
					e.preventDefault();
					void act('id', async () => {
						const v = idText.trim();
						idBib = await bibtexFor(/^(https?:\/\/(dx\.)?doi\.org\/|doi:)?10\./i.test(v) ? { doi: v } : { arxiv: v });
					});
				}}
			>
				<label class="sr-only" for="ref-id">DOI or arXiv id</label>
				<input id="ref-id" class="field" bind:value={idText} placeholder="10.1093/comjnl/27.2.97 or 1706.03762" />
				<button class="btn primary" type="submit" disabled={busy !== '' || !idText.trim()}>{busy === 'id' ? 'Fetching…' : 'Fetch'}</button>
			</form>
			{#if idBib}
				<pre class="bib" data-testid="fetched-bibtex">{idBib.bibtex}</pre>
				<div class="row">
					<button class="btn" disabled={busy !== ''} onclick={() => void act('add', () => add(idBib!.bibtex))}>Add</button>
					<button class="btn primary" disabled={busy !== '' || !idBib.key} onclick={() => void act('add', () => add(idBib!.bibtex, idBib!.key ?? undefined))}>Add &amp; cite</button>
				</div>
			{/if}
		{:else if tab === 'zotero'}
			{#if !zSaved}
				<form
					class="row"
					onsubmit={(e) => {
						e.preventDefault();
						setZoteroKey(zkey.trim());
						zSaved = true;
					}}
				>
					<label class="sr-only" for="zkey">Zotero API key</label>
					<input id="zkey" class="field" type="password" bind:value={zkey} placeholder="Zotero API key" autocomplete="off" />
					<button class="btn" type="submit" disabled={!zkey.trim()}>Save</button>
					<a class="link" href="https://www.zotero.org/settings/keys/new" target="_blank" rel="noopener noreferrer">New key</a>
				</form>
			{:else}
				<div class="row">
					<button class="btn" disabled={busy !== ''} onclick={() => void act('zcol', async () => { zCollections = (await zoteroCollections()).collections; })}>Load collections</button>
					<select class="field" aria-label="Zotero collection" bind:value={zCollection}>
						<option value="">Whole library</option>
						{#each zCollections as c (c.key)}<option value={c.key}>{c.name} ({c.items})</option>{/each}
					</select>
					<button class="btn primary" disabled={busy !== ''} onclick={() => void act('zimp', async () => { const r = await zoteroItems({ collection: zCollection || undefined }); await add(r.bibtex); })}>{busy === 'zimp' ? 'Importing…' : 'Import'}</button>
					<button class="btn ghost" onclick={() => { setZoteroKey(null); zSaved = false; zkey = ''; }}>Forget key</button>
				</div>
			{/if}
		{:else if tab === 'mendeley'}
			{#if !mConfigured}
				<p class="muted">Mendeley is not set up on this server.</p>
			{:else if !mConnected}
				<button class="btn primary" disabled={busy !== ''} onclick={() => void act('mauth', async () => { const { url } = await mendeleyAuthorizeUrl(); window.open(url, 'mendeley', 'width=520,height=680'); })}>Connect Mendeley</button>
			{:else}
				<div class="row">
					<button class="btn primary" disabled={busy !== ''} onclick={() => void act('mimp', async () => { const r = await mendeleyDocuments(); await add(r.bibtex); })}>{busy === 'mimp' ? 'Importing…' : 'Import library'}</button>
					<button class="btn ghost" onclick={() => { forgetMendeley(); mConnected = false; }}>Disconnect</button>
				</div>
			{/if}
		{:else}
			<p class="muted">BibTeX (.bib) or RIS (.ris) exported from ReadCube Papers, EndNote, Mendeley or Zotero.</p>
			<input
				type="file"
				accept=".bib,.ris,.txt"
				aria-label="Reference file"
				onchange={async (e) => {
					const f = (e.currentTarget as HTMLInputElement).files?.[0];
					if (f) fileText = await f.text();
				}}
			/>
			<textarea class="field area" rows="6" aria-label="BibTeX or RIS text" bind:value={fileText} placeholder="…or paste BibTeX / RIS here"></textarea>
			<button
				class="btn primary"
				disabled={busy !== '' || !fileText.trim()}
				onclick={() => void act('file', async () => { const bib = /^TY {2}- /m.test(fileText) ? risToBibtex(fileText) : fileText; await add(bib); })}>Import</button
			>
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
	.target {
		display: flex;
		gap: 8px;
		align-items: center;
	}
	.target label {
		font-size: 13px;
		color: var(--c-muted);
	}
	.target .field {
		flex: 1;
	}
	.tabs {
		display: flex;
		gap: 4px;
		border-bottom: 1px solid var(--c-border);
		flex-wrap: wrap;
	}
	.tabs button {
		padding: 6px 10px;
		border: 0;
		border-bottom: 2px solid transparent;
		background: none;
		color: var(--c-secondary-text);
		cursor: pointer;
		font-size: 13px;
	}
	.tabs button.on {
		color: var(--c-fg);
		border-bottom-color: var(--c-primary);
	}
	.row {
		display: flex;
		gap: 8px;
		align-items: center;
		flex-wrap: wrap;
	}
	.row .field {
		flex: 1;
		min-width: 160px;
	}
	.results {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 10px;
		max-height: 46vh;
		overflow: auto;
	}
	.results li {
		padding: 8px 10px;
		border: 1px solid var(--c-border);
		border-radius: 8px;
	}
	.r-title {
		font-weight: 600;
	}
	.r-meta {
		font-size: 12px;
		color: var(--c-muted);
		margin: 2px 0 6px;
	}
	.key {
		flex: 1;
		font-family: var(--font-mono);
		font-size: 12px;
	}
	.bib {
		margin: 0;
		padding: 8px;
		max-height: 30vh;
		overflow: auto;
		background: var(--c-raised);
		border-radius: 6px;
		font: 12px var(--font-mono);
		white-space: pre-wrap;
	}
	.area {
		width: 100%;
		font-family: var(--font-mono);
		font-size: 12px;
	}
	.muted {
		color: var(--c-muted);
		margin: 0;
		font-size: 13px;
	}
	.link {
		font-size: 13px;
		color: var(--c-primary-text);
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
