<!--
	CommitHistory — History → GitHub (commits on the linked repository) or
	History → Git (commits in the project's own repository, per branch).
	A commit opens to the files it changed; Restore makes the project's files
	those of the commit (Git: recorded as a new commit; GitHub: a local change
	to push).
-->
<script lang="ts">
	import Icon from './Icon.svelte';
	import {
		ApiError,
		getGithubToken,
		gitCommitFiles,
		gitCommits,
		gitRestore,
		githubCommitFiles,
		githubCommits,
		githubRestore,
		listBranches,
		type CommitEntry,
		type CommitFile
	} from '$lib/api';

	interface Props {
		kind: 'github' | 'git';
		projectId: string;
		/** Bumped by the parent to reload. */
		refreshKey: number;
		/** Paths that exist in the project (others are not opened). */
		filePaths: string[];
		onOpenFile: (path: string) => void;
		/** Open Version control (to connect / link GitHub). */
		onVersionControl: () => void;
		canWrite?: boolean;
		beforeSync?: () => Promise<void>;
		onRestored?: () => void;
	}

	let { kind, projectId, refreshKey, filePaths, onOpenFile, onVersionControl, canWrite = false, beforeSync, onRestored = () => {} }: Props = $props();

	let commits = $state<CommitEntry[]>([]);
	let loading = $state(false);
	let error = $state<string | null>(null);
	/** GitHub: no sign-in, or not linked. */
	let blocked = $state<'' | 'signin' | 'unlinked'>('');
	let where = $state('');
	let branches = $state<string[]>([]);
	let branch = $state('');
	let current = $state('');
	let restoring = $state<string | null>(null);
	let notice = $state<string | null>(null);
	let hideAuto = $state(true);
	let open = $state<string | null>(null);
	let files = $state<Record<string, CommitFile[] | 'loading' | string>>({});

	const AUTO = 'Changes from ThoTeX';

	function errText(e: unknown): string {
		if (e instanceof ApiError) return `${e.message}${e.code ? ` (${e.code})` : ''}`;
		return e instanceof Error ? e.message : String(e);
	}

	async function load() {
		loading = true;
		error = null;
		blocked = '';
		open = null;
		files = {};
		try {
			if (kind === 'github') {
				if (!getGithubToken()) {
					blocked = 'signin';
					commits = [];
					return;
				}
				const r = await githubCommits(projectId);
				if (!r.linked) {
					blocked = 'unlinked';
					commits = [];
					return;
				}
				where = `${r.repo} · ${r.branch}`;
				commits = r.commits;
			} else {
				const [list, r] = await Promise.all([
					listBranches(projectId).catch(() => []),
					gitCommits(projectId, branch || undefined)
				]);
				branches = list.map((b) => b.name);
				current = r.current ?? list.find((b) => b.current)?.name ?? '';
				if (!branch) branch = r.branch;
				commits = r.commits;
			}
		} catch (e) {
			error = errText(e);
			commits = [];
		} finally {
			loading = false;
		}
	}

	$effect(() => {
		void [kind, refreshKey, branch];
		void load();
	});

	const shown = $derived(kind === 'git' && hideAuto ? commits.filter((c) => c.message !== AUTO) : commits);

	const groups = $derived.by(() => {
		const out: { day: string; items: CommitEntry[] }[] = [];
		for (const c of shown) {
			const day = new Date(c.date).toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' });
			const g = out[out.length - 1];
			if (g && g.day === day) g.items.push(c);
			else out.push({ day, items: [c] });
		}
		return out;
	});

	function time(iso: string): string {
		return new Date(iso).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
	}

	async function toggle(c: CommitEntry) {
		if (open === c.sha) {
			open = null;
			return;
		}
		open = c.sha;
		if (files[c.sha] && files[c.sha] !== 'loading' && typeof files[c.sha] !== 'string') return;
		files[c.sha] = 'loading';
		try {
			const r = kind === 'github' ? await githubCommitFiles(projectId, c.sha) : await gitCommitFiles(projectId, c.sha);
			files[c.sha] = r.files;
		} catch (e) {
			files[c.sha] = errText(e);
		}
	}

	async function restore(c: CommitEntry) {
		const short = c.sha.slice(0, 7);
		const what = kind === 'github' ? 'Push afterwards to record it on GitHub.' : 'The current state is kept as a commit.';
		if (!confirm(`Restore the whole project to ${short}?\n\n“${c.message}”\n\n${what}`)) return;
		restoring = c.sha;
		error = null;
		notice = null;
		try {
			await beforeSync?.();
			const r = kind === 'github' ? await githubRestore(projectId, c.sha) : await gitRestore(projectId, c.sha);
			const n = (r.updated?.length ?? 0) + (r.deleted?.length ?? 0);
			notice = n ? `Restored to ${short}: ${r.updated?.length ?? 0} updated, ${r.deleted?.length ?? 0} deleted.` : `Already the same as ${short}.`;
			if (n) onRestored();
			if (kind === 'git') await load();
		} catch (e) {
			error = errText(e);
		} finally {
			restoring = null;
		}
	}

	const STATUS: Record<string, string> = {
		A: 'added',
		M: 'changed',
		D: 'deleted',
		R: 'renamed',
		C: 'copied',
		added: 'added',
		modified: 'changed',
		removed: 'deleted',
		renamed: 'renamed',
		copied: 'copied',
		changed: 'changed'
	};
</script>

<div class="controls">
	{#if kind === 'git'}
		<label class="sr-only" for="hist-branch">Branch</label>
		<select id="hist-branch" class="field sel" bind:value={branch}>
			{#each branches.length ? branches : [branch || 'main'] as b (b)}<option value={b}>{b}{b === current ? ' (current)' : ''}</option>{/each}
		</select>
		<label class="check"><input type="checkbox" bind:checked={hideAuto} /> Hide automatic</label>
	{:else if where}
		<span class="where mono" title={where}>{where}</span>
	{/if}
</div>
{#if notice}<p class="ok" role="status">{notice}</p>{/if}
<div class="list">
	{#if loading && commits.length === 0}
		<p class="hint">Loading…</p>
	{:else if blocked === 'signin'}
		<p class="hint">Not connected to GitHub.</p>
		<button class="btn" onclick={onVersionControl}>Version control</button>
	{:else if blocked === 'unlinked'}
		<p class="hint">Not linked to a GitHub repository.</p>
		<button class="btn" onclick={onVersionControl}>Version control</button>
	{:else if error}
		<p class="err">{error}</p>
	{:else if shown.length === 0}
		<p class="hint">{commits.length ? 'Only automatic snapshots.' : 'No commits.'}</p>
	{:else}
		{#each groups as g (g.day)}
			<div class="day">{g.day}</div>
			{#each g.items as c (c.sha)}
				<div class="commit" class:open={open === c.sha}>
					<button class="item" aria-expanded={open === c.sha} onclick={() => void toggle(c)}>
						<span class="row1">
							<span class="time">{time(c.date)}</span>
							<span class="sha mono">{c.sha.slice(0, 7)}</span>
							{#if c.synced}<span class="pill">synced</span>{/if}
							{#if c.merge}<span class="pill">merge</span>{/if}
						</span>
						<span class="msg">{c.message || '—'}</span>
						{#if c.author}<span class="who"><span class="dot" aria-hidden="true"></span>{c.author}</span>{/if}
					</button>
					{#if open === c.sha}
						<div class="files">
							{#if files[c.sha] === 'loading'}
								<p class="hint">Loading…</p>
							{:else if typeof files[c.sha] === 'string'}
								<p class="err">{files[c.sha]}</p>
							{:else}
								{@const list = files[c.sha] as CommitFile[]}
								{#if list.length === 0}<p class="hint">No file changes.</p>{/if}
								<ul>
									{#each list as f (f.path)}
										<li>
											<span class="st st-{(STATUS[f.status] ?? 'changed')}">{STATUS[f.status] ?? f.status}</span>
											{#if filePaths.includes(f.path)}
												<button class="link mono" onclick={() => onOpenFile(f.path)}>{f.path}</button>
											{:else}
												<span class="mono">{f.path}</span>
											{/if}
											{#if f.additions != null}<span class="delta"><span class="plus">+{f.additions}</span> <span class="minus">−{f.deletions}</span></span>{/if}
										</li>
									{/each}
								</ul>
							{/if}
							<div class="acts">
								{#if canWrite && (kind === 'github' || branch === current)}
									<button class="btn ghost sm" disabled={restoring !== null} onclick={() => void restore(c)}>
										<Icon name="history" size={13} />
										{restoring === c.sha ? 'Restoring…' : 'Restore project to this commit'}
									</button>
								{/if}
								{#if c.url}
									<a class="gh" href={c.url} target="_blank" rel="noopener noreferrer">Open on GitHub <Icon name="external" size={12} /></a>
								{/if}
							</div>
						</div>
					{/if}
				</div>
			{/each}
		{/each}
	{/if}
</div>

<style>
	.controls {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
		padding: var(--space-2) var(--space-3);
		border-bottom: 1px solid var(--c-border);
		font-size: 13px;
	}
	.controls:empty {
		display: none;
	}
	.sel {
		height: 30px;
		padding: 0 8px;
		flex: 1;
		min-width: 0;
	}
	.check {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		color: var(--c-muted);
		white-space: nowrap;
	}
	.where {
		color: var(--c-muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.list {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		padding: var(--space-2) 0;
	}
	.ok {
		margin: var(--space-2) var(--space-3) 0;
		color: var(--c-success);
		font-size: 13px;
	}
	.acts {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		flex-wrap: wrap;
		margin-top: var(--space-2);
	}
	.acts .btn.sm {
		height: 28px;
		padding: 0 10px;
		font-size: 12.5px;
		gap: 6px;
	}
	.hint,
	.err {
		margin: var(--space-3);
		color: var(--c-muted);
		font-size: 13px;
	}
	.list > .btn {
		margin: 0 var(--space-3);
	}
	.err {
		color: var(--c-error);
	}
	.day {
		padding: var(--space-2) var(--space-3) 4px;
		font-size: 11px;
		font-weight: 600;
		letter-spacing: 0.04em;
		text-transform: uppercase;
		color: var(--c-muted);
	}
	.commit.open {
		background: var(--c-raised);
	}
	.item {
		display: grid;
		gap: 2px;
		width: 100%;
		padding: 8px var(--space-3);
		border: none;
		background: none;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.item:hover {
		background: var(--c-raised);
	}
	.row1 {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: 12px;
	}
	.time {
		font-weight: 600;
	}
	.sha {
		color: var(--c-muted);
		font-size: 11px;
	}
	.msg {
		font-size: 13px;
		overflow-wrap: anywhere;
	}
	.who {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 12px;
		color: var(--c-muted);
	}
	.dot {
		width: 6px;
		height: 6px;
		border-radius: 50%;
		background: var(--c-primary-solid);
	}
	.files {
		padding: 0 var(--space-3) var(--space-3);
		font-size: 12px;
	}
	.files ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 4px;
	}
	.files li {
		display: flex;
		align-items: baseline;
		gap: 6px;
		min-width: 0;
	}
	.files .mono {
		overflow-wrap: anywhere;
	}
	.st {
		flex-shrink: 0;
		width: 54px;
		color: var(--c-muted);
	}
	.st-added {
		color: var(--c-success);
	}
	.st-deleted {
		color: var(--c-error);
	}
	.link {
		border: none;
		background: none;
		padding: 0;
		color: var(--c-primary-text);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.link:hover {
		text-decoration: underline;
	}
	.delta {
		margin-left: auto;
		flex-shrink: 0;
	}
	.plus {
		color: var(--c-success);
	}
	.minus {
		color: var(--c-error);
	}
	.gh {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		margin-top: 8px;
		color: var(--c-primary-text);
		font-size: 12px;
	}
	.mono {
		font-family: var(--font-mono);
	}
</style>
