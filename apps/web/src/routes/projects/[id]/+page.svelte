<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { page } from '$app/stores';
	import { goto } from '$app/navigation';
	import { clearSession, getEmail, getToken } from '$lib/auth';
	import {
		ApiError,
		listProjects,
		getProject,
		listFiles,
		getFileContent,
		saveFileContent,
		deleteFile,
		createBuild,
		getBuild,
		fetchArtifactBlob,
		cancelBuild,
		listBuilds
	} from '$lib/api';
	import { TERMINAL_BUILD_STATUSES, type BuildRecord, type ProjectFile } from '$lib/types';
	import LatexEditor from '$lib/components/LatexEditor.svelte';
	import PdfViewer from '$lib/components/PdfViewer.svelte';
	import FileTree from '$lib/components/FileTree.svelte';
	import NewFileDialog from '$lib/components/NewFileDialog.svelte';
	import { validatePath } from '$lib/paths';
	// Phase 1 live collaboration (additive hook — see src/lib/collab/collab.ts).
	import {
		createCollabProvider,
		createCollabBinding,
		docNameFor,
		type CollabSession
	} from '$lib/collab/collab';
	import type { Extension } from '@codemirror/state';

	const projectId = $derived($page.params.id ?? '');
	const email = getEmail();

	// ---- project & files ----
	let projectName = $state('…');
	let files = $state<ProjectFile[]>([]);
	let filesLoading = $state(true);
	let filesError = $state<string | null>(null);

	// ---- editor ----
	let activePath = $state<string | null>(null);
	let editorContent = $state('');
	let savedContent = $state('');
	let contentLoading = $state(false);
	const dirty = $derived(editorContent !== savedContent);

	// ---- live collaboration (Phase 1, opt-in per file) ----
	let collabSession: CollabSession | undefined;
	let collabExtensions = $state<Extension[]>([]);
	let collabKey = $state(0); // bump to remount the editor when (re)connecting
	let collabError = $state<string | null>(null);
	const collabOn = $derived(collabSession !== undefined);

	function enableCollab() {
		if (!activePath) return;
		const token = getToken();
		if (!token) {
			collabError = 'Sign in again to use live collaboration.';
			return;
		}
		disableCollab();
		collabError = null;
		const session = createCollabProvider(docNameFor(projectId, activePath), token);
		session.provider.on('authenticationFailed', (e: { reason?: string }) => {
			collabError = `Collaboration auth failed${e?.reason ? `: ${e.reason}` : ''}.`;
		});
		// First sync carries the server-seeded document: adopt it as the save baseline.
		let syncedOnce = false;
		session.provider.on('synced', () => {
			if (!syncedOnce) {
				syncedOnce = true;
				savedContent = session.ytext.toString();
			}
		});
		collabSession = session;
		collabExtensions = [createCollabBinding(session)];
		// Start the remounted editor empty; the server seeds the shared Y.Text
		// from the files table (never pre-fill: it would duplicate the seed).
		editorContent = '';
		savedContent = '';
		collabKey += 1;
	}

	function disableCollab() {
		collabSession?.destroy();
		collabSession = undefined;
		collabExtensions = [];
		collabError = null;
	}

	// ---- dialogs / action errors ----
	let showNewFile = $state(false);
	let actionError = $state<string | null>(null);

	// ---- mobile tabs (mobile-first: one pane visible at a time) ----
	let mobileTab = $state<'files' | 'editor' | 'preview'>('editor');

	// ---- builds ----
	let rootFile = $state('main.tex');
	let currentBuildId = $state<string | null>(null);
	let build = $state<BuildRecord | null>(null);
	let buildBusy = $state(false);
	let buildNotice = $state<string | null>(null);
	let pollTimer: ReturnType<typeof setInterval> | undefined;
	let pollFailures = 0;
	let pdfUrl = $state<string | null>(null);
	let pdfLabel = $state<string | null>(null);

	// ---- build history (client-side session history + server list when available) ----
	interface HistoryEntry {
		build_id: string;
		root_file: string;
		engine: string;
		status: string;
		created_at: string;
	}
	let history = $state<HistoryEntry[]>([]);
	let inspected = $state<BuildRecord | null>(null);
	let inspectedPdfBusy = $state(false);

	const historyKey = $derived(`thotex_history_${projectId}`);

	function loadHistory() {
		try {
			const raw = localStorage.getItem(historyKey);
			history = raw ? (JSON.parse(raw) as HistoryEntry[]) : [];
		} catch {
			history = [];
		}
	}

	function persistHistory() {
		try {
			localStorage.setItem(historyKey, JSON.stringify(history.slice(0, 50)));
		} catch {
			/* ignore */
		}
	}

	function upsertHistory(rec: BuildRecord) {
		const entry: HistoryEntry = {
			build_id: rec.id,
			root_file: rec.root_file,
			engine: rec.engine,
			status: rec.status,
			created_at: rec.created_at
		};
		const rest = history.filter((h) => h.build_id !== rec.id);
		history = [entry, ...rest].slice(0, 50);
		persistHistory();
	}

	// ---- helpers ----

	function sessionExpired(e: unknown): boolean {
		if (e instanceof ApiError && e.status === 401) {
			stopPolling();
			clearSession();
			goto('/login');
			return true;
		}
		return false;
	}

	function errMsg(e: unknown): string {
		return e instanceof ApiError
			? `${e.message}${e.code ? ` (${e.code})` : ''}`
			: e instanceof Error
				? e.message
				: String(e);
	}

	function stopPolling() {
		if (pollTimer !== undefined) {
			clearInterval(pollTimer);
			pollTimer = undefined;
		}
	}

	onDestroy(() => {
		stopPolling();
		disableCollab();
		if (pdfUrl) URL.revokeObjectURL(pdfUrl);
	});

	// ---- init ----

	async function init() {
		filesLoading = true;
		filesError = null;
		try {
			try {
				projectName = (await getProject(projectId)).name;
			} catch {
				const all = await listProjects();
				projectName = all.find((p) => p.id === projectId)?.name ?? 'Project';
			}
			files = await listFiles(projectId);
			loadHistory();
			const serverBuilds = await listBuilds(projectId);
			if (serverBuilds) {
				for (const b of [...serverBuilds].reverse()) upsertHistory(b);
			}
			const texFiles = files.filter((f) => f.path.endsWith('.tex')).map((f) => f.path);
			if (texFiles.includes('main.tex')) rootFile = 'main.tex';
			else if (texFiles.length > 0) rootFile = texFiles[0];
			const toOpen = texFiles.includes(rootFile) ? rootFile : (texFiles[0] ?? files[0]?.path);
			if (toOpen) await openFile(toOpen, true);
		} catch (e) {
			if (!sessionExpired(e)) filesError = errMsg(e);
		} finally {
			filesLoading = false;
		}
	}

	// ---- file operations ----

	async function openFile(path: string, force = false) {
		if (!force && dirty && activePath && !confirm(`Discard unsaved changes to ${activePath}?`)) {
			return;
		}
		activePath = path;
		contentLoading = true;
		actionError = null;
		// On mobile the panes are tabbed — jump to the editor when a file is picked.
		mobileTab = 'editor';
		if (collabOn) {
			// Live session: reconnect the shared document for the new file; the
			// server seeds it from the files table, so no API fetch is needed.
			enableCollab();
			contentLoading = false;
			return;
		}
		try {
			const content = await getFileContent(projectId, path);
			savedContent = content;
			editorContent = content;
		} catch (e) {
			if (!sessionExpired(e)) actionError = `Could not open ${path}: ${errMsg(e)}`;
		} finally {
			contentLoading = false;
		}
	}

	async function doSave() {
		if (!activePath || !dirty) return;
		actionError = null;
		try {
			await saveFileContent(projectId, activePath, editorContent);
			savedContent = editorContent;
			files = await listFiles(projectId);
		} catch (e) {
			if (!sessionExpired(e)) actionError = `Save failed: ${errMsg(e)}`;
		}
	}

	async function createNewFile(path: string) {
		showNewFile = false;
		actionError = null;
		try {
			await saveFileContent(projectId, path, '');
			files = await listFiles(projectId);
			await openFile(path, true);
		} catch (e) {
			if (!sessionExpired(e)) actionError = `Could not create ${path}: ${errMsg(e)}`;
		}
	}

	async function removeFile(path: string) {
		if (!confirm(`Delete ${path}? This cannot be undone.`)) return;
		actionError = null;
		try {
			await deleteFile(projectId, path);
			files = await listFiles(projectId);
			if (activePath === path) {
				activePath = null;
				editorContent = '';
				savedContent = '';
			}
		} catch (e) {
			if (!sessionExpired(e)) actionError = `Delete failed: ${errMsg(e)}`;
		}
	}

	// ---- compile flow ----

	async function compile() {
		if (buildBusy) return;
		actionError = null;
		buildNotice = null;
		if (dirty && activePath) await doSave();
		const rf = rootFile.trim() || 'main.tex';
		const pathErr = validatePath(rf);
		if (pathErr) {
			actionError = `Root file: ${pathErr}`;
			return;
		}
		stopPolling();
		buildBusy = true;
		pollFailures = 0;
		build = null;
		try {
			const res = await createBuild(projectId, rf, 'xelatex');
			currentBuildId = res.build_id;
			const rec = await getBuild(res.build_id);
			if (res.build_id !== currentBuildId) return; // superseded by a newer compile
			build = rec;
			upsertHistory(rec);
			if (TERMINAL_BUILD_STATUSES.has(rec.status)) {
				buildBusy = false;
				await finishBuild(rec);
			} else {
				pollTimer = setInterval(() => void pollBuild(), 2000);
			}
		} catch (e) {
			buildBusy = false;
			currentBuildId = null;
			if (!sessionExpired(e)) actionError = `Compile failed to start: ${errMsg(e)}`;
		}
	}

	async function pollBuild() {
		const id = currentBuildId;
		if (!id) {
			stopPolling();
			return;
		}
		try {
			const rec = await getBuild(id);
			if (id !== currentBuildId) return; // stale response — ignore
			pollFailures = 0;
			build = rec;
			upsertHistory(rec);
			if (TERMINAL_BUILD_STATUSES.has(rec.status)) {
				stopPolling();
				buildBusy = false;
				await finishBuild(rec);
			}
		} catch (e) {
			if (sessionExpired(e)) {
				stopPolling();
				buildBusy = false;
				return;
			}
			pollFailures += 1;
			if (pollFailures >= 3) {
				stopPolling();
				buildBusy = false;
				actionError = `Lost contact with build ${id}: ${errMsg(e)}`;
			}
		}
	}

	async function finishBuild(rec: BuildRecord) {
		if (rec.status === 'SUCCEEDED') {
			await loadArtifact(rec.id, rec.root_file.replace(/\.tex$/i, '.pdf'));
			buildNotice = `Build succeeded — PDF updated (${rec.root_file}).`;
		} else if (rec.status === 'FAILED') {
			buildNotice = `Build failed${rec.error_code ? ` (${rec.error_code})` : ''} — previous PDF kept.`;
		} else if (rec.status === 'TIMED_OUT') {
			buildNotice = 'Build timed out.';
		} else if (rec.status === 'CANCELLED') {
			buildNotice = 'Build cancelled.';
		}
	}

	/** Fetch the artifact with Authorization and hand an object URL to the PDF viewer. */
	async function loadArtifact(id: string, label: string) {
		try {
			const blob = await fetchArtifactBlob(id);
			if (pdfUrl) URL.revokeObjectURL(pdfUrl);
			pdfUrl = URL.createObjectURL(blob);
			pdfLabel = label;
		} catch (e) {
			if (!sessionExpired(e)) buildNotice = `Build succeeded but the PDF could not be downloaded: ${errMsg(e)}`;
		}
	}

	async function cancelCurrentBuild() {
		const id = currentBuildId;
		if (!id) return;
		try {
			await cancelBuild(id);
			buildNotice = 'Cancel requested — waiting for the worker to stop…';
		} catch (e) {
			if (!sessionExpired(e)) actionError = `Cancel failed: ${errMsg(e)}`;
		}
	}

	async function inspectBuild(id: string) {
		actionError = null;
		try {
			inspected = await getBuild(id);
		} catch (e) {
			if (!sessionExpired(e)) actionError = `Could not load build: ${errMsg(e)}`;
		}
	}

	async function viewHistoryPdf(entry: HistoryEntry) {
		inspectedPdfBusy = true;
		try {
			await loadArtifact(entry.build_id, entry.root_file.replace(/\.tex$/i, '.pdf'));
		} finally {
			inspectedPdfBusy = false;
		}
	}

	function statusClass(status: string): string {
		switch (status) {
			case 'SUCCEEDED':
				return 'ok';
			case 'FAILED':
			case 'TIMED_OUT':
				return 'bad';
			case 'CANCELLED':
				return 'muted';
			default:
				return 'busy';
		}
	}

	function logout() {
		stopPolling();
		clearSession();
		goto('/login');
	}

	onMount(init);
</script>

<svelte:head>
	<title>ThoTeX — {projectName}</title>
</svelte:head>

<main>
	<header>
		<a href="/projects" class="back">‹ Projects</a>
		<h1>{projectName}</h1>
		<span class="user">{email}</span>
		<button onclick={logout}>Sign out</button>
	</header>

	{#if filesError}
		<p class="error" role="alert">{filesError}</p>
		<button onclick={init}>Retry</button>
	{:else}
		<div class="ide">
			<aside class="explorer-pane" class:active={mobileTab === 'files'}>
				{#if filesLoading}
					<p class="hint">Loading files…</p>
				{:else}
					<FileTree
						files={files.map((f) => f.path)}
						{activePath}
						dirtyPath={dirty && activePath ? activePath : null}
						onSelect={(p) => void openFile(p)}
						onDelete={(p) => void removeFile(p)}
						onNewFile={() => (showNewFile = true)}
					/>
				{/if}
			</aside>

			<section class="editor-pane" class:active={mobileTab === 'editor'}>
				<div class="editor-bar">
					<span class="filename mono">
						{activePath ?? 'No file open'}
						{#if dirty}<span class="dirty" title="Unsaved changes"> ●</span>{/if}
					</span>
					<button onclick={() => void doSave()} disabled={!dirty || !activePath} title="Save (Ctrl+S)">
						Save
					</button>
					<button
						onclick={() => (collabOn ? disableCollab() : enableCollab())}
						disabled={!activePath}
						title={collabOn
							? 'Disconnect live collaboration'
							: 'Edit this file live with collaborators'}
						class:live={collabOn}
					>
						{collabOn ? '● Live' : 'Go live'}
					</button>
				</div>
				{#if collabError}
					<p class="error" role="alert">{collabError}</p>
				{/if}
				{#if contentLoading}
					<p class="hint">Loading file…</p>
				{:else if activePath}
					<div class="editor-wrap">
						{#key collabKey}
							<LatexEditor
								content={editorContent}
								onChange={(doc) => (editorContent = doc)}
								onSave={() => void doSave()}
								extraExtensions={collabExtensions}
							/>
						{/key}
					</div>
				{:else}
					<p class="hint">Select a file, or create a new one.</p>
				{/if}
				{#if actionError}
					<p class="error" role="alert">{actionError}</p>
				{/if}
			</section>

			<aside class="build-pane" class:active={mobileTab === 'preview'}>
				<section>
					<h2>Compile</h2>
					<label class="rootfile">
						Root file
						<input
							list="tex-files"
							bind:value={rootFile}
							class="mono"
							aria-label="Root file"
							disabled={buildBusy}
						/>
						<datalist id="tex-files">
							{#each files.filter((f) => f.path.endsWith('.tex')) as f (f.path)}
								<option value={f.path}></option>
							{/each}
						</datalist>
					</label>
					<div class="compile-row">
						<button onclick={() => void compile()} disabled={buildBusy} class="primary">
							{buildBusy ? 'Compiling…' : 'Compile'}
						</button>
						{#if buildBusy}
							<button onclick={() => void cancelCurrentBuild()}>Cancel</button>
						{/if}
						<span class="engine">XeLaTeX</span>
					</div>
					{#if build}
						<p>
							Status:
							<span class={`status ${statusClass(build.status)}`}>{build.status}</span>
						</p>
						{#if buildBusy && !TERMINAL_BUILD_STATUSES.has(build.status)}
							<p class="hint">Working… polling every 2s.</p>
						{/if}
						<p class="mono small">build id: {build.id}</p>
					{/if}
					{#if buildNotice}
						<p class="notice">{buildNotice}</p>
					{/if}
					{#if build?.status === 'FAILED'}
						<div class="diagnostics">
							<h3>Diagnostics</h3>
							{#if build.error_code}
								<p class="mono">error: {build.error_code}</p>
							{/if}
							{#if build.log}
								<pre class="log">{build.log}</pre>
							{:else}
								<p class="hint">No build log was returned.</p>
							{/if}
						</div>
					{/if}
				</section>

				<section>
					<h2>PDF preview{#if pdfLabel} <span class="mono small">({pdfLabel})</span>{/if}</h2>
					<PdfViewer {pdfUrl} />
				</section>

				<section>
					<h2>Build history</h2>
					{#if history.length === 0}
						<p class="hint">No builds yet this session.</p>
					{:else}
						<ul class="history">
							{#each history as h (h.build_id)}
								<li>
									<button class="hist-row" onclick={() => void inspectBuild(h.build_id)}>
										<span class={`status ${statusClass(h.status)}`}>{h.status}</span>
										<span class="mono small">{h.root_file}</span>
									</button>
									{#if h.status === 'SUCCEEDED'}
										<button
											class="mini"
											disabled={inspectedPdfBusy}
											onclick={() => void viewHistoryPdf(h)}
										>
											View PDF
										</button>
									{/if}
								</li>
							{/each}
						</ul>
					{/if}
					{#if inspected}
						<div class="inspected">
							<h3 class="mono small">{inspected.id}</h3>
							<p>
								Status:
								<span class={`status ${statusClass(inspected.status)}`}>{inspected.status}</span>
							</p>
							{#if inspected.error_code}
								<p class="mono small">error: {inspected.error_code}</p>
							{/if}
							{#if inspected.log}
								<pre class="log">{inspected.log}</pre>
							{/if}
							<button class="mini" onclick={() => (inspected = null)}>Close</button>
						</div>
					{/if}
				</section>
			</aside>
		</div>
		<nav class="mobile-tabs" aria-label="Project views">
			<button class:active={mobileTab === 'files'} onclick={() => (mobileTab = 'files')}>
				Files
			</button>
			<button class:active={mobileTab === 'editor'} onclick={() => (mobileTab = 'editor')}>
				Editor{#if dirty}<span class="dot" aria-label="Unsaved changes"> ●</span>{/if}
			</button>
			<button class:active={mobileTab === 'preview'} onclick={() => (mobileTab = 'preview')}>
				Preview
			</button>
		</nav>
	{/if}

	<NewFileDialog
		open={showNewFile}
		onCreate={(p) => void createNewFile(p)}
		onClose={() => (showNewFile = false)}
	/>
</main>

<style>
	main {
		font-family: system-ui, sans-serif;
		max-width: 1400px;
		margin: 0 auto;
		padding: 0.75rem;
	}
	header {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		margin-bottom: 0.75rem;
		flex-wrap: wrap;
	}
	h1 {
		margin: 0;
		font-size: 1.1rem;
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.back {
		color: var(--color-info);
		text-decoration: none;
		font-size: 0.9rem;
		white-space: nowrap;
	}
	.back:hover {
		text-decoration: underline;
	}
	.user {
		display: none;
	}
	@media (min-width: 640px) {
		main {
			padding: 1rem;
		}
		h1 {
			font-size: 1.3rem;
		}
		.user {
			display: inline;
			margin-left: auto;
			color: var(--color-text-muted);
			font-size: 0.85rem;
		}
	}
	/* Mobile-first: single column, one pane visible at a time via the tab bar. */
	.ide {
		display: block;
	}
	.explorer-pane,
	.editor-pane,
	.build-pane {
		display: none;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		padding: 0.75rem;
		background: var(--color-surface);
		box-shadow: var(--shadow-sm);
	}
	.explorer-pane.active,
	.editor-pane.active,
	.build-pane.active {
		display: block;
	}
	.mobile-tabs {
		display: flex;
		position: sticky;
		bottom: 0;
		z-index: 20;
		background: var(--color-surface);
		border-top: 1px solid var(--color-border);
		margin: 0.75rem -0.75rem 0;
		padding: 0.5rem 0.75rem calc(0.5rem + env(safe-area-inset-bottom));
		gap: 0.5rem;
	}
	.mobile-tabs button {
		flex: 1;
		padding: 0.65rem 0.5rem;
		font-weight: 600;
		border: 1px solid var(--color-border);
		border-radius: 8px;
		background: var(--color-bg-subtle);
	}
	.mobile-tabs button.active {
		background: var(--color-primary);
		border-color: var(--color-primary);
		color: var(--color-surface);
	}
	.mobile-tabs .dot {
		color: #ffd23e;
	}
	.mobile-tabs button.active .dot {
		color: #ffd23e;
	}
	/* Desktop: three-column IDE, tab bar hidden. */
	@media (min-width: 1024px) {
		.ide {
			display: grid;
			grid-template-columns: 230px minmax(0, 1fr) 380px;
			gap: 1rem;
			align-items: start;
		}
		.explorer-pane {
			display: block;
		}
		.editor-pane,
		.build-pane {
			display: flex;
			flex-direction: column;
		}
		.build-pane {
			gap: 1rem;
		}
		.mobile-tabs {
			display: none;
		}
	}
	.editor-pane.active {
		display: flex;
		flex-direction: column;
	}
	.editor-bar {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin-bottom: 0.5rem;
		flex-wrap: wrap;
	}
	.filename {
		flex: 1;
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.dirty {
		color: var(--color-warning);
	}
	.editor-wrap {
		min-height: 60dvh;
		border: 1px solid var(--color-border);
		border-radius: 4px;
	}
	.build-pane.active {
		display: flex;
		flex-direction: column;
		gap: 1rem;
	}
	@media (min-width: 1024px) {
		.editor-pane {
			display: flex;
			flex-direction: column;
		}
		.editor-wrap {
			min-height: 420px;
		}
		.build-pane {
			max-height: calc(100vh - 120px);
			overflow-y: auto;
		}
	}
	.build-pane section {
		border-bottom: 1px solid var(--color-bg-subtle);
		padding-bottom: 1rem;
	}
	.build-pane section:last-child {
		border-bottom: none;
		padding-bottom: 0;
	}
	h2 {
		margin: 0 0 0.5rem;
		font-size: 1rem;
	}
	h3 {
		margin: 0.75rem 0 0.25rem;
		font-size: 0.9rem;
	}
	.rootfile {
		display: block;
		font-size: 0.85rem;
		color: var(--color-text-muted);
		margin-bottom: 0.5rem;
	}
	.rootfile input {
		display: block;
		width: 100%;
		margin-top: 0.25rem;
		padding: 0.4rem;
		box-sizing: border-box;
		border: 1px solid var(--color-border);
		border-radius: 4px;
	}
	.compile-row {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin-bottom: 0.5rem;
	}
	.engine {
		margin-left: auto;
		font-size: 0.8rem;
		color: var(--color-text-muted);
	}
	button {
		padding: 0.45rem 1rem;
		cursor: pointer;
		border-radius: 6px;
		border: 1px solid var(--color-border);
		background: var(--color-surface);
		font-size: 0.9rem;
	}
	button:disabled {
		opacity: 0.55;
		cursor: default;
	}
	button.primary {
		background: var(--color-primary);
		border-color: var(--color-primary);
		color: var(--color-surface);
		font-weight: 600;
	}
	button.live {
		border-color: var(--color-success);
		color: var(--color-success);
		font-weight: 600;
	}
	button:not(:disabled):hover {
		background: var(--color-bg-subtle);
		border-color: var(--color-border-strong);
	}
	button.primary:not(:disabled):hover {
		background: var(--color-primary-hover);
		border-color: var(--color-primary-hover);
		color: var(--color-on-primary);
	}
	button.primary:not(:disabled):active {
		background: var(--color-primary-active);
		border-color: var(--color-primary-active);
	}
	button.live:not(:disabled):hover {
		background: var(--color-success-bg);
	}
	.mobile-tabs button:not(.active):not(:disabled):hover {
		background: var(--color-bg-subtle);
	}
	.mono {
		font-family: monospace;
	}
	.small {
		font-size: 0.78rem;
	}
	.status {
		display: inline-block;
		padding: 0.1rem 0.5rem;
		border-radius: 999px;
		font-size: 0.75rem;
		font-weight: 700;
		letter-spacing: 0.02em;
	}
	.status.ok {
		background: var(--color-success-bg);
		color: var(--color-success);
	}
	.status.bad {
		background: var(--color-danger-bg);
		color: var(--color-danger);
	}
	.status.busy {
		background: var(--color-info-bg);
		color: var(--color-info);
	}
	.status.muted {
		background: var(--color-bg-subtle);
		color: var(--color-text-muted);
	}
	.notice {
		font-size: 0.88rem;
		background: var(--color-notice-bg);
		border: 1px solid var(--color-notice-border);
		border-radius: 6px;
		padding: 0.5rem 0.65rem;
	}
	.error {
		color: var(--color-danger);
		font-size: 0.9rem;
	}
	.hint {
		color: var(--color-text-muted);
		font-size: 0.88rem;
	}
	.diagnostics {
		margin-top: 0.5rem;
	}
	pre.log {
		white-space: pre-wrap;
		word-break: break-word;
		font-family: monospace;
		font-size: 0.75rem;
		background: var(--color-code-bg);
		color: var(--color-code-text);
		padding: 0.6rem;
		border-radius: 6px;
		max-height: 260px;
		overflow: auto;
		margin: 0.4rem 0 0;
	}
	.history {
		list-style: none;
		padding: 0;
		margin: 0;
		display: flex;
		flex-direction: column;
		gap: 0.3rem;
	}
	.history li {
		display: flex;
		align-items: center;
		gap: 0.4rem;
	}
	.hist-row {
		flex: 1;
		display: flex;
		align-items: center;
		gap: 0.5rem;
		text-align: left;
		padding: 0.35rem 0.5rem;
	}
	button.mini {
		padding: 0.25rem 0.6rem;
		font-size: 0.78rem;
	}
	.inspected {
		margin-top: 0.75rem;
		border: 1px solid var(--color-border);
		border-radius: 6px;
		padding: 0.6rem;
		background: var(--color-surface-raised);
	}
	.inspected h3 {
		margin: 0 0 0.4rem;
		word-break: break-all;
	}
	/* Touch devices: comfortable tap targets. */
	@media (pointer: coarse) {
		button {
			min-height: 44px;
		}
		button.mini {
			min-height: 36px;
			padding: 0.4rem 0.8rem;
		}
		.hist-row {
			padding: 0.6rem 0.5rem;
		}
	}
</style>
