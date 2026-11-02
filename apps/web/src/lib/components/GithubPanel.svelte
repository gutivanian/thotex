<!--
	GithubPanel — GitHub sync for one project: link a repository (owner),
	push the project as a commit, pull commits back, unlink.
-->
<script lang="ts">
	import Modal from './Modal.svelte';
	import GithubToken from './GithubToken.svelte';
	import RepoPicker from './RepoPicker.svelte';
	import {
		ApiError,
		getGithubToken,
		githubLink,
		githubPull,
		githubPush,
		githubRepos,
		githubStatus,
		githubUnlink
	} from '$lib/api';
	import type { GithubRepo, GithubStatus, PullResult } from '$lib/types';

	interface Props {
		open: boolean;
		projectId: string;
		projectName: string;
		isOwner: boolean;
		canWrite: boolean;
		onClose: () => void;
		/** Save pending edits before a push or pull. */
		beforeSync?: () => Promise<void>;
		/** Files changed in the project (after a pull). */
		onPulled: (r: PullResult) => void;
		/** Called with an ApiError 401 (session over). */
		onSessionError: (e: unknown) => boolean;
		/** Inside the Version control side panel instead of a dialog. */
		inline?: boolean;
	}

	let { open, projectId, projectName, isOwner, canWrite, onClose, beforeSync, onPulled, onSessionError, inline = false }: Props = $props();

	let token = $state<string | null>(getGithubToken());
	let status = $state<GithubStatus | null>(null);
	let loading = $state(false);
	let busy = $state<'' | 'link' | 'push' | 'pull' | 'unlink'>('');
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);
	let pullResult = $state<PullResult | null>(null);

	// Link form
	let repos = $state<GithubRepo[]>([]);
	let login = $state('');
	let createNew = $state(true);
	let repoName = $state('');
	/** The suggested name for a new repository, kept while "Existing" is chosen. */
	let newRepoName = $state('');
	let branch = $state('');
	let makePrivate = $state(true);
	let message = $state('');

	function errText(e: unknown): string {
		if (e instanceof ApiError) return `${e.message}${e.code ? ` (${e.code})` : ''}`;
		return e instanceof Error ? e.message : String(e);
	}

	function handle(e: unknown) {
		if (!onSessionError(e)) error = errText(e);
	}

	async function refresh() {
		loading = true;
		error = null;
		try {
			status = await githubStatus(projectId);
			if (!status.linked && token && isOwner) {
				const r = await githubRepos();
				repos = r.repos;
				login = r.login;
				newRepoName ||= `${r.login}/${projectName.trim().replace(/[^A-Za-z0-9._-]+/g, '-').replace(/^-+|-+$/g, '') || 'thotex-project'}`;
				if (createNew && !repoName) repoName = newRepoName;
			}
		} catch (e) {
			handle(e);
		} finally {
			loading = false;
		}
	}

	$effect(() => {
		if (open) {
			notice = null;
			pullResult = null;
			void refresh();
		}
	});

	async function doLink() {
		busy = 'link';
		error = null;
		try {
			const r = await githubLink(projectId, {
				repo: repoName.trim(),
				branch: branch.trim() || undefined,
				create: createNew,
				private: makePrivate
			});
			notice = `Linked to ${r.repo} (${r.branch}).`;
			await refresh();
		} catch (e) {
			handle(e);
		} finally {
			busy = '';
		}
	}

	async function doPush() {
		busy = 'push';
		error = null;
		notice = null;
		try {
			await beforeSync?.();
			const r = await githubPush(projectId, message.trim());
			notice = r.pushed ? `Pushed ${r.commit?.slice(0, 7)}.` : 'Nothing to push.';
			message = '';
			await refresh();
		} catch (e) {
			handle(e);
		} finally {
			busy = '';
		}
	}

	async function doPull() {
		busy = 'pull';
		error = null;
		notice = null;
		try {
			await beforeSync?.();
			const r = await githubPull(projectId);
			pullResult = r;
			notice = r.pulled
				? `Pulled ${r.commit?.slice(0, 7)}: ${r.updated?.length ?? 0} updated, ${r.deleted?.length ?? 0} deleted${r.conflict_count ? `, ${r.conflict_count} conflict${r.conflict_count === 1 ? '' : 's'}` : ''}.`
				: 'Already up to date.';
			if (r.pulled) onPulled(r);
			await refresh();
		} catch (e) {
			handle(e);
		} finally {
			busy = '';
		}
	}

	async function doUnlink() {
		busy = 'unlink';
		error = null;
		try {
			await githubUnlink(projectId);
			notice = 'Unlinked.';
			await refresh();
		} catch (e) {
			handle(e);
		} finally {
			busy = '';
		}
	}

	const changes = $derived(
		(status?.local_changes?.changed.length ?? 0) + (status?.local_changes?.deleted.length ?? 0)
	);
</script>

{#snippet content()}
	<div class="panel" class:inline>
		<GithubToken
			onChange={(t) => {
				token = t;
				void refresh();
			}}
		/>

		{#if loading && !status}
			<p class="muted">Loading…</p>
		{:else if status?.linked}
			<dl class="facts">
				<div>
					<dt>Repository</dt>
					<dd><a href={`https://github.com/${status.repo}/tree/${status.branch}`} target="_blank" rel="noopener noreferrer">{status.repo}</a> · {status.branch}</dd>
				</div>
				<div>
					<dt>Last sync</dt>
					<dd>{status.synced_at ? new Date(status.synced_at).toLocaleString() : '—'}{status.base_commit ? ` · ${status.base_commit.slice(0, 7)}` : ''}</dd>
				</div>
				<div>
					<dt>ThoTeX changes</dt>
					<dd data-testid="gh-local-changes">{changes}</dd>
				</div>
				{#if status.remote}
					<div>
						<dt>GitHub</dt>
						<dd data-testid="gh-remote">{status.remote.has_new_commits ? 'New commits' : 'Up to date'}</dd>
					</div>
				{/if}
			</dl>

			{#if canWrite && token}
				<div class="actions">
					<button class="btn" disabled={busy !== ''} onclick={() => void doPull()}>{busy === 'pull' ? 'Pulling…' : 'Pull from GitHub'}</button>
				</div>
				<form
					class="push"
					onsubmit={(e) => {
						e.preventDefault();
						void doPush();
					}}
				>
					<label class="sr-only" for="gh-msg">Commit message</label>
					<input id="gh-msg" class="field" bind:value={message} placeholder="Commit message" maxlength="500" />
					<button class="btn primary" type="submit" disabled={busy !== ''}>{busy === 'push' ? 'Pushing…' : 'Push to GitHub'}</button>
				</form>
			{/if}

			{#if pullResult?.conflicts?.length}
				<ul class="conflicts" aria-label="Files changed on both sides">
					{#each pullResult.conflicts as c (c.path)}
						<li><code>{c.path}</code> <span class:bad={c.resolution === 'conflict markers'}>{c.resolution}</span></li>
					{/each}
				</ul>
			{/if}

			{#if isOwner}
				<button class="btn ghost danger-text" disabled={busy !== ''} onclick={() => void doUnlink()}>Unlink</button>
			{/if}
		{:else if status}
			{#if !isOwner}
				<p class="muted">Not linked.</p>
			{:else if token}
				<form
					class="link-form"
					onsubmit={(e) => {
						e.preventDefault();
						void doLink();
					}}
				>
					<div class="seg" role="radiogroup" aria-label="Repository type">
						<label><input type="radio" name="gh-mode" checked={createNew} onchange={() => { createNew = true; repoName = newRepoName; }} /> New repository</label>
						<label><input type="radio" name="gh-mode" checked={!createNew} onchange={() => { if (createNew) newRepoName = repoName; createNew = false; repoName = ''; }} /> Existing, empty</label>
					</div>
					<label for="gh-repo">Repository</label>
					{#if createNew}
						<input id="gh-repo" class="field" bind:value={repoName} placeholder={`${login || 'owner'}/name`} autocomplete="off" />
					{:else}
						<RepoPicker id="gh-repo" repos={repos.filter((r) => r.can_push)} bind:value={repoName} loading={loading} />
					{/if}
					<label for="gh-branch">Branch</label>
					<input id="gh-branch" class="field" bind:value={branch} placeholder="default" autocomplete="off" />
					{#if createNew}
						<label class="check"><input type="checkbox" bind:checked={makePrivate} /> Private</label>
					{/if}
					<button class="btn primary" type="submit" disabled={busy !== '' || !repoName.trim()}>{busy === 'link' ? 'Linking…' : 'Link and push'}</button>
				</form>
			{/if}
		{/if}

		{#if notice}<p class="ok" role="status">{notice}</p>{/if}
		{#if error}<p class="err" role="alert">{error}</p>{/if}
	</div>
{/snippet}

{#if inline}
	{@render content()}
{:else}
	<Modal {open} title="GitHub" {onClose} width="480px">
		{@render content()}
	</Modal>
{/if}

<style>
	.panel {
		display: grid;
		gap: 14px;
	}
	.panel.inline {
		padding: 12px;
		align-content: start;
	}
	.muted {
		color: var(--c-muted);
		margin: 0;
	}
	.facts {
		display: grid;
		gap: 6px;
		margin: 0;
	}
	.facts div {
		display: flex;
		gap: 10px;
	}
	.facts dt {
		width: 120px;
		flex: none;
		color: var(--c-muted);
	}
	.facts dd {
		margin: 0;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.facts a {
		color: var(--c-primary-text);
	}
	.actions,
	.push {
		display: flex;
		gap: 8px;
		flex-wrap: wrap;
	}
	.push .field {
		flex: 1;
		min-width: 160px;
	}
	.link-form {
		display: grid;
		gap: 6px;
	}
	.link-form > label:not(.check) {
		font-size: 13px;
		font-weight: 500;
		margin-top: 4px;
	}
	.seg {
		display: flex;
		gap: 16px;
		flex-wrap: wrap;
		font-size: 13px;
	}
	.check {
		display: flex;
		gap: 6px;
		align-items: center;
		font-size: 13px;
	}
	.conflicts {
		margin: 0;
		padding-left: 18px;
		font-size: 13px;
	}
	.conflicts code {
		font-family: var(--font-mono);
	}
	.conflicts span {
		color: var(--c-muted);
	}
	.conflicts .bad {
		color: var(--c-error);
	}
	.ok {
		color: var(--c-success);
		margin: 0;
	}
	.err {
		color: var(--c-error);
		margin: 0;
	}
	.danger-text {
		justify-self: start;
		color: var(--c-error);
	}
</style>
