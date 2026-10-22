<!--
	GitPanel — clone the project with git, manage personal git tokens, and
	work with branches (create, compare, merge into the project, delete).
-->
<script lang="ts">
	import Modal from './Modal.svelte';
	import Icon from './Icon.svelte';
	import {
		ApiError,
		compareBranch,
		createBranch,
		createGitToken,
		deleteBranch,
		deleteGitToken,
		gitRepoInfo,
		listBranches,
		listGitTokens,
		mergeBranch,
		type Branch,
		type GitToken
	} from '$lib/api';

	interface Props {
		open: boolean;
		projectId: string;
		canWrite: boolean;
		onClose: () => void;
		/** Save pending edits before a branch operation. */
		beforeSync?: () => Promise<void>;
		/** Project files changed (after a merge). */
		onMerged: () => void;
		onSessionError: (e: unknown) => boolean;
		/** In the editor's side panel instead of a dialog. */
		inline?: boolean;
		/** Opens the GitHub dialog (shown as a link at the top). */
		onGithub?: () => void;
	}

	let { open, projectId, canWrite, onClose, beforeSync, onMerged, onSessionError, inline = false, onGithub }: Props = $props();

	let available = $state(true);
	let tokens = $state<GitToken[]>([]);
	let branches = $state<Branch[]>([]);
	let newToken = $state<string | null>(null);
	let tokenLabel = $state('');
	let branchName = $state('');
	let compare = $state<{ name: string; changes: { status: string; path: string }[] } | null>(null);
	let busy = $state('');
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	const cloneUrl = $derived(typeof location !== 'undefined' ? `${location.origin}/git/${projectId}.git` : '');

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

	async function refresh() {
		await act('load', async () => {
			const [info, t, b] = await Promise.all([gitRepoInfo(projectId), listGitTokens(), listBranches(projectId)]);
			available = info.available;
			tokens = t;
			branches = b;
		});
	}

	$effect(() => {
		if (open) {
			newToken = null;
			notice = null;
			compare = null;
			void refresh();
		}
	});

	const STATUS: Record<string, string> = { A: 'added', M: 'changed', D: 'deleted', R: 'renamed', C: 'copied' };
</script>

{#snippet content()}
	<div class="panel" class:inline>
		{#if !available}
			<p class="err">Git is not available on this server.</p>
		{/if}
		{#if onGithub}
			<button class="btn ghost gh" onclick={onGithub}><Icon name="git-branch" /> GitHub</button>
		{/if}
		<section>
			<h3>Branches</h3>
			{#if canWrite}
				<form
					class="row"
					onsubmit={(e) => {
						e.preventDefault();
						void act('branch', async () => {
							await beforeSync?.();
							const b = await createBranch(projectId, branchName.trim());
							notice = `Created ${b.name}.`;
							branchName = '';
							branches = await listBranches(projectId);
						});
					}}
				>
					<label class="sr-only" for="git-branch-name">New branch name</label>
					<input id="git-branch-name" class="field" placeholder="New branch from the project" maxlength="100" bind:value={branchName} />
					<button class="btn" type="submit" disabled={busy !== '' || !branchName.trim()}>Create branch</button>
				</form>
			{/if}
			<ul class="list branches">
				{#each branches as b (b.name)}
					<li>
						<span class="name">{b.name}{#if b.name === 'main'} <span class="pill muted">project</span>{/if}</span>
						{#if b.name !== 'main'}
							<span class="muted" data-testid="ahead-behind">{b.ahead} ahead · {b.behind} behind</span>
							<button class="btn ghost" disabled={busy !== ''} onclick={() => void act('compare', async () => { const c = await compareBranch(projectId, b.name); compare = { name: b.name, changes: c.changes }; })}>Compare</button>
							{#if canWrite}
								<button
									class="btn ghost"
									disabled={busy !== '' || b.ahead === 0}
									onclick={() =>
										void act('merge', async () => {
											if (!confirm(`Merge ${b.name} into the project?`)) return;
											await beforeSync?.();
											const r = await mergeBranch(projectId, b.name);
											notice = r.merged
												? `Merged ${b.name}: ${r.updated?.length ?? 0} updated, ${r.deleted?.length ?? 0} deleted${r.conflict_count ? `, ${r.conflict_count} conflict${r.conflict_count === 1 ? '' : 's'}` : ''}.`
												: 'Nothing to merge.';
											if (r.merged) onMerged();
											branches = await listBranches(projectId);
										})}>Merge</button
								>
								<button class="icon-btn" aria-label={`Delete branch ${b.name}`} disabled={busy !== ''} onclick={() => void act('delete', async () => { if (!confirm(`Delete branch ${b.name}?`)) return; await deleteBranch(projectId, b.name); if (compare?.name === b.name) compare = null; notice = `Deleted branch ${b.name}.`; branches = await listBranches(projectId); })}><Icon name="trash" /></button>
							{/if}
						{/if}
					</li>
				{/each}
			</ul>
			{#if compare}
				<div class="compare" aria-label={`Changes on ${compare.name}`}>
					<strong>{compare.name}</strong>
					{#if compare.changes.length === 0}
						<span class="muted"> · no differences</span>
					{:else}
						<ul>
							{#each compare.changes as c (c.path)}
								<li><span class="st">{STATUS[c.status] ?? c.status}</span> <code>{c.path}</code></li>
							{/each}
						</ul>
					{/if}
				</div>
			{/if}
		</section>

		<section>
			<h3>Clone</h3>
			<div class="row">
				<code class="url" data-testid="clone-url">git clone {cloneUrl}</code>
				<button class="icon-btn" title="Copy" aria-label="Copy clone command" onclick={() => void navigator.clipboard?.writeText(`git clone ${cloneUrl}`)}><Icon name="copy" /></button>
			</div>
			<p class="muted">Password: a git token below (any user name).</p>
		</section>

		<section>
			<h3>Git tokens</h3>
			{#if newToken}
				<div class="token-new" role="status">
					<code data-testid="new-token">{newToken}</code>
					<button class="icon-btn" title="Copy" aria-label="Copy token" onclick={() => void navigator.clipboard?.writeText(newToken ?? '')}><Icon name="copy" /></button>
				</div>
				<p class="muted">Shown once.</p>
			{/if}
			<form
				class="row"
				onsubmit={(e) => {
					e.preventDefault();
					void act('token', async () => {
						const t = await createGitToken(tokenLabel.trim());
						newToken = t.token;
						tokenLabel = '';
						tokens = await listGitTokens();
					});
				}}
			>
				<label class="sr-only" for="git-token-label">Token name</label>
				<input id="git-token-label" class="field" placeholder="Token name" maxlength="80" bind:value={tokenLabel} />
				<button class="btn" type="submit" disabled={busy !== ''}>Create token</button>
			</form>
			{#if tokens.length}
				<ul class="list">
					{#each tokens as t (t.id)}
						<li>
							<span class="name">{t.label || 'Untitled'}</span>
							<span class="muted">{t.last_used_at ? `used ${new Date(t.last_used_at).toLocaleDateString()}` : 'never used'}</span>
							<button class="icon-btn" aria-label={`Delete token ${t.label || 'Untitled'}`} onclick={() => void act('token', async () => { await deleteGitToken(t.id); tokens = await listGitTokens(); })}><Icon name="trash" /></button>
						</li>
					{/each}
				</ul>
			{/if}
		</section>

		{#if notice}<p class="ok" role="status">{notice}</p>{/if}
		{#if error}<p class="err" role="alert">{error}</p>{/if}
	</div>
{/snippet}

{#if inline}
	<section class="side" aria-label="Version control">
		<div class="head">
			<span class="title">Version control</span>
			<button class="icon-btn" title="Refresh" aria-label="Refresh branches" onclick={() => void refresh()}><Icon name="refresh" size={15} /></button>
			<button class="icon-btn" aria-label="Close version control" onclick={onClose}><Icon name="x" /></button>
		</div>
		{@render content()}
	</section>
{:else}
	<Modal {open} title="Git" {onClose} width="560px">
		{@render content()}
	</Modal>
{/if}

<style>
	.panel {
		display: grid;
		gap: 16px;
	}
	.side {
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
		flex-shrink: 0;
	}
	.title {
		flex: 1;
		font-family: var(--font-display);
		font-weight: 600;
		font-size: 15px;
	}
	/* Narrow side bar: the branch name gets its own line. */
	.panel.inline .list .name {
		flex-basis: 100%;
	}
	.panel.inline .url {
		flex-basis: 0;
	}
	.panel.inline {
		padding: 12px;
		overflow-y: auto;
		min-height: 0;
		align-content: start;
	}
	.gh {
		justify-self: start;
	}
	h3 {
		margin: 0 0 6px;
		font-size: 13px;
		font-weight: 600;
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
	.url,
	.token-new code {
		flex: 1;
		min-width: 0;
		padding: 6px 8px;
		border-radius: 6px;
		background: var(--c-raised);
		font-family: var(--font-mono);
		font-size: 12px;
		overflow-wrap: anywhere;
	}
	.token-new {
		display: flex;
		gap: 8px;
		align-items: center;
	}
	.muted {
		color: var(--c-muted);
		font-size: 12px;
		margin: 4px 0 0;
	}
	.list {
		list-style: none;
		margin: 8px 0 0;
		padding: 0;
		display: grid;
		gap: 4px;
	}
	.list li {
		display: flex;
		gap: 8px;
		align-items: center;
		flex-wrap: wrap;
	}
	.list .name {
		flex: 1;
		min-width: 0;
		font-family: var(--font-mono);
		font-size: 13px;
		overflow-wrap: anywhere;
	}
	.compare {
		margin-top: 8px;
		padding: 8px 10px;
		border: 1px solid var(--c-border);
		border-radius: 8px;
		font-size: 13px;
	}
	.compare ul {
		margin: 6px 0 0;
		padding-left: 18px;
	}
	.compare .st {
		color: var(--c-muted);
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
